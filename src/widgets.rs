//! macOS-style desktop widgets (Sonoma): clock, calendar, weather, batteries, system monitor.
//! Each widget is its own window sitting just above the desktop: drag to move, drag the
//! bottom-right corner to resize (always square), right-click for options.
//! Widgets are laid out on a fixed SIZE grid; resizing only changes the canvas scale.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{self, snap_widget, WidgetCfg, WIDGET_MAX, WIDGET_MIN};
use crate::gfx::*;
use crate::glass;
use crate::prayer;
use crate::symbols::Sym;
use crate::sys::{self, Cmd, Weather};
use crate::util;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

pub const SIZE: f32 = 164.0;
const M: f32 = 10.0;
const R: f32 = 24.0;

/// Room for widgets in logical pixels: the screen without the Dock.
pub fn area(env: &Env) -> (f32, f32) {
    let (m, s) = (env.scr.mon, env.scr.s);
    ((m.right - m.left) as f32 / s - 12.0, (m.bottom - m.top) as f32 / s - env.cfg.dock.icon_size - 40.0)
}

pub struct Widget {
    pub surf: Surface,
    pub idx: usize,
    kind: String,
    key: String,
    drag: Option<(i32, i32)>,
    down_at: (i32, i32),
    moved: bool,
    /// Side length in logical pixels.
    size: f32,
    resizing: bool,
    /// While resizing: top-left corner of the card (physical) and pointer-to-edge offset.
    anchor: (f32, f32, f32),
    near_corner: bool,
    /// Text of the note, or path of the photo.
    text: String,
    photo: Option<Arc<Pixmap>>,
    incoming: Option<Receiver<Option<(PathBuf, Pixmap)>>>,
    /// When to look at the note or change the photo.
    next: Instant,
    /// Outline of the grid cell a dragged widget would land in.
    ghost: Option<Surface>,
}

impl Widget {
    pub fn new(env: &Env, idx: usize, cfg: &WidgetCfg) -> Widget {
        let mut w = Widget {
            surf: Surface::create("MacWin Widget", 1.0, 1.0, 1.0, false, false),
            idx,
            kind: cfg.kind.clone(),
            key: String::new(),
            drag: None,
            down_at: (0, 0),
            moved: false,
            size: 0.0,
            resizing: false,
            anchor: (0.0, 0.0, 0.0),
            near_corner: false,
            text: String::new(),
            photo: None,
            incoming: None,
            next: Instant::now(),
            ghost: None,
        };
        w.surf.keep_in_peek();
        w.configure(env, cfg);
        w
    }

    pub fn is(&self, kind: &str) -> bool {
        self.kind == kind
    }

    /// Adopt position and size from the config.
    pub fn configure(&mut self, env: &Env, cfg: &WidgetCfg) {
        self.set_size(env, cfg.size);
        let s = env.scr.s;
        let m = M * self.size / SIZE;
        self.surf.x = env.scr.mon.left + ((cfg.x - m) * s).round() as i32;
        self.surf.y = env.scr.mon.top + ((cfg.y - m) * s).round() as i32;
        self.key.clear();
    }

    fn set_size(&mut self, env: &Env, size: f32) {
        let size = size.clamp(WIDGET_MIN, WIDGET_MAX);
        let scale = env.scr.s * size / SIZE;
        if size != self.size || scale != self.surf.cv.s {
            self.size = size;
            self.surf.resize(SIZE + 2.0 * M, SIZE + 2.0 * M, scale);
        }
    }

    fn at_corner(&self, p: (i32, i32)) -> bool {
        let (x, y) = self.surf.local(p);
        let e = M + SIZE;
        (e - 26.0..=e).contains(&x) && (e - 26.0..=e).contains(&y)
    }

    pub fn tick(&mut self, env: &mut Env) {
        if self.drag.is_some() {
            return;
        }
        self.near_corner = self.at_corner(env.cursor);
        self.refresh(env);
        let c = &env.clock;
        let key = format!(
            "{}|{}|{}|{}|{}",
            self.near_corner,
            env.bd_gen,
            env.dark,
            env.scr.s,
            match self.kind.as_str() {
                "clock" => format!("{}:{}:{}", c.h, c.m, c.sec),
                "calendar" => format!("{}-{}-{}", c.year, c.month, c.day),
                "weather" => format!("{:?}{}", env.sys.weather, env.cfg.location.city),
                "prayer" => format!("{}{}{:?}", c.hm(), env.cfg.location.city, env.sys.weather.as_ref().map(|w| w.utc_offset)),
                "battery" => format!("{:?}", env.battery),
                "system" => format!("{:.0}{:.0}", env.load.now.cpu * 100.0, env.load.now.ram * 100.0),
                "music" => env.sys.media.as_ref().map(|m| format!("{}{}{}{}", m.title, m.artist, m.playing, m.art.is_some())).unwrap_or_default(),
                _ => self.text.clone(),
            }
        );
        if key == self.key && self.surf.is_visible() {
            return;
        }
        self.key = key;
        self.paint(env);
        let first = !self.surf.is_visible();
        self.surf.present(1.0, 0);
        if first {
            self.surf.place_above_desktop();
        }
    }

    /// Notes and photos come from files.
    fn refresh(&mut self, env: &Env) {
        if let Some(r) = self.incoming.as_ref().and_then(|r| r.try_recv().ok()) {
            self.incoming = None;
            if let Some((p, pm)) = r {
                self.text = p.to_string_lossy().to_string();
                self.photo = Some(Arc::new(pm));
                self.key.clear();
            }
        }
        if Instant::now() < self.next {
            return;
        }
        match self.kind.as_str() {
            "notes" => {
                self.next = Instant::now() + Duration::from_secs(1);
                self.text = std::fs::read_to_string(notes_path()).unwrap_or_default().chars().take(1500).collect();
            }
            "photo" => {
                self.next = Instant::now() + Duration::from_secs(1800);
                let (dir, last) = (photo_folder(env), self.text.clone());
                let (tx, rx) = channel();
                self.incoming = Some(rx);
                std::thread::spawn(move || {
                    let mut all = Vec::new();
                    photos(&dir, 0, &mut all);
                    all.retain(|p| p.to_string_lossy() != last);
                    let n = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.subsec_nanos() as usize / 100);
                    let found = (0..all.len().min(5)).find_map(|i| {
                        let p = &all[(n + i * 7) % all.len()];
                        Some((p.clone(), sys::picture(&p.to_string_lossy(), 900)?.0))
                    });
                    let _ = tx.send(found);
                });
            }
            _ => self.next = Instant::now() + Duration::from_secs(3600),
        }
    }

    #[cfg(debug_assertions)]
    pub fn sample(&mut self, text: &str, photo: Arc<Pixmap>) {
        self.text = text.into();
        self.photo = Some(photo);
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let o = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, SIZE, SIZE, R, 8.0, 0.3, 3.0);
        match self.kind.as_str() {
            "clock" => clock(cv, env, o),
            "calendar" => calendar(cv, env, o),
            "weather" => weather(cv, env, o),
            "battery" => batteries(cv, env, o),
            "system" => system(cv, env, o),
            "prayer" => prayers(cv, env, o),
            "music" => music(cv, env, o),
            "photo" => photo(cv, env, o, self.photo.as_deref()),
            "notes" => notes(cv, env, o, &self.text),
            _ => {
                cv.rrect(M, M, SIZE, SIZE, R, Rgba(60, 60, 64, 230));
                cv.text(M + SIZE / 2.0, M + SIZE / 2.0, &self.kind, 13.0, W::Regular, WHITE, Align::Center);
            }
        }
        if self.near_corner || self.resizing {
            // Resize grip hugging the corner, like the one on macOS windows.
            let e = M + SIZE;
            cv.arc(e - R, e - R, R - 6.0, std::f32::consts::FRAC_PI_2 + 0.25, std::f32::consts::FRAC_PI_2 - 0.5, 3.4, theme(env.dark).text.alpha(0.55));
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32) {
        let c = env.cursor;
        match msg {
            WM_LBUTTONDOWN => {
                self.drag = Some((c.0 - self.surf.x, c.1 - self.surf.y));
                self.down_at = c;
                self.moved = false;
                self.resizing = self.at_corner(c);
                let s = env.scr.s;
                let m = M * self.size / SIZE * s;
                let (ax, ay) = (self.surf.x as f32 + m, self.surf.y as f32 + m);
                self.anchor = (ax, ay, self.size - (c.0 as f32 - ax).max(c.1 as f32 - ay) / s);
                unsafe {
                    SetCapture(self.surf.hwnd);
                }
            }
            WM_MOUSEMOVE => {
                if let Some((ox, oy)) = self.drag {
                    if (c.0 - self.down_at.0).abs() + (c.1 - self.down_at.1).abs() > 4 {
                        self.moved = true;
                    }
                    if self.moved && self.resizing {
                        // The larger movement decides, both sides follow: always square.
                        let s = env.scr.s;
                        let (ax, ay, grab) = self.anchor;
                        self.resize_at(env, (c.0 as f32 - ax).max(c.1 as f32 - ay) / s + grab);
                        self.paint(env);
                        self.surf.present(1.0, 0);
                    } else if self.moved {
                        self.surf.x = c.0 - ox;
                        self.surf.y = c.1 - oy;
                        if env.cfg.widget_grid {
                            self.show_cell(env);
                        }
                        self.paint(env);
                        self.surf.present(0.92, 0);
                    }
                }
            }
            WM_LBUTTONUP => {
                if self.drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    let s = env.scr.s;
                    self.ghost = None;
                    if std::mem::take(&mut self.resizing) && self.moved {
                        self.resize_at(env, (self.size / 4.0).round() * 4.0);
                        if env.cfg.widget_grid {
                            // May have grown over its neighbour.
                            (self.surf.x, self.surf.y) = self.cell(env);
                        }
                        self.report(env);
                    } else if self.moved && env.cfg.widget_grid {
                        (self.surf.x, self.surf.y) = self.cell(env);
                        self.paint(env); // the glass shows another part of the wallpaper
                        self.surf.present(1.0, 0);
                        self.report(env);
                    } else if self.moved {
                        // Snap to an 8px grid.
                        let m = M * self.size / SIZE;
                        let snap = |v: f32| (v / 8.0).round() * 8.0 - m;
                        let lx = snap((self.surf.x - env.scr.mon.left) as f32 / s + m);
                        let ly = snap((self.surf.y - env.scr.mon.top) as f32 / s + m);
                        self.surf.x = env.scr.mon.left + (lx * s).round() as i32;
                        self.surf.y = env.scr.mon.top + (ly * s).round() as i32;
                        self.paint(env);
                        self.surf.present(1.0, 0);
                        self.report(env);
                    } else if self.kind == "music" && env.sys.media.is_some() && self.surf.local(c).1 > M + SIZE - 52.0 {
                        let third = ((self.surf.local(c).0 - M) / SIZE * 3.0) as i32;
                        env.actions.push(Action::Sys([Cmd::Prev, Cmd::PlayPause, Cmd::Next][third.clamp(0, 2) as usize].clone()));
                    } else if self.kind == "photo" {
                        env.actions.push(Action::Open(if self.text.is_empty() { photo_folder(env).to_string_lossy().to_string() } else { self.text.clone() }));
                    } else if self.kind == "notes" {
                        if !notes_path().exists() {
                            let _ = std::fs::create_dir_all(config::dir());
                            let _ = std::fs::write(notes_path(), "");
                        }
                        env.actions.push(Action::Open(notes_path().to_string_lossy().to_string()));
                    } else {
                        let target = match self.kind.as_str() {
                            "clock" => "ms-clock:",
                            "calendar" => "outlookcal:",
                            "weather" => "msnweather://forecast",
                            "battery" => "ms-settings:batterysaver",
                            "system" => "taskmgr.exe",
                            "prayer" => "ms-clock:",
                            _ => "",
                        };
                        if !target.is_empty() {
                            env.actions.push(Action::Open(target.into()));
                        }
                    }
                }
            }
            WM_RBUTTONUP => env.actions.push(Action::ShowMenu(MenuKind::Widget(self.idx))),
            _ => {}
        }
    }

    /// Window position on the free grid cell closest to where the widget is now.
    fn cell(&self, env: &Env) -> (i32, i32) {
        let (s, m) = (env.scr.s, M * self.size / SIZE);
        let at = ((self.surf.x - env.scr.mon.left) as f32 / s + m, (self.surf.y - env.scr.mon.top) as f32 / s + m);
        let others: Vec<WidgetCfg> = env.cfg.widgets.iter().enumerate().filter(|w| w.0 != self.idx).map(|w| w.1.clone()).collect();
        let (x, y) = snap_widget(&others, env.cfg.widget_size, at, self.size, area(env));
        (env.scr.mon.left + ((x - m) * s).round() as i32, env.scr.mon.top + ((y - m) * s).round() as i32)
    }

    fn show_cell(&mut self, env: &Env) {
        let at = self.cell(env);
        if self.ghost.as_ref().is_some_and(|g| (g.x, g.y) == at) {
            return;
        }
        let size = self.size;
        let g = self.ghost.get_or_insert_with(|| {
            let mut g = Surface::create("MacWin Grid", 1.0, 1.0, 1.0, false, false);
            g.resize(SIZE + 2.0 * M, SIZE + 2.0 * M, env.scr.s * size / SIZE);
            g.cv.clear();
            g.cv.rrect(M, M, SIZE, SIZE, R, WHITE.alpha(0.16));
            g.cv.rrect_stroke(M + 1.0, M + 1.0, SIZE - 2.0, SIZE - 2.0, R - 1.0, 2.0, WHITE.alpha(0.55));
            g
        });
        (g.x, g.y) = at;
        g.present(1.0, 0);
        g.place_above_desktop();
    }

    /// Resize keeping the card's top-left corner where it was when the drag started.
    fn resize_at(&mut self, env: &Env, size: f32) {
        self.set_size(env, size);
        let m = M * self.size / SIZE * env.scr.s;
        self.surf.x = (self.anchor.0 - m).round() as i32;
        self.surf.y = (self.anchor.1 - m).round() as i32;
        self.key.clear();
    }

    /// Tell the app the new position and size.
    fn report(&mut self, env: &mut Env) {
        let s = env.scr.s;
        let m = M * self.size / SIZE;
        let x = ((self.surf.x - env.scr.mon.left) as f32 / s + m).round();
        let y = ((self.surf.y - env.scr.mon.top) as f32 / s + m).round();
        env.actions.push(Action::WidgetMoved(self.idx, x, y, self.size));
    }
}

fn bg(cv: &mut Canvas, env: &Env, o: (i32, i32)) -> (Rgba, Rgba) {
    glass::rrect(cv, &env.glass.widgets, o, M, M, SIZE, SIZE, R, env.dark);
    let t = theme(env.dark);
    (t.text, t.sub)
}

// ---------------------------------------------------------------- clock

fn clock(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let dark = env.dark;
    let (face, ink, sub) = if dark {
        (Rgba(28, 28, 30, 246), WHITE, WHITE.alpha(0.5))
    } else {
        (Rgba(255, 255, 255, 248), Rgba(20, 20, 22, 255), BLACK.alpha(0.45))
    };
    bg(cv, env, o);
    let (cx, cy) = (M + SIZE / 2.0, M + SIZE / 2.0);
    let r = SIZE / 2.0 - 10.0;
    cv.circle(cx, cy, r, face);
    for i in 0..60 {
        let a = i as f32 / 60.0 * TAU;
        let (s, c) = a.sin_cos();
        let (r1, w, col) = if i % 5 == 0 { (r - 9.0, 0.0, ink) } else { (r - 5.0, 0.8, sub) };
        if i % 5 != 0 {
            cv.line(cx + s * r1, cy - c * r1, cx + s * (r - 3.0), cy - c * (r - 3.0), w, col);
        }
    }
    for h in 1..=12 {
        let a = h as f32 / 12.0 * TAU;
        let rr = r - 14.0;
        cv.text(cx + a.sin() * rr, cy - a.cos() * rr + 5.0, &h.to_string(), 13.0, W::Semibold, ink, Align::Center);
    }
    let t = &env.clock;
    let sec = t.sec as f32;
    let min = t.m as f32 + sec / 60.0;
    let hour = (t.h % 12) as f32 + min / 60.0;
    let hand = |cv: &mut Canvas, a: f32, len: f32, tail: f32, w: f32, c: Rgba| {
        let (s, co) = a.sin_cos();
        cv.line(cx - s * tail, cy + co * tail, cx + s * len, cy - co * len, w, c);
    };
    hand(cv, hour / 12.0 * TAU, r * 0.5, 0.0, 4.5, ink);
    hand(cv, min / 60.0 * TAU, r * 0.78, 0.0, 3.2, ink);
    cv.circle(cx, cy, 4.0, ink);
    hand(cv, sec / 60.0 * TAU, r * 0.86, 12.0, 1.4, Rgba(255, 149, 0, 255));
    cv.circle(cx, cy, 2.4, Rgba(255, 149, 0, 255));
    cv.circle(cx, cy, 1.0, face);
}

// ---------------------------------------------------------------- calendar

pub fn days_in_month(y: u16, m: u16) -> u16 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

fn calendar(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let (fg, sub) = bg(cv, env, o);
    let red = Rgba(255, 59, 48, 255);
    let c = &env.clock;
    const MONTHS: [&str; 12] =
        ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
    cv.text(M + 14.0, M + 24.0, MONTHS[(c.month as usize).clamp(1, 12) - 1], 11.5, W::Bold, red, Align::Left);
    let first_wday = ((c.wday as i32 - (c.day as i32 - 1) % 7) + 7) % 7;
    let n = days_in_month(c.year, c.month) as i32;
    let (gx, gy, cw, ch) = (M + 12.0, M + 44.0, (SIZE - 24.0) / 7.0, 17.0);
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        cv.text(gx + cw * (i as f32 + 0.5), gy, d, 9.5, W::Semibold, sub, Align::Center);
    }
    for day in 1..=n {
        let cell = first_wday + day - 1;
        let (col, row) = (cell % 7, cell / 7);
        let x = gx + cw * (col as f32 + 0.5);
        let y = gy + 18.0 + row as f32 * ch;
        let today = day == c.day as i32;
        if today {
            cv.circle(x, y - 3.6, 8.6, red);
        }
        let weekend = col == 0 || col == 6;
        let color = if today { WHITE } else if weekend { sub } else { fg };
        cv.text(x, y, &day.to_string(), 10.5, if today { W::Bold } else { W::Semibold }, color, Align::Center);
    }
}

// ---------------------------------------------------------------- weather

pub fn condition(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly Clear",
        2 => "Partly Cloudy",
        3 => "Cloudy",
        45 | 48 => "Foggy",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow Showers",
        95..=99 => "Thunderstorms",
        _ => "—",
    }
}

fn sun(cv: &mut Canvas, cx: f32, cy: f32, r: f32) {
    let c = Rgba(255, 204, 0, 255);
    for i in 0..8 {
        let a = i as f32 / 8.0 * TAU;
        cv.line(cx + a.sin() * r * 1.35, cy - a.cos() * r * 1.35, cx + a.sin() * r * 1.75, cy - a.cos() * r * 1.75, r * 0.22, c);
    }
    cv.circle(cx, cy, r, c);
}

const MOON: Rgba = Rgba(255, 226, 140, 255);

fn cloud(cv: &mut Canvas, cx: f32, cy: f32, w: f32, c: Rgba) {
    let h = w * 0.36;
    cv.rrect(cx - w / 2.0, cy - h / 2.0, w, h, h / 2.0, c);
    cv.circle(cx - w * 0.12, cy - h * 0.45, w * 0.24, c);
    cv.circle(cx + w * 0.16, cy - h * 0.35, w * 0.18, c);
}

pub fn weather_icon(cv: &mut Canvas, cx: f32, cy: f32, size: f32, code: i32, day: bool) {
    let white = WHITE;
    let grey = Rgba(210, 214, 224, 255);
    match code {
        0 | 1 => {
            if day {
                sun(cv, cx, cy, size * 0.28)
            } else {
                cv.sym(cx, cy, Sym::Moon, size * 0.8, MOON)
            }
        }
        2 => {
            if day {
                sun(cv, cx - size * 0.14, cy - size * 0.12, size * 0.2);
            } else {
                cv.sym(cx - size * 0.14, cy - size * 0.14, Sym::Moon, size * 0.6, MOON);
            }
            cloud(cv, cx + size * 0.06, cy + size * 0.12, size * 0.7, white);
        }
        3 | 45 | 48 => {
            cloud(cv, cx, cy, size * 0.85, grey);
            if code != 3 {
                for i in 0..2 {
                    let y = cy + size * (0.28 + i as f32 * 0.13);
                    cv.line(cx - size * 0.35, y, cx + size * 0.35, y, size * 0.06, grey);
                }
            }
        }
        _ => {
            cloud(cv, cx, cy - size * 0.1, size * 0.8, if code >= 95 { grey } else { white });
            if code >= 95 {
                let (x, y, s) = (cx, cy + size * 0.12, size);
                cv.polygon(
                    &[(x + s * 0.06, y), (x - s * 0.1, y + s * 0.2), (x, y + s * 0.2), (x - s * 0.06, y + s * 0.38), (x + s * 0.12, y + s * 0.14), (x + s * 0.02, y + s * 0.14)],
                    Rgba(255, 204, 0, 255),
                );
            } else if (71..=77).contains(&code) || code == 85 || code == 86 {
                for i in 0..3 {
                    cv.circle(cx + (i as f32 - 1.0) * size * 0.2, cy + size * 0.28, size * 0.05, white);
                }
            } else {
                for i in 0..3 {
                    let x = cx + (i as f32 - 1.0) * size * 0.2;
                    cv.line(x, cy + size * 0.2, x - size * 0.05, cy + size * 0.34, size * 0.06, Rgba(100, 180, 255, 255));
                }
            }
        }
    }
}

fn weather(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let w: Option<&Weather> = env.sys.weather.as_ref();
    let (fg, sub) = bg(cv, env, o);
    let city = env.cfg.location.city.clone();
    cv.text_fit(M + 14.0, M + 26.0, &city, 13.5, W::Semibold, fg, SIZE - 28.0);
    let f = env.cfg.weather.fahrenheit;
    let conv = |c: f32| if f { c * 9.0 / 5.0 + 32.0 } else { c };
    match w {
        Some(w) => {
            cv.text(M + 13.0, M + 70.0, &format!("{:.0}°", conv(w.temp)), 40.0, W::Regular, fg, Align::Left);
            weather_icon(cv, M + SIZE - 34.0, M + 92.0, 30.0, w.code, w.is_day);
            cv.text(M + 14.0, M + SIZE - 32.0, condition(w.code), 12.0, W::Semibold, fg, Align::Left);
            cv.text(
                M + 14.0,
                M + SIZE - 15.0,
                &format!("H:{:.0}° L:{:.0}°", conv(w.high), conv(w.low)),
                12.0,
                W::Semibold,
                sub,
                Align::Left,
            );
        }
        None => {
            cv.text(M + 14.0, M + 70.0, "--°", 40.0, W::Regular, sub, Align::Left);
            cv.text(M + 14.0, M + SIZE - 15.0, "Loading weather…", 11.5, W::Regular, sub, Align::Left);
        }
    }
}

// ---------------------------------------------------------------- batteries / system

fn ring(cv: &mut Canvas, cx: f32, cy: f32, r: f32, v: f32, w: f32, track: Rgba, c: Rgba) {
    cv.arc(cx, cy, r, 0.0, TAU - 0.0001, w, track);
    cv.arc(cx, cy, r, 0.0, TAU * v.clamp(0.0, 1.0), w, c);
}

fn batteries(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let (fg, sub) = bg(cv, env, o);
    let track = theme(env.dark).fill;
    let (cx, cy) = (M + SIZE / 2.0, M + 70.0);
    match env.battery {
        Some(b) => {
            let col = if b.charging {
                GREEN
            } else if b.percent <= 20 {
                RED
            } else {
                GREEN
            };
            ring(cv, cx, cy, 40.0, b.percent as f32 / 100.0, 8.0, track, col);
            laptop(cv, cx, cy, fg);
            if b.charging {
                cv.circle(cx + 28.0, cy - 28.0, 9.0, col);
                cv.polygon(
                    &[(cx + 29.5, cy - 34.0), (cx + 24.5, cy - 27.0), (cx + 28.0, cy - 27.0), (cx + 26.5, cy - 22.0), (cx + 31.5, cy - 29.0), (cx + 28.0, cy - 29.0)],
                    WHITE,
                );
            }
            cv.text(cx, M + SIZE - 30.0, &format!("{}%", b.percent), 20.0, W::Semibold, fg, Align::Center);
            cv.text(cx, M + SIZE - 13.0, if b.charging { "Charging" } else { "This PC" }, 11.0, W::Regular, sub, Align::Center);
        }
        None => {
            ring(cv, cx, cy, 40.0, 1.0, 8.0, track, sub);
            laptop(cv, cx, cy, fg);
            cv.text(cx, M + SIZE - 22.0, "Power Adapter", 13.0, W::Semibold, fg, Align::Center);
        }
    }
}

fn laptop(cv: &mut Canvas, cx: f32, cy: f32, c: Rgba) {
    cv.rrect_stroke(cx - 13.0, cy - 10.0, 26.0, 17.0, 2.5, 1.8, c);
    cv.rrect(cx - 17.0, cy + 9.0, 34.0, 3.0, 1.5, c);
}

fn system(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let (fg, sub) = bg(cv, env, o);
    let track = theme(env.dark).fill;
    cv.text(M + 14.0, M + 24.0, "System", 13.5, W::Semibold, fg, Align::Left);
    let l = &env.load;
    let (cpu, ram, used, total) = (l.now.cpu, l.now.ram, l.ram_used, l.ram_total);
    let items = [
        ("CPU", cpu, Rgba(10, 132, 255, 255), format!("{:.0}%", cpu * 100.0)),
        ("Memory", ram, Rgba(191, 90, 242, 255), format!("{used:.1}/{total:.0} GB")),
    ];
    for (i, (label, v, col, detail)) in items.into_iter().enumerate() {
        let cx = M + SIZE / 4.0 + i as f32 * SIZE / 2.0;
        let cy = M + 80.0;
        ring(cv, cx, cy, 27.0, v, 6.5, track, col);
        cv.text(cx, cy + 5.0, &format!("{:.0}%", v * 100.0), 13.0, W::Semibold, fg, Align::Center);
        cv.text(cx, M + 133.0, label, 11.0, W::Semibold, fg, Align::Center);
        cv.text(cx, M + 148.0, &detail, 9.5, W::Regular, sub, Align::Center);
    }
}

// ---------------------------------------------------------------- music, photos, notes

fn music(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let (fg, sub) = bg(cv, env, o);
    let (x, w) = (M + 14.0, SIZE - 28.0);
    let Some(m) = &env.sys.media else {
        cv.sym(M + SIZE / 2.0, M + 66.0, Sym::Music, 38.0, sub);
        cv.text(M + SIZE / 2.0, M + 112.0, "Not Playing", 13.5, W::Semibold, fg, Align::Center);
        return;
    };
    crate::island::art(cv, m, x, M + 14.0, 58.0, 9.0, 1.0);
    cv.sym(M + SIZE - 22.0, M + 22.0, Sym::Music, 13.0, sub);
    cv.text_fit(x, M + 91.0, &m.title, 13.0, W::Semibold, fg, w);
    cv.text_fit(x, M + 107.0, &m.artist, 11.5, W::Regular, sub, w);
    let cy = M + SIZE - 28.0;
    for (i, (s, z)) in [(Sym::Prev, 19.0), (if m.playing { Sym::Pause } else { Sym::Play }, 23.0), (Sym::Next, 19.0)].into_iter().enumerate() {
        cv.sym(M + SIZE * (i as f32 + 0.5) / 3.0, cy, s, z, fg);
    }
}

fn photo_folder(env: &Env) -> PathBuf {
    match env.cfg.photos.trim() {
        "" => util::pictures().unwrap_or_default(),
        p => PathBuf::from(config::expand_env(p)),
    }
}

fn photos(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            if depth < 4 && !e.file_name().to_string_lossy().starts_with('.') {
                photos(&p, depth + 1, out);
            }
        } else if p.extension().is_some_and(|x| ["jpg", "jpeg", "png", "webp", "heic"].iter().any(|k| x.eq_ignore_ascii_case(k))) {
            out.push(p);
        }
        if out.len() >= 5000 {
            return;
        }
    }
}

fn photo(cv: &mut Canvas, env: &Env, o: (i32, i32), pm: Option<&Pixmap>) {
    let Some(pm) = pm else {
        let (fg, sub) = bg(cv, env, o);
        cv.sym(M + SIZE / 2.0, M + 66.0, Sym::Viewfinder, 38.0, sub);
        cv.text(M + SIZE / 2.0, M + 112.0, "No Photos", 13.5, W::Semibold, fg, Align::Center);
        cv.text(M + SIZE / 2.0, M + 128.0, "Add some to Pictures", 10.5, W::Regular, sub, Align::Center);
        return;
    };
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let k = SIZE / w.min(h);
    if let Some(p) = rrect_path(M, M, SIZE, SIZE, R) {
        // Tall pictures: the upper part, where faces are.
        cv.image_path(pm, &p, M + (SIZE - w * k) / 2.0, M + (SIZE - h * k) * if h > w { 0.3 } else { 0.5 }, w * k, h * k, 1.0);
    }
    glass::edge(cv, M, M, SIZE, SIZE, R, env.dark);
}

fn notes_path() -> PathBuf {
    config::dir().join("notes.txt")
}

/// Text broken into lines of at most `w`.
fn wrap(cv: &Canvas, t: &str, size: f32, w: f32, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for l in t.lines() {
        let mut cur = String::new();
        for word in l.split_whitespace() {
            let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && cv.measure(&next, size, W::Regular) > w {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = next;
            }
            if out.len() >= max {
                return out;
            }
        }
        out.push(cur);
    }
    out.truncate(max);
    out
}

fn notes(cv: &mut Canvas, env: &Env, o: (i32, i32), text: &str) {
    let (fg, sub) = bg(cv, env, o);
    cv.text(M + 14.0, M + 24.0, "Notes", 13.5, W::Semibold, Rgba(255, 179, 0, 255), Align::Left);
    let empty = text.trim().is_empty();
    let t = if empty { "Click to write a note." } else { text.trim() };
    for (i, l) in wrap(cv, t, 12.0, SIZE - 28.0, 7).iter().enumerate() {
        cv.text_fit(M + 14.0, M + 46.0 + i as f32 * 16.5, l, 12.0, W::Regular, if empty { sub } else { fg }, SIZE - 28.0);
    }
}

// ---------------------------------------------------------------- prayer times

fn prayers(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let (fg, sub) = bg(cv, env, o);
    let l = &env.cfg.location;
    let (t, _, next) = prayer::today(env);
    cv.text(M + 14.0, M + 25.0, "Prayer Times", 12.5, W::Semibold, fg, Align::Left);
    cv.text_fit(M + 14.0, M + 39.0, &l.city, 10.5, W::Regular, sub, SIZE - 28.0);
    for (i, (name, time)) in prayer::NAMES.iter().zip(&t).enumerate() {
        let y = M + 47.0 + i as f32 * 21.6;
        let on = i == next;
        if on {
            cv.rrect(M + 8.0, y, SIZE - 16.0, 21.0, 6.5, accent());
        }
        let txt = match time {
            Some(m) => prayer::clock_text(*m, env.cfg.menubar.use_24h),
            None => "—".into(),
        };
        let col = if on { WHITE } else { fg };
        let w = if on { W::Semibold } else { W::Regular };
        cv.text(M + 15.0, y + 14.8, name, 12.0, w, col, Align::Left);
        cv.text(M + SIZE - 15.0, y + 14.8, &txt, 12.0, w, col, Align::Right);
    }
}
