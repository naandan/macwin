//! The notch: attached to the top edge like a MacBook, or a floating Dynamic Island pill.
//! It morphs with springs and greets with a handwritten "hello" when MacWin starts.
//! Collapsed: live info that takes turns (now playing, timer, weather + battery, next prayer).
//! Activities: volume, track changes, charging, Wi-Fi, Bluetooth, Caps Lock, prayer times.
//! Hover or click: expands into swipeable pages. Swipe by dragging, scrolling the
//! wheel/touchpad, or clicking the icons at the bottom. Files dropped on it stay on the shelf.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, VK_CAPITAL, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::hello;
use crate::pager::Pager;
use crate::meter::{speed, PAST};
use crate::prayer;
use crate::symbols::Sym;
use crate::sys::{Cmd, Media};
use crate::widgets::{condition, weather_icon};
use crate::win::Surface;
use crate::{Action, Env};

const WW: f32 = 480.0;
const WH: f32 = 240.0;
/// Pen stroke, then a pause before the notch closes again.
const HELLO_DELAY: f32 = 0.7;
const HELLO_DRAW: f32 = 2.4;
const HELLO_HOLD: f32 = 1.4;
/// Seconds each piece of live info stays in the collapsed notch.
const TURN: f32 = 8.0;
/// Translucent, so it stays readable on black and on glass alike.
const GREY: Rgba = Rgba(255, 255, 255, 162);
const SHELF_MAX: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Home,
    Music,
    Weather,
    Prayer,
    Timer,
    Shelf,
    Calendar,
    System,
}

pub const PAGES: [(Page, Sym); 8] = [
    (Page::Home, Sym::Home),
    (Page::Music, Sym::Music),
    (Page::Weather, Sym::Sun),
    (Page::Prayer, Sym::Crescent),
    (Page::Timer, Sym::Timer),
    (Page::Shelf, Sym::Tray),
    (Page::Calendar, Sym::Calendar),
    (Page::System, Sym::Cpu),
];

/// A short announcement.
#[derive(Clone, PartialEq, Debug)]
struct Toast {
    sym: Sym,
    color: Rgba,
    title: String,
    sub: String,
}

/// Countdown: running until `end`, or paused with `left` seconds.
#[derive(Clone, Copy)]
struct Timer {
    total: f32,
    left: f32,
    end: Option<Instant>,
}

impl Timer {
    fn left(&self) -> f32 {
        self.end.map_or(self.left, |e| e.saturating_duration_since(Instant::now()).as_secs_f32())
    }
}

fn mmss(secs: f32) -> String {
    let s = secs.ceil().max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

struct ShelfItem {
    path: String,
    name: String,
    icon: Option<Icon>,
}

/// What alerts compare against.
#[derive(Clone, Copy, PartialEq, Default)]
struct Seen {
    battery: Option<(bool, u8)>,
    wifi: Option<bool>,
    bluetooth: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Collapsed,
    Volume,
    Track,
    Toast,
    Hello,
    Expanded,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Prev,
    Play,
    Next,
    Seek,
    Dot(usize),
    Go(Page),
    Start(u32),
    TimerToggle,
    TimerAdd,
    TimerStop,
    File(usize),
    FileRemove(usize),
    ShelfClear,
    Place,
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
    pager: Pager,
    /// Where the button went down, and whether it became a swipe.
    drag: Option<(f32, bool)>,
    attached: bool,
    hello: Option<Instant>,
    toast: Option<Toast>,
    seen: Option<Seen>,
    caps: bool,
    caps_down: bool,
    /// Prayer index and whether it was the early warning.
    announced: Option<(usize, bool, u8)>,
    timer: Option<Timer>,
    shelf: Vec<ShelfItem>,
    clock: Instant,
    hover: Option<Hit>,
    /// Where the user is dragging the progress bar to (0..1).
    seeking: Option<f32>,
    /// Fixed turn of the collapsed info (snapshots).
    turn: Option<usize>,
}

impl Island {
    pub fn new(env: &Env) -> Island {
        let mut i = Island {
            surf: Surface::new("MacWin Island", WW, WH, env.scr.s, true),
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
            pager: Pager::new(PAGES.len()),
            drag: None,
            attached: true,
            hello: None,
            toast: None,
            seen: None,
            caps: unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0,
            caps_down: false,
            announced: None,
            timer: None,
            shelf: Vec::new(),
            clock: Instant::now(),
            hover: None,
            seeking: None,
            turn: None,
        };
        i.load_shelf();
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

    /// Can a change be shown here, or is the notch away or busy?
    pub fn free(&self, env: &Env) -> bool {
        !env.fullscreen && !self.expanded && self.hello.is_none()
    }

    pub fn volume_hud(&mut self, v: f32, muted: bool) {
        self.volume = (v, muted);
        self.activity_until = Some((Mode::Volume, Instant::now() + Duration::from_millis(1600)));
    }

    fn say(&mut self, sym: Sym, color: Rgba, title: &str, sub: &str, secs: f32) {
        self.toast = Some(Toast { sym, color, title: title.into(), sub: sub.into() });
        self.activity_until = Some((Mode::Toast, Instant::now() + Duration::from_secs_f32(secs)));
    }

    /// Announce what changed since the last tick.
    fn alerts(&mut self, env: &Env) {
        let now = Seen { battery: env.battery.map(|b| (b.charging, b.percent)), wifi: env.sys.wifi, bluetooth: env.sys.bluetooth };
        let down = unsafe { GetAsyncKeyState(VK_CAPITAL.0 as i32) } as u16 & 0x8000 != 0;
        let caps = down && !self.caps_down;
        self.caps_down = down;
        self.caps ^= caps;
        let old = self.seen.replace(now);
        if env.cfg.notch.alerts && !self.expanded {
            if let Some(old) = old.filter(|o| *o != now) {
                if let (Some(a), Some(b)) = (old.battery, now.battery) {
                    let pct = format!("{}%", b.1);
                    if b.0 != a.0 {
                        let (t, c) = if b.0 { ("Charging", GREEN) } else { ("On Battery", GREY) };
                        self.say(Sym::Bolt, c, t, &pct, 2.6);
                    } else if !b.0 && [20, 10, 5].iter().any(|l| a.1 > *l && b.1 <= *l) {
                        self.say(Sym::Bolt, RED, "Low Battery", &pct, 5.0);
                    }
                }
                let blue = Rgba(10, 132, 255, 255);
                if let (Some(a), Some(b)) = (old.wifi, now.wifi) {
                    if a != b {
                        self.say(Sym::Wifi, if b { blue } else { GREY }, "Wi-Fi", if b { "On" } else { "Off" }, 2.2);
                    }
                }
                if let (Some(a), Some(b)) = (old.bluetooth, now.bluetooth) {
                    if a != b {
                        self.say(Sym::Bluetooth, if b { blue } else { GREY }, "Bluetooth", if b { "On" } else { "Off" }, 2.2);
                    }
                }
            }
            if caps {
                self.say(Sym::CapsLock, if self.caps { GREEN } else { GREY }, "Caps Lock", if self.caps { "On" } else { "Off" }, 1.4);
            }
        }
        if env.cfg.notch.prayer_alerts {
            let (t, min, next) = prayer::today(env);
            let due = (0..5).find(|&i| t[i] == Some(min)).map(|i| (i, false));
            let soon = t[next].filter(|x| prayer::until(*x, min) == 10).map(|_| (next, true));
            if let Some((i, early)) = due.or(soon) {
                let id = (i, early, env.clock.day as u8);
                if self.announced != Some(id) {
                    self.announced = Some(id);
                    let name = prayer::NAMES[i];
                    let green = Rgba(48, 209, 128, 255);
                    if early {
                        self.say(Sym::Crescent, green, name, "in 10 minutes", 6.0);
                    } else {
                        self.say(Sym::Crescent, green, &format!("Time for {name}"), &env.cfg.location.city, 12.0);
                        chime();
                    }
                }
            }
        }
        if self.timer.is_some_and(|t| t.end.is_some() && t.left() <= 0.0) {
            let t = self.timer.take().unwrap();
            self.say(Sym::Timer, Rgba(255, 159, 10, 255), "Time’s Up", &format!("{} min timer", (t.total / 60.0).round()), 10.0);
            chime();
        }
    }

    fn load_shelf(&mut self) {
        let t = std::fs::read_to_string(shelf_path()).unwrap_or_default();
        self.add_files(t.lines().filter(|l| std::path::Path::new(l).exists()).map(String::from).collect());
    }

    fn add_files(&mut self, v: Vec<String>) {
        for path in v {
            if self.shelf.iter().any(|s| s.path == path) {
                continue;
            }
            let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
            let icon = crate::util::load_icon(&path, 128, true).map(Icon::new);
            self.shelf.push(ShelfItem { path, name, icon });
        }
        let extra = self.shelf.len().saturating_sub(SHELF_MAX);
        self.shelf.drain(..extra);
        self.last_key.clear();
    }

    fn save_shelf(&self) {
        let t: Vec<&str> = self.shelf.iter().map(|s| s.path.as_str()).collect();
        let _ = std::fs::write(shelf_path(), t.join("\n"));
    }

    pub fn drop_files(&mut self, v: Vec<String>) {
        self.add_files(v);
        self.save_shelf();
        self.expanded = true;
        self.go(Page::Shelf);
    }

    fn go(&mut self, p: Page) {
        self.pager.go(PAGES.iter().position(|x| x.0 == p).unwrap_or(0));
        self.last_key.clear();
    }

    /// What the collapsed notch can show besides music and timers.
    fn turns(env: &Env) -> Vec<Turn> {
        let n = &env.cfg.notch;
        let mut v = Vec::new();
        if n.show_weather && env.sys.weather.is_some() {
            v.push(Turn::Weather);
        }
        if n.show_battery && env.battery.is_some() {
            v.push(Turn::Battery);
        }
        if n.show_system {
            v.push(Turn::System);
        }
        if n.show_prayer {
            v.push(Turn::Prayer);
        }
        if v.is_empty() {
            v.push(Turn::Weather);
        }
        v
    }

    fn pill(&self) -> Rect {
        Rect::new((WW - self.w.x) / 2.0, self.top, self.w.x, self.h.x)
    }

    fn target(&self, env: &Env) -> (f32, f32) {
        match self.mode {
            Mode::Collapsed => {
                // Swells a little under the mouse before it opens.
                let k = if self.hover_since.is_some() { 1.0 } else { 0.0 };
                (env.cfg.notch.width.clamp(140.0, 340.0) + 12.0 * k, self.ch + 2.0 * k)
            }
            Mode::Hello => (158.0, 54.0),
            Mode::Volume => (320.0, 40.0),
            Mode::Track => (360.0, 58.0),
            Mode::Toast => (300.0, 46.0),
            Mode::Expanded => (440.0, 206.0),
        }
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
                // Open on what matters now: a dragged file, music, a running timer.
                let dragging = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
                self.go(if dragging {
                    Page::Shelf
                } else if media.as_ref().is_some_and(|m| m.playing) {
                    Page::Music
                } else if self.timer.is_some() {
                    Page::Timer
                } else {
                    Page::Home
                });
                self.pager.jump(self.pager.page);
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

        self.alerts(env);
        self.hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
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
        moving |= self.pager.step(dt);
        moving |= approach(&mut self.show_t, if env.fullscreen { 0.0 } else { 1.0 }, dt, 12.0);
        let playing = media.as_ref().is_some_and(|m| m.playing);
        if playing {
            self.phase += dt;
        }
        let on_music = PAGES[self.pager.page].0 == Page::Music;
        let animate_eq = playing && (self.mode != Mode::Expanded || on_music);
        // Hand-over between two pieces of live info.
        let clock = self.clock.elapsed().as_secs_f32();
        let turning = self.mode == Mode::Collapsed && !playing && self.timer.is_none() && Self::turns(env).len() > 1 && clock % TURN < 0.5;
        moving |= turning;

        let key = format!(
            "{}{}{}{}{}{:?}{}{}{}{:?}{:?}{:?}{:.0}{:.0}{:?}{}{:?}{}{:?}{}{}{}",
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
            self.pager.page,
            env.load.now.cpu * 100.0,
            env.load.now.ram * 100.0,
            self.hover,
            self.timer.map(|t| mmss(t.left())).unwrap_or_default(),
            self.toast,
            (clock / TURN) as u32,
            self.seeking,
            self.shelf.len(),
            speed(env.load.now.down),
            speed(env.load.now.up),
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
    /// mode: 0 collapsed, 1 volume, 2 track, 3..=10 expanded pages, 11 hello, 12 alert,
    /// 13 collapsed with the next prayer, 14 with a timer, 15 battery, 16 system monitor.
    pub fn snapshot(&mut self, env: &Env, mode: u8) -> &tiny_skia::Pixmap {
        self.mode = match mode {
            0 => Mode::Collapsed,
            1 => Mode::Volume,
            2 => Mode::Track,
            11 => Mode::Hello,
            12 => Mode::Toast,
            13..=16 => Mode::Collapsed,
            _ => Mode::Expanded,
        };
        let want = match mode {
            13 => Turn::Prayer,
            15 => Turn::Battery,
            16 => Turn::System,
            _ => Turn::Weather,
        };
        self.turn = Self::turns(env).iter().position(|t| *t == want).or(Some(0));
        self.timer = matches!(mode, 7 | 14).then(|| Timer { total: 1500.0, left: 1122.0, end: None });
        self.toast = Some(Toast { sym: Sym::Crescent, color: Rgba(48, 209, 128, 255), title: "Dhuhr".into(), sub: "in 10 minutes".into() });
        self.hello = None;
        if mode == 11 {
            self.hello = Instant::now().checked_sub(Duration::from_secs_f32(HELLO_DELAY + HELLO_DRAW));
        } else if (3..=10).contains(&mode) {
            self.pager.jump((mode - 3) as usize);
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
        if env.cfg.notch.material == "glass" {
            // White text needs some shade, however clear the glass is set.
            let op = env.glass.notch.opacity.max(0.45);
            if let Some(b) = &env.glass.notch.bd {
                cv.backdrop_fill(&b.pm, b.rect, origin, &path, 1.04);
            }
            cv.fill(&path, Rgba(16, 16, 20, 255).alpha(if env.glass.notch.bd.is_some() { op } else { 0.6 + 0.4 * op }));
            cv.stroke(&path, 1.0, WHITE.alpha(0.2));
        } else {
            cv.fill(&path, BLACK);
        }
        if !attached {
            cv.rrect_stroke(p.x + 0.5, p.y + 0.5, p.w - 1.0, p.h - 1.0, r, 1.0, WHITE.alpha(0.08));
        }
        if a <= 0.01 {
            return;
        }
        let grey = GREY.alpha(a);
        let white = WHITE.alpha(a);
        match mode {
            Mode::Collapsed => {
                let playing = media.filter(|m| m.playing);
                // Slide to the next piece of info.
                let turns = Self::turns(env);
                let c = self.clock.elapsed().as_secs_f32();
                let n = self.turn.unwrap_or((c / TURN) as usize);
                let busy = playing.is_some() || self.timer.is_some();
                let t = if self.turn.is_some() || turns.len() < 2 || busy { 1.0 } else { (c % TURN / 0.45).min(1.0) };
                let e = t * t * (3.0 - 2.0 * t);
                let area = Rect::new(p.x, p.y, p.w, p.h);
                let pc = &mut self.pages_cv;
                pc.clear();
                if busy {
                    live(pc, env, playing, self.timer.as_ref(), area, phase);
                } else {
                    let now = turns[n % turns.len()];
                    let was = turns[(n + turns.len() - 1) % turns.len()];
                    turn(pc, env, now, Rect { y: p.y + (1.0 - e) * p.h, ..area });
                    if e < 1.0 {
                        turn(pc, env, was, Rect { y: p.y - e * p.h, ..area });
                    }
                }
                cv.layer(&pc.pm, &path, a);
            }
            Mode::Toast => {
                if let Some(t) = &self.toast {
                    let cy = p.y + p.h / 2.0;
                    cv.circle(p.x + 28.0, cy, 14.0, t.color.alpha(0.2 * a));
                    cv.sym(p.x + 28.0, cy, t.sym, 17.0, t.color.alpha(a));
                    let sw = cv.measure(&t.sub, 13.0, W::Semibold).min(130.0);
                    cv.text_fit(p.x + 52.0, cy + 4.8, &t.title, 13.5, W::Semibold, white, p.w - 86.0 - sw);
                    let sub = cv.elide(&t.sub, 13.0, W::Semibold, 130.0);
                    cv.text(p.x + p.w - 20.0, cy + 4.8, &sub, 13.0, W::Semibold, t.color.alpha(a), Align::Right);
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
                // Segments overlap at their caps, so the word fades as one layer.
                self.pages_cv.clear();
                hello::draw(&mut self.pages_cv, p.x + p.w / 2.0, p.y + p.h / 2.0, 42.0, e);
                cv.layer(&self.pages_cv.pm, &path, a * end.clamp(0.0, 1.0));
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
                        eq_bars(cv, p.x + p.w - 28.0, cy, 18.0, phase, m.tint.unwrap_or(GREEN).alpha(a));
                    }
                }
            }
            Mode::Expanded => {
                // Pages are drawn on a separate layer and clipped to the pill.
                let pos = self.pager.pos;
                let settled = self.pager.settled();
                let pc = &mut self.pages_cv;
                pc.clear();
                let content_h = p.h - 26.0;
                let hover = self.hover;
                for (i, (page, _)) in PAGES.iter().enumerate() {
                    let off = (i as f32 - pos) * p.w;
                    if off.abs() >= p.w {
                        continue;
                    }
                    let pr = Rect::new(p.x + off, p.y, p.w, content_h);
                    let mut hits = Vec::new();
                    match page {
                        Page::Home => page_home(pc, env, media, self.timer.as_ref(), pr, hover, &mut hits),
                        Page::Music => page_music(pc, media, pr, phase, pressed, self.seeking, &mut hits),
                        Page::Weather => page_weather(pc, env, pr, &mut hits),
                        Page::Prayer => page_prayer(pc, env, pr, &mut hits),
                        Page::Timer => page_timer(pc, self.timer.as_ref(), pr, hover, &mut hits),
                        Page::Shelf => page_shelf(pc, &self.shelf, pr, hover, &mut hits),
                        Page::Calendar => page_calendar(pc, env, pr),
                        Page::System => page_system(pc, env, pr),
                    }
                    if settled && i == self.pager.page {
                        self.hits.extend(hits);
                    }
                }
                cv.layer(&pc.pm, &path, a);
                // Page icons.
                let dy = p.y + p.h - 15.0;
                let step = 30.0;
                let dx0 = p.x + p.w / 2.0 - (PAGES.len() as f32 - 1.0) * step / 2.0;
                for (i, (_, sym)) in PAGES.iter().enumerate() {
                    let x = dx0 + i as f32 * step;
                    let on = i == self.pager.page;
                    if on {
                        cv.rrect(x - 13.0, dy - 9.5, 26.0, 19.0, 9.5, WHITE.alpha(0.17 * a));
                    }
                    let v = if on { 1.0 } else if hover == Some(Hit::Dot(i)) { 0.85 } else { 0.42 };
                    cv.sym(x, dy, *sym, 13.0, WHITE.alpha(v * a));
                    self.hits.push((Rect::new(x - step / 2.0, dy - 12.0, step, 26.0), Hit::Dot(i)));
                }
            }
        }
    }

    pub fn wheel(&mut self, delta: i32) {
        if self.mode != Mode::Expanded {
            return;
        }
        self.pager.wheel(delta);
    }

    fn seek_at(&self, lx: f32) -> Option<f32> {
        self.hits.iter().find(|h| h.1 == Hit::Seek).map(|(r, _)| ((lx - r.x) / r.w).clamp(0.0, 1.0)).or(self.seeking)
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
                    if hit == Some(Hit::Seek) {
                        self.seeking = self.seek_at(lx);
                    } else {
                        self.drag = Some((lx, false));
                    }
                    unsafe {
                        SetCapture(self.surf.hwnd);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if self.seeking.is_some() {
                    self.seeking = self.seek_at(lx);
                } else if let (Some((start, _)), Some(Hit::File(i))) = (self.drag, self.pressed) {
                    // Pull a file out instead of turning the page.
                    if (lx - start).abs() > 6.0 || hit != self.pressed {
                        self.drag = None;
                        self.pressed = None;
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        if let Some(f) = self.shelf.get(i) {
                            env.actions.push(Action::DragOut(f.path.clone()));
                        }
                    }
                } else if let Some((start, swiping)) = self.drag {
                    let w = self.w.x.max(1.0);
                    if swiping {
                        self.pager.drag_to(lx / w);
                    } else if (lx - start).abs() > 6.0 {
                        self.pressed = None;
                        self.drag = Some((start, true));
                        self.pager.grab(lx / w);
                    }
                }
            }
            WM_LBUTTONUP => {
                let drag = self.drag.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                if let (Some(v), Some(m)) = (self.seeking.take(), &mut env.sys.media) {
                    env.actions.push(Action::Sys(Cmd::Seek(v * m.len)));
                    self.pressed = None;
                    return;
                }
                if let Some((_, true)) = drag {
                    self.pager.release();
                } else if hit.is_some() && hit == self.pressed {
                    match hit.unwrap() {
                        Hit::Prev => env.actions.push(Action::Sys(Cmd::Prev)),
                        Hit::Play => env.actions.push(Action::Sys(Cmd::PlayPause)),
                        Hit::Next => env.actions.push(Action::Sys(Cmd::Next)),
                        Hit::Dot(i) => self.go(PAGES[i].0),
                        Hit::Go(p) => self.go(p),
                        Hit::Start(m) => {
                            let secs = m as f32 * 60.0;
                            self.timer = Some(Timer { total: secs, left: secs, end: Some(Instant::now() + Duration::from_secs_f32(secs)) });
                        }
                        Hit::TimerToggle => {
                            if let Some(t) = &mut self.timer {
                                t.left = t.left();
                                t.end = if t.end.is_some() { None } else { Some(Instant::now() + Duration::from_secs_f32(t.left)) };
                            }
                        }
                        Hit::TimerAdd => {
                            if let Some(t) = &mut self.timer {
                                t.total += 60.0;
                                t.left += 60.0;
                                t.end = t.end.map(|e| e + Duration::from_secs(60));
                            }
                        }
                        Hit::TimerStop => self.timer = None,
                        Hit::File(i) => {
                            if let Some(f) = self.shelf.get(i) {
                                env.actions.push(Action::Open(f.path.clone()));
                            }
                        }
                        Hit::FileRemove(i) => {
                            if i < self.shelf.len() {
                                self.shelf.remove(i);
                                self.save_shelf();
                            }
                        }
                        Hit::ShelfClear => {
                            self.shelf.clear();
                            self.save_shelf();
                        }
                        Hit::Place => env.actions.push(Action::PickLocation),
                        Hit::Seek => {}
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

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Weather,
    Battery,
    System,
    Prayer,
}

fn shelf_path() -> std::path::PathBuf {
    crate::config::dir().join("shelf.txt")
}

fn chime() {
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
    }
}

fn degrees(env: &Env, c: f32) -> String {
    format!("{:.0}°", if env.cfg.weather.fahrenheit { c * 9.0 / 5.0 + 32.0 } else { c })
}

/// Collapsed: music and/or a countdown.
fn live(cv: &mut Canvas, env: &Env, media: Option<&Media>, timer: Option<&Timer>, p: Rect, phase: f32) {
    let cy = p.y + p.h / 2.0;
    let orange = Rgba(255, 159, 10, 255);
    let right = p.x + p.w - 14.0;
    if let Some(m) = media {
        match &m.art {
            Some(img) => cv.image(img, p.x + 10.0, cy - 9.0, 18.0, 18.0, 5.0, 1.0),
            None => cv.sym(p.x + 20.0, cy, Sym::Music, 13.0, GREY),
        }
        if env.mb_h <= 0.0 && timer.is_none() {
            cv.text(p.x + 36.0, cy + 4.5, &env.clock.hm(), 13.0, W::Semibold, WHITE, Align::Left);
        }
    }
    match (timer, media) {
        (Some(t), m) => {
            let left = t.left();
            let c = if t.end.is_some() { orange } else { GREY };
            cv.text(right, cy + 4.6, &mmss(left), 13.0, W::Semibold, c, Align::Right);
            if m.is_none() {
                let x = p.x + 21.0;
                cv.arc(x, cy, 7.0, 0.0, TAU - 0.0001, 2.4, orange.alpha(0.28));
                cv.arc(x, cy, 7.0, 0.0, TAU * (left / t.total.max(1.0)).clamp(0.0, 1.0), 2.4, c);
            }
        }
        (None, Some(m)) => eq_bars(cv, p.x + p.w - 22.0, cy, p.h * 0.5, phase, m.tint.unwrap_or(GREEN)),
        _ => {}
    }
}

/// Collapsed: one piece of everyday info.
fn turn(cv: &mut Canvas, env: &Env, t: Turn, p: Rect) {
    let cy = p.y + p.h / 2.0;
    match t {
        Turn::Weather => {
            if let Some(w) = env.sys.weather.as_ref().filter(|_| env.cfg.notch.show_weather) {
                weather_icon(cv, p.x + 22.0, cy, 17.0, w.code, w.is_day);
                cv.text(p.x + 36.0, cy + 4.5, &degrees(env, w.temp), 12.5, W::Semibold, WHITE, Align::Left);
                let city = cv.elide(&env.cfg.location.city, 12.5, W::Semibold, p.w - 86.0);
                cv.text(p.x + p.w - 15.0, cy + 4.5, &city, 12.5, W::Semibold, WHITE.alpha(0.72), Align::Right);
            } else if env.mb_h <= 0.0 {
                cv.text(p.x + 16.0, cy + 4.6, &env.clock.hm(), 13.5, W::Semibold, WHITE, Align::Left);
            }
        }
        Turn::Battery => {
            let Some(b) = env.battery else { return };
            let bh = (p.h * 0.42).min(12.0);
            battery_icon(cv, p.x + 13.0, cy - bh / 2.0, bh * 2.2, bh, b.percent, b.charging, 1.0);
            cv.text(p.x + 48.0, cy + 4.5, if b.charging { "Charging" } else { "Battery" }, 12.5, W::Semibold, WHITE, Align::Left);
            cv.text(p.x + p.w - 15.0, cy + 4.5, &format!("{}%", b.percent), 12.5, W::Semibold, WHITE.alpha(0.72), Align::Right);
        }
        Turn::System => {
            let l = &env.load.now;
            // Memory needs room next to the speed.
            let rings = [(l.cpu, CPU), (l.ram, RAM)];
            for (i, (v, c)) in rings.into_iter().take(if p.w >= 196.0 { 2 } else { 1 }).enumerate() {
                let x = p.x + 22.0 + i as f32 * 52.0;
                cv.arc(x, cy, 6.4, 0.0, TAU - 0.0001, 2.6, c.alpha(0.28));
                cv.arc(x, cy, 6.4, 0.0, TAU * v.clamp(0.02, 0.9999), 2.6, c);
                cv.text(x + 11.5, cy + 4.2, &format!("{:.0}%", v * 100.0), 11.5, W::Semibold, WHITE, Align::Left);
            }
            let txt = speed(l.down);
            let x = p.x + p.w - 15.0;
            cv.text(x, cy + 4.2, &txt, 11.5, W::Semibold, WHITE, Align::Right);
            arrow(cv, x - cv.measure(&txt, 11.5, W::Semibold) - 8.0, cy, true, NET);
        }
        Turn::Prayer => {
            let (t, now, next) = prayer::today(env);
            let green = Rgba(48, 209, 128, 255);
            cv.sym(p.x + 21.0, cy, Sym::Crescent, 15.0, green);
            cv.text(p.x + 34.0, cy + 4.5, prayer::NAMES[next], 12.5, W::Semibold, WHITE, Align::Left);
            if let Some(m) = t[next] {
                let left = prayer::until(m, now);
                // Exact time while it's far away, a countdown in the last hour.
                let txt = if left <= 60 { format!("in {left} min") } else { prayer::clock_text(m, env.cfg.menubar.use_24h) };
                cv.text(p.x + p.w - 15.0, cy + 4.5, &txt, 12.5, W::Semibold, green, Align::Right);
            }
        }
    }
}

// ---------------------------------------------------------------- pages

type Hits = Vec<(Rect, Hit)>;

fn tile(cv: &mut Canvas, r: Rect, on: bool) {
    cv.rrect(r.x, r.y, r.w, r.h, 13.0, WHITE.alpha(if on { 0.15 } else { 0.09 }));
}

/// Round button with a symbol or text.
fn pill_button(cv: &mut Canvas, r: Rect, label: &str, fg: Rgba, bg: Rgba, on: bool) {
    cv.rrect(r.x, r.y, r.w, r.h, r.h / 2.0, if on { bg.mix(WHITE, 0.14) } else { bg });
    cv.text(r.x + r.w / 2.0, r.y + r.h / 2.0 + 4.6, label, 13.0, W::Semibold, fg, Align::Center);
}

fn page_home(cv: &mut Canvas, env: &Env, media: Option<&Media>, timer: Option<&Timer>, r: Rect, hover: Option<Hit>, hits: &mut Hits) {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let c = &env.clock;
    let hello = match c.h {
        4..=10 => "Good morning",
        11..=14 => "Good day",
        15..=17 => "Good afternoon",
        _ => "Good evening",
    };
    let x = r.x + 26.0;
    cv.text(x, r.y + 38.0, hello, 13.0, W::Semibold, GREY, Align::Left);
    cv.text(x - 2.0, r.y + 84.0, &c.hm(), 46.0, W::Semibold, WHITE, Align::Left);
    let date = format!("{}, {} {}", DAYS[(c.wday as usize).min(6)], c.day, MONTHS[(c.month as usize).clamp(1, 12) - 1]);
    cv.text(x, r.y + 107.0, &date, 13.5, W::Semibold, Rgba(255, 69, 58, 255), Align::Left);
    // Battery or processor, as a thin bar.
    let (label, v, col) = match env.battery {
        Some(b) => (
            format!("{}% {}", b.percent, if b.charging { "charging" } else { "battery" }),
            b.percent as f32 / 100.0,
            if b.percent <= 20 && !b.charging { RED } else { GREEN },
        ),
        None => (format!("CPU {:.0}%   Memory {:.0}%", env.load.now.cpu * 100.0, env.load.now.ram * 100.0), env.load.now.cpu, Rgba(10, 132, 255, 255)),
    };
    let (by, bw) = (r.y + 142.0, 150.0);
    cv.text(x, by, &label, 11.5, W::Semibold, GREY, Align::Left);
    cv.rrect(x, by + 8.0, bw, 5.0, 2.5, WHITE.alpha(0.16));
    cv.rrect(x, by + 8.0, (bw * v.clamp(0.0, 1.0)).max(5.0), 5.0, 2.5, col);

    let (tw, gap) = (214.0, 8.0);
    let tx = r.x + r.w - tw - 18.0;
    let th = (r.h - 22.0 - 2.0 * gap) / 3.0;
    let mut cell = |cv: &mut Canvas, i: usize, p: Page| {
        let t = Rect::new(tx, r.y + 18.0 + i as f32 * (th + gap), tw, th);
        tile(cv, t, hover == Some(Hit::Go(p)));
        hits.push((t, Hit::Go(p)));
        (t, t.y + th / 2.0)
    };
    let sub = GREY;
    // Weather
    let (t, cy) = cell(cv, 0, Page::Weather);
    match &env.sys.weather {
        Some(w) => {
            weather_icon(cv, t.x + 24.0, cy, 27.0, w.code, w.is_day);
            cv.text_fit(t.x + 46.0, cy - 2.0, condition(w.code), 12.5, W::Semibold, WHITE, tw - 104.0);
            cv.text_fit(t.x + 46.0, cy + 13.0, &env.cfg.location.city, 11.0, W::Regular, sub, tw - 104.0);
            cv.text(t.x + tw - 14.0, cy + 7.5, &degrees(env, w.temp), 21.0, W::Semibold, WHITE, Align::Right);
        }
        None => {
            cv.sym(t.x + 24.0, cy, Sym::Location, 16.0, sub);
            cv.text_fit(t.x + 46.0, cy + 4.5, &env.cfg.location.city, 12.5, W::Semibold, WHITE, tw - 60.0);
        }
    }
    // Next prayer, with the time since the last one filling up
    let (t, cy) = cell(cv, 1, Page::Prayer);
    let (times, now, next) = prayer::today(env);
    let green = Rgba(48, 209, 128, 255);
    let prev = times[(next + 4) % 5];
    if let Some(m) = times[next] {
        let left = prayer::until(m, now);
        let span = prev.map_or(720, |p| prayer::until(m, p)).max(1);
        let f = 1.0 - (left as f32 / span as f32).clamp(0.0, 1.0);
        cv.arc(t.x + 24.0, cy, 13.0, 0.0, TAU - 0.0001, 2.6, green.alpha(0.22));
        cv.arc(t.x + 24.0, cy, 13.0, 0.0, (TAU * f).max(0.05), 2.6, green);
        cv.sym(t.x + 24.0, cy, Sym::Crescent, 13.0, green);
        cv.text(t.x + 46.0, cy - 2.0, prayer::NAMES[next], 12.5, W::Semibold, WHITE, Align::Left);
        cv.text(t.x + 46.0, cy + 13.0, &format!("in {}", prayer::left_text(left)), 11.0, W::Regular, sub, Align::Left);
        cv.text(t.x + tw - 14.0, cy + 5.5, &prayer::clock_text(m, env.cfg.menubar.use_24h), 15.5, W::Semibold, WHITE, Align::Right);
    }
    // Timer, else music
    if let Some(tm) = timer {
        let orange = Rgba(255, 159, 10, 255);
        let (t, cy) = cell(cv, 2, Page::Timer);
        cv.sym(t.x + 24.0, cy, Sym::Timer, 20.0, orange);
        cv.text(t.x + 46.0, cy + 4.5, if tm.end.is_some() { "Timer" } else { "Paused" }, 12.5, W::Semibold, WHITE, Align::Left);
        cv.text(t.x + tw - 14.0, cy + 6.0, &mmss(tm.left()), 16.0, W::Semibold, orange, Align::Right);
    } else {
        let (t, cy) = cell(cv, 2, Page::Music);
        match media {
            Some(m) => {
                art(cv, m, t.x + 9.0, cy - 15.0, 30.0, 7.0, 1.0);
                cv.text_fit(t.x + 46.0, cy - 2.0, &m.title, 12.5, W::Semibold, WHITE, tw - 90.0);
                cv.text_fit(t.x + 46.0, cy + 13.0, &m.artist, 11.0, W::Regular, sub, tw - 90.0);
                cv.sym(t.x + tw - 22.0, cy, if m.playing { Sym::Pause } else { Sym::Play }, 15.0, WHITE);
                hits.insert(0, (Rect::new(t.x + tw - 42.0, t.y, 42.0, th), Hit::Play));
            }
            None => {
                cv.sym(t.x + 24.0, cy, Sym::Music, 17.0, sub);
                cv.text(t.x + 46.0, cy + 4.5, "Not Playing", 12.5, W::Semibold, sub, Align::Left);
            }
        }
    }
}

fn page_music(cv: &mut Canvas, media: Option<&Media>, r: Rect, phase: f32, pressed: Option<Hit>, seeking: Option<f32>, hits: &mut Hits) {
    let grey = GREY;
    let Some(m) = media else {
        cv.rrect_vgrad(r.x + 30.0, r.y + 50.0, 76.0, 76.0, 18.0, Rgba(60, 60, 66, 255), Rgba(36, 36, 40, 255));
        cv.sym(r.x + 68.0, r.y + 88.0, Sym::Music, 38.0, grey);
        cv.text(r.x + 124.0, r.y + 80.0, "Not Playing", 17.0, W::Semibold, WHITE, Align::Left);
        cv.text_fit(r.x + 124.0, r.y + 101.0, "Play music or a video in any app", 12.5, W::Regular, grey, r.w - 146.0);
        cv.text_fit(r.x + 124.0, r.y + 118.0, "and control it from here.", 12.5, W::Regular, grey, r.w - 146.0);
        return;
    };
    let tint = m.tint.unwrap_or(GREEN);
    let (ax, ay) = (r.x + 24.0, r.y + 22.0);
    art(cv, m, ax, ay, 66.0, 14.0, 1.0);
    let tx = ax + 82.0;
    let maxw = r.x + r.w - tx - 60.0;
    cv.text_fit(tx, ay + 21.0, &m.title, 16.5, W::Semibold, WHITE, maxw);
    cv.text_fit(tx, ay + 41.0, &m.artist, 13.5, W::Regular, grey, maxw);
    cv.text_fit(tx, ay + 59.0, &m.source, 11.5, W::Regular, grey.alpha(0.7), maxw);
    if m.playing {
        eq_bars(cv, r.x + r.w - 38.0, ay + 18.0, 20.0, phase, tint);
    }
    if m.len > 1.0 {
        let y = ay + 88.0;
        let (bx, bw) = (ax + 44.0, r.w - 48.0 - 88.0);
        let f = seeking.unwrap_or(m.position() / m.len);
        cv.rrect(bx, y - 2.5, bw, 5.0, 2.5, WHITE.alpha(0.2));
        cv.rrect(bx, y - 2.5, (bw * f).max(5.0), 5.0, 2.5, tint);
        if seeking.is_some() {
            cv.circle(bx + bw * f, y, 6.0, WHITE);
        }
        let t = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
        cv.text(ax, y + 4.0, &t(m.len * f), 11.0, W::Semibold, grey, Align::Left);
        cv.text(r.x + r.w - 24.0, y + 4.0, &format!("-{}", t(m.len * (1.0 - f))), 11.0, W::Semibold, grey, Align::Right);
        hits.push((Rect::new(bx, y - 9.0, bw, 18.0), Hit::Seek));
    }
    let cy = r.y + r.h - 32.0;
    let cx = r.x + r.w / 2.0;
    for (h, x, g, size) in [
        (Hit::Prev, cx - 68.0, Sym::Prev, 25.0),
        (Hit::Play, cx, if m.playing { Sym::Pause } else { Sym::Play }, 29.0),
        (Hit::Next, cx + 68.0, Sym::Next, 25.0),
    ] {
        if pressed == Some(h) {
            cv.circle(x, cy, 21.0, WHITE.alpha(0.16));
        }
        cv.sym(x, cy, g, size, WHITE);
        hits.push((Rect::new(x - 26.0, cy - 21.0, 52.0, 42.0), h));
    }
}

/// Place name with a pin; a click changes it.
fn place(cv: &mut Canvas, env: &Env, x: f32, y: f32, w: f32, hits: &mut Hits) {
    let l = &env.cfg.location;
    cv.sym(x + 5.0, y - 4.6, Sym::Location, 13.0, GREY);
    cv.text_fit(x + 16.0, y, &l.city, 13.5, W::Semibold, GREY, w - 16.0);
    hits.push((Rect::new(x - 4.0, y - 17.0, cv.measure(&l.city, 13.5, W::Semibold).min(w) + 26.0, 24.0), Hit::Place));
}

fn page_weather(cv: &mut Canvas, env: &Env, r: Rect, hits: &mut Hits) {
    let grey = GREY;
    let x = r.x + 26.0;
    place(cv, env, x, r.y + 37.0, 210.0, hits);
    let Some(w) = &env.sys.weather else {
        cv.text(x - 2.0, r.y + 90.0, "--°", 48.0, W::Regular, WHITE.alpha(0.6), Align::Left);
        cv.text(x, r.y + 116.0, "Weather unavailable", 14.0, W::Regular, grey, Align::Left);
        return;
    };
    let t = degrees(env, w.temp);
    cv.text(x - 2.0, r.y + 88.0, &t, 48.0, W::Regular, WHITE, Align::Left);
    let dx = x + cv.measure(&t, 48.0, W::Regular) + 10.0;
    cv.text(dx, r.y + 67.0, condition(w.code), 14.0, W::Semibold, WHITE, Align::Left);
    cv.text(dx, r.y + 85.0, &format!("H:{}  L:{}", degrees(env, w.high), degrees(env, w.low)), 12.5, W::Regular, grey, Align::Left);
    weather_icon(cv, r.x + r.w - 62.0, r.y + 58.0, 62.0, w.code, w.is_day);
    let rain = w.hours.iter().map(|h| h.rain).max().unwrap_or(0);
    let info = format!("Feels like {}   ·   Humidity {}%   ·   Rain {}%", degrees(env, w.feels), w.humidity, rain);
    if w.hours.is_empty() {
        return;
    }
    cv.text(x, r.y + 108.0, &info, 11.5, W::Regular, grey, Align::Left);
    let n = w.hours.len().min(8);
    let step = (r.w - 40.0) / n as f32;
    tile(cv, Rect::new(r.x + 18.0, r.y + 117.0, r.w - 36.0, 58.0), false);
    for (i, h) in w.hours.iter().take(n).enumerate() {
        let cx = r.x + 20.0 + step * (i as f32 + 0.5);
        let l = if i == 0 { "Now".to_string() } else { format!("{:02}", h.h) };
        cv.text(cx, r.y + 131.0, &l, 10.5, W::Semibold, if i == 0 { WHITE } else { grey }, Align::Center);
        weather_icon(cv, cx, r.y + 146.0, 18.0, h.code, h.is_day);
        cv.text(cx + 1.5, r.y + 169.0, &degrees(env, h.temp), 11.5, W::Semibold, WHITE, Align::Center);
    }
}

fn page_prayer(cv: &mut Canvas, env: &Env, r: Rect, hits: &mut Hits) {
    let green = Rgba(48, 209, 128, 255);
    let (t, now, next) = prayer::today(env);
    let x = r.x + 26.0;
    place(cv, env, x, r.y + 37.0, 200.0, hits);
    cv.text_fit(x, r.y + 54.0, &env.cfg.location.region, 11.0, W::Regular, GREY.alpha(0.8), 230.0);
    if let Some(m) = t[next] {
        let left = prayer::until(m, now);
        cv.text(x - 1.0, r.y + 92.0, &format!("{} in {}", prayer::NAMES[next], prayer::left_text(left)), 23.0, W::Semibold, WHITE, Align::Left);
    }
    cv.sym(r.x + r.w - 50.0, r.y + 52.0, Sym::Crescent, 44.0, green.alpha(0.9));
    let gap = 7.0;
    let w = (r.w - 36.0 - 4.0 * gap) / 5.0;
    for (i, (name, time)) in prayer::NAMES.iter().zip(&t).enumerate() {
        let c = Rect::new(r.x + 18.0 + i as f32 * (w + gap), r.y + 112.0, w, 58.0);
        let on = i == next;
        let past = time.is_some_and(|m| m <= now) && !on;
        if on {
            cv.rrect_vgrad(c.x, c.y, c.w, c.h, 13.0, Rgba(42, 190, 118, 255), Rgba(24, 142, 92, 255));
        } else {
            tile(cv, c, false);
        }
        let k = if past { 0.5 } else { 1.0 };
        cv.text(c.x + w / 2.0, c.y + 23.0, name, 12.0, W::Semibold, if on { WHITE.alpha(0.9) } else { GREY.alpha(k) }, Align::Center);
        let txt = time.map_or("—".into(), |m| prayer::clock_text(m, env.cfg.menubar.use_24h));
        let sz = if txt.len() > 5 { 12.5 } else { 16.0 };
        cv.text(c.x + w / 2.0, c.y + 44.0, &txt, sz, W::Semibold, WHITE.alpha(k), Align::Center);
    }
}

fn page_timer(cv: &mut Canvas, timer: Option<&Timer>, r: Rect, hover: Option<Hit>, hits: &mut Hits) {
    let orange = Rgba(255, 159, 10, 255);
    let Some(t) = timer else {
        cv.text(r.x + r.w / 2.0, r.y + 48.0, "Timer", 17.0, W::Semibold, WHITE, Align::Center);
        cv.text(r.x + r.w / 2.0, r.y + 68.0, "Focus, a break, or tea. It keeps counting in the notch.", 12.0, W::Regular, GREY, Align::Center);
        let list = [1u32, 5, 10, 15, 25, 45];
        let step = (r.w - 48.0) / list.len() as f32;
        for (i, m) in list.into_iter().enumerate() {
            let (cx, cy) = (r.x + 24.0 + step * (i as f32 + 0.5), r.y + 120.0);
            let on = hover == Some(Hit::Start(m));
            cv.circle(cx, cy, 27.0, orange.alpha(if on { 0.34 } else { 0.18 }));
            cv.text(cx, cy + 4.0, &m.to_string(), 19.0, W::Semibold, orange, Align::Center);
            cv.text(cx, cy + 16.0, "min", 9.5, W::Semibold, orange.alpha(0.8), Align::Center);
            hits.push((Rect::new(cx - 27.0, cy - 27.0, 54.0, 54.0), Hit::Start(m)));
        }
        return;
    };
    let left = t.left();
    let (cx, cy) = (r.x + 104.0, r.y + r.h / 2.0 + 6.0);
    cv.arc(cx, cy, 60.0, 0.0, TAU - 0.0001, 8.0, orange.alpha(0.2));
    cv.arc(cx, cy, 60.0, 0.0, (TAU * (left / t.total.max(1.0)).clamp(0.0, 1.0)).max(0.02), 8.0, if t.end.is_some() { orange } else { GREY });
    cv.text(cx, cy + 9.0, &mmss(left), if left >= 3600.0 { 21.0 } else { 27.0 }, W::Semibold, WHITE, Align::Center);
    cv.text(cx, cy + 27.0, &format!("of {} min", (t.total / 60.0).round()), 10.5, W::Semibold, GREY, Align::Center);
    let bx = r.x + 204.0;
    let bw = r.w - 204.0 - 26.0;
    let half = (bw - 8.0) / 2.0;
    let go = Rect::new(bx, cy - 40.0, bw, 36.0);
    let (l, fg, bg) = if t.end.is_some() { ("Pause", orange, orange.alpha(0.22)) } else { ("Resume", GREEN, GREEN.alpha(0.22)) };
    pill_button(cv, go, l, fg, bg, hover == Some(Hit::TimerToggle));
    let add = Rect::new(bx, cy + 5.0, half, 36.0);
    pill_button(cv, add, "+1 min", WHITE, WHITE.alpha(0.13), hover == Some(Hit::TimerAdd));
    let stop = Rect::new(bx + half + 8.0, cy + 5.0, half, 36.0);
    pill_button(cv, stop, "Cancel", RED, RED.alpha(0.2), hover == Some(Hit::TimerStop));
    hits.extend([(go, Hit::TimerToggle), (add, Hit::TimerAdd), (stop, Hit::TimerStop)]);
}

fn page_shelf(cv: &mut Canvas, shelf: &[ShelfItem], r: Rect, hover: Option<Hit>, hits: &mut Hits) {
    if shelf.is_empty() {
        let b = Rect::new(r.x + 24.0, r.y + 24.0, r.w - 48.0, r.h - 34.0);
        cv.rrect(b.x, b.y, b.w, b.h, 16.0, WHITE.alpha(0.06));
        cv.rrect_stroke(b.x + 0.5, b.y + 0.5, b.w - 1.0, b.h - 1.0, 16.0, 1.2, WHITE.alpha(0.2));
        let cx = b.x + b.w / 2.0;
        cv.sym(cx, b.y + 44.0, Sym::Tray, 34.0, GREY);
        cv.text(cx, b.y + 86.0, "Drop files here", 15.0, W::Semibold, WHITE, Align::Center);
        cv.text(cx, b.y + 106.0, "Keep them at hand, then drag them into another app.", 12.0, W::Regular, GREY, Align::Center);
        return;
    }
    cv.text(r.x + 26.0, r.y + 33.0, "Shelf", 14.0, W::Semibold, WHITE, Align::Left);
    let clear = Rect::new(r.x + r.w - 78.0, r.y + 18.0, 56.0, 22.0);
    pill_button(cv, clear, "Clear", WHITE, WHITE.alpha(0.13), hover == Some(Hit::ShelfClear));
    hits.push((clear, Hit::ShelfClear));
    const COLS: usize = 6;
    let step = (r.w - 32.0) / COLS as f32;
    for (i, f) in shelf.iter().enumerate() {
        let c = Rect::new(r.x + 16.0 + (i % COLS) as f32 * step, r.y + 44.0 + (i / COLS) as f32 * 66.0, step, 64.0);
        let on = matches!(hover, Some(Hit::File(h) | Hit::FileRemove(h)) if h == i);
        if on {
            cv.rrect(c.x + 2.0, c.y, c.w - 4.0, c.h, 10.0, WHITE.alpha(0.13));
        }
        let cx = c.x + c.w / 2.0;
        match &f.icon {
            Some(ic) => cv.icon(ic, cx - 18.0, c.y + 6.0, 36.0, 1.0),
            None => cv.rrect(cx - 14.0, c.y + 6.0, 28.0, 36.0, 5.0, WHITE.alpha(0.8)),
        }
        let name = cv.elide(&f.name, 10.0, W::Regular, step - 10.0);
        cv.text(cx, c.y + 56.0, &name, 10.0, W::Regular, WHITE, Align::Center);
        if on {
            let (x, y) = (c.x + c.w - 11.0, c.y + 9.0);
            cv.circle(x, y, 7.5, Rgba(90, 90, 96, 255));
            cv.line(x - 2.4, y - 2.4, x + 2.4, y + 2.4, 1.4, WHITE);
            cv.line(x + 2.4, y - 2.4, x - 2.4, y + 2.4, 1.4, WHITE);
            hits.push((Rect::new(x - 9.0, y - 9.0, 18.0, 18.0), Hit::FileRemove(i)));
        }
        hits.push((c, Hit::File(i)));
    }
}

fn page_calendar(cv: &mut Canvas, env: &Env, r: Rect) {
    let red = Rgba(255, 69, 58, 255);
    let grey = GREY;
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

const CPU: Rgba = Rgba(10, 132, 255, 255);
const RAM: Rgba = Rgba(191, 90, 242, 255);
const NET: Rgba = Rgba(48, 209, 88, 255);
const UP: Rgba = Rgba(100, 210, 255, 255);

fn arrow(cv: &mut Canvas, x: f32, y: f32, down: bool, c: Rgba) {
    let k = if down { 1.0 } else { -1.0 };
    cv.polygon(&[(x - 3.6, y - 2.6 * k), (x + 3.6, y - 2.6 * k), (x, y + 3.4 * k)], c);
}

/// Line graph of the last minute, newest on the right. `v` yields oldest first, scaled to 0..1.
fn graph(cv: &mut Canvas, r: Rect, v: impl ExactSizeIterator<Item = f32>, c: Rgba) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let step = r.w / (PAST - 1) as f32;
    let base = r.y + r.h;
    let pts: Vec<(f32, f32)> = v.enumerate().map(|(i, v)| (r.x + r.w - (n - 1 - i) as f32 * step, base - v.clamp(0.0, 1.0) * r.h)).collect();
    let mut fill = pts.clone();
    fill.extend([(r.x + r.w, base), (pts[0].0, base)]);
    cv.polygon(&fill, c.alpha(0.2));
    for w in pts.windows(2) {
        cv.line(w[0].0, w[0].1, w[1].0, w[1].1, 1.5, c);
    }
    let end = pts[n - 1];
    cv.circle(end.0, end.1, 2.3, c);
}

fn page_system(cv: &mut Canvas, env: &Env, r: Rect) {
    let l = &env.load;
    let (gap, h) = (7.0, 75.0);
    let w = (r.w - 36.0 - gap) / 2.0;
    let card = |i: usize| Rect::new(r.x + 18.0 + (i % 2) as f32 * (w + gap), r.y + 14.0 + (i / 2) as f32 * (h + gap), w, h);
    let plot = |c: Rect| Rect::new(c.x + 96.0, c.y + 15.0, w - 110.0, h - 28.0);

    let cards = [
        ("CPU", l.now.cpu, CPU, format!("Peak {:.0}%", l.past.iter().map(|s| s.cpu).fold(0.0, f32::max) * 100.0)),
        ("Memory", l.now.ram, RAM, format!("{:.1} of {:.0} GB", l.ram_used, l.ram_total)),
    ];
    for (i, (label, v, col, sub)) in cards.into_iter().enumerate() {
        let c = card(i);
        tile(cv, c, false);
        graph(cv, plot(c), l.past.iter().map(|s| if i == 0 { s.cpu } else { s.ram }), col);
        cv.text(c.x + 13.0, c.y + 20.0, label, 11.5, W::Semibold, col, Align::Left);
        cv.text(c.x + 12.0, c.y + 45.0, &format!("{:.0}%", v * 100.0), 22.0, W::Semibold, WHITE, Align::Left);
        cv.text(c.x + 13.0, c.y + 62.0, &sub, 10.5, W::Regular, GREY, Align::Left);
    }

    let c = card(2);
    tile(cv, c, false);
    // Both lines share a scale; small background traffic stays near the bottom.
    let top = l.past.iter().map(|s| s.down.max(s.up)).fold(128.0 * 1024.0, f32::max);
    graph(cv, plot(c), l.past.iter().map(|s| s.up / top), UP);
    graph(cv, plot(c), l.past.iter().map(|s| s.down / top), NET);
    cv.text(c.x + 13.0, c.y + 20.0, "Network", 11.5, W::Semibold, NET, Align::Left);
    for (y, v, down, col) in [(42.0, l.now.down, true, NET), (61.0, l.now.up, false, UP)] {
        arrow(cv, c.x + 17.0, c.y + y - 4.4, down, col);
        cv.text(c.x + 26.0, c.y + y, &speed(v), 13.0, W::Semibold, WHITE, Align::Left);
    }

    let c = card(3);
    tile(cv, c, false);
    let orange = Rgba(255, 159, 10, 255);
    let used = if l.disk_total > 0.0 { 1.0 - l.disk_free / l.disk_total } else { 0.0 };
    cv.text(c.x + 13.0, c.y + 20.0, "Storage", 11.5, W::Semibold, orange, Align::Left);
    cv.text(c.x + w - 13.0, c.y + 20.0, &format!("{:.0}% used", used * 100.0), 10.5, W::Regular, GREY, Align::Right);
    cv.text(c.x + 12.0, c.y + 45.0, &format!("{:.0} GB", l.disk_free), 22.0, W::Semibold, WHITE, Align::Left);
    let tw = cv.measure(&format!("{:.0} GB", l.disk_free), 22.0, W::Semibold);
    cv.text(c.x + 18.0 + tw, c.y + 45.0, "free", 12.0, W::Regular, GREY, Align::Left);
    let (bx, bw) = (c.x + 13.0, w - 26.0);
    cv.rrect(bx, c.y + 56.0, bw, 6.0, 3.0, WHITE.alpha(0.14));
    cv.rrect(bx, c.y + 56.0, (bw * used).max(6.0), 6.0, 3.0, if used > 0.92 { RED } else { orange });
}

pub fn art(cv: &mut Canvas, m: &Media, x: f32, y: f32, sz: f32, r: f32, a: f32) {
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
