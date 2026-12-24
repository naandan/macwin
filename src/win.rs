//! Per-pixel-alpha layered windows (UpdateLayeredWindow).
//! Fully transparent pixels are click-through, so windows can be larger than their content.

use std::ffi::c_void;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::Canvas;

pub const CLASS: PCWSTR = w!("MacWinLayer");

pub fn register_class(proc_: WNDPROC) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc_,
            hInstance: hinst.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

pub struct Surface {
    pub hwnd: HWND,
    pub cv: Canvas,
    /// Physical screen position of the window's top-left corner.
    pub x: i32,
    pub y: i32,
    memdc: HDC,
    dib: HBITMAP,
    bits: *mut u8,
    dib_w: i32,
    dib_h: i32,
    visible: bool,
    topmost: bool,
}

impl Surface {
    pub fn new(title: &str, w: f32, h: f32, s: f32, accept_files: bool) -> Surface {
        Self::create(title, w, h, s, accept_files, true)
    }

    /// A window that takes the keyboard focus (settings, alerts).
    pub fn window(title: &str, w: f32, h: f32, s: f32, topmost: bool) -> Surface {
        let surf = Self::create(title, w, h, s, false, topmost);
        unsafe {
            let ex = GetWindowLongW(surf.hwnd, GWL_EXSTYLE);
            SetWindowLongW(surf.hwnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as i32));
        }
        surf
    }

    /// Bring to the front and focus.
    pub fn activate(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn takes_focus(hwnd: HWND) -> bool {
        unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0 }
    }

    pub fn create(title: &str, w: f32, h: f32, s: f32, accept_files: bool, topmost: bool) -> Surface {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let t = HSTRING::from(title);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if topmost { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) },
                CLASS,
                &t,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinst,
                None,
            )
            .expect("CreateWindowExW");
            if accept_files {
                DragAcceptFiles(hwnd, true);
            }
            Surface {
                hwnd,
                cv: Canvas::new(w, h, s),
                x: 0,
                y: 0,
                memdc: CreateCompatibleDC(None),
                dib: HBITMAP::default(),
                bits: std::ptr::null_mut(),
                dib_w: 0,
                dib_h: 0,
                visible: false,
                topmost,
            }
        }
    }

    pub fn resize(&mut self, w: f32, h: f32, s: f32) {
        self.cv = Canvas::new(w, h, s);
    }

    /// Logical cursor position relative to this window.
    pub fn local(&self, p: (i32, i32)) -> (f32, f32) {
        ((p.0 - self.x) as f32 / self.cv.s, (p.1 - self.y) as f32 / self.cv.s)
    }

    fn ensure_dib(&mut self, w: i32, h: i32) {
        if w == self.dib_w && h == self.dib_h && !self.bits.is_null() {
            return;
        }
        unsafe {
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(self.memdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .expect("CreateDIBSection");
            SelectObject(self.memdc, dib);
            if !self.dib.is_invalid() {
                let _ = DeleteObject(self.dib);
            }
            self.dib = dib;
            self.bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
        }
    }

    /// Push the canvas to the screen at (self.x, self.y + dy) with a global opacity.
    pub fn present(&mut self, alpha: f32, dy: i32) {
        let w = self.cv.pm.width() as i32;
        let h = self.cv.pm.height() as i32;
        self.ensure_dib(w, h);
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, (w * h * 4) as usize);
            for (d, s) in dst.chunks_exact_mut(4).zip(self.cv.pm.data().chunks_exact(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
            let screen = GetDC(None);
            let pt_dst = POINT { x: self.x, y: self.y + dy };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen,
                Some(&pt_dst),
                Some(&size),
                self.memdc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen);
        }
        self.set_visible(true);
    }

    pub fn set_visible(&mut self, v: bool) {
        if v == self.visible {
            return;
        }
        self.visible = v;
        unsafe {
            let _ = ShowWindow(self.hwnd, if v { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if v && self.topmost {
                self.raise();
            }
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Desktop-widget z-order: directly above the desktop, below every normal window.
    pub fn place_above_desktop(&self) {
        unsafe {
            let Ok(progman) = FindWindowW(w!("Progman"), None) else { return };
            let above = GetWindow(progman, GW_HWNDPREV).unwrap_or_default();
            if above == self.hwnd {
                return;
            }
            let after = if above.0.is_null() { HWND_TOP } else { above };
            let _ = SetWindowPos(self.hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Physical screen rectangle covered by the window.
    pub fn contains_screen(&self, p: (i32, i32)) -> bool {
        let w = self.cv.pm.width() as i32;
        let h = self.cv.pm.height() as i32;
        p.0 >= self.x && p.0 < self.x + w && p.1 >= self.y && p.1 < self.y + h
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.dib.is_invalid() {
                let _ = DeleteObject(self.dib);
            }
            let _ = DeleteDC(self.memdc);
        }
    }
}
