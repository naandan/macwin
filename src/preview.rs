//! Window previews above the Dock: live DWM thumbnails like the Windows taskbar's, in a
//! macOS-style panel. DWM can't draw into our per-pixel-alpha windows, so every thumbnail gets
//! a small plain window of its own, laid exactly over its place in the panel.

use std::ffi::c_void;
use std::time::Instant;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dialog::traffic_light;
use crate::gfx::*;
use crate::glass;
use crate::util;
use crate::win::Surface;
use crate::Env;

const M: f32 = 22.0;
const PAD: f32 = 10.0;
const HEAD: f32 = 28.0;
const TW: f32 = 216.0;
const TH: f32 = 132.0;
const CLASS: PCWSTR = w!("MacWinThumb");
/// Room for the arrow and the Dock's own hover bubble.
const GAP: f32 = 12.0;

struct Card {
    hwnd: HWND,
    title: String,
    thumb: Option<Thumb>,
}

/// A window showing a live thumbnail of `source`.
struct Thumb {
    host: HWND,
    id: isize,
    /// Source size.
    size: (i32, i32),
}

unsafe extern "system" fn thumb_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // The panel underneath handles the mouse.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(h, msg, w, l),
    }
}

impl Thumb {
    fn new(source: HWND) -> Option<Thumb> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(thumb_proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassExW(&wc); // fails harmlessly the second time
            let host = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, inst, None).ok()?;
            let r = DwmRegisterThumbnail(host, source).and_then(|id| Ok((id, DwmQueryThumbnailSourceSize(id)?)));
            match r {
                // Minimized windows without a cached picture report a tiny size.
                Ok((id, s)) if s.cx >= 170 && s.cy >= 60 => {
                    let round = DWMWCP_ROUNDSMALL;
                    let _ = DwmSetWindowAttribute(host, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const c_void, 4);
                    let none = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE
                    let _ = DwmSetWindowAttribute(host, DWMWA_BORDER_COLOR, &none as *const _ as *const c_void, 4);
                    Some(Thumb { host, id, size: (s.cx, s.cy) })
                }
                r => {
                    if let Ok((id, _)) = r {
                        let _ = DwmUnregisterThumbnail(id);
                    }
                    let _ = DestroyWindow(host);
                    None
                }
            }
        }
    }

    fn place(&self, r: RECT) {
        unsafe {
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: 0, top: 0, right: r.right - r.left, bottom: r.bottom - r.top },
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(self.id, &p);
            let _ = SetWindowPos(self.host, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

impl Drop for Thumb {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
            let _ = DestroyWindow(self.host);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Card(usize),
    Close(usize),
}

pub struct Preview {
    pub surf: Surface,
    pub item: usize,
    name: String,
    icon: (Icon, Option<Icon>),
    cards: Vec<Card>,
    /// Panel size and thumbnail width.
    w: f32,
    h: f32,
    tw: f32,
    anchor: (i32, i32),
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    key: String,
    t: f32,
    shown: bool,
    closing: bool,
    away: Option<Instant>,
}

impl Preview {
    /// `at`: centre x and lowest y (physical).
    pub fn new(env: &Env, item: usize, name: String, icon: (Icon, Option<Icon>), wins: &[HWND], at: (i32, i32)) -> Preview {
        let cards = wins.iter().take(8).map(|&hwnd| Card { hwnd, title: util::window_title(hwnd), thumb: Thumb::new(hwnd) }).collect();
        Self::build(env, item, name, icon, cards, at)
    }

    fn build(env: &Env, item: usize, name: String, icon: (Icon, Option<Icon>), cards: Vec<Card>, at: (i32, i32)) -> Preview {
        let mut p = Preview {
            surf: Surface::new("MacWin Preview", 10.0, 10.0, env.scr.s, false),
            item,
            name,
            icon,
            cards,
            w: 0.0,
            h: 0.0,
            tw: 0.0,
            anchor: at,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            key: String::new(),
            t: 0.0,
            shown: false,
            closing: false,
            away: None,
        };
        p.layout(env);
        p
    }

    fn layout(&mut self, env: &Env) {
        let s = env.scr.s;
        let m = env.scr.mon;
        let n = self.cards.len().max(1) as f32;
        let room = (m.right - m.left) as f32 / s - 40.0;
        self.tw = ((room - PAD * (n + 1.0)) / n).min(TW);
        self.w = n * self.tw + (n + 1.0) * PAD;
        self.h = HEAD + self.tw * TH / TW + PAD;
        self.surf.resize(self.w + 2.0 * M, self.h + 2.0 * M, s);
        let half = (self.w / 2.0 * s) as i32;
        let cx = self.anchor.0.clamp(m.left + half + 8, (m.right - half - 8).max(m.left + half + 8));
        self.surf.x = cx - half - (M * s) as i32;
        self.surf.y = self.anchor.1 - ((self.h + M + GAP) * s) as i32;
        self.shown = false;
        self.key.clear();
    }

    pub fn state(&self) -> String {
        self.cards.iter().map(|c| format!("preview {:?} live={:?} shown={}\n", c.title, c.thumb.as_ref().map(|t| t.size), self.shown)).collect()
    }

    pub fn close(&mut self) {
        self.closing = true;
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    pub fn shows_any(&self, wins: &[HWND]) -> bool {
        self.cards.iter().any(|c| wins.contains(&c.hwnd))
    }

    /// Mouse over the panel, or on its way down to the Dock.
    pub fn holds(&self, p: (i32, i32)) -> bool {
        let s = self.surf.cv.s;
        let (l, t) = (self.surf.x + (M * s) as i32, self.surf.y + (M * s) as i32);
        p.0 >= l && p.0 <= l + (self.w * s) as i32 && p.1 >= t && p.1 <= self.anchor.1 + (30.0 * s) as i32
    }

    pub fn tick(&mut self, env: &Env, on_item: bool, dt: f32) -> bool {
        if on_item || self.holds(env.cursor) || self.pressed.is_some() {
            self.away = None;
        } else if self.away.get_or_insert_with(Instant::now).elapsed().as_secs_f32() > 0.25 {
            self.closing = true;
        }
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 24.0);
        if self.closing {
            // Thumbnails can't fade with the panel.
            for c in &mut self.cards {
                c.thumb = None;
            }
            if self.t < 0.03 {
                return false;
            }
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        let key = format!("{:?}{:?}{}{}{}", self.hover, self.pressed, env.bd_gen, env.dark, self.cards.len());
        if key != self.key {
            self.key = key;
            self.paint(env);
        } else if !moving {
            if !self.shown && !self.closing {
                self.show_thumbs();
            }
            return true;
        }
        self.surf.present(self.t, ((1.0 - self.t) * 8.0 * env.scr.s) as i32);
        if self.shown {
            self.show_thumbs();
        }
        true
    }

    fn area(&self, i: usize) -> Rect {
        Rect::new(M + PAD + i as f32 * (self.tw + PAD), M + HEAD, self.tw, self.tw * TH / TW)
    }

    fn show_thumbs(&mut self) {
        self.shown = true;
        let s = self.surf.cv.s;
        for (i, c) in self.cards.iter().enumerate() {
            let Some(t) = &c.thumb else { continue };
            let a = self.area(i);
            let (iw, ih) = (a.w - 8.0, a.h - 8.0);
            let k = (iw / t.size.0 as f32).min(ih / t.size.1 as f32);
            let (w, h) = (t.size.0 as f32 * k, t.size.1 as f32 * k);
            let x = self.surf.x + ((a.x + (a.w - w) / 2.0) * s) as i32;
            let y = self.surf.y + ((a.y + (a.h - h) / 2.0) * s) as i32;
            t.place(RECT { left: x, top: y, right: x + (w * s) as i32, bottom: y + (h * s) as i32 });
        }
    }

    pub fn mouse(&mut self, env: &Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => self.pressed = hit,
            WM_LBUTTONUP | WM_MBUTTONUP => {
                match hit {
                    Some(Hit::Card(i)) if msg == WM_LBUTTONUP && hit == self.pressed => {
                        unsafe { util::bring_front(self.cards[i].hwnd) };
                        self.closing = true;
                    }
                    Some(Hit::Close(i)) if hit == self.pressed => self.remove(env, i),
                    Some(Hit::Card(i) | Hit::Close(i)) if msg == WM_MBUTTONUP => self.remove(env, i),
                    _ => {}
                }
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn remove(&mut self, env: &Env, i: usize) {
        util::close_window(self.cards[i].hwnd);
        self.cards.remove(i);
        if self.cards.is_empty() {
            self.closing = true;
        } else {
            self.layout(env);
        }
    }

    /// For `--snapshot`: made-up windows.
    pub fn snapshot(env: &Env, name: &str, icon: (Icon, Option<Icon>), titles: &[&str], at: (i32, i32)) -> Preview {
        let cards = titles.iter().map(|t| Card { hwnd: HWND::default(), title: t.to_string(), thumb: None }).collect();
        let mut p = Self::build(env, 0, name.into(), icon, cards, at);
        p.hover = Some(Hit::Card(0));
        p.paint(env);
        p
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let areas: Vec<Rect> = (0..self.cards.len()).map(|i| self.area(i)).collect();
        let mut hits = Vec::new();
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, self.w, self.h, 14.0, 16.0, 0.32, 6.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, self.w, self.h, 14.0, env.dark);
        for (i, (c, a)) in self.cards.iter().zip(&areas).enumerate() {
            let on = matches!(self.hover, Some(Hit::Card(h) | Hit::Close(h)) if h == i);
            let whole = Rect::new(a.x - 4.0, M + 4.0, a.w + 8.0, HEAD + a.h);
            if on {
                cv.rrect(whole.x, whole.y, whole.w, whole.h, 10.0, th.hover);
            }
            cv.icon(&self.icon.0, a.x + 2.0, M + 8.0, 16.0, 1.0);
            if let Some(b) = &self.icon.1 {
                cv.icon(b, a.x + 11.0, M + 16.0, 9.0, 1.0);
            }
            let title = if c.title.is_empty() { &self.name } else { &c.title };
            cv.text_fit(a.x + 24.0, M + 20.5, title, 11.5, W::Semibold, th.text, a.w - 48.0);
            let x = Rect::new(a.x + a.w - 18.0, M + 7.0, 18.0, 18.0);
            if on {
                traffic_light(cv, x.x + 9.0, x.y + 9.0, Rgba(255, 95, 87, 255), self.hover == Some(Hit::Close(i)));
            }
            cv.rrect(a.x, a.y, a.w, a.h, 8.0, BLACK.alpha(if env.dark { 0.28 } else { 0.10 }));
            // Shows through when there is no live picture.
            let sz = 52.0f32.min(a.h * 0.5);
            cv.icon(&self.icon.0, a.x + (a.w - sz) / 2.0, a.y + (a.h - sz) / 2.0 - if c.thumb.is_none() { 6.0 } else { 0.0 }, sz, 1.0);
            if c.thumb.is_none() && util::is_minimized(c.hwnd) {
                cv.text(a.x + a.w / 2.0, a.y + a.h - 12.0, "Minimized", 11.0, W::Regular, th.sub, Align::Center);
            }
            hits.push((x, Hit::Close(i)));
            hits.push((whole, Hit::Card(i)));
        }
        self.hits = hits;
    }
}
