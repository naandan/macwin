//! Per-pixel-alpha layered windows (UpdateLayeredWindow).
//! Fully transparent pixels are click-through, so windows can be larger than their content.

use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::ffi::c_void;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::DragAcceptFiles;
use windows::Win32::UI::WindowsAndMessaging::*;

use tiny_skia::Pixmap;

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

/// Counts frames shown, to tell whether anything is animating.
pub static PRESENTS: AtomicU32 = AtomicU32::new(0);

/// Premultiplied RGBA layers over an opaque background, written as BGRA, on several cores.
fn compose(dst: &mut [u8], w: usize, bg: &[u8], layers: &[(&[u8], i32)]) {
    let row = w * 4;
    let rows = dst.len() / row;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
    let band = rows.div_ceil(cores).max(1);
    std::thread::scope(|s| {
        for (i, part) in dst.chunks_mut(band * row).enumerate() {
            s.spawn(move || {
                for (j, line) in part.chunks_exact_mut(row).enumerate() {
                    let at = (i * band + j) * row;
                    line.copy_from_slice(&bg[at..at + row]);
                    for (src, dx) in layers {
                        let (a, b) = ((*dx).clamp(0, w as i32) as usize, (w as i32 + dx).clamp(0, w as i32) as usize);
                        if a >= b {
                            continue;
                        }
                        let from = at + (a as i32 - dx) as usize * 4;
                        let src = &src[from..from + (b - a) * 4];
                        for (d, s) in line[a * 4..b * 4].chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                            match s[3] {
                                0 => {}
                                255 => d.copy_from_slice(s),
                                sa => {
                                    let k = 255 - sa as u32;
                                    for c in 0..4 {
                                        d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8;
                                    }
                                }
                            }
                        }
                    }
                    line.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                }
            });
        }
    });
}

/// The window holding the desktop icons: Progman, or a WorkerW after some wallpaper changes.
fn desktop() -> Option<HWND> {
    static LAST: AtomicIsize = AtomicIsize::new(0);
    let icons = |h: HWND| unsafe { FindWindowExW(h, None, w!("SHELLDLL_DefView"), None) }.is_ok();
    let last = HWND(LAST.load(Ordering::Relaxed) as *mut _);
    if !last.0.is_null() && icons(last) {
        return Some(last);
    }
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok();
        let mut found = progman.filter(|h| icons(*h));
        let mut h = HWND::default();
        while found.is_none() {
            let Ok(next) = FindWindowExW(None, h, w!("WorkerW"), None) else { break };
            found = icons(next).then_some(next);
            h = next;
        }
        LAST.store(found.map_or(0, |h| h.0 as isize), Ordering::Relaxed);
        found.or(progman)
    }
}

/// Where desktop widgets are compared to the desktop.
#[derive(PartialEq, Debug)]
pub enum Order {
    Right,
    /// The desktop covers a widget (Show Desktop raised it).
    Covered,
    /// Some other window is below a widget.
    Loose,
}

pub fn widget_order(widgets: &[HWND]) -> Order {
    let Some(desktop) = desktop().filter(|_| !widgets.is_empty()) else { return Order::Right };
    let (mut left, mut loose, mut h) = (widgets.len(), false, desktop);
    for _ in 0..500 {
        match unsafe { GetWindow(h, GW_HWNDPREV) } {
            Ok(up) => h = up,
            Err(_) => return Order::Covered,
        }
        if widgets.contains(&h) {
            left -= 1;
            if left == 0 {
                return if loose { Order::Loose } else { Order::Right };
            }
        } else if !loose {
            loose = unsafe { IsWindowVisible(h) }.as_bool();
        }
    }
    Order::Loose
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
        }
        self.push(alpha, dy);
    }

    /// Hand the DIB to the window manager.
    fn push(&mut self, alpha: f32, dy: i32) {
        PRESENTS.fetch_add(1, Ordering::Relaxed);
        let (w, h) = (self.dib_w, self.dib_h);
        unsafe {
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

    /// Shows `bg` with `layers` slid sideways by whole pixels and our own canvas on top.
    /// Much faster than redrawing for full-screen animations. All have the window's size.
    pub fn present_layers(&mut self, bg: &Pixmap, layers: &[(&Pixmap, i32)], alpha: f32) {
        let (w, h) = (self.cv.pm.width() as i32, self.cv.pm.height() as i32);
        self.ensure_dib(w, h);
        let mut all: Vec<(&[u8], i32)> = layers.iter().map(|l| (l.0.data(), l.1)).collect();
        all.push((self.cv.pm.data(), 0));
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h * 4) as usize) };
        compose(dst, w as usize, bg.data(), &all);
        self.push(alpha, 0);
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

    /// Stay visible while Windows shows the desktop through the other windows.
    pub fn keep_in_peek(&self) {
        let yes = BOOL(1);
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd, DWMWA_EXCLUDED_FROM_PEEK, &yes as *const _ as *const c_void, 4);
        }
    }

    /// Desktop-widget z-order: directly above the desktop, below every normal window.
    pub fn place_above_desktop(&self) {
        unsafe {
            let Some(desktop) = desktop() else { return };
            let above = GetWindow(desktop, GW_HWNDPREV).unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_slide_and_blend() {
        let (w, h) = (4usize, 3usize);
        let bg = [10u8, 20, 30, 255].repeat(w * h);
        let red = [200u8, 0, 0, 255].repeat(w * h);
        let half = [0u8, 0, 128, 128].repeat(w * h);
        let mut out = vec![0; w * h * 4];
        compose(&mut out, w, &bg, &[(&red, 3), (&red, -3)]);
        let px = |o: &[u8], x: usize, y: usize| o[(y * w + x) * 4..][..4].to_vec();
        assert_eq!(px(&out, 0, 1), [0, 0, 200, 255]);
        assert_eq!(px(&out, 1, 2), [30, 20, 10, 255]);
        assert_eq!(px(&out, 3, 0), [0, 0, 200, 255]);
        compose(&mut out, w, &bg, &[(&half, 0), (&red, 9), (&red, -9)]);
        assert_eq!(px(&out, 2, 1), [143, 10, 5, 255]);
    }
}
