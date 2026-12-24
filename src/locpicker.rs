//! "Choose Location": search a kecamatan or city, or ask Windows where this PC is.

use std::time::Instant;

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dialog::traffic_light;
use crate::gfx::*;
use crate::glass;
use crate::places::{self, Place};
use crate::symbols::Sym;
use crate::sys::Locate;
use crate::textfield::TextField;
use crate::win::Surface;
use crate::{Action, Env};

const M: f32 = 30.0;
const WW: f32 = 400.0;
const WH: f32 = 440.0;
const ROW: f32 = 40.0;
const TOP: f32 = 138.0;
const SHOWN: usize = 7;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Close,
    Here,
    Row(usize),
    Privacy,
}

pub struct Picker {
    pub surf: Surface,
    field: TextField,
    results: Vec<&'static Place>,
    sel: usize,
    first: usize,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    mouse: (i32, i32),
    waiting: bool,
    note: Option<&'static str>,
    key: String,
    t: f32,
    closing: bool,
    start: Instant,
}

impl Picker {
    pub fn new(env: &Env) -> Picker {
        let mut surf = Surface::window("MacWin Location", WW + 2.0 * M, WH + 2.0 * M, env.scr.s, true);
        surf.resize(WW + 2.0 * M, WH + 2.0 * M, env.scr.s);
        let m = env.scr.mon;
        surf.x = m.left + (m.right - m.left - surf.cv.pm.width() as i32) / 2;
        surf.y = m.top + (m.bottom - m.top - surf.cv.pm.height() as i32) / 2;
        Picker {
            surf,
            field: TextField::default(),
            results: Vec::new(),
            sel: 0,
            first: 0,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            mouse: env.cursor,
            waiting: false,
            note: None,
            key: String::new(),
            t: 0.0,
            closing: false,
            start: Instant::now(),
        }
    }

    fn search(&mut self) {
        self.results = places::search(&self.field.text, 60);
        self.sel = 0;
        self.first = 0;
        self.note = None;
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 22.0);
        if self.closing && self.t < 0.02 {
            return false;
        }
        if self.waiting {
            match env.sys.locate {
                Locate::Found(la, lo) => {
                    self.waiting = false;
                    match places::nearest(la, lo) {
                        Some(p) => {
                            // Keep the exact position, only the label comes from the list.
                            let mut l = p.location();
                            (l.latitude, l.longitude) = ((la * 1000.0).round() / 1000.0, (lo * 1000.0).round() / 1000.0);
                            self.apply(env, l);
                        }
                        None => self.note = Some("Found you, but outside the known places. Search a city instead."),
                    }
                }
                Locate::Failed => {
                    self.waiting = false;
                    self.note = Some("Windows didn’t share a location.");
                }
                _ => {}
            }
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        if env.cursor != self.mouse {
            self.mouse = env.cursor;
            if let Some(Hit::Row(i)) = self.hover {
                self.sel = i;
            }
        }
        let blink = self.start.elapsed().as_millis() / 530 % 2 == 0;
        let key = format!(
            "{}{}{}{:?}{:?}{}{}{}{:?}{}",
            self.field.text, self.sel, self.first, self.hover, self.pressed, blink, env.dark, env.bd_gen, self.note, self.waiting
        );
        if key != self.key {
            self.key = key;
            self.paint(env, blink);
        } else if !moving {
            return true;
        }
        self.surf.present(self.t, ((1.0 - self.t) * 8.0 * env.scr.s) as i32);
        true
    }

    pub fn snapshot(&mut self, env: &Env, query: &str) -> &tiny_skia::Pixmap {
        self.field.set(query);
        self.search();
        self.paint(env, true);
        &self.surf.cv.pm
    }

    fn apply(&mut self, env: &mut Env, l: crate::config::LocationCfg) {
        let mut c = env.cfg.clone();
        c.location = l;
        env.actions.push(Action::Config(Box::new(c), true));
        self.closing = true;
    }

    fn choose(&mut self, env: &mut Env, i: usize) {
        if let Some(p) = self.results.get(i) {
            self.apply(env, p.location());
        }
    }

    pub fn char(&mut self, c: char) {
        if self.field.char(c) {
            self.search();
        }
        self.start = Instant::now();
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        match k {
            VK_ESCAPE => self.closing = true,
            VK_RETURN => self.choose(env, self.sel),
            VK_UP => self.sel = self.sel.saturating_sub(1),
            VK_DOWN => self.sel = (self.sel + 1).min(self.results.len().saturating_sub(1)),
            k => {
                if self.field.key(k) {
                    self.search();
                }
            }
        }
        self.first = self.first.clamp((self.sel + 1).saturating_sub(SHOWN), self.sel);
        self.start = Instant::now();
    }

    pub fn wheel(&mut self, delta: i32) {
        let max = self.results.len().saturating_sub(SHOWN);
        self.first = if delta < 0 { (self.first + 2).min(max) } else { self.first.saturating_sub(2) };
        self.sel = self.sel.clamp(self.first, self.first + SHOWN - 1);
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => self.pressed = hit,
            WM_LBUTTONUP => {
                if hit == self.pressed {
                    match hit {
                        Some(Hit::Close) => self.closing = true,
                        Some(Hit::Row(i)) => self.choose(env, i),
                        Some(Hit::Privacy) => env.actions.push(Action::Open("ms-settings:privacy-location".into())),
                        Some(Hit::Here) if !self.waiting => {
                            self.waiting = true;
                            self.note = None;
                            env.sys.locate = Locate::Busy;
                            env.actions.push(Action::Locate);
                        }
                        _ => {}
                    }
                }
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn paint(&mut self, env: &Env, blink: bool) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        let mut hits = Vec::new();
        cv.clear();
        cv.shadow(M, M, WW, WH, 16.0, 26.0, 0.42, 9.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, WW, WH, 16.0, env.dark);
        traffic_light(cv, M + 20.0, M + 20.0, Rgba(255, 95, 87, 255), self.hover == Some(Hit::Close));
        hits.push((Rect::new(M + 11.0, M + 11.0, 18.0, 18.0), Hit::Close));
        cv.text(M + WW / 2.0, M + 25.0, "Choose Location", 13.5, W::Bold, th.text, Align::Center);

        let f = Rect::new(M + 16.0, M + 44.0, WW - 32.0, 34.0);
        cv.rrect(f.x, f.y, f.w, f.h, 9.0, th.fill.alpha(0.55));
        cv.rrect_stroke(f.x - 0.5, f.y - 0.5, f.w + 1.0, f.h + 1.0, 9.5, 2.0, accent().alpha(0.55));
        cv.sym(f.x + 17.0, f.y + 17.0, Sym::Search, 15.0, th.sub);
        self.field.paint(cv, f.x + 32.0, f.y + 22.0, f.w - 46.0, 13.5, "Kecamatan or city, e.g. Coblong Bandung", th.text, th.sub, blink);

        let h = Rect::new(M + 10.0, M + 88.0, WW - 20.0, 34.0);
        if self.hover == Some(Hit::Here) {
            cv.rrect(h.x, h.y, h.w, h.h, 8.0, th.hover);
        }
        cv.sym(h.x + 21.0, h.y + 17.0, Sym::Location, 15.0, accent());
        let label = if self.waiting { "Asking Windows for your location…" } else { "Use Current Location" };
        cv.text(h.x + 38.0, h.y + 21.8, label, 13.0, W::Semibold, accent(), Align::Left);
        hits.push((h, Hit::Here));
        cv.rrect(M + 16.0, M + TOP - 8.0, WW - 32.0, 1.0, 0.0, th.sep);

        if let Some(n) = self.note {
            cv.text(M + WW / 2.0, M + TOP + 40.0, n, 12.0, W::Regular, th.sub, Align::Center);
            if n.starts_with("Windows") {
                let r = Rect::new(M + WW / 2.0 - 110.0, M + TOP + 54.0, 220.0, 26.0);
                crate::dialog::button(cv, r, "Open Location Settings", false, self.hover == Some(Hit::Privacy), self.pressed == Some(Hit::Privacy), th);
                hits.push((r, Hit::Privacy));
            }
        } else if self.results.is_empty() {
            let l = &env.cfg.location;
            let (a, b) = if self.field.text.trim().is_empty() {
                ("Current location".to_string(), if l.region.is_empty() { l.city.clone() } else { format!("{}, {}", l.city, l.region) })
            } else {
                ("No place found".to_string(), "Try the name of the kecamatan, kota or kabupaten".to_string())
            };
            cv.text(M + WW / 2.0, M + TOP + 60.0, &a, 12.0, W::Regular, th.sub, Align::Center);
            let b = cv.elide(&b, 13.5, W::Semibold, WW - 40.0);
            cv.text(M + WW / 2.0, M + TOP + 81.0, &b, 13.5, W::Semibold, th.text, Align::Center);
        } else {
            for (n, p) in self.results.iter().enumerate().skip(self.first).take(SHOWN) {
                let r = Rect::new(M + 10.0, M + TOP + (n - self.first) as f32 * ROW, WW - 20.0, ROW - 2.0);
                let on = n == self.sel;
                if on {
                    cv.rrect(r.x, r.y, r.w, r.h, 8.0, accent());
                }
                let (c, s) = if on { (WHITE, WHITE.alpha(0.8)) } else { (th.text, th.sub) };
                cv.text_fit(r.x + 14.0, r.y + 16.5, p.name, 13.0, W::Semibold, c, r.w - 100.0);
                cv.text_fit(r.x + 14.0, r.y + 31.0, &p.region, 11.0, W::Regular, s, r.w - 28.0);
                if p.district {
                    cv.text(r.x + r.w - 12.0, r.y + 16.5, "Kecamatan", 10.5, W::Regular, s, Align::Right);
                }
                hits.push((r, Hit::Row(n)));
            }
        }
        self.hits = hits;
    }
}
