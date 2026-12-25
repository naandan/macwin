//! Windows shrink into their Dock icon when minimized and grow out of it again, like on macOS.
//! The picture is the window's live DWM thumbnail, cut into thin rows that each get a place of
//! their own on a see-through window over the whole screen.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Instant;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::util;

const CLASS: PCWSTR = w!("MacWinGenie");
const ROWS: usize = 100;
const SECS: f32 = 0.42;
/// The picture stays this long over a window that came back, until that has drawn itself.
const LAND: f32 = 0.12;

/// Animations wanted (setting), for `open`.
static ON: AtomicBool = AtomicBool::new(false);
/// Minimized window to bring back.
static WANTED: AtomicIsize = AtomicIsize::new(0);

/// Bring `h` to the front; a minimized window comes out of the Dock first.
pub fn open(h: HWND) {
    if ON.load(Ordering::Relaxed) && util::is_minimized(h) {
        WANTED.store(h.0 as isize, Ordering::Relaxed);
    } else {
        unsafe { util::bring_front(h) };
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

type Edges = (f32, f32, f32, f32);

/// Edge of row `v` (0 = top of the window, 1 = bottom) at time `t`: (left, right, y).
fn edge(from: Edges, to: Edges, genie: bool, v: f32, t: f32) -> (f32, f32, f32) {
    let ((l, top, r, bottom), (tl, ttop, tr, tbottom)) = (from, to);
    if !genie {
        let e = smooth(t);
        return (mix(l, tl, e), mix(r, tr, e), mix(mix(top, bottom, v), mix(ttop, tbottom, v), e));
    }
    // First the lower edge is sucked in, then the rest slides after it.
    let y0 = mix(top, tbottom, smooth((t - 0.22) / 0.78));
    let y1 = mix(bottom, tbottom, smooth(t / 0.55));
    let y = mix(y0, y1, v);
    let bend = smooth(t / 0.45) * smooth((y - top) / (ttop - top).max(1.0));
    (mix(l, tl, bend), mix(r, tr, bend), y)
}

/// A see-through window with one thumbnail per row.
struct Layer {
    host: HWND,
    rows: Vec<isize>,
}

struct Run {
    hwnd: HWND,
    /// The next frame is laid out on the hidden one and shown all at once.
    layers: [Layer; 2],
    front: usize,
    /// Size of the thumbnail's picture.
    size: (i32, i32),
    from: Edges,
    to: Edges,
    genie: bool,
    open: bool,
    start: Instant,
    /// Since when the real window is back.
    landed: Option<Instant>,
    /// Frames shown and the longest time one took, for `state`.
    pace: (u32, f32),
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            for id in &self.rows {
                let _ = DwmUnregisterThumbnail(*id);
            }
            let _ = DestroyWindow(self.host);
        }
    }
}

unsafe extern "system" fn host_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(h, msg, w, l),
    }
}

/// Windows' own animation for a window, off while ours takes its place.
fn native(h: HWND, on: bool) -> Result<()> {
    let off = BOOL(!on as i32);
    unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as *const c_void, 4) }
}

impl Layer {
    fn new(hwnd: HWND, rows: usize) -> Result<Layer> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(host_proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc); // fails harmlessly the second time
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
            let host = CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None)?;
            // Layered and transparent: clicks go through to the windows below.
            let _ = SetLayeredWindowAttributes(host, COLORREF(0), 255, LWA_ALPHA);
            let mut l = Layer { host, rows: Vec::new() };
            l.show(false);
            for _ in 0..rows {
                l.rows.push(DwmRegisterThumbnail(host, hwnd)?);
            }
            Ok(l)
        }
    }

    fn show(&self, on: bool) {
        let cloak = BOOL(!on as i32);
        unsafe {
            let _ = DwmSetWindowAttribute(self.host, DWMWA_CLOAK, &cloak as *const _ as *const c_void, 4);
        }
    }
}

impl Run {
    /// Everything that takes time, still invisible.
    fn prepare(hwnd: HWND, genie: bool) -> Result<Run> {
        let n = if genie { ROWS } else { 1 };
        let zero = (0.0, 0.0, 0.0, 0.0);
        Ok(Run {
            hwnd,
            layers: [Layer::new(hwnd, n)?, Layer::new(hwnd, n)?],
            front: 0,
            size: (0, 0),
            from: zero,
            to: zero,
            genie,
            open: false,
            start: Instant::now(),
            landed: None,
            pace: (0, 0.0),
        })
    }

    fn begin(mut self, mon: RECT, frame: RECT, icon: RECT, open: bool) -> Result<Run> {
        unsafe {
            let s = DwmQueryThumbnailSourceSize(self.layers[0].rows[0])?;
            // No picture was kept of it.
            if s.cx * 2 < frame.right - frame.left || s.cy * 2 < frame.bottom - frame.top {
                return Err(E_FAIL.into());
            }
            let rel = |r: RECT| ((r.left - mon.left) as f32, (r.top - mon.top) as f32, (r.right - mon.left) as f32, (r.bottom - mon.top) as f32);
            (self.size, self.from, self.to, self.open) = ((s.cx, s.cy), rel(frame), rel(icon), open);
            for l in &self.layers {
                SetWindowPos(l.host, HWND_TOPMOST, mon.left, mon.top, mon.right - mon.left, mon.bottom - mon.top, SWP_NOACTIVATE | SWP_SHOWWINDOW)?;
            }
            self.draw(if open { 1.0 } else { 0.0 });
        }
        self.start = Instant::now();
        Ok(self)
    }

    fn draw(&mut self, t: f32) {
        let began = Instant::now();
        let back = 1 - self.front;
        crate::win::PRESENTS.fetch_add(1, Ordering::Relaxed); // keeps the frame clock at full speed
        let n = self.layers[back].rows.len() as f32;
        // Gone into the icon at the very end.
        let opacity = (255.0 * ((1.0 - t) / 0.12).clamp(0.0, 1.0)) as u8;
        for (i, id) in self.layers[back].rows.iter().enumerate() {
            let (a, b) = (i as f32 / n, (i + 1) as f32 / n);
            let (l0, r0, y0) = edge(self.from, self.to, self.genie, a, t);
            let (l1, r1, y1) = edge(self.from, self.to, self.genie, b, t);
            let h = self.size.1 as f32;
            let dst = RECT {
                left: ((l0 + l1) / 2.0).round() as i32,
                top: y0.round() as i32,
                right: ((r0 + r1) / 2.0).round() as i32,
                bottom: y1.round() as i32,
            };
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: dst,
                rcSource: RECT { left: 0, top: (a * h) as i32, right: self.size.0, bottom: ((b * h) as i32).max((a * h) as i32 + 1) },
                opacity,
                fVisible: (dst.bottom > dst.top && dst.right > dst.left).into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(*id, &p);
            }
        }
        self.layers[back].show(true);
        self.layers[self.front].show(false);
        self.front = back;
        self.pace = (self.pace.0 + 1, self.pace.1.max(began.elapsed().as_secs_f32() * 1000.0));
    }
}

#[derive(Default)]
pub struct Genie {
    run: Option<Run>,
    /// Made in advance for the window in front, or it would vanish for a moment first.
    ready: Option<Run>,
    genie: bool,
    /// Last visible frame of windows that were in front.
    seen: HashMap<isize, RECT>,
    /// Window whose Windows animation is off.
    muted: Option<HWND>,
    /// What happened last, for `state`.
    pub note: String,
    pub last: String,
    pub pace: String,
}

impl Genie {
    /// `effect`: "genie", "scale" or "off".
    pub fn set(&mut self, effect: &str) {
        let on = effect != "off";
        ON.store(on, Ordering::Relaxed);
        self.genie = effect != "scale";
        self.ready = None;
        if !on {
            self.mute(None);
            self.run = None;
        }
    }

    fn mute(&mut self, h: Option<HWND>) {
        if self.muted == h {
            return;
        }
        if let Some(old) = self.muted.take() {
            let _ = native(old, true);
        }
        if let Some(h) = h {
            let r = native(h, false);
            self.muted = r.is_ok().then_some(h);
        }
    }

    /// The window in front and where it is.
    pub fn track(&mut self, h: HWND, frame: RECT) {
        if !ON.load(Ordering::Relaxed) {
            return;
        }
        self.mute(Some(h));
        if self.muted == Some(h) && self.run.is_none() && self.ready.as_ref().map(|r| r.hwnd) != Some(h) {
            let t = Instant::now();
            self.ready = Run::prepare(h, self.genie).ok();
            self.note = format!("ready={} in {:.1} ms", self.ready.is_some(), t.elapsed().as_secs_f32() * 1000.0);
        }
        if self.seen.len() > 200 {
            self.seen.retain(|h, _| unsafe { IsWindow(HWND(*h as *mut _)) }.as_bool());
        }
        self.seen.insert(h.0 as isize, frame);
    }

    /// Window to bring back that was asked for since the last call.
    pub fn wanted(&self) -> Option<HWND> {
        let h = WANTED.swap(0, Ordering::Relaxed);
        (h != 0).then_some(HWND(h as *mut _))
    }

    pub fn start(&mut self, h: HWND, mon: RECT, icon: Option<RECT>, open: bool) {
        if self.run.as_ref().is_some_and(|r| r.landed.is_none()) {
            self.finish();
        }
        self.run = None;
        let ready = self.ready.take_if(|r| r.hwnd == h);
        let run = match (icon, self.seen.get(&(h.0 as isize))) {
            (Some(icon), Some(frame)) if ON.load(Ordering::Relaxed) => {
                ready.map_or_else(|| Run::prepare(h, self.genie), Ok).and_then(|r| r.begin(mon, *frame, icon, open))
            }
            _ => Err(E_FAIL.into()),
        };
        self.last = format!("start open={open} {:?}", run.as_ref().map(|r| (r.size, r.from, r.to)).map_err(|e| e.code()));
        match run {
            Ok(r) => self.run = Some(r),
            Err(_) if open => unsafe { util::bring_front(h) },
            Err(_) => {}
        }
    }

    /// End of the animation: the window itself takes over.
    fn finish(&mut self) {
        if let Some(r) = &self.run {
            self.pace = format!("{} frames, longest {:.1} ms", r.pace.0, r.pace.1);
        }
        match &mut self.run {
            Some(r) if r.open && r.landed.is_none() => {
                r.draw(0.0);
                r.landed = Some(Instant::now());
                let _ = native(r.hwnd, false);
                unsafe { util::bring_front(r.hwnd) };
                if let Some(old) = self.muted.replace(r.hwnd).filter(|o| *o != r.hwnd) {
                    let _ = native(old, true);
                }
            }
            _ => self.run = None,
        }
    }

    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    pub fn tick(&mut self) {
        let Some(r) = &mut self.run else { return };
        if let Some(t) = r.landed {
            if t.elapsed().as_secs_f32() > LAND {
                self.run = None;
            }
            return;
        }
        let t = r.start.elapsed().as_secs_f32() / SECS;
        if t >= 1.0 {
            self.finish();
        } else {
            r.draw(if r.open { 1.0 - t } else { t });
        }
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        if self.run.as_ref().is_some_and(|r| r.landed.is_none()) {
            self.finish();
        }
        self.mute(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_meet() {
        let (from, to) = ((100.0, 50.0, 900.0, 650.0), (480.0, 700.0, 530.0, 750.0));
        for genie in [true, false] {
            assert_eq!(edge(from, to, genie, 0.0, 0.0), (100.0, 900.0, 50.0));
            assert_eq!(edge(from, to, genie, 1.0, 0.0), (100.0, 900.0, 650.0));
            let (l, r, y) = edge(from, to, genie, 1.0, 1.0);
            assert_eq!((l.round(), r.round(), y.round()), (480.0, 530.0, 750.0));
            // Rows never fold over each other.
            for t in 0..=20 {
                let y: Vec<f32> = (0..=72).map(|i| edge(from, to, genie, i as f32 / 72.0, t as f32 / 20.0).2).collect();
                assert!(y.windows(2).all(|w| w[1] >= w[0] - 0.01));
            }
        }
    }
}
