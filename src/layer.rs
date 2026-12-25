//! A see-through window over the whole screen that shows live pictures of other windows.
//! DWM can't draw them into our per-pixel-alpha windows, so they need one of their own.

use std::ffi::c_void;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("MacWinPictures");

unsafe extern "system" fn host_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(h, msg, w, l),
    }
}

pub struct Layer {
    pub host: HWND,
    pub pictures: Vec<isize>,
}

impl Layer {
    pub fn new() -> Option<Layer> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(host_proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc); // fails harmlessly the second time
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
            let host = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None).ok()?;
            // Layered and transparent: clicks go through to the windows below.
            let _ = SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA);
            Some(Layer { host, pictures: Vec::new() })
        }
    }

    /// Picture of `source`, on top of the earlier ones.
    pub fn add(&mut self, source: HWND) -> Option<isize> {
        let id = unsafe { DwmRegisterThumbnail(self.host, source) }.ok()?;
        self.pictures.push(id);
        Some(id)
    }

    /// Move a picture above the others.
    pub fn lift(&mut self, id: isize, source: HWND) -> Option<isize> {
        let new = self.add(source)?;
        self.pictures.retain(|p| *p != id);
        unsafe {
            let _ = DwmUnregisterThumbnail(id);
        }
        Some(new)
    }

    pub fn set(&self, id: isize, to: RECT) {
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: to,
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(id, &p);
        }
    }

    /// Cover `r` (physical), above everything.
    pub fn place(&self, r: RECT) {
        unsafe {
            let _ = SetWindowPos(self.host, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub fn show(&self, on: bool) {
        let cloak = BOOL(!on as i32);
        unsafe {
            let _ = DwmSetWindowAttribute(self.host, DWMWA_CLOAK, &cloak as *const _ as *const c_void, 4);
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            for id in &self.pictures {
                let _ = DwmUnregisterThumbnail(*id);
            }
            let _ = DestroyWindow(self.host);
        }
    }
}
