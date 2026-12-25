//! Background worker for slow / blocking system APIs:
//! media sessions (SMTC), radios (Wi-Fi/Bluetooth) and the weather.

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
use windows::Storage::FileAccessMode;
use windows::Storage::Streams::{FileRandomAccessStream, IRandomAccessStream, IRandomAccessStreamReference, InMemoryRandomAccessStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::gfx::{pixmap_from_bgra, Rgba};

#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub playing: bool,
    pub art: Option<Arc<Pixmap>>,
    /// Average colour of the artwork, brightened for use on black.
    pub tint: Option<Rgba>,
    /// Position and length in seconds, as of `at`. Length 0 = unknown.
    pub pos: f32,
    pub len: f32,
    pub at: Option<Instant>,
}

impl Media {
    pub fn position(&self) -> f32 {
        let run = self.at.filter(|_| self.playing).map_or(0.0, |t| t.elapsed().as_secs_f32());
        (self.pos + run).clamp(0.0, self.len.max(0.0))
    }
}

fn art_tint(pm: &Pixmap) -> Rgba {
    // Weighted by saturation: covers are often mostly black or white.
    let (mut n, mut c) = (0.0f32, [0.0f32; 3]);
    for p in pm.pixels().iter().step_by(7) {
        let v = [p.red() as f32, p.green() as f32, p.blue() as f32];
        let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
        let w = 1.0 + (hi - lo) * 0.6;
        n += w;
        (0..3).for_each(|i| c[i] += v[i] * w);
    }
    let c = c.map(|x| x / n.max(1.0));
    let k = 215.0 / c[0].max(c[1]).max(c[2]).max(30.0);
    let f = |x: f32| (x * k).clamp(0.0, 255.0) as u8;
    Rgba::rgb(f(c[0]), f(c[1]), f(c[2]))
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
    pub feels: f32,
    pub humidity: i32,
    /// The next hours, starting now.
    pub hours: Vec<Hour>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub h: u8,
    pub temp: f32,
    pub code: i32,
    pub is_day: bool,
    /// Chance of rain in percent.
    pub rain: i32,
}

/// Answer of the Windows location service.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Locate {
    #[default]
    Idle,
    Busy,
    Found(f64, f64),
    Failed,
}

#[derive(Clone, Default)]
pub struct SysState {
    pub weather: Option<Weather>,
    pub media: Option<Media>,
    /// None = no such radio / no access.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub locate: Locate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    /// Jump to a position in the track (seconds).
    Seek(f32),
    Locate,
    SetWifi(bool),
    SetBluetooth(bool),
    SetAllRadios(bool),
    /// Latitude, longitude of the global location.
    SetLocation(f64, f64),
}

fn fetch_weather(lat: f64, lon: f64) -> Option<Weather> {
    let path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &current=temperature_2m,weather_code,is_day,apparent_temperature,relative_humidity_2m\
         &hourly=temperature_2m,weather_code,is_day,precipitation_probability&forecast_hours=8&daily=temperature_2m_max,temperature_2m_min\
         &timezone=auto&forecast_days=1"
    );
    parse_weather(&crate::http::get("api.open-meteo.com", &path).ok()?)
}

fn parse_weather(text: &str) -> Option<Weather> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let cur = &v["current"];
    let daily = &v["daily"];
    let hourly = &v["hourly"];
    let hours = (0..hourly["time"].as_array().map_or(0, |t| t.len()))
        .filter_map(|i| {
            Some(Hour {
                // "2026-01-16T10:00"
                h: hourly["time"][i].as_str()?.get(11..13)?.parse().ok()?,
                temp: hourly["temperature_2m"][i].as_f64()? as f32,
                code: hourly["weather_code"][i].as_i64()? as i32,
                is_day: hourly["is_day"][i].as_i64().unwrap_or(1) == 1,
                rain: hourly["precipitation_probability"][i].as_i64().unwrap_or(0) as i32,
            })
        })
        .collect();
    let temp = cur["temperature_2m"].as_f64()? as f32;
    Some(Weather {
        feels: cur["apparent_temperature"].as_f64().map_or(temp, |v| v as f32),
        humidity: cur["relative_humidity_2m"].as_f64().unwrap_or(0.0) as i32,
        hours,
        temp,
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
    image_from(&props.Thumbnail().ok()?, 128).map(Arc::new)
}

/// Decode an image stream, cropped to a square of `size` pixels.
pub fn image_from(src: &impl Interface, size: u32) -> Option<Pixmap> {
    (|| -> windows::core::Result<Option<Pixmap>> {
        let src: IRandomAccessStreamReference = src.cast()?;
        let stream: IRandomAccessStream = src.OpenReadAsync()?.get()?.cast()?;
        let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (dec.PixelWidth()? as f32, dec.PixelHeight()? as f32);
        if w < 1.0 || h < 1.0 {
            return Ok(None);
        }
        #[allow(non_snake_case)]
        let S = size;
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
        Ok(pixmap_from_bgra(&data, S, S, false))
    })()
    .ok()
    .flatten()
}

/// A picture file, upright and at most `max` pixels on its longer side, and its real size.
pub fn picture(path: &str, max: u32) -> Option<(Pixmap, u32, u32)> {
    let open = || -> windows::core::Result<IRandomAccessStream> { FileRandomAccessStream::OpenAsync(&path.into(), FileAccessMode::Read)?.get() };
    picture_from(&open().ok()?, max)
}

fn picture_from(stream: &IRandomAccessStream, max: u32) -> Option<(Pixmap, u32, u32)> {
    (|| -> windows::core::Result<Option<(Pixmap, u32, u32)>> {
        let dec = BitmapDecoder::CreateAsync(stream)?.get()?;
        let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
        let turned = dec.OrientedPixelWidth()? != w;
        let k = (max as f32 / w.max(h).max(1) as f32).min(1.0);
        let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let tf = BitmapTransform::new()?;
        tf.SetScaledWidth(sw)?;
        tf.SetScaledHeight(sh)?;
        tf.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let pd = dec
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &tf,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        let data = pd.DetachPixelData()?;
        let ((sw, sh), (w, h)) = if turned { ((sh, sw), (h, w)) } else { ((sw, sh), (w, h)) };
        Ok(pixmap_from_bgra(&data, sw, sh, false).map(|p| (p, w, h)))
    })()
    .ok()
    .flatten()
}

/// First page of a PDF and the number of pages.
pub fn pdf_page(path: &str, max: u32) -> Option<(Pixmap, u32)> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    (|| -> windows::core::Result<Option<(Pixmap, u32)>> {
        let file = FileRandomAccessStream::OpenAsync(&path.into(), FileAccessMode::Read)?.get()?;
        let doc = PdfDocument::LoadFromStreamAsync(&file)?.get()?;
        let page = doc.GetPage(0)?;
        let size = page.Size()?;
        let o = PdfPageRenderOptions::new()?;
        let k = max as f32 / size.Width.max(size.Height).max(1.0);
        o.SetDestinationWidth((size.Width * k) as u32)?;
        o.SetDestinationHeight((size.Height * k) as u32)?;
        let out = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&out, &o)?.get()?;
        Ok(picture_from(&out.cast()?, max).map(|p| (p.0, doc.PageCount().unwrap_or(1))))
    })()
    .ok()
    .flatten()
}

/// Position from the Windows location service (Wi-Fi, GPS or IP, Windows decides).
fn locate() -> Option<(f64, f64)> {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if Geolocator::RequestAccessAsync().ok()?.get().ok()? != GeolocationAccessStatus::Allowed {
        return None;
    }
    let g = Geolocator::new().ok()?;
    let p = g
        .GetGeopositionAsyncWithAgeAndTimeout(
            windows::Foundation::TimeSpan { Duration: 600 * 10_000_000 },
            windows::Foundation::TimeSpan { Duration: 20 * 10_000_000 },
        )
        .ok()?
        .get()
        .ok()?;
    let b = p.Coordinate().ok()?.Point().ok()?.Position().ok()?;
    Some((b.Latitude, b.Longitude))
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
    let (mut t_media, mut t_radio) = (long_ago, long_ago);
    let mut radio_list = radios();
    let mut art_key = String::new();
    let mut art: Option<Arc<Pixmap>> = None;
    let mut art_tries = 0;
    let mut location: Option<(f64, f64)> = None;
    let mut t_weather = long_ago;

    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(first) => {
                let mut cmds = vec![first];
                while let Ok(c) = rx.try_recv() {
                    cmds.push(c);
                }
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
                        Cmd::Seek(p) => {
                            if let Some(s) = &session {
                                let _ = s.TryChangePlaybackPositionAsync((p as f64 * 1e7) as i64).and_then(|o| o.get());
                            }
                        }
                        Cmd::Locate => {
                            state.lock().unwrap().locate = Locate::Busy;
                            let st = state.clone();
                            // The first request can sit in a Windows consent prompt.
                            std::thread::spawn(move || {
                                let r = locate().map_or(Locate::Failed, |(la, lo)| Locate::Found(la, lo));
                                st.lock().unwrap().locate = r;
                            });
                        }
                        Cmd::SetWifi(on) => set_radio(&radio_list, Some(RadioKind::WiFi), on),
                        Cmd::SetBluetooth(on) => set_radio(&radio_list, Some(RadioKind::Bluetooth), on),
                        Cmd::SetAllRadios(on) => set_radio(&radio_list, None, on),
                        Cmd::SetLocation(la, lo) => {
                            location = Some((la, lo));
                            t_weather = long_ago;
                        }
                    }
                    match c {
                        Cmd::SetWifi(_) | Cmd::SetBluetooth(_) | Cmd::SetAllRadios(_) => t_radio = long_ago,
                        Cmd::PlayPause | Cmd::Next | Cmd::Prev | Cmd::Seek(_) => t_media = long_ago,
                        _ => {}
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
                let (mut pos, mut len) = (0.0, 0.0);
                if let Ok(t) = s.GetTimelineProperties() {
                    let secs = |d: windows::core::Result<windows::Foundation::TimeSpan>| d.map_or(0.0, |d| d.Duration as f32 / 1e7);
                    pos = secs(t.Position());
                    len = secs(t.EndTime());
                    // Apps report the position now and then: add the time since.
                    if let Ok(u) = t.LastUpdatedTime() {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) + 11_644_473_600.0;
                        let since = now - u.UniversalTime as f64 / 1e7;
                        if playing && (0.0..86_400.0).contains(&since) {
                            pos += since as f32;
                        }
                    }
                }
                let tint = art.as_ref().map(|a| art_tint(a));
                Some(Media { title, artist, source, playing, art: art.clone(), tint, pos, len, at: Some(Instant::now()) })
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_answer() {
        let t = r#"{"utc_offset_seconds":25200,"current":{"temperature_2m":27.4,"weather_code":61,"is_day":0,"apparent_temperature":31.0,"relative_humidity_2m":88},
            "hourly":{"time":["2026-01-16T19:00","2026-01-16T20:00"],"temperature_2m":[27.0,26.5],"weather_code":[61,3],"is_day":[0,0],"precipitation_probability":[70,null]},
            "daily":{"temperature_2m_max":[31.2],"temperature_2m_min":[23.9]}}"#;
        let w = parse_weather(t).unwrap();
        assert_eq!((w.feels, w.humidity, w.utc_offset), (31.0, 88, 7.0));
        assert_eq!((w.hours.len(), w.hours[0].h, w.hours[0].rain, w.hours[1].rain), (2, 19, 70, 0));
    }

    #[test]
    fn position_runs_only_while_playing() {
        let m = Media { pos: 10.0, len: 12.0, at: Some(Instant::now() - Duration::from_secs(5)), ..Default::default() };
        assert_eq!(m.position(), 10.0);
        assert_eq!(Media { playing: true, ..m }.position(), 12.0);
    }
}

#[cfg(test)]
mod online {
    /// Needs internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn weather() {
        let t = crate::http::get("api.open-meteo.com", "/v1/forecast?latitude=-6.2&longitude=106.8&current=temperature_2m");
        assert!(t.as_ref().is_ok_and(|t| t.contains("temperature_2m")), "{t:?}");
        assert!(super::fetch_weather(-6.2, 106.8).is_some_and(|w| !w.hours.is_empty()));
        assert!(crate::http::get("api.open-meteo.com", "/nothing-here").is_err());
        // Bad certificates must be refused.
        assert!(crate::http::get("expired.badssl.com", "/").is_err());
    }
}
