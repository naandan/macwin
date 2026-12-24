//! What works differently when MacWin was installed as an MSIX package (Microsoft Store).
//! Windows keeps a packaged app's registry and AppData writes to itself, so settings that
//! other programs must see need another way.

use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::*;
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// None for the plain macwin.exe.
pub fn family() -> Option<&'static str> {
    static F: OnceLock<Option<String>> = OnceLock::new();
    F.get_or_init(|| unsafe {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        let r = GetCurrentPackageFamilyName(&mut n, PWSTR(buf.as_mut_ptr()));
        (r == ERROR_SUCCESS && n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
    })
    .as_deref()
}

pub fn packaged() -> bool {
    family().is_some()
}

/// The package's own data folder, which other programs (Explorer, Notepad) see too.
pub fn data_dir() -> Option<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(base).join("Packages").join(family()?).join("LocalState"))
}

/// Runs WinRT calls that wait on a thread of their own, so the window thread can't lock up.
fn off_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Option<T> {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        f().ok()
    })
    .join()
    .ok()?
}

/// Must match TaskId in packaging/AppxManifest.xml.
fn task() -> Result<StartupTask> {
    StartupTask::GetAsync(h!("MacWin"))?.get()
}

pub fn autostart() -> bool {
    off_thread(|| task()?.State()).is_some_and(|s| s == StartupTaskState::Enabled || s == StartupTaskState::EnabledByPolicy)
}

pub fn set_autostart(on: bool) {
    let blocked = off_thread(move || {
        let t = task()?;
        if on {
            Ok(t.RequestEnableAsync()?.get()? == StartupTaskState::DisabledByUser)
        } else {
            t.Disable()?;
            Ok(false)
        }
    });
    // Once switched off in Windows, only the user can switch it on again, over there.
    if blocked == Some(true) {
        crate::util::shell_open("ms-settings:startupapps", "", None);
    }
}
