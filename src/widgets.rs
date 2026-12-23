//! macOS-style desktop widgets (Sonoma): clock, calendar, weather, batteries, system monitor.
//! Each widget is its own window sitting just above the desktop; drag to move, right-click for options.

use std::f32::consts::{PI, TAU};

use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::WidgetCfg;
use crate::gfx::*;
use crate::glass;
use crate::sys::Weather;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

pub const SIZE: f32 = 164.0;
const M: f32 = 10.0;
const R: f32 = 24.0;

pub struct Widget {
    pub surf: Surface,
    pub idx: usize,
    kind: String,
    key: String,
    drag: Option<(i32, i32)>,
    down_at: (i32, i32),
    moved: bool,
}

impl Widget {
    pub fn new(env: &Env, idx: usize, cfg: &WidgetCfg) -> Widget {
        let s = env.scr.s;
        let mut surf = Surface::create("MacWin Widget", SIZE + 2.0 * M, SIZE + 2.0 * M, s, false, false);
        surf.x = env.scr.mon.left + ((cfg.x - M) * s).round() as i32;
        surf.y = env.scr.mon.top + ((cfg.y - M) * s).round() as i32;
        Widget { surf, idx, kind: cfg.kind.clone(), key: String::new(), drag: None, down_at: (0, 0), moved: false }
    }

    pub fn tick(&mut self, env: &mut Env) {
        if self.drag.is_some() {
            return;
        }
        let c = &env.clock;
        let key = format!(
            "{}|{}|{}|{}",
            env.bd_gen,
            env.dark,
            env.scr.s,
            match self.kind.as_str() {
                "clock" => format!("{}:{}:{}", c.h, c.m, c.sec),
                "calendar" => format!("{}-{}-{}", c.year, c.month, c.day),
                "weather" => format!("{:?}{}", env.sys.weather, env.cfg.weather.city),
                "battery" => format!("{:?}", env.battery),
                "system" => format!("{:.0}{:.0}", env.stats.0 * 100.0, env.stats.1 * 100.0),
                _ => String::new(),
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
            _ => {
                cv.rrect(M, M, SIZE, SIZE, R, Rgba(60, 60, 64, 230));
                cv.text(M + SIZE / 2.0, M + SIZE / 2.0, &self.kind, 13.0, W::Regular, WHITE, Align::Center);
            }
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32) {
        let c = env.cursor;
        match msg {
            WM_LBUTTONDOWN => {
                self.drag = Some((c.0 - self.surf.x, c.1 - self.surf.y));
                self.down_at = c;
                self.moved = false;
                unsafe {
                    SetCapture(self.surf.hwnd);
                }
            }
            WM_MOUSEMOVE => {
                if let Some((ox, oy)) = self.drag {
                    if (c.0 - self.down_at.0).abs() + (c.1 - self.down_at.1).abs() > 4 {
                        self.moved = true;
                    }
                    if self.moved {
                        self.surf.x = c.0 - ox;
                        self.surf.y = c.1 - oy;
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
                    if self.moved {
                        // Snap to an 8px grid.
                        let lx = ((self.surf.x - env.scr.mon.left) as f32 / s + M) / 8.0;
                        let ly = ((self.surf.y - env.scr.mon.top) as f32 / s + M) / 8.0;
                        let (lx, ly) = (lx.round() * 8.0, ly.round() * 8.0);
                        self.surf.x = env.scr.mon.left + ((lx - M) * s).round() as i32;
                        self.surf.y = env.scr.mon.top + ((ly - M) * s).round() as i32;
                        self.surf.present(1.0, 0);
                        env.actions.push(Action::WidgetMoved(self.idx, lx, ly));
                    } else {
                        let target = match self.kind.as_str() {
                            "clock" => "ms-clock:",
                            "calendar" => "outlookcal:",
                            "weather" => "msnweather://forecast",
                            "battery" => "ms-settings:batterysaver",
                            "system" => "taskmgr.exe",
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
}

fn bg(cv: &mut Canvas, env: &Env, o: (i32, i32)) -> (Rgba, Rgba) {
    let dark = env.dark;
    glass::rrect(cv, env.backdrop.as_deref(), o, M, M, SIZE, SIZE, R, dark, glass::Tint::Regular);
    if dark {
        (WHITE, WHITE.alpha(0.6))
    } else {
        (Rgba(22, 22, 24, 255), BLACK.alpha(0.55))
    }
}

// ---------------------------------------------------------------- clock

fn clock(cv: &mut Canvas, env: &Env, o: (i32, i32)) {
    let dark = env.dark;
    let (face, ink, sub) = if dark {
        (Rgba(28, 28, 30, 246), WHITE, WHITE.alpha(0.5))
    } else {
        (Rgba(255, 255, 255, 248), Rgba(20, 20, 22, 255), BLACK.alpha(0.45))
    };
    glass::rrect(cv, env.backdrop.as_deref(), o, M, M, SIZE, SIZE, R, dark, glass::Tint::Regular);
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

fn moon(cv: &mut Canvas, cx: f32, cy: f32, r: f32, bg: Rgba) {
    cv.circle(cx, cy, r, Rgba(236, 236, 245, 255));
    cv.circle(cx + r * 0.55, cy - r * 0.35, r * 0.85, bg);
}

fn cloud(cv: &mut Canvas, cx: f32, cy: f32, w: f32, c: Rgba) {
    let h = w * 0.36;
    cv.rrect(cx - w / 2.0, cy - h / 2.0, w, h, h / 2.0, c);
    cv.circle(cx - w * 0.12, cy - h * 0.45, w * 0.24, c);
    cv.circle(cx + w * 0.16, cy - h * 0.35, w * 0.18, c);
}

pub fn weather_icon(cv: &mut Canvas, cx: f32, cy: f32, size: f32, code: i32, day: bool, bgc: Rgba) {
    let white = WHITE;
    let grey = Rgba(210, 214, 224, 255);
    match code {
        0 | 1 => {
            if day {
                sun(cv, cx, cy, size * 0.28)
            } else {
                moon(cv, cx, cy, size * 0.34, bgc)
            }
        }
        2 => {
            if day {
                sun(cv, cx - size * 0.14, cy - size * 0.12, size * 0.2);
            } else {
                moon(cv, cx - size * 0.14, cy - size * 0.12, size * 0.24, bgc);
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
    let day = w.map_or(true, |w| w.is_day);
    let (top, bot) = if day {
        (Rgba(76, 152, 232, 250), Rgba(40, 104, 196, 250))
    } else {
        (Rgba(36, 46, 86, 250), Rgba(14, 18, 40, 250))
    };
    let _ = o;
    cv.rrect_vgrad(M, M, SIZE, SIZE, R, top, bot);
    cv.rrect_vgrad(M, M, SIZE, SIZE * 0.55, R, WHITE.alpha(0.18), WHITE.alpha(0.0));
    cv.rrect_stroke_vgrad(M + 0.6, M + 0.6, SIZE - 1.2, SIZE - 1.2, R - 0.6, 1.2, WHITE.alpha(0.6), WHITE.alpha(0.12));
    let city = env.cfg.weather.city.clone();
    cv.text_fit(M + 14.0, M + 26.0, &city, 13.5, W::Semibold, WHITE, SIZE - 28.0);
    let f = env.cfg.weather.fahrenheit;
    let conv = |c: f32| if f { c * 9.0 / 5.0 + 32.0 } else { c };
    match w {
        Some(w) => {
            cv.text(M + 13.0, M + 70.0, &format!("{:.0}°", conv(w.temp)), 40.0, W::Regular, WHITE, Align::Left);
            weather_icon(cv, M + SIZE - 34.0, M + 92.0, 30.0, w.code, w.is_day, top.mix(bot, 0.6));
            cv.text(M + 14.0, M + SIZE - 32.0, condition(w.code), 12.0, W::Semibold, WHITE, Align::Left);
            cv.text(
                M + 14.0,
                M + SIZE - 15.0,
                &format!("H:{:.0}° L:{:.0}°", conv(w.high), conv(w.low)),
                12.0,
                W::Semibold,
                WHITE.alpha(0.85),
                Align::Left,
            );
        }
        None => {
            cv.text(M + 14.0, M + 70.0, "--°", 40.0, W::Regular, WHITE.alpha(0.8), Align::Left);
            cv.text(M + 14.0, M + SIZE - 15.0, "Loading weather…", 11.5, W::Regular, WHITE.alpha(0.8), Align::Left);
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
    let track = if env.dark { WHITE.alpha(0.14) } else { BLACK.alpha(0.08) };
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
    let track = if env.dark { WHITE.alpha(0.14) } else { BLACK.alpha(0.08) };
    cv.text(M + 14.0, M + 24.0, "System", 13.5, W::Semibold, fg, Align::Left);
    let (cpu, ram, used, total) = env.stats;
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
    let _ = PI;
}
