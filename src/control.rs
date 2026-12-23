//! Control Center panel (top-right): connectivity, dark mode, lock, screenshot,
//! brightness & volume sliders, now playing, battery, settings.

use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_K, VK_LWIN};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::ico;
use crate::gfx::*;
use crate::glass;
use crate::sys::Cmd;
use crate::win::Surface;
use crate::{Action, Env};

const PW: f32 = 340.0;
const PH: f32 = 488.0;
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
    Bright,
    Vol,
    Mute,
    Prev,
    Play,
    Next,
    Battery,
    Settings,
}

struct Theme {
    tile_hover: Rgba,
    text: Rgba,
    sub: Rgba,
    off_circle: Rgba,
    track: Rgba,
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            tile_hover: WHITE.alpha(0.14),
            text: WHITE,
            sub: WHITE.alpha(0.55),
            off_circle: WHITE.alpha(0.16),
            track: WHITE.alpha(0.14),
        }
    } else {
        Theme {
            tile_hover: WHITE,
            text: Rgba(28, 28, 30, 255),
            sub: BLACK.alpha(0.5),
            off_circle: BLACK.alpha(0.08),
            track: BLACK.alpha(0.13),
        }
    }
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
    bright_local: Option<(f32, Instant)>,
    bright_sent: f32,
}

impl Control {
    pub fn new(env: &Env) -> Control {
        let mut c = Control {
            surf: Surface::new("MacWin Control Center", PW + 2.0 * M, PH + 2.0 * M, env.scr.s, false),
            open: false,
            t: 0.0,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            drag: None,
            vol_local: None,
            bright_local: None,
            bright_sent: -1.0,
        };
        c.relayout(env);
        c
    }

    pub fn relayout(&mut self, env: &Env) {
        let s = env.scr.s;
        self.surf.resize(PW + 2.0 * M, PH + 2.0 * M, s);
        let m = env.scr.mon;
        self.surf.x = m.right - ((PW + 2.0 * M) * s) as i32 - (2.0 * s) as i32;
        self.surf.y = m.top + ((env.mb_h.max(20.0) - 6.0) * s) as i32;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        let o = !self.open;
        self.set_open(o);
    }

    pub fn set_open(&mut self, o: bool) {
        self.open = o;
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
        self.surf.is_visible() && Rect::new(M, M, PW, PH).contains(lx, ly)
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let moving = approach(&mut self.t, if self.open { 1.0 } else { 0.0 }, dt, 16.0);
        if self.t <= 0.001 {
            self.surf.set_visible(false);
            return;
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

    fn bright_value(&self, env: &Env) -> Option<f32> {
        if let Some((v, t)) = self.bright_local {
            if self.drag == Some(Hit::Bright) || t.elapsed() < Duration::from_secs(10) {
                return Some(v);
            }
        }
        env.sys.brightness
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let dark = env.dark;
        let vol = self.vol_value(env);
        let bright = self.bright_value(env);
        let hover = self.hover;
        let pressed = self.pressed;
        let mut hits: Vec<(Rect, Hit)> = Vec::new();
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();

        cv.shadow(M, M, PW, PH, 28.0, 14.0, 0.35, 5.0);
        glass::rrect(cv, env.backdrop.as_deref(), origin, M, M, PW, PH, 28.0, dark, glass::Tint::Regular);

        let x0 = M + PAD;
        let cw = PW - 2.0 * PAD;
        let half = (cw - GAP) / 2.0;
        let mut y = M + PAD;

        let tile = |cv: &mut Canvas, r: Rect, h: Option<Hit>| {
            let hv = h.is_some() && h == hover;
            let pr = h.is_some() && h == pressed;
            glass::chip(cv, r.x, r.y, r.w, r.h, 18.0, dark, hv || pr);
            if pr {
                cv.rrect(r.x, r.y, r.w, r.h, 18.0, ACCENT.alpha(0.15));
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
            (Hit::Wifi, ico::WIFI, "Wi-Fi", wifi),
            (Hit::Bt, ico::BLUETOOTH, "Bluetooth", bt),
            (Hit::Airplane, ico::AIRPLANE, "Airplane", airplane),
        ];
        for (i, (h, g, label, state)) in rows.into_iter().enumerate() {
            let ry = y + 6.0 + i as f32 * 46.0;
            let rr = Rect::new(conn.x + 4.0, ry, conn.w - 8.0, 46.0);
            if hover == Some(h) {
                cv.rrect(rr.x, rr.y, rr.w, rr.h, 12.0, th.tile_hover.alpha(0.6));
            }
            let on = state == Some(true);
            let cx = rr.x + 22.0;
            let cy = ry + 23.0;
            cv.circle(cx, cy, 15.0, if on { ACCENT } else { th.off_circle });
            cv.glyph(cx, cy, g, 14.0, if on { WHITE } else { th.text });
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
        cv.circle(dark_r.x + 26.0, dark_r.y + 35.0, 15.0, if env.dark { ACCENT } else { th.off_circle });
        cv.glyph(dark_r.x + 26.0, dark_r.y + 35.0, ico::MOON, 14.0, if env.dark { WHITE } else { th.text });
        cv.text(dark_r.x + 50.0, dark_r.y + 33.0, "Dark Mode", 13.0, W::Semibold, th.text, Align::Left);
        cv.text(dark_r.x + 50.0, dark_r.y + 49.0, if env.dark { "On" } else { "Off" }, 11.5, W::Regular, th.sub, Align::Left);
        hits.push((dark_r, Hit::Dark));

        let sq = (half - GAP) / 2.0;
        for (i, (h, g, label)) in [(Hit::Lock, '\u{EC15}', "Screen\nMirroring"), (Hit::Shot, ico::CAMERA, "Screenshot")].into_iter().enumerate() {
            let r = Rect::new(rx + i as f32 * (sq + GAP), y + 80.0, sq, 70.0);
            tile(cv, r, Some(h));
            let lines: Vec<&str> = label.split('\n').collect();
            let gy = if lines.len() > 1 { 22.0 } else { 28.0 };
            cv.glyph(r.x + r.w / 2.0, r.y + gy, g, 18.0, th.text);
            for (li, l) in lines.iter().enumerate() {
                let by = r.y + if lines.len() > 1 { 47.0 } else { 56.0 } + li as f32 * 13.0;
                cv.text(r.x + r.w / 2.0, by, l, 11.0, W::Regular, th.sub, Align::Center);
            }
            hits.push((r, h));
        }
        y += r1h + GAP;

        // ---- Row 2/3: sliders
        let slider = |cv: &mut Canvas, hits: &mut Vec<(Rect, Hit)>, y: f32, label: &str, g: char, v: Option<f32>, h: Hit| {
            let r = Rect::new(x0, y, cw, 64.0);
            tile(cv, r, None);
            cv.text(r.x + 14.0, r.y + 21.0, label, 13.0, W::Semibold, th.text, Align::Left);
            let tr = Rect::new(r.x + 12.0, r.y + 31.0, r.w - 24.0, 24.0);
            cv.rrect(tr.x, tr.y, tr.w, tr.h, 12.0, th.track);
            match v {
                Some(v) => {
                    let fw = (tr.h + (tr.w - tr.h) * v.clamp(0.0, 1.0)).min(tr.w);
                    cv.rrect(tr.x, tr.y, fw, tr.h, 12.0, WHITE);
                    if !dark {
                        cv.rrect_stroke(tr.x + 0.5, tr.y + 0.5, fw - 1.0, tr.h - 1.0, 12.0, 1.0, BLACK.alpha(0.10));
                    }
                    cv.circle(tr.x + fw - 12.0, tr.y + 12.0, 11.0, WHITE);
                    cv.rrect_stroke(tr.x + fw - 23.0, tr.y + 1.0, 22.0, 22.0, 11.0, 1.0, BLACK.alpha(0.12));
                    cv.glyph(tr.x + 12.0, tr.y + 12.0, g, 12.0, Rgba(110, 110, 116, 255));
                    hits.push((tr, h));
                }
                None => {
                    cv.glyph(tr.x + 12.0, tr.y + 12.0, g, 12.0, th.sub);
                    cv.text(tr.x + tr.w / 2.0, tr.y + 16.5, "Not available on this display", 11.5, W::Regular, th.sub, Align::Center);
                }
            }
            r
        };
        slider(cv, &mut hits, y, "Display", ico::BRIGHTNESS, bright, Hit::Bright);
        y += 64.0 + GAP;
        let muted = vol.is_some_and(|v| v.1);
        let sr = slider(cv, &mut hits, y, "Sound", ico::VOLUME, vol.map(|v| if v.1 { 0.0 } else { v.0 }), Hit::Vol);
        if let Some((v, m)) = vol {
            let mr = Rect::new(sr.x + sr.w - 46.0, sr.y + 6.0, 36.0, 22.0);
            if hover == Some(Hit::Mute) {
                cv.rrect(mr.x, mr.y, mr.w, mr.h, 8.0, th.tile_hover);
            }
            let txt = if m { "Muted".to_string() } else { format!("{}%", (v * 100.0).round()) };
            cv.text(mr.x + mr.w - 6.0, sr.y + 21.0, &txt, 11.5, W::Regular, th.sub, Align::Right);
            cv.glyph(mr.x - 6.0, sr.y + 17.0, if muted { ico::MUTE } else { ico::VOLUME }, 12.0, th.sub);
            hits.push((Rect::new(mr.x - 20.0, mr.y, mr.w + 20.0, mr.h), Hit::Mute));
        }
        y += 64.0 + GAP;

        // ---- Row 4: now playing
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
                        cv.glyph(ax + 30.0, ay + 30.0, ico::MUSIC, 22.0, WHITE);
                    }
                }
                let tx = ax + 72.0;
                let maxw = mr.x + mr.w - tx - 112.0;
                cv.text_fit(tx, ay + 22.0, &m.title, 13.5, W::Semibold, th.text, maxw);
                cv.text_fit(tx, ay + 40.0, &m.artist, 12.0, W::Regular, th.sub, maxw);
                cv.text_fit(tx, ay + 56.0, &m.source, 10.5, W::Regular, th.sub.alpha(0.7), maxw);
                let cy = mr.y + mr.h / 2.0;
                let ctrls = [
                    (Hit::Prev, mr.x + mr.w - 92.0, ico::PREV, 15.0),
                    (Hit::Play, mr.x + mr.w - 56.0, if m.playing { ico::PAUSE } else { ico::PLAY }, 20.0),
                    (Hit::Next, mr.x + mr.w - 20.0, ico::NEXT, 15.0),
                ];
                for (h, cx, g, size) in ctrls {
                    if hover == Some(h) {
                        cv.circle(cx, cy, 16.0, th.tile_hover.mix(th.text, 0.08));
                    }
                    cv.glyph(cx, cy, g, size, th.text);
                    hits.push((Rect::new(cx - 17.0, cy - 20.0, 34.0, 40.0), h));
                }
            }
            None => {
                cv.rrect(ax, ay, 60.0, 60.0, 10.0, th.off_circle);
                cv.glyph(ax + 30.0, ay + 30.0, ico::MUSIC, 22.0, th.sub);
                cv.text(ax + 72.0, ay + 35.0, "Not Playing", 13.5, W::Semibold, th.sub, Align::Left);
            }
        }
        y += 96.0 + GAP;

        // ---- Row 5: battery + settings
        let br = Rect::new(x0, y, half, 50.0);
        tile(cv, br, Some(Hit::Battery));
        match env.battery {
            Some(b) => {
                let col = if b.charging { GREEN } else if b.percent <= 20 { RED } else { th.text };
                cv.rrect_stroke(br.x + 14.5, br.y + 19.5, 24.0, 12.0, 3.5, 1.2, th.sub);
                cv.rrect(br.x + 39.5, br.y + 23.0, 2.0, 5.0, 1.0, th.sub);
                cv.rrect(br.x + 16.5, br.y + 21.5, 20.0 * b.percent as f32 / 100.0, 8.0, 2.0, col);
                cv.text(br.x + 50.0, br.y + 24.0, &format!("{}%", b.percent), 13.0, W::Semibold, th.text, Align::Left);
                cv.text(br.x + 50.0, br.y + 39.0, if b.charging { "Charging" } else { "On Battery" }, 11.0, W::Regular, th.sub, Align::Left);
            }
            None => {
                cv.glyph(br.x + 26.0, br.y + 25.0, ico::PLUG, 16.0, th.text);
                cv.text(br.x + 50.0, br.y + 30.0, "Power Adapter", 13.0, W::Semibold, th.text, Align::Left);
            }
        }
        hits.push((br, Hit::Battery));
        let st = Rect::new(x0 + half + GAP, y, half, 50.0);
        tile(cv, st, Some(Hit::Settings));
        cv.glyph(st.x + 26.0, st.y + 25.0, ico::SETTINGS, 16.0, th.text);
        cv.text(st.x + 50.0, st.y + 30.0, "Settings", 13.0, W::Semibold, th.text, Align::Left);
        hits.push((st, Hit::Settings));

        self.hits = hits;
    }

    fn slider_value(&self, h: Hit, lx: f32) -> Option<f32> {
        let r = self.hits.iter().find(|(_, x)| *x == h)?.0;
        Some(((lx - r.x - r.h / 2.0) / (r.w - r.h)).clamp(0.0, 1.0))
    }

    fn apply_slider(&mut self, env: &mut Env, h: Hit, lx: f32) {
        let Some(v) = self.slider_value(h, lx) else { return };
        match h {
            Hit::Vol => {
                self.vol_local = Some((v, Instant::now()));
                env.actions.push(Action::SetVolume(v));
            }
            Hit::Bright => {
                self.bright_local = Some((v, Instant::now()));
                if (v - self.bright_sent).abs() >= 0.02 || v == 0.0 || v == 1.0 {
                    self.bright_sent = v;
                    env.actions.push(Action::Sys(Cmd::SetBrightness(v)));
                }
            }
            _ => {}
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                if let Some(h @ (Hit::Vol | Hit::Bright)) = hit {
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
                    if h == Hit::Bright {
                        if let Some((v, _)) = self.bright_local {
                            env.actions.push(Action::Sys(Cmd::SetBrightness(v)));
                        }
                    }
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
            Hit::Settings => a.push(Action::Open("ms-settings:".into())),
            Hit::Vol | Hit::Bright => {}
        }
        if matches!(h, Hit::Battery | Hit::Settings) {
            a.push(Action::HideCC);
        }
    }
}
