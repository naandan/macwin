//! Control Center panel (top-right): connectivity, dark mode, lock, screenshot,
//! brightness & volume sliders, now playing, battery, settings.

use std::time::{Duration, Instant};

use std::collections::HashMap;

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::sys::Cmd;
use crate::win::Surface;
use crate::{Action, Env};

const PW: f32 = 340.0;
const M: f32 = 14.0; // shadow margin around the panel
const PAD: f32 = 12.0;
const GAP: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Wifi,
    Bt,
    Airplane,
    Dark,
    Lock,
    Shot,
    /// Which display.
    Bright(usize),
    Vol,
    Mute,
    Prev,
    Play,
    Next,
    Battery,
    Settings,
}

/// How far an arrow key moves a slider.
pub const SLIDER_STEP: f32 = 0.05;

/// The thick slider of the panels.
pub fn capsule(cv: &mut Canvas, r: Rect, v: f32, g: Sym, th: Theme) {
    cv.rrect(r.x, r.y, r.w, r.h, r.h / 2.0, th.fill);
    let fw = (r.h + (r.w - r.h) * v.clamp(0.0, 1.0)).min(r.w);
    cv.rrect(r.x, r.y, fw, r.h, 12.0, WHITE);
    cv.circle(r.x + fw - 12.0, r.y + 12.0, 11.0, WHITE);
    cv.rrect_stroke(r.x + fw - 23.0, r.y + 1.0, 22.0, 22.0, 11.0, 1.0, BLACK.alpha(0.12));
    cv.sym(r.x + 13.0, r.y + 12.0, g, 15.0, Rgba(110, 110, 116, 255));
}

/// Height of the display module: one slider per screen.
fn display_h(env: &Env) -> f32 {
    64.0 + SCREEN_H * (env.displays.len().clamp(1, SCREENS) - 1) as f32
}

/// Most screens with a slider.
const SCREENS: usize = 4;
const SCREEN_H: f32 = 54.0;

/// Panel height for the enabled modules.
fn height(env: &Env) -> f32 {
    let c = &env.cfg.control_center;
    let rows = [(true, 150.0), (c.show_display, display_h(env)), (c.show_sound, 64.0), (c.show_media, 96.0), (true, 50.0)];
    2.0 * PAD - GAP + rows.iter().filter(|r| r.0).map(|r| r.1 + GAP).sum::<f32>()
}

pub struct Control {
    pub surf: Surface,
    open: bool,
    t: f32,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag: Option<Hit>,
    vol_local: Option<(f32, Instant)>,
    /// Set here a moment ago: the screen answers later.
    bright_local: HashMap<usize, (f32, Instant)>,
    /// Slider the arrow keys move, and whether to mark it.
    focus: Option<Hit>,
    ring: bool,
    ph: f32,
}

impl Control {
    pub fn new(env: &Env) -> Control {
        let mut c = Control {
            surf: Surface::window("MacWin Control Center", PW + 2.0 * M, 100.0, env.scr.s, true),
            open: false,
            t: 0.0,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            drag: None,
            vol_local: None,
            bright_local: HashMap::new(),
            focus: None,
            ring: false,
            ph: 0.0,
        };
        c.relayout(env);
        c
    }

    pub fn relayout(&mut self, env: &Env) {
        let s = env.scr.s;
        self.ph = height(env);
        self.surf.resize(PW + 2.0 * M, self.ph + 2.0 * M, s);
        let m = env.scr.mon;
        self.surf.x = m.right - ((PW + 2.0 * M) * s) as i32 - (2.0 * s) as i32;
        self.surf.y = m.top + ((env.mb_h.max(20.0) - 6.0) * s) as i32;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, o: bool) {
        self.open = o;
        self.ring = false;
        if !o {
            self.drag = None;
            self.pressed = None;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    pub fn contains_screen(&self, p: (i32, i32)) -> bool {
        let (lx, ly) = self.surf.local(p);
        self.surf.is_visible() && Rect::new(M, M, PW, self.ph).contains(lx, ly)
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let moving = approach(&mut self.t, if self.open { 1.0 } else { 0.0 }, dt, 16.0);
        if self.t <= 0.001 {
            self.surf.set_visible(false);
            return;
        }
        if height(env) != self.ph {
            self.relayout(env); // a display came or went
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        let _ = moving;
        self.paint(env);
        let e = 1.0 - (1.0 - self.t).powi(3);
        self.surf.present(e, (-(1.0 - e) * 12.0 * env.scr.s) as i32);
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn vol_value(&self, env: &Env) -> Option<(f32, bool)> {
        if let Some((v, t)) = self.vol_local {
            if self.drag == Some(Hit::Vol) || t.elapsed() < Duration::from_millis(400) {
                return Some((v, false));
            }
        }
        env.vol
    }

    fn bright_value(&self, env: &Env, i: usize) -> f32 {
        match self.bright_local.get(&i) {
            Some((v, t)) if self.drag == Some(Hit::Bright(i)) || t.elapsed() < Duration::from_secs(3) => *v,
            _ => env.displays.get(i).map_or(0.0, |d| d.level),
        }
    }

    fn paint(&mut self, env: &Env) {
        let dark = env.dark;
        let th = theme(dark);
        let ph = self.ph;
        let mods = env.cfg.control_center.clone();
        let vol = self.vol_value(env);
        let screens: Vec<(String, f32)> = env.displays.iter().take(SCREENS).enumerate().map(|(i, d)| (d.name.clone(), self.bright_value(env, i))).collect();
        let focus = self.focus.filter(|_| self.ring);
        let hover = self.hover;
        let pressed = self.pressed;
        let mut hits: Vec<(Rect, Hit)> = Vec::new();
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();

        cv.shadow(M, M, PW, ph, 28.0, 14.0, 0.35, 5.0);
        glass::rrect(cv, &env.glass.cc, origin, M, M, PW, ph, 28.0, dark);

        let x0 = M + PAD;
        let cw = PW - 2.0 * PAD;
        let half = (cw - GAP) / 2.0;
        let mut y = M + PAD;

        let tile = |cv: &mut Canvas, r: Rect, h: Option<Hit>| {
            let hv = h.is_some() && h == hover;
            let pr = h.is_some() && h == pressed;
            glass::chip(cv, r.x, r.y, r.w, r.h, 18.0, dark, hv || pr);
            if pr {
                cv.rrect(r.x, r.y, r.w, r.h, 18.0, accent().alpha(0.15));
            }
        };

        // ---- Row 1: connectivity block + dark mode / lock / screenshot
        let r1h = 150.0;
        let conn = Rect::new(x0, y, half, r1h);
        tile(cv, conn, None);
        let wifi = env.sys.wifi;
        let bt = env.sys.bluetooth;
        let airplane = match (wifi, bt) {
            (None, None) => None,
            (w, b) => Some(w != Some(true) && b != Some(true)),
        };
        let rows = [
            (Hit::Wifi, if wifi == Some(false) { Sym::WifiOff } else { Sym::Wifi }, "Wi-Fi", wifi),
            (Hit::Bt, Sym::Bluetooth, "Bluetooth", bt),
            (Hit::Airplane, Sym::Airplane, "Airplane", airplane),
        ];
        for (i, (h, g, label, state)) in rows.into_iter().enumerate() {
            let ry = y + 6.0 + i as f32 * 46.0;
            let rr = Rect::new(conn.x + 4.0, ry, conn.w - 8.0, 46.0);
            if hover == Some(h) {
                cv.rrect(rr.x, rr.y, rr.w, rr.h, 12.0, th.hover);
            }
            let on = state == Some(true);
            let cx = rr.x + 22.0;
            let cy = ry + 23.0;
            cv.circle(cx, cy, 15.0, if on { accent() } else { th.fill });
            cv.sym(cx, cy, g, 18.0, if on { WHITE } else { th.text });
            cv.text(rr.x + 46.0, ry + 21.0, label, 13.0, W::Semibold, th.text, Align::Left);
            let sub = match state {
                Some(true) => "On",
                Some(false) => "Off",
                None => "Unavailable",
            };
            cv.text(rr.x + 46.0, ry + 37.0, sub, 11.5, W::Regular, th.sub, Align::Left);
            hits.push((rr, h));
        }

        let rx = x0 + half + GAP;
        let dark_r = Rect::new(rx, y, half, 70.0);
        tile(cv, dark_r, Some(Hit::Dark));
        cv.circle(dark_r.x + 26.0, dark_r.y + 35.0, 15.0, if env.dark { accent() } else { th.fill });
        cv.sym(dark_r.x + 26.0, dark_r.y + 35.0, Sym::Moon, 17.0, if env.dark { WHITE } else { th.text });
        cv.text(dark_r.x + 50.0, dark_r.y + 33.0, "Dark Mode", 13.0, W::Semibold, th.text, Align::Left);
        cv.text(dark_r.x + 50.0, dark_r.y + 49.0, if env.dark { "On" } else { "Off" }, 11.5, W::Regular, th.sub, Align::Left);
        hits.push((dark_r, Hit::Dark));

        let sq = (half - GAP) / 2.0;
        for (i, (h, g, label)) in [(Hit::Lock, Sym::Mirror, "Screen\nMirroring"), (Hit::Shot, Sym::Viewfinder, "Screenshot")].into_iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (sq + GAP), y + 80.0, sq, 70.0);
            tile(cv, r, Some(h));
            let lines: Vec<&str> = label.split('\n').collect();
            let gy = if lines.len() > 1 { 22.0 } else { 28.0 };
            cv.sym(r.x + r.w / 2.0, r.y + gy, g, 22.0, th.text);
            for (li, l) in lines.iter().enumerate() {
                let by = r.y + if lines.len() > 1 { 47.0 } else { 56.0 } + li as f32 * 13.0;
                cv.text(r.x + r.w / 2.0, by, l, 11.0, W::Regular, th.sub, Align::Center);
            }
            hits.push((r, h));
        }
        y += r1h + GAP;

        // ---- Row 2/3: sliders
        let slider = |cv: &mut Canvas, hits: &mut Vec<(Rect, Hit)>, y: f32, label: &str, g: Sym, v: Option<f32>, h: Hit| {
            let r = Rect::new(x0, y, cw, 64.0);
            cv.text_fit(r.x + 14.0, r.y + 21.0, label, 13.0, W::Semibold, th.text, r.w - 80.0);
            let tr = Rect::new(r.x + 12.0, r.y + 31.0, r.w - 24.0, 24.0);
            match v {
                Some(v) => {
                    capsule(cv, tr, v, g, th);
                    if focus == Some(h) {
                        cv.rrect_stroke(tr.x - 2.5, tr.y - 2.5, tr.w + 5.0, tr.h + 5.0, 14.5, 2.0, accent());
                    }
                    hits.push((tr, h));
                }
                None => {
                    cv.rrect(tr.x, tr.y, tr.w, tr.h, 12.0, th.fill);
                    cv.sym(tr.x + 13.0, tr.y + 12.0, g, 15.0, th.sub);
                    cv.text(tr.x + tr.w / 2.0, tr.y + 16.5, "Not available on this display", 11.5, W::Regular, th.sub, Align::Center);
                }
            }
            r
        };
        if mods.show_display {
            let h = display_h(env);
            tile(cv, Rect::new(x0, y, cw, h), None);
            if screens.is_empty() {
                slider(cv, &mut hits, y, "Display", Sym::Sun, None, Hit::Bright(0));
            }
            for (i, (name, v)) in screens.iter().enumerate() {
                let ry = y + i as f32 * SCREEN_H;
                let label = if screens.len() == 1 { "Display" } else { name.as_str() };
                slider(cv, &mut hits, ry, label, Sym::Sun, Some(*v), Hit::Bright(i));
                cv.text(x0 + cw - 16.0, ry + 21.0, &format!("{}%", (v * 100.0).round()), 11.5, W::Regular, th.sub, Align::Right);
            }
            y += h + GAP;
        }
        if mods.show_sound {
            tile(cv, Rect::new(x0, y, cw, 64.0), None);
            let g = vol.map_or(Sym::Mute, |v| Sym::speaker(v.0, v.1));
            let sr = slider(cv, &mut hits, y, "Sound", g, vol.map(|v| if v.1 { 0.0 } else { v.0 }), Hit::Vol);
            if let Some((v, m)) = vol {
                let txt = if m { "Muted".to_string() } else { format!("{}%", (v * 100.0).round()) };
                let mr = Rect::new(sr.x + sr.w - 60.0, sr.y + 6.0, 50.0, 21.0);
                if hover == Some(Hit::Mute) {
                    cv.rrect(mr.x, mr.y, mr.w, mr.h, 7.0, th.hover);
                }
                cv.text(mr.x + mr.w - 6.0, sr.y + 21.0, &txt, 11.5, W::Regular, th.sub, Align::Right);
                hits.push((mr, Hit::Mute));
            }
            y += 64.0 + GAP;
        }

        // ---- Row 4: now playing
        if mods.show_media {
            let mr = Rect::new(x0, y, cw, 96.0);
            tile(cv, mr, None);
            let ax = mr.x + 14.0;
            let ay = mr.y + 18.0;
            match &env.sys.media {
                Some(m) => {
                    match &m.art {
                        Some(img) => cv.image(img, ax, ay, 60.0, 60.0, 10.0, 1.0),
                        None => {
                            cv.rrect_vgrad(ax, ay, 60.0, 60.0, 10.0, Rgba(255, 94, 120, 255), Rgba(140, 60, 220, 255));
                            cv.sym(ax + 30.0, ay + 30.0, Sym::Music, 32.0, WHITE);
                        }
                    }
                    let tx = ax + 72.0;
                    let maxw = mr.x + mr.w - tx - 112.0;
                    cv.text_fit(tx, ay + 22.0, &m.title, 13.5, W::Semibold, th.text, maxw);
                    cv.text_fit(tx, ay + 40.0, &m.artist, 12.0, W::Regular, th.sub, maxw);
                    cv.text_fit(tx, ay + 56.0, &m.source, 10.5, W::Regular, th.sub.alpha(0.7), maxw);
                    let cy = mr.y + mr.h / 2.0;
                    let ctrls = [
                        (Hit::Prev, mr.x + mr.w - 92.0, Sym::Prev, 20.0),
                        (Hit::Play, mr.x + mr.w - 56.0, if m.playing { Sym::Pause } else { Sym::Play }, 24.0),
                        (Hit::Next, mr.x + mr.w - 20.0, Sym::Next, 20.0),
                    ];
                    for (h, cx, g, size) in ctrls {
                        if hover == Some(h) {
                            cv.circle(cx, cy, 16.0, th.hover);
                        }
                        cv.sym(cx, cy, g, size, th.text);
                        hits.push((Rect::new(cx - 17.0, cy - 20.0, 34.0, 40.0), h));
                    }
                }
                None => {
                    cv.rrect(ax, ay, 60.0, 60.0, 10.0, th.fill);
                    cv.sym(ax + 30.0, ay + 30.0, Sym::Music, 32.0, th.sub);
                    cv.text(ax + 72.0, ay + 35.0, "Not Playing", 13.5, W::Semibold, th.sub, Align::Left);
                }
            }
            y += 96.0 + GAP;
        }

        // ---- Row 5: battery + settings
        let br = Rect::new(x0, y, half, 50.0);
        if mods.show_battery {
            tile(cv, br, Some(Hit::Battery));
            hits.push((br, Hit::Battery));
        }
        match env.battery {
            _ if !mods.show_battery => {}
            Some(b) => {
                let col = if b.charging { GREEN } else if b.percent <= 20 { RED } else { th.text };
                cv.rrect_stroke(br.x + 14.5, br.y + 19.5, 24.0, 12.0, 3.5, 1.2, th.sub);
                cv.rrect(br.x + 39.5, br.y + 23.0, 2.0, 5.0, 1.0, th.sub);
                cv.rrect(br.x + 16.5, br.y + 21.5, 20.0 * b.percent as f32 / 100.0, 8.0, 2.0, col);
                cv.text(br.x + 50.0, br.y + 24.0, &format!("{}%", b.percent), 13.0, W::Semibold, th.text, Align::Left);
                cv.text(br.x + 50.0, br.y + 39.0, if b.charging { "Charging" } else { "On Battery" }, 11.0, W::Regular, th.sub, Align::Left);
            }
            None => {
                cv.sym(br.x + 26.0, br.y + 25.0, Sym::Plug, 20.0, th.text);
                cv.text(br.x + 50.0, br.y + 30.0, "Power Adapter", 13.0, W::Semibold, th.text, Align::Left);
            }
        }
        let st = if mods.show_battery { Rect::new(x0 + half + GAP, y, half, 50.0) } else { Rect::new(x0, y, cw, 50.0) };
        tile(cv, st, Some(Hit::Settings));
        cv.sym(st.x + 26.0, st.y + 25.0, Sym::Gear, 21.0, th.text);
        cv.text(st.x + 50.0, st.y + 30.0, "Settings", 13.0, W::Semibold, th.text, Align::Left);
        hits.push((st, Hit::Settings));

        self.hits = hits;
    }

    fn slider_value(&self, h: Hit, lx: f32) -> Option<f32> {
        let r = self.hits.iter().find(|(_, x)| *x == h)?.0;
        Some(((lx - r.x - r.h / 2.0) / (r.w - r.h)).clamp(0.0, 1.0))
    }

    fn apply_slider(&mut self, env: &mut Env, h: Hit, lx: f32) {
        if let Some(v) = self.slider_value(h, lx) {
            self.set(env, h, v);
        }
    }

    fn set(&mut self, env: &mut Env, h: Hit, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.focus = Some(h);
        match h {
            Hit::Vol => {
                self.vol_local = Some((v, Instant::now()));
                env.actions.push(Action::SetVolume(v));
            }
            Hit::Bright(i) => {
                self.bright_local.insert(i, (v, Instant::now()));
                env.actions.push(Action::SetBrightness(i, v));
            }
            _ => {}
        }
    }

    fn nudge(&mut self, env: &mut Env, h: Hit, d: f32) {
        let v = match h {
            Hit::Vol => self.vol_value(env).map(|v| if v.1 { 0.0 } else { v.0 }),
            Hit::Bright(i) => Some(self.bright_value(env, i)),
            _ => None,
        };
        if let Some(v) = v {
            self.set(env, h, v + d);
        }
    }

    /// Left and right move the slider under the mouse (or the last one used), up, down and
    /// Tab go to the next one.
    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        if k == VK_ESCAPE {
            return self.set_open(false);
        }
        let is_slider = |h: &Hit| matches!(h, Hit::Vol | Hit::Bright(_));
        let all: Vec<Hit> = self.hits.iter().map(|h| h.1).filter(is_slider).collect();
        if all.is_empty() || !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_TAB) {
            return;
        }
        let cur = self.focus.filter(|h| all.contains(h));
        let cur = if self.ring { cur } else { self.hover.filter(is_slider).or(cur) };
        self.ring = true;
        let at = cur.and_then(|h| all.iter().position(|x| *x == h));
        let n = all.len();
        let to = match (k, at) {
            (_, None) => 0,
            (VK_UP, Some(i)) => (i + n - 1) % n,
            (VK_DOWN | VK_TAB, Some(i)) => (i + 1) % n,
            (_, Some(i)) => i,
        };
        self.focus = Some(all[to]);
        match k {
            VK_LEFT => self.nudge(env, all[to], -SLIDER_STEP),
            VK_RIGHT => self.nudge(env, all[to], SLIDER_STEP),
            _ => {}
        }
    }

    pub fn wheel(&mut self, env: &mut Env, d: i32) {
        if let Some(h) = self.hover {
            self.nudge(env, h, d as f32 / 120.0 * 0.02);
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                self.ring = false;
                if let Some(h @ (Hit::Vol | Hit::Bright(_))) = hit {
                    self.drag = Some(h);
                    unsafe {
                        SetCapture(self.surf.hwnd);
                    }
                    self.apply_slider(env, h, lx);
                }
            }
            WM_MOUSEMOVE => {
                if let Some(h) = self.drag {
                    self.apply_slider(env, h, lx);
                }
            }
            WM_LBUTTONUP => {
                if let Some(h) = self.drag.take() {
                    self.apply_slider(env, h, lx);
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                } else if hit.is_some() && hit == self.pressed {
                    self.click(env, hit.unwrap());
                }
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn click(&mut self, env: &mut Env, h: Hit) {
        let a = &mut env.actions;
        match h {
            Hit::Wifi => match env.sys.wifi {
                Some(on) => a.push(Action::Sys(Cmd::SetWifi(!on))),
                None => a.push(Action::Open("ms-settings:network-wifi".into())),
            },
            Hit::Bt => match env.sys.bluetooth {
                Some(on) => a.push(Action::Sys(Cmd::SetBluetooth(!on))),
                None => a.push(Action::Open("ms-settings:bluetooth".into())),
            },
            Hit::Airplane => {
                if env.sys.wifi.is_none() && env.sys.bluetooth.is_none() {
                    a.push(Action::Open("ms-settings:network-airplanemode".into()));
                } else {
                    let all_off = env.sys.wifi != Some(true) && env.sys.bluetooth != Some(true);
                    a.push(Action::Sys(Cmd::SetAllRadios(all_off)));
                }
            }
            Hit::Dark => a.push(Action::ToggleDark),
            Hit::Lock => a.push(Action::Keys(vec![VK_LWIN], VK_K)),
            Hit::Shot => a.push(Action::Screenshot),
            Hit::Mute => a.push(Action::ToggleMute),
            Hit::Prev => a.push(Action::Sys(Cmd::Prev)),
            Hit::Play => a.push(Action::Sys(Cmd::PlayPause)),
            Hit::Next => a.push(Action::Sys(Cmd::Next)),
            Hit::Battery => a.push(Action::Open("ms-settings:batterysaver".into())),
            Hit::Settings => a.push(Action::Command(crate::ID_SETTINGS)),
            Hit::Vol | Hit::Bright(_) => {}
        }
        if matches!(h, Hit::Battery | Hit::Settings) {
            a.push(Action::HideCC);
        }
    }
}
