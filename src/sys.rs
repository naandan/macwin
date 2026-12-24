//! Background worker for slow / blocking system APIs:
//! media sessions (SMTC), radios (Wi-Fi/Bluetooth) and display brightness.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use windows::core::Interface;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Graphics::Imaging::*;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStream;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::gfx::pixmap_from_bgra;

#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub playing: bool,
    pub art: Option<Arc<Pixmap>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    /// °C
    pub temp: f32,
    pub high: f32,
    pub low: f32,
    /// WMO weather code
    pub code: i32,
    pub is_day: bool,
    /// UTC offset of the location in hours.
    pub utc_offset: f64,
}

#[derive(Clone, Default)]
pub struct SysState {
    pub weather: Option<Weather>,
    pub media: Option<Media>,
    /// None = no such radio / no access.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// 0..1, None = not supported (e.g. desktop monitor without WMI brightness).
    pub brightness: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    SetWifi(bool),
    SetBluetooth(bool),
    SetAllRadios(bool),
    SetBrightness(f32),
    /// Latitude, longitude of the global location.
    SetLocation(f64, f64),
}

fn fetch_weather(lat: f64, lon: f64) -> Option<Weather> {
    use windows::Foundation::Uri;
    use windows::Web::Http::HttpClient;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &current=temperature_2m,weather_code,is_day&daily=temperature_2m_max,temperature_2m_min\
         &timezone=auto&forecast_days=1"
    );
    // curl.exe ships with Windows 10+ and uses the system TLS stack with normal certificate
    // checks; the WinRT HttpClient fails on some machines (0x80072F8F), so it's only a fallback.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let curl = Command::new("curl.exe")
        .args(["-s", "-f", "-m", "15", &url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string());
    let text = match curl {
        Some(t) => t,
        None => (|| -> windows::core::Result<String> {
            let client = HttpClient::new()?;
            let uri = Uri::CreateUri(&windows::core::HSTRING::from(url.as_str()))?;
            Ok(client.GetStringAsync(&uri)?.get()?.to_string())
        })()
        .ok()?,
    };
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let cur = &v["current"];
    let daily = &v["daily"];
    Some(Weather {
        temp: cur["temperature_2m"].as_f64()? as f32,
        code: cur["weather_code"].as_i64()? as i32,
        is_day: cur["is_day"].as_i64().unwrap_or(1) == 1,
        utc_offset: v["utc_offset_seconds"].as_f64()? / 3600.0,
        high: daily["temperature_2m_max"][0].as_f64()? as f32,
        low: daily["temperature_2m_min"][0].as_f64()? as f32,
    })
}

pub fn spawn() -> (Arc<Mutex<SysState>>, Sender<Cmd>) {
    let state = Arc::new(Mutex::new(SysState::default()));
    let (tx, rx) = channel();
    let st = state.clone();
    std::thread::spawn(move || worker(st, rx));
    (state, tx)
}

fn ps(script: &str) -> Option<String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn read_brightness() -> Option<f32> {
    let s = ps("(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness")?;
    s.parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
}

fn write_brightness(v: f32) {
    let pct = (v.clamp(0.0, 1.0) * 100.0).round() as u32;
    ps(&format!(
        "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods | Select-Object -First 1).WmiSetBrightness(1,{pct}) | Out-Null"
    ));
}

fn radios() -> Vec<Radio> {
    (|| -> windows::core::Result<Vec<Radio>> {
        let v = Radio::GetRadiosAsync()?.get()?;
        let mut out = Vec::new();
        for i in 0..v.Size()? {
            out.push(v.GetAt(i)?);
        }
        Ok(out)
    })()
    .unwrap_or_default()
}

fn radio_state(list: &[Radio], kind: RadioKind) -> Option<bool> {
    list.iter()
        .find(|r| r.Kind().ok() == Some(kind))
        .and_then(|r| r.State().ok())
        .map(|s| s == RadioState::On)
}

fn set_radio(list: &[Radio], kind: Option<RadioKind>, on: bool) {
    let st = if on { RadioState::On } else { RadioState::Off };
    for r in list {
        if kind.map_or(true, |k| r.Kind().ok() == Some(k)) {
            if let Ok(op) = r.SetStateAsync(st) {
                let _ = op.get();
            }
        }
    }
}

fn pretty_source(aumid: &str) -> String {
    let s = aumid.rsplit('!').next().unwrap_or(aumid);
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s);
    let s = s.rsplit('.').next().unwrap_or(s);
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn load_art(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Arc<Pixmap>> {
    (|| -> windows::core::Result<Option<Arc<Pixmap>>> {
        let thumb = props.Thumbnail()?;
        let stream: IRandomAccessStream = thumb.OpenReadAsync()?.get()?.cast()?;
        let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (dec.PixelWidth()? as f32, dec.PixelHeight()? as f32);
        if w < 1.0 || h < 1.0 {
            return Ok(None);
        }
        const S: u32 = 128;
        let k = S as f32 / w.min(h);
        let (sw, sh) = (((w * k).round() as u32).max(S), ((h * k).round() as u32).max(S));
        let tf = BitmapTransform::new()?;
        tf.SetScaledWidth(sw)?;
        tf.SetScaledHeight(sh)?;
        tf.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        tf.SetBounds(BitmapBounds { X: (sw - S) / 2, Y: (sh - S) / 2, Width: S, Height: S })?;
        let pd = dec
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &tf,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        let data = pd.DetachPixelData()?;
        Ok(pixmap_from_bgra(&data, S, S, false).map(Arc::new))
    })()
    .ok()
    .flatten()
}

fn worker(state: Arc<Mutex<SysState>>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mgr = Manager::RequestAsync().and_then(|op| op.get()).ok();
    if let Ok(op) = Radio::RequestAccessAsync() {
        let _ = op.get();
    }
    let long_ago = Instant::now() - Duration::from_secs(3600);
    let (mut t_media, mut t_radio, mut t_bright) = (long_ago, long_ago, long_ago);
    let mut radio_list = radios();
    let mut art_key = String::new();
    let mut art: Option<Arc<Pixmap>> = None;
    let mut art_tries = 0;
    let mut brightness_supported = true;
    let mut location: Option<(f64, f64)> = None;
    let mut t_weather = long_ago;

    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(first) => {
                let mut cmds = vec![first];
                while let Ok(c) = rx.try_recv() {
                    cmds.push(c);
                }
                // Coalesce brightness drags: only the last value matters.
                let last_b = cmds.iter().rev().find_map(|c| match c {
                    Cmd::SetBrightness(v) => Some(*v),
                    _ => None,
                });
                for c in cmds {
                    let session = mgr.as_ref().and_then(|m| m.GetCurrentSession().ok());
                    match c {
                        Cmd::PlayPause => {
                            if let Some(s) = &session {
                                let _ = s.TryTogglePlayPauseAsync().and_then(|o| o.get());
                            }
                        }
                        Cmd::Next => {
                            if let Some(s) = &session {
                                let _ = s.TrySkipNextAsync().and_then(|o| o.get());
                            }
                        }
                        Cmd::Prev => {
                            if let Some(s) = &session {
                                let _ = s.TrySkipPreviousAsync().and_then(|o| o.get());
                            }
                        }
                        Cmd::SetWifi(on) => set_radio(&radio_list, Some(RadioKind::WiFi), on),
                        Cmd::SetBluetooth(on) => set_radio(&radio_list, Some(RadioKind::Bluetooth), on),
                        Cmd::SetAllRadios(on) => set_radio(&radio_list, None, on),
                        Cmd::SetBrightness(_) => {}
                        Cmd::SetLocation(la, lo) => {
                            location = Some((la, lo));
                            t_weather = long_ago;
                        }
                    }
                    match c {
                        Cmd::SetWifi(_) | Cmd::SetBluetooth(_) | Cmd::SetAllRadios(_) => t_radio = long_ago,
                        Cmd::PlayPause | Cmd::Next | Cmd::Prev => t_media = long_ago,
                        _ => {}
                    }
                }
                if let Some(v) = last_b {
                    if brightness_supported {
                        write_brightness(v);
                        state.lock().unwrap().brightness = Some(v);
                        t_bright = Instant::now();
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        let now = Instant::now();

        if now - t_media > Duration::from_millis(800) {
            t_media = now;
            let media = mgr.as_ref().and_then(|m| m.GetCurrentSession().ok()).and_then(|s| {
                let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
                let title = props.Title().ok()?.to_string();
                let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
                let playing = s
                    .GetPlaybackInfo()
                    .and_then(|i| i.PlaybackStatus())
                    .map(|st| st == Status::Playing)
                    .unwrap_or(false);
                let source = pretty_source(&s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default());
                let key = format!("{title}\u{1}{artist}");
                if key != art_key {
                    art_key = key;
                    art = None;
                    art_tries = 0;
                }
                // Thumbnails often arrive a moment after the track changes: retry a few times.
                if art.is_none() && art_tries < 4 {
                    art_tries += 1;
                    art = load_art(&props);
                }
                if title.is_empty() {
                    return None;
                }
                Some(Media { title, artist, source, playing, art: art.clone() })
            });
            state.lock().unwrap().media = media;
        }

        if now - t_radio > Duration::from_secs(3) {
            t_radio = now;
            radio_list = radios();
            let (w, b) = (
                radio_state(&radio_list, RadioKind::WiFi),
                radio_state(&radio_list, RadioKind::Bluetooth),
            );
            let mut s = state.lock().unwrap();
            s.wifi = w;
            s.bluetooth = b;
        }

        if let Some((la, lo)) = location {
            // Every 20 minutes; retry after 1 minute on failure.
            let due = if state.lock().unwrap().weather.is_some() { 1200 } else { 60 };
            if now - t_weather > Duration::from_secs(due) {
                t_weather = now;
                if let Some(w) = fetch_weather(la, lo) {
                    state.lock().unwrap().weather = Some(w);
                }
            }
        }

        if brightness_supported && now - t_bright > Duration::from_secs(8) {
            t_bright = now;
            let b = read_brightness();
            if b.is_none() {
                brightness_supported = false;
            }
            state.lock().unwrap().brightness = b;
        }
    }
}
