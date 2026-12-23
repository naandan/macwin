//! The notch: attached to the top edge like a MacBook, or a floating Dynamic Island pill.
//! It morphs with springs and greets with a handwritten "hello" when MacWin starts.
//! Collapsed: live info (now playing / weather + battery). Activities: volume HUD, track change.
//! Hover or click: expands into swipeable pages: Music, Weather, Calendar, System.
//! Swipe by dragging, scrolling the wheel/touchpad, or clicking the page dots.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::hello;
use crate::symbols::Sym;
use crate::sys::{Cmd, Media};
use crate::widgets::{condition, weather_icon};
use crate::win::Surface;
use crate::{Action, Env};

const WW: f32 = 480.0;
const WH: f32 = 220.0;
/// Pen stroke, then a pause before the notch closes again.
const HELLO_DELAY: f32 = 0.7;
const HELLO_DRAW: f32 = 2.4;
const HELLO_HOLD: f32 = 1.4;
const PAGES: [&str; 4] = ["Music", "Weather", "Calendar", "System"];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Collapsed,
    Volume,
    Track,
    Hello,
    Expanded,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Prev,
    Play,
    Next,
    Dot(usize),
}

pub struct Island {
    pub surf: Surface,
    pages_cv: Canvas,
    w: Spring,
    h: Spring,
    mode: Mode,
    expanded: bool,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    volume: (f32, bool),
    activity_until: Option<(Mode, Instant)>,
    last_title: Option<String>,
    phase: f32,
    show_t: f32,
    hits: Vec<(Rect, Hit)>,
    pressed: Option<Hit>,
    last_key: String,
    top: f32,
    ch: f32,
    page: usize,
    page_pos: Spring,
    /// (start x, current dx, swiping)
    drag: Option<(f32, f32, bool)>,
    wheel_acc: i32,
    last_flip: Instant,
    attached: bool,
    hello: Option<Instant>,
}

impl Island {
    pub fn new(env: &Env) -> Island {
        let mut i = Island {
            surf: Surface::new("MacWin Island", WW, WH, env.scr.s, false),
            pages_cv: Canvas::new(WW, WH, env.scr.s),
            w: Spring::new(150.0),
            h: Spring::new(28.0),
            mode: Mode::Collapsed,
            expanded: false,
            hover_since: None,
            leave_since: None,
            volume: (0.0, false),
            activity_until: None,
            last_title: None,
            phase: 0.0,
            show_t: 1.0,
            hits: Vec::new(),
            pressed: None,
            last_key: String::new(),
            top: 8.0,
            ch: 34.0,
            page: 0,
            page_pos: Spring::new(0.0),
            drag: None,
            wheel_acc: 0,
            last_flip: Instant::now(),
            attached: true,
            hello: None,
        };
        i.relayout(env);
        i
    }

    pub fn relayout(&mut self, env: &Env) {
        let s = env.scr.s;
        self.surf.resize(WW, WH, s);
        self.pages_cv = Canvas::new(WW, WH, s);
        let m = env.scr.mon;
        self.surf.x = m.left + ((m.right - m.left) as f32 - WW * s) as i32 / 2;
        self.surf.y = m.top;
        let in_bar = env.mb_h > 0.0;
        self.attached = env.cfg.notch.style != "island";
        (self.top, self.ch) = match (self.attached, in_bar) {
            (true, true) => (0.0, env.mb_h),
            (true, false) => (0.0, 30.0),
            (false, true) => (2.0, env.mb_h - 4.0),
            (false, false) => (8.0, 34.0),
        };
        self.last_key.clear();
    }

    pub fn say_hello(&mut self) {
        self.hello = Some(Instant::now());
        self.expanded = false;
    }

    pub fn volume_hud(&mut self, v: f32, muted: bool) {
        self.volume = (v, muted);
        self.activity_until = Some((Mode::Volume, Instant::now() + Duration::from_millis(1600)));
    }

    fn pill(&self) -> Rect {
        Rect::new((WW - self.w.x) / 2.0, self.top, self.w.x, self.h.x)
    }

    fn target(&self, env: &Env) -> (f32, f32) {
        match self.mode {
            Mode::Collapsed => (env.cfg.notch.width.clamp(140.0, 340.0), self.ch),
            Mode::Hello => (290.0, 112.0),
            Mode::Volume => (320.0, 40.0),
            Mode::Track => (360.0, 58.0),
            Mode::Expanded => (440.0, 190.0),
        }
    }

    fn flip(&mut self, dir: i32) {
        let n = PAGES.len() as i32;
        self.page = (self.page as i32 + dir).clamp(0, n - 1) as usize;
        self.last_flip = Instant::now();
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let now = Instant::now();
        let media = env.sys.media.clone();

        let title = media.as_ref().map(|m| m.title.clone());
        if title != self.last_title {
            if self.last_title.is_some() && title.is_some() && !self.expanded && env.cfg.notch.track_hud {
                self.activity_until = Some((Mode::Track, now + Duration::from_millis(3500)));
            }
            self.last_title = title;
        }

        // The greeting owns the notch until it is finished.
        let hello_t = self.hello.map(|t| t.elapsed().as_secs_f32());
        if hello_t.is_some_and(|t| t > HELLO_DELAY + HELLO_DRAW + HELLO_HOLD) {
            self.hello = None;
        }
        let greeting = self.hello.is_some();

        let (lx, ly) = self.surf.local(env.cursor);
        let p = self.pill();
        let over = lx >= p.x - 4.0 && lx <= p.x + p.w + 4.0 && ly >= 0.0 && ly <= p.y + p.h + 6.0;
        if (over || self.drag.is_some()) && self.show_t > 0.5 && !greeting {
            self.leave_since = None;
            let since = *self.hover_since.get_or_insert(now);
            if env.cfg.notch.expand_on_hover && now - since > Duration::from_millis(250) && !self.expanded {
                self.expanded = true;
                // Open on the music page while something plays.
                if media.as_ref().is_some_and(|m| m.playing) {
                    self.page = 0;
                    self.page_pos = Spring::new(0.0);
                }
            }
        } else {
            self.hover_since = None;
            if self.expanded {
                let since = *self.leave_since.get_or_insert(now);
                if now - since > Duration::from_millis(400) {
                    self.expanded = false;
                    self.leave_since = None;
                }
            }
        }

        if let Some((_, until)) = self.activity_until {
            if now > until {
                self.activity_until = None;
            }
        }
        self.mode = if hello_t.is_some_and(|t| t > HELLO_DELAY) && greeting {
            Mode::Hello
        } else if self.expanded {
            Mode::Expanded
        } else if let Some((m, _)) = self.activity_until {
            m
        } else {
            Mode::Collapsed
        };

        let (tw, th) = self.target(env);
        let mut moving = self.w.step(tw, dt, 230.0, 21.0);
        moving |= self.h.step(th, dt, 260.0, 24.0);
        moving |= self.page_pos.step(self.page as f32, dt, 260.0, 30.0);
        moving |= approach(&mut self.show_t, if env.fullscreen { 0.0 } else { 1.0 }, dt, 12.0);
        let playing = media.as_ref().is_some_and(|m| m.playing);
        if playing {
            self.phase += dt;
        }
        let animate_eq = playing && (self.mode != Mode::Expanded || self.page == 0);

        let key = format!(
            "{}{}{}{}{}{:?}{}{}{}{:?}{:?}{:?}{:.0}{:.0}",
            env.bd_gen,
            self.mode as u8,
            env.clock.hm(),
            env.clock.sec / 10,
            env.dark,
            env.battery,
            media.as_ref().map(|m| format!("{}{}{}{}", m.title, m.artist, m.playing, m.art.is_some())).unwrap_or_default(),
            self.volume.0,
            self.volume.1,
            self.pressed,
            env.sys.weather,
            self.drag.map(|d| d.1 as i32),
            env.stats.0 * 100.0,
            env.stats.1 * 100.0,
        );
        if !(moving || animate_eq || greeting || key != self.last_key) {
            return;
        }
        self.last_key = key;
        if self.show_t <= 0.001 {
            self.surf.set_visible(false);
            return;
        }
        self.paint(env, media.as_ref(), tw, th);
        self.surf.present(self.show_t, (-(1.0 - self.show_t) * 50.0 * env.scr.s) as i32);
    }

    /// Render a given state without presenting (for `--snapshot`).
    /// mode: 0 collapsed, 1 volume, 2 track, 3..=6 expanded pages, 7 hello.
    pub fn snapshot(&mut self, env: &Env, mode: u8) -> &tiny_skia::Pixmap {
        self.mode = match mode {
            0 => Mode::Collapsed,
            1 => Mode::Volume,
            2 => Mode::Track,
            7 => Mode::Hello,
            _ => Mode::Expanded,
        };
        if mode == 7 {
            self.hello = Instant::now().checked_sub(Duration::from_secs_f32(HELLO_DELAY + HELLO_DRAW));
        } else if mode >= 3 {
            self.page = (mode - 3) as usize;
            self.page_pos = Spring::new(self.page as f32);
        }
        self.volume = (0.6, false);
        self.phase = 1.3;
        let media = env.sys.media.clone();
        let (tw, th) = self.target(env);
        self.w = Spring::new(tw);
        self.h = Spring::new(th);
        self.paint(env, media.as_ref(), tw, th);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env, media: Option<&Media>, tw: f32, th: f32) {
        self.hits.clear();
        let p = self.pill();
        let r = if self.attached { (p.h * 0.36).clamp(8.0, 30.0) } else { (p.h / 2.0).min(44.0) };
        let attached = self.attached;
        let origin = (self.surf.x, self.surf.y);
        let hello_p = self.hello.map_or(0.0, |t| (t.elapsed().as_secs_f32() - HELLO_DELAY) / HELLO_DRAW);
        let a = (1.0 - ((p.w - tw).abs() / 70.0 + (p.h - th).abs() / 40.0)).clamp(0.0, 1.0);
        let a = a * a;
        let phase = self.phase;
        let mode = self.mode;
        let volume = self.volume;
        let pressed = self.pressed;
        let cv = &mut self.surf.cv;
        cv.clear();
        let path = if attached { notch_path(p, r, (r * 0.8).min(9.0)) } else { rrect_path(p.x, p.y, p.w, p.h, r) };
        let Some(path) = path else { return };
        // At rest an attached notch is part of the bezel: no shadow until it grows.
        let lift = if attached { ((p.h - 44.0) / 60.0).clamp(0.0, 1.0) } else { 1.0 };
        if lift > 0.0 {
            cv.shadow(p.x, p.y, p.w, p.h, r, 14.0, 0.35 * lift, 4.0);
        }
        let op = env.glass.notch.opacity;
        if let Some(b) = env.glass.notch.bd.as_ref().filter(|_| op < 0.995) {
            cv.backdrop_fill(&b.pm, b.rect, origin, &path, 1.0);
        }
        cv.fill(&path, BLACK.alpha(op));
        if !attached {
            cv.rrect_stroke(p.x + 0.5, p.y + 0.5, p.w - 1.0, p.h - 1.0, r, 1.0, WHITE.alpha(0.08));
        }
        if a <= 0.01 {
            return;
        }
        let grey = Rgba(160, 160, 166, 255).alpha(a);
        let white = WHITE.alpha(a);
        match mode {
            Mode::Collapsed => {
                let cy = p.y + p.h / 2.0;
                let in_bar = env.mb_h > 0.0;
                if let Some(m) = media.filter(|m| m.playing) {
                    match &m.art {
                        Some(img) => cv.image(img, p.x + 10.0, cy - 9.0, 18.0, 18.0, 5.0, a),
                        None => cv.sym(p.x + 20.0, cy, Sym::Music, 13.0, grey),
                    }
                    if !in_bar {
                        cv.text(p.x + 36.0, cy + 4.5, &env.clock.hm(), 13.0, W::Semibold, white, Align::Left);
                    }
                    eq_bars(cv, p.x + p.w - 22.0, cy, p.h * 0.5, phase, GREEN.alpha(a));
                } else {
                    if let Some(w) = env.sys.weather.as_ref().filter(|_| env.cfg.notch.show_weather) {
                        weather_icon(cv, p.x + 22.0, cy, 17.0, w.code, w.is_day);
                        let t = if env.cfg.weather.fahrenheit { w.temp * 9.0 / 5.0 + 32.0 } else { w.temp };
                        cv.text(p.x + 36.0, cy + 4.5, &format!("{t:.0}°"), 12.5, W::Semibold, white, Align::Left);
                    } else if !in_bar {
                        cv.text(p.x + 16.0, cy + 4.6, &env.clock.hm(), 13.5, W::Semibold, white, Align::Left);
                    }
                    if let Some(b) = env.battery.filter(|_| env.cfg.notch.show_battery) {
                        let bh = (p.h * 0.42).min(12.0);
                        battery_icon(cv, p.x + p.w - 40.0, cy - bh / 2.0, bh * 2.2, bh, b.percent, b.charging, a);
                        cv.text(p.x + p.w - 45.0, cy + 4.3, &format!("{}%", b.percent), 11.5, W::Semibold, white, Align::Right);
                    }
                }
            }
            Mode::Volume => {
                let cy = p.y + p.h / 2.0;
                cv.sym(p.x + 27.0, cy, Sym::speaker(volume.0, volume.1), 19.0, white);
                let (bx, bw) = (p.x + 50.0, p.w - 112.0);
                cv.rrect(bx, cy - 3.5, bw, 7.0, 3.5, WHITE.alpha(0.22 * a));
                let v = if volume.1 { 0.0 } else { volume.0 };
                if v > 0.0 {
                    cv.rrect(bx, cy - 3.5, (bw * v).max(7.0), 7.0, 3.5, white);
                }
                cv.text(p.x + p.w - 20.0, cy + 5.0, &format!("{}", (volume.0 * 100.0).round()), 13.0, W::Semibold, white, Align::Right);
            }
            Mode::Hello => {
                // Ease in and out like a hand that starts and lands softly.
                let t = hello_p.clamp(0.0, 1.0);
                let e = t * t * (3.0 - 2.0 * t);
                // Fade out just before the notch closes.
                let end = ((HELLO_DRAW + HELLO_HOLD) / HELLO_DRAW - hello_p) * HELLO_DRAW / 0.35;
                hello::draw(cv, p.x + p.w / 2.0, p.y + p.h / 2.0 + if attached { 4.0 } else { 0.0 }, 66.0, e, a * end.clamp(0.0, 1.0));
            }
            Mode::Track => {
                if let Some(m) = media {
                    let cy = p.y + p.h / 2.0;
                    art(cv, m, p.x + 12.0, cy - 17.0, 34.0, 9.0, a);
                    let tx = p.x + 56.0;
                    let maxw = p.w - 56.0 - 52.0;
                    cv.text_fit(tx, cy - 1.0, &m.title, 13.5, W::Semibold, white, maxw);
                    cv.text_fit(tx, cy + 15.0, &m.artist, 12.0, W::Regular, grey, maxw);
                    if m.playing {
                        eq_bars(cv, p.x + p.w - 28.0, cy, 18.0, phase, GREEN.alpha(a));
                    }
                }
            }
            Mode::Expanded => {
                // Pages are drawn on a separate layer and clipped to the pill.
                let pos = self.page_pos.x - self.drag.map_or(0.0, |d| d.1) / p.w;
                let settled = (pos - self.page as f32).abs() < 0.02;
                let pc = &mut self.pages_cv;
                pc.clear();
                let content_h = p.h - 22.0;
                for i in 0..PAGES.len() {
                    let off = (i as f32 - pos) * p.w;
                    if off.abs() >= p.w {
                        continue;
                    }
                    let pr = Rect::new(p.x + off, p.y, p.w, content_h);
                    let hits = if settled && i == self.page { Some(&mut self.hits) } else { None };
                    match i {
                        0 => page_music(pc, media, pr, phase, pressed, hits),
                        1 => page_weather(pc, env, pr),
                        2 => page_calendar(pc, env, pr),
                        _ => page_system(pc, env, pr),
                    }
                }
                cv.layer(&pc.pm, &path, a);
                // Page dots.
                let n = PAGES.len();
                let dy = p.y + p.h - 13.0;
                let dx0 = p.x + p.w / 2.0 - (n as f32 - 1.0) * 6.0;
                for i in 0..n {
                    let x = dx0 + i as f32 * 12.0;
                    let on = i == self.page;
                    cv.circle(x, dy, if on { 3.2 } else { 2.6 }, WHITE.alpha(if on { 0.95 } else { 0.32 } * a));
                    self.hits.push((Rect::new(x - 6.0, dy - 8.0, 12.0, 16.0), Hit::Dot(i)));
                }
            }
        }
    }

    pub fn wheel(&mut self, delta: i32) {
        if self.mode != Mode::Expanded {
            return;
        }
        self.wheel_acc += delta;
        if self.wheel_acc.abs() >= 120 && self.last_flip.elapsed() > Duration::from_millis(300) {
            self.flip(if self.wheel_acc < 0 { 1 } else { -1 });
            self.wheel_acc = 0;
            self.last_key.clear();
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        if self.hello.is_some() {
            // A click skips the greeting.
            if msg == WM_LBUTTONDOWN {
                self.hello = None;
            }
            return;
        }
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                if self.mode != Mode::Expanded {
                    self.expanded = true;
                } else {
                    self.drag = Some((lx, 0.0, false));
                    unsafe {
                        SetCapture(self.surf.hwnd);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if let Some((start, _, swiping)) = self.drag {
                    let dx = lx - start;
                    let sw = swiping || dx.abs() > 8.0;
                    if sw {
                        self.pressed = None;
                    }
                    // Rubber-band at the ends.
                    let at_end = (self.page == 0 && dx > 0.0) || (self.page == PAGES.len() - 1 && dx < 0.0);
                    self.drag = Some((start, if at_end { dx * 0.3 } else { dx }, sw));
                }
            }
            WM_LBUTTONUP => {
                let drag = self.drag.take();
                if drag.is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                if let Some((_, dx, true)) = drag {
                    // Continue smoothly from where the content was released.
                    let w = self.w.x.max(1.0);
                    self.page_pos.x -= dx / w;
                    if dx < -60.0 {
                        self.flip(1);
                    } else if dx > 60.0 {
                        self.flip(-1);
                    }
                } else if hit.is_some() && hit == self.pressed {
                    match hit.unwrap() {
                        Hit::Prev => env.actions.push(Action::Sys(Cmd::Prev)),
                        Hit::Play => env.actions.push(Action::Sys(Cmd::PlayPause)),
                        Hit::Next => env.actions.push(Action::Sys(Cmd::Next)),
                        Hit::Dot(i) => {
                            self.page = i;
                            self.last_flip = Instant::now();
                        }
                    }
                }
                self.pressed = None;
                self.last_key.clear();
            }
            WM_RBUTTONUP => {
                self.expanded = false;
                self.activity_until = None;
            }
            _ => {}
        }
    }
}

/// Shape attached to the top edge: concave shoulders, rounded bottom corners.
fn notch_path(p: Rect, r: f32, f: f32) -> Option<tiny_skia::Path> {
    let k = 0.448; // 1 - circle constant
    let (x, y, x1, y1) = (p.x, p.y, p.x + p.w, p.y + p.h);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x - f, y);
    pb.cubic_to(x - f * k, y, x, y + f * k, x, y + f);
    pb.line_to(x, y1 - r);
    pb.cubic_to(x, y1 - r * k, x + r * k, y1, x + r, y1);
    pb.line_to(x1 - r, y1);
    pb.cubic_to(x1 - r * k, y1, x1, y1 - r * k, x1, y1 - r);
    pb.line_to(x1, y + f);
    pb.cubic_to(x1, y + f * k, x1 + f * k, y, x1 + f, y);
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------- pages

fn page_music(cv: &mut Canvas, media: Option<&Media>, r: Rect, phase: f32, pressed: Option<Hit>, hits: Option<&mut Vec<(Rect, Hit)>>) {
    let grey = Rgba(160, 160, 166, 255);
    let Some(m) = media else {
        cv.rrect_vgrad(r.x + 24.0, r.y + 26.0, 76.0, 76.0, 18.0, Rgba(60, 60, 66, 255), Rgba(36, 36, 40, 255));
        cv.sym(r.x + 62.0, r.y + 64.0, Sym::Music, 38.0, grey);
        cv.text(r.x + 118.0, r.y + 56.0, "Not Playing", 17.0, W::Semibold, WHITE, Align::Left);
        cv.text_fit(r.x + 118.0, r.y + 78.0, "Play music or a video in any app", 12.5, W::Regular, grey, r.w - 140.0);
        cv.text_fit(r.x + 118.0, r.y + 96.0, "and control it from here.", 12.5, W::Regular, grey, r.w - 140.0);
        return;
    };
    let (ax, ay) = (r.x + 24.0, r.y + 22.0);
    art(cv, m, ax, ay, 72.0, 16.0, 1.0);
    let tx = ax + 88.0;
    let maxw = r.x + r.w - tx - 56.0;
    cv.text_fit(tx, ay + 24.0, &m.title, 16.5, W::Semibold, WHITE, maxw);
    cv.text_fit(tx, ay + 45.0, &m.artist, 13.5, W::Regular, grey, maxw);
    cv.text_fit(tx, ay + 64.0, &m.source, 11.5, W::Regular, grey.alpha(0.7), maxw);
    if m.playing {
        eq_bars(cv, r.x + r.w - 38.0, ay + 18.0, 20.0, phase, GREEN);
    }
    let cy = r.y + r.h - 34.0;
    let cx = r.x + r.w / 2.0;
    let ctrls = [
        (Hit::Prev, cx - 68.0, Sym::Prev, 27.0),
        (Hit::Play, cx, if m.playing { Sym::Pause } else { Sym::Play }, 30.0),
        (Hit::Next, cx + 68.0, Sym::Next, 27.0),
    ];
    let mut out = Vec::new();
    for (h, x, g, size) in ctrls {
        if pressed == Some(h) {
            cv.circle(x, cy, 22.0, WHITE.alpha(0.16));
        }
        cv.sym(x, cy, g, size, WHITE);
        out.push((Rect::new(x - 26.0, cy - 22.0, 52.0, 44.0), h));
    }
    if let Some(h) = hits {
        h.extend(out);
    }
}

fn page_weather(cv: &mut Canvas, env: &Env, r: Rect) {
    let grey = Rgba(170, 170, 178, 255);
    let city = env.cfg.location.city.clone();
    cv.sym(r.x + 31.0, r.y + 30.0, Sym::Location, 13.0, grey);
    cv.text(r.x + 42.0, r.y + 35.0, &city, 13.5, W::Semibold, grey, Align::Left);
    match &env.sys.weather {
        Some(w) => {
            let f = env.cfg.weather.fahrenheit;
            let conv = |c: f32| if f { c * 9.0 / 5.0 + 32.0 } else { c };
            cv.text(r.x + 24.0, r.y + 98.0, &format!("{:.0}°", conv(w.temp)), 56.0, W::Regular, WHITE, Align::Left);
            cv.text(r.x + 28.0, r.y + 126.0, condition(w.code), 15.0, W::Semibold, WHITE, Align::Left);
            cv.text(r.x + 28.0, r.y + 146.0, &format!("H:{:.0}°  L:{:.0}°", conv(w.high), conv(w.low)), 13.0, W::Regular, grey, Align::Left);
            weather_icon(cv, r.x + r.w - 96.0, r.y + 82.0, 92.0, w.code, w.is_day);
        }
        None => {
            cv.text(r.x + 24.0, r.y + 98.0, "--°", 56.0, W::Regular, WHITE.alpha(0.6), Align::Left);
            cv.text(r.x + 28.0, r.y + 126.0, "Weather unavailable", 14.0, W::Regular, grey, Align::Left);
        }
    }
}

fn page_calendar(cv: &mut Canvas, env: &Env, r: Rect) {
    let red = Rgba(255, 69, 58, 255);
    let grey = Rgba(150, 150, 158, 255);
    let c = &env.clock;
    const DAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    cv.text(r.x + 26.0, r.y + 38.0, DAYS[(c.wday as usize).min(6)], 13.0, W::Bold, red, Align::Left);
    cv.text(r.x + 22.0, r.y + 104.0, &c.day.to_string(), 62.0, W::Regular, WHITE, Align::Left);
    let month = MONTHS[(c.month as usize).clamp(1, 12) - 1];
    cv.text(r.x + 26.0, r.y + 130.0, &format!("{month} {}", c.year), 13.5, W::Semibold, grey, Align::Left);
    cv.text(r.x + 26.0, r.y + 150.0, &c.hm(), 13.5, W::Regular, grey, Align::Left);

    // Mini month grid on the right.
    let first = ((c.wday as i32 - (c.day as i32 - 1) % 7) + 7) % 7;
    let n = crate::widgets::days_in_month(c.year, c.month) as i32;
    let (gx, gy, cw, chh) = (r.x + r.w - 220.0, r.y + 34.0, 28.0, 19.0);
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        cv.text(gx + cw * (i as f32 + 0.5), gy, d, 10.0, W::Semibold, grey, Align::Center);
    }
    for day in 1..=n {
        let cell = first + day - 1;
        let (col, row) = (cell % 7, cell / 7);
        let x = gx + cw * (col as f32 + 0.5);
        let y = gy + 20.0 + row as f32 * chh;
        let today = day == c.day as i32;
        if today {
            cv.circle(x, y - 4.0, 9.5, red);
        }
        let color = if today { WHITE } else if col == 0 || col == 6 { grey } else { WHITE.alpha(0.9) };
        cv.text(x, y, &day.to_string(), 11.0, if today { W::Bold } else { W::Regular }, color, Align::Center);
    }
}

fn page_system(cv: &mut Canvas, env: &Env, r: Rect) {
    let grey = Rgba(150, 150, 158, 255);
    let track = WHITE.alpha(0.14);
    let (cpu, ram, _, _) = env.stats;
    let vol = env.vol.map(|v| if v.1 { 0.0 } else { v.0 });
    let mut rings: Vec<(&str, Option<f32>, Rgba, String)> = Vec::new();
    match env.battery {
        Some(b) => rings.push((
            if b.charging { "Charging" } else { "Battery" },
            Some(b.percent as f32 / 100.0),
            if b.percent <= 20 && !b.charging { RED } else { GREEN },
            format!("{}%", b.percent),
        )),
        None => rings.push(("Power", Some(1.0), GREEN, "AC".into())),
    }
    rings.push(("CPU", Some(cpu), Rgba(10, 132, 255, 255), format!("{:.0}%", cpu * 100.0)));
    rings.push(("Memory", Some(ram), Rgba(191, 90, 242, 255), format!("{:.0}%", ram * 100.0)));
    rings.push(("Volume", vol, Rgba(255, 159, 10, 255), vol.map(|v| format!("{:.0}", v * 100.0)).unwrap_or("—".into())));
    let step = r.w / rings.len() as f32;
    for (i, (label, v, col, txt)) in rings.into_iter().enumerate() {
        let cx = r.x + step * (i as f32 + 0.5);
        let cy = r.y + 76.0;
        cv.arc(cx, cy, 30.0, 0.0, TAU - 0.0001, 7.0, track);
        if let Some(v) = v {
            cv.arc(cx, cy, 30.0, 0.0, TAU * v.clamp(0.0, 1.0), 7.0, col);
        }
        cv.text(cx, cy + 5.0, &txt, 13.5, W::Semibold, WHITE, Align::Center);
        cv.text(cx, cy + 56.0, label, 12.0, W::Semibold, grey, Align::Center);
    }
}

fn art(cv: &mut Canvas, m: &Media, x: f32, y: f32, sz: f32, r: f32, a: f32) {
    match &m.art {
        Some(img) => cv.image(img, x, y, sz, sz, r, a),
        None => {
            cv.rrect_vgrad(x, y, sz, sz, r, Rgba(255, 94, 120, 255).alpha(a), Rgba(140, 60, 220, 255).alpha(a));
            cv.sym(x + sz / 2.0, y + sz / 2.0, Sym::Music, sz * 0.55, WHITE.alpha(a));
        }
    }
}

/// Animated equalizer bars centred at (cx, cy).
pub fn eq_bars(cv: &mut Canvas, cx: f32, cy: f32, h: f32, phase: f32, c: Rgba) {
    let n = 4;
    let bw = 2.6;
    let gap = 2.2;
    let total = n as f32 * bw + (n - 1) as f32 * gap;
    for i in 0..n {
        let f = i as f32;
        let v = 0.5 + 0.5 * (phase * (6.0 + f * 1.7) + f * 1.3).sin() * (phase * (2.3 + f * 0.6)).cos();
        let bh = (h * (0.25 + 0.75 * v.abs())).max(3.0);
        let x = cx - total / 2.0 + f * (bw + gap);
        cv.rrect(x, cy - bh / 2.0, bw, bh, bw / 2.0, c);
    }
}

pub fn battery_icon(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, pct: u8, charging: bool, a: f32) {
    let body = w - 3.0;
    cv.rrect_stroke(x + 0.5, y + 0.5, body - 1.0, h - 1.0, h * 0.3, 1.2, WHITE.alpha(0.55 * a));
    cv.rrect(x + body + 0.5, y + h * 0.32, 2.0, h * 0.36, 1.0, WHITE.alpha(0.55 * a));
    let fill = (body - 4.0) * (pct as f32 / 100.0).clamp(0.0, 1.0);
    let col = if charging {
        GREEN
    } else if pct <= 20 {
        RED
    } else {
        WHITE
    };
    if fill > 0.5 {
        cv.rrect(x + 2.0, y + 2.0, fill, h - 4.0, (h - 4.0) * 0.3, col.alpha(a));
    }
}
