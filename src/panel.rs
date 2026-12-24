//! Small panels under a menu bar icon: Sound and Background Apps.

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::control::{capsule, SLIDER_STEP};
use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::tray::{Click, Item};
use crate::win::Surface;
use crate::{Action, Env};

const PW: f32 = 300.0;
const M: f32 = 14.0;
const PAD: f32 = 12.0;
const HEAD: f32 = 34.0;
const ROW: f32 = 44.0;
const LINK: f32 = 32.0;
/// Rows of background apps before the list scrolls.
const ROWS: usize = 9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Sound,
    Tray,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Vol,
    Mute,
    Link(&'static str),
    App(usize),
}

pub struct Panel {
    pub surf: Surface,
    pub kind: Kind,
    /// Middle of the menu bar icon (physical).
    cx: i32,
    ph: f32,
    t: f32,
    closing: bool,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag: bool,
    key: String,
    items: Vec<Item>,
    gen: u64,
    top: usize,
    /// Last left click on an app, to tell double clicks.
    last: Option<(usize, std::time::Instant)>,
    /// Row chosen with the arrow keys.
    row: Option<usize>,
}

impl Panel {
    pub fn new(env: &Env, kind: Kind, cx: i32) -> Panel {
        let mut p = Panel {
            surf: Surface::window("MacWin Panel", 1.0, 1.0, 1.0, true),
            kind,
            cx,
            ph: 0.0,
            t: 0.0,
            closing: false,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            drag: false,
            key: String::new(),
            items: Vec::new(),
            gen: u64::MAX,
            top: 0,
            last: None,
            row: None,
        };
        if kind == Kind::Tray {
            p.items = crate::tray::items();
            p.gen = crate::tray::gen();
        }
        p.layout(env);
        p
    }

    fn layout(&mut self, env: &Env) {
        let ph = match self.kind {
            Kind::Sound => HEAD + 24.0 + 26.0 + 2.0 * LINK + 9.0 + PAD,
            Kind::Tray => HEAD + self.items.len().clamp(1, ROWS) as f32 * ROW + 9.0 + LINK + PAD,
        };
        if ph != self.ph {
            self.ph = ph;
            self.surf.resize(PW + 2.0 * M, ph + 2.0 * M, env.scr.s);
        }
        let (s, m) = (env.scr.s, env.scr.mon);
        let w = ((PW + 2.0 * M) * s) as i32;
        self.surf.x = (self.cx - w / 2).clamp(m.left, (m.right - w).max(m.left));
        self.surf.y = m.top + ((env.mb_h - 6.0) * s) as i32;
        self.top = self.top.min(self.items.len().saturating_sub(ROWS));
        self.key.clear();
    }

    pub fn close(&mut self) {
        self.closing = true;
    }

    pub fn is_closing(&self) -> bool {
        self.closing
    }

    pub fn contains_screen(&self, p: (i32, i32)) -> bool {
        let (x, y) = self.surf.local(p);
        Rect::new(M, M, PW, self.ph).contains(x, y)
    }

    pub fn tick(&mut self, env: &Env, dt: f32) -> bool {
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 18.0);
        if self.closing && self.t < 0.02 {
            return false;
        }
        if self.kind == Kind::Tray && self.gen != crate::tray::gen() {
            self.gen = crate::tray::gen();
            self.items = crate::tray::items();
            self.row = None;
            self.layout(env);
        }
        let (x, y) = self.surf.local(env.cursor);
        self.hover = self.hit(x, y);
        let key = format!("{}{:?}{:?}{:?}{}{}{}{:?}", env.bd_gen, self.hover, self.pressed, env.vol, env.sound_name, self.top, env.dark, self.row);
        if key != self.key {
            self.key = key;
            self.paint(env);
        } else if !moving {
            return true;
        }
        let e = 1.0 - (1.0 - self.t).powi(3);
        self.surf.present(e, (-(1.0 - e) * 10.0 * env.scr.s) as i32);
        true
    }

    pub fn snapshot(&mut self, env: &Env, items: Vec<Item>) -> &tiny_skia::Pixmap {
        self.items = items;
        self.layout(env);
        self.paint(env);
        &self.surf.cv.pm
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(x, y)).map(|h| h.1)
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let (hover, pressed, ph) = (self.hover, self.pressed, self.ph);
        let mut hits = Vec::new();
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, PW, ph, 18.0, 14.0, 0.35, 5.0);
        glass::rrect(cv, &env.glass.cc, origin, M, M, PW, ph, 18.0, env.dark);
        let (x, w) = (M + PAD, PW - 2.0 * PAD);
        let mut y = M;
        let title = if self.kind == Kind::Sound { "Sound" } else { "Background Apps" };
        cv.text(x + 2.0, y + 23.0, title, 13.5, W::Bold, th.text, Align::Left);
        let links: &[(&'static str, &'static str)] = match self.kind {
            Kind::Sound => &[("Volume of Each App…", "ms-settings:apps-volume"), ("Sound Settings…", "ms-settings:sound")],
            Kind::Tray => &[("Startup Apps…", "ms-settings:startupapps")],
        };
        match self.kind {
            Kind::Sound => {
                let (v, muted) = env.vol.unwrap_or((0.0, true));
                if env.vol.is_some() {
                    let t = if muted { "Muted".into() } else { format!("{}%", (v * 100.0).round()) };
                    let mr = Rect::new(x + w - 56.0, y + 8.0, 56.0, 22.0);
                    if hover == Some(Hit::Mute) {
                        cv.rrect(mr.x, mr.y, mr.w, mr.h, 7.0, th.hover);
                    }
                    cv.text(mr.x + mr.w - 6.0, y + 23.0, &t, 12.0, W::Regular, th.sub, Align::Right);
                    hits.push((mr, Hit::Mute));
                }
                y += HEAD;
                let r = Rect::new(x, y, w, 24.0);
                capsule(cv, r, if muted { 0.0 } else { v }, env.vol.map_or(Sym::Mute, |v| Sym::speaker(v.0, v.1)), th);
                if env.vol.is_some() {
                    hits.push((r, Hit::Vol));
                }
                y += 24.0;
                let name = if env.vol.is_none() { "No sound output" } else { env.sound_name.as_str() };
                cv.text_fit(x + 2.0, y + 18.0, name, 11.5, W::Regular, th.sub, w - 4.0);
                y += 26.0;
            }
            Kind::Tray => {
                y += HEAD;
                if self.items.is_empty() {
                    cv.text(M + PW / 2.0, y + 26.0, "Nothing here right now", 12.5, W::Regular, th.sub, Align::Center);
                }
                for (n, (i, it)) in self.items.iter().enumerate().skip(self.top).take(ROWS).enumerate() {
                    let r = Rect::new(M + 6.0, y + n as f32 * ROW, PW - 12.0, ROW);
                    if hover == Some(Hit::App(i)) || self.row == Some(i) {
                        let on = pressed == Some(Hit::App(i)) || self.row == Some(i);
                        cv.rrect(r.x, r.y + 1.0, r.w, r.h - 2.0, 9.0, if on { accent().alpha(0.35) } else { th.hover });
                    }
                    let cy = r.y + ROW / 2.0;
                    match &it.icon {
                        Some(ic) => cv.icon(ic, r.x + 10.0, cy - 11.0, 22.0, 1.0),
                        None => cv.sym(r.x + 21.0, cy, Sym::DockPanel, 20.0, th.sub),
                    }
                    let (name, sub) = match (it.name.as_str(), it.tip.as_str()) {
                        ("", t) => (t, ""),
                        (n, t) if t == n => (n, ""),
                        (n, t) => (n, t),
                    };
                    let tw = r.w - 54.0;
                    if sub.is_empty() {
                        cv.text_fit(r.x + 44.0, cy + 4.6, name, 13.0, W::Semibold, th.text, tw);
                    } else {
                        cv.text_fit(r.x + 44.0, cy - 2.0, name, 13.0, W::Semibold, th.text, tw);
                        cv.text_fit(r.x + 44.0, cy + 13.0, sub, 11.0, W::Regular, th.sub, tw);
                    }
                    hits.push((r, Hit::App(i)));
                }
                let shown = self.items.len().clamp(1, ROWS) as f32 * ROW;
                if self.items.len() > ROWS {
                    let len = shown * ROWS as f32 / self.items.len() as f32;
                    let ty = y + (shown - len) * self.top as f32 / (self.items.len() - ROWS) as f32;
                    cv.rrect(M + PW - 6.0, ty, 3.0, len, 1.5, th.text.alpha(0.3));
                }
                y += shown;
            }
        }
        cv.rrect(x, y + 4.0, w, 1.0, 0.0, th.sep);
        y += 9.0;
        for (label, target) in links {
            let r = Rect::new(M + 6.0, y, PW - 12.0, LINK);
            if hover == Some(Hit::Link(target)) {
                cv.rrect(r.x, r.y + 1.0, r.w, r.h - 2.0, 8.0, th.hover);
            }
            cv.text(x + 2.0, y + 20.6, label, 13.0, W::Regular, th.text, Align::Left);
            hits.push((r, Hit::Link(target)));
            y += LINK;
        }
        self.hits = hits;
    }

    fn slide(&self, env: &mut Env, x: f32) {
        if let Some((r, _)) = self.hits.iter().find(|h| h.1 == Hit::Vol) {
            env.actions.push(Action::SetVolume(((x - r.x - r.h / 2.0) / (r.w - r.h)).clamp(0.0, 1.0)));
        }
    }

    fn step(&self, env: &mut Env, d: f32) {
        if let Some((v, m)) = env.vol.filter(|_| self.kind == Kind::Sound) {
            env.actions.push(Action::SetVolume((if m { 0.0 } else { v } + d).clamp(0.0, 1.0)));
        }
    }

    pub fn wheel(&mut self, env: &mut Env, d: i32) {
        if self.kind == Kind::Sound {
            return self.step(env, d as f32 / 120.0 * 0.02);
        }
        let max = self.items.len().saturating_sub(ROWS);
        self.top = if d > 0 { self.top.saturating_sub(1) } else { (self.top + 1).min(max) };
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        match k {
            VK_ESCAPE => self.closing = true,
            VK_LEFT => self.step(env, -SLIDER_STEP),
            VK_RIGHT => self.step(env, SLIDER_STEP),
            VK_UP | VK_DOWN if self.kind == Kind::Sound => self.step(env, if k == VK_UP { SLIDER_STEP } else { -SLIDER_STEP }),
            VK_M if self.kind == Kind::Sound => env.actions.push(Action::ToggleMute),
            VK_UP | VK_DOWN if !self.items.is_empty() => {
                let last = self.items.len() - 1;
                let r = match self.row {
                    None => 0,
                    Some(r) if k == VK_UP => r.saturating_sub(1),
                    Some(r) => (r + 1).min(last),
                };
                self.row = Some(r);
                self.top = self.top.clamp((r + 1).saturating_sub(ROWS), r);
            }
            VK_RETURN => {
                if let Some(it) = self.row.and_then(|r| self.items.get(r)) {
                    it.click(Click::Double, env.cursor);
                    self.closing = true;
                }
            }
            _ => {}
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, x: f32, y: f32) {
        let hit = self.hit(x, y);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                self.row = None;
                if hit == Some(Hit::Vol) {
                    self.drag = true;
                    unsafe {
                        SetCapture(self.surf.hwnd);
                    }
                    self.slide(env, x);
                }
            }
            WM_MOUSEMOVE if self.drag => self.slide(env, x),
            WM_LBUTTONUP => {
                if std::mem::take(&mut self.drag) {
                    self.slide(env, x);
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                } else if hit == self.pressed {
                    match hit {
                        Some(Hit::Mute) => env.actions.push(Action::ToggleMute),
                        Some(Hit::Link(t)) => {
                            env.actions.push(Action::Open(t.into()));
                            self.closing = true;
                        }
                        Some(Hit::App(i)) => {
                            // Stays open for the second click: many apps open on a double click.
                            let time = std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
                            let twice = self.last.is_some_and(|(j, t)| j == i && t.elapsed() < time);
                            self.last = (!twice).then(|| (i, std::time::Instant::now()));
                            if let Some(it) = self.items.get(i) {
                                it.click(if twice { Click::Double } else { Click::Left }, env.cursor);
                            }
                            self.closing |= twice;
                        }
                        _ => {}
                    }
                }
                self.pressed = None;
            }
            WM_RBUTTONUP => {
                if let Some(Hit::App(i)) = hit {
                    if let Some(it) = self.items.get(i) {
                        it.click(Click::Right, env.cursor);
                    }
                }
            }
            _ => {}
        }
    }
}
