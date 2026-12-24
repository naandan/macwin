//! Master volume via Core Audio (UI thread, STA).

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;

pub struct Audio {
    ep: Option<IAudioEndpointVolume>,
    fetched: Instant,
}

impl Audio {
    pub fn new() -> Audio {
        Audio { ep: None, fetched: Instant::now() - Duration::from_secs(60) }
    }

    fn endpoint(&mut self) -> Option<&IAudioEndpointVolume> {
        // Re-acquire periodically so we follow default-device changes (headphones etc).
        if self.ep.is_none() || self.fetched.elapsed() > Duration::from_secs(3) {
            self.fetched = Instant::now();
            self.ep = unsafe {
                (|| -> windows::core::Result<IAudioEndpointVolume> {
                    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
                    dev.Activate(CLSCTX_ALL, None)
                })()
                .ok()
            };
        }
        self.ep.as_ref()
    }

    /// Name of the speakers or headphones in use.
    pub fn name(&self) -> String {
        unsafe {
            (|| -> windows::core::Result<String> {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
                Ok(dev.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string())
            })()
            .unwrap_or_default()
        }
    }

    /// (volume 0..1, muted)
    pub fn get(&mut self) -> Option<(f32, bool)> {
        let ep = self.endpoint()?;
        unsafe {
            let v = ep.GetMasterVolumeLevelScalar().ok()?;
            let m = ep.GetMute().ok()?.as_bool();
            Some((v, m))
        }
    }

    pub fn set(&mut self, v: f32) {
        if let Some(ep) = self.endpoint() {
            unsafe {
                let _ = ep.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                if v > 0.0 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn set_mute(&mut self, m: bool) {
        if let Some(ep) = self.endpoint() {
            unsafe {
                let _ = ep.SetMute(m, std::ptr::null());
            }
        }
    }
}
