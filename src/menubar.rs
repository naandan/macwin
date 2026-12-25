//! macOS-style menu bar: ⌘ system menu, active app name, working app menus
//! (File/Edit/View/Window/Help send standard shortcuts), status icons and clock.

use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::win::Surface;
use crate::meter::speed;
use crate::panel::Kind;
use crate::{Action, Env, MenuKind};

pub const APP_MENUS: [&str; 5] = ["File", "Edit", "View", "Window", "Help"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Logo,
    App,
    Menu(usize),
    Battery,
    Wifi,
    Volume,
    Background,
    Search,
    Cc,
    Clock,
    Speed,
}

pub struct MenuBar {
    pub surf: Surface,
    hits: Vec<(Rect, Hit)>,
    open: Option<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    key: String,
    show_t: f32,
    w: f32,
    h: f32,
    logo: Option<Icon>,
}

impl MenuBar {
    pub fn new(env: &Env) -> MenuBar {
        let w = (env.scr.mon.right - env.scr.mon.left) as f32 / env.scr.s;
        let mut m = MenuBar {
            surf: Surface::new("MacWin Menu Bar", w, env.mb_h, env.scr.s, false),
            hits: Vec::new(),
            open: None,
            hover: None,
            pressed: None,
            key: String::new(),
            show_t: 1.0,
            w,
            h: env.mb_h,
            logo: load_logo(env),
        };
        m.relayout(env);
        m
    }

    pub fn relayout(&mut self, env: &Env) {
        self.w = (env.scr.mon.right - env.scr.mon.left) as f32 / env.scr.s;
        self.h = env.mb_h;
        self.surf.resize(self.w, self.h, env.scr.s);
        self.surf.x = env.scr.mon.left;
        self.surf.y = env.scr.mon.top;
        self.key.clear();
    }

    /// Physical height.
    pub fn height_px(env: &Env) -> i32 {
        (env.mb_h * env.scr.s).round() as i32
    }

    pub fn close_menu(&mut self) {
        self.open = None;
        self.key.clear();
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let moving = approach(&mut self.show_t, if env.fullscreen { 0.0 } else { 1.0 }, dt, 12.0);
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = if ly >= 0.0 && ly < self.h {
            self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
        } else {
            None
        };
        let c = &env.clock;
        let key = format!(
            "{}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{}",
            env.bd_gen,
            env.active_name,
            c.hm(),
            if env.cfg.menubar.show_seconds { c.sec } else { 0 },
            env.dark,
            env.battery,
            env.vol.map(|v| ((v.0 * 20.0) as i32, v.1)),
            env.sys.wifi,
            (self.open, self.hover, self.pressed),
            (env.cc_open, env.panel, env.background),
            c.day,
            self.w,
            if env.cfg.menubar.show_speed { speed(env.load.now.down) + &speed(env.load.now.up) } else { String::new() }
        );
        if !moving && key == self.key {
            return;
        }
        self.key = key;
        if self.show_t <= 0.001 {
            self.surf.set_visible(false);
            return;
        }
        self.paint(env);
        self.surf.present(self.show_t, (-(1.0 - self.show_t) * self.h * env.scr.s) as i32);
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let dark = env.dark;
        let fg = theme(dark).text;
        let hl = if dark { WHITE.alpha(0.20) } else { BLACK.alpha(0.12) };
        let (w, bar_h) = (self.w, self.h);
        let (open, hover, pressed) = (self.open, self.hover, self.pressed);
        let mut hits = Vec::new();
        let origin = (self.surf.x, self.surf.y);
        let logo = self.logo.as_ref();
        let cv = &mut self.surf.cv;
        cv.clear();
        if let Some(path) = rrect_path(0.0, 0.0, w, bar_h, 0.0) {
            glass::fill(cv, &env.glass.menubar, origin, &path, dark, 1.0);
        }
        cv.rrect(0.0, bar_h - 1.0, w, 1.0, 0.0, if dark { WHITE.alpha(0.07) } else { BLACK.alpha(0.08) });

        let cy = bar_h / 2.0;
        let base = cy + 4.7;
        let item = |cv: &mut Canvas, hits: &mut Vec<(Rect, Hit)>, x: f32, wd: f32, h: Hit| {
            let r = Rect::new(x, 2.5, wd, bar_h - 5.0);
            let panel = matches!((h, env.panel), (Hit::Volume, Some(Kind::Sound)) | (Hit::Background, Some(Kind::Tray)));
            if open == Some(h) || pressed == Some(h) || panel {
                cv.rrect(r.x, r.y, r.w, r.h, 5.0, hl);
            } else if hover == Some(h) {
                cv.rrect(r.x, r.y, r.w, r.h, 5.0, hl.alpha(0.5));
            }
            hits.push((r, h));
        };

        // Left: ⌘, app name (bold), app menus.
        let mut x = 10.0;
        item(cv, &mut hits, x, 30.0, Hit::Logo);
        match logo {
            Some(img) => cv.icon(img, x + 6.0, cy - 9.0, 18.0, 1.0),
            None => cv.sym(x + 15.0, cy, Sym::Command, 17.0, fg),
        }
        x += 34.0;
        let name = cv.elide(&env.active_name, 13.5, W::Bold, 220.0);
        let nw = cv.measure(&name, 13.5, W::Bold);
        item(cv, &mut hits, x, nw + 18.0, Hit::App);
        cv.text(x + 9.0, base, &name, 13.5, W::Bold, fg, Align::Left);
        x += nw + 20.0;
        for (i, m) in APP_MENUS.iter().enumerate() {
            let mw = cv.measure(m, 13.5, W::Regular);
            item(cv, &mut hits, x, mw + 18.0, Hit::Menu(i));
            cv.text(x + 9.0, base, m, 13.5, W::Regular, fg, Align::Left);
            x += mw + 20.0;
        }

        // Right: clock, Control Center, search, Wi-Fi, volume, battery (right to left).
        let c = &env.clock;
        let mb = &env.cfg.menubar;
        let time = {
            let (h, suffix) = if mb.use_24h {
                (format!("{:02}", c.h), "")
            } else {
                let h12 = if c.h % 12 == 0 { 12 } else { c.h % 12 };
                (format!("{h12}"), if c.h < 12 { " AM" } else { " PM" })
            };
            let secs = if mb.show_seconds { format!(":{:02}", c.sec) } else { String::new() };
            format!("{h}:{:02}{secs}{suffix}", c.m)
        };
        let clock = if mb.show_date { format!("{}  {}", short_date(c), time) } else { time };
        let mut rx = w - 10.0;
        let cw = cv.measure(&clock, 13.5, W::Regular);
        rx -= cw + 18.0;
        item(cv, &mut hits, rx, cw + 18.0, Hit::Clock);
        cv.text(rx + 9.0, base, &clock, 13.5, W::Regular, fg, Align::Left);

        rx -= 34.0;
        item(cv, &mut hits, rx, 32.0, Hit::Cc);
        if env.cc_open {
            cv.rrect(rx, 3.0, 32.0, bar_h - 6.0, 5.0, hl);
        }
        cv.sym(rx + 16.0, cy, Sym::Toggles, 18.0, fg);

        if mb.show_search {
            rx -= 32.0;
            item(cv, &mut hits, rx, 30.0, Hit::Search);
            cv.sym(rx + 15.0, cy, Sym::Search, 16.0, fg);
        }

        if env.sys.wifi.is_some() && mb.show_wifi {
            rx -= 32.0;
            item(cv, &mut hits, rx, 30.0, Hit::Wifi);
            let on = env.sys.wifi == Some(true);
            cv.sym(rx + 15.0, cy, if on { Sym::Wifi } else { Sym::WifiOff }, 18.5, if on { fg } else { fg.alpha(0.45) });
        }

        if let Some((v, muted)) = env.vol.filter(|_| mb.show_volume) {
            rx -= 32.0;
            item(cv, &mut hits, rx, 30.0, Hit::Volume);
            cv.sym(rx + 15.0, cy, Sym::speaker(v, muted), 18.0, fg);
        }

        if let Some(b) = env.battery {
            let pct = format!("{}%", b.percent);
            let tw = if mb.show_battery_percent { cv.measure(&pct, 12.5, W::Regular) + 6.0 } else { 0.0 };
            let bw = tw + 26.0 + 16.0;
            rx -= bw + 2.0;
            item(cv, &mut hits, rx, bw, Hit::Battery);
            if mb.show_battery_percent {
                cv.text(rx + 8.0, base - 0.5, &pct, 12.5, W::Regular, fg, Align::Left);
            }
            battery(cv, rx + 8.0 + tw, cy - 5.5, b.percent, b.charging, fg);
        }

        if env.background && mb.show_background {
            rx -= 28.0;
            item(cv, &mut hits, rx, 26.0, Hit::Background);
            cv.sym(rx + 13.0, cy + 0.5, Sym::ChevronDown, 13.0, fg);
        }

        if mb.show_speed {
            // Fixed width, so the bar doesn't jump around with the digits.
            rx -= 66.0;
            item(cv, &mut hits, rx, 64.0, Hit::Speed);
            for (v, down, dy) in [(env.load.now.up, false, -4.9), (env.load.now.down, true, 5.3)] {
                let (ax, ay) = (rx + 9.5, cy + dy);
                let k = if down { 1.0 } else { -1.0 };
                let c = if v < 1024.0 { fg.alpha(0.5) } else { fg };
                cv.polygon(&[(ax - 2.7, ay - 1.9 * k), (ax + 2.7, ay - 1.9 * k), (ax, ay + 2.4 * k)], c);
                cv.text(rx + 59.0, ay + 3.3, &speed(v), 9.5, W::Semibold, c, Align::Right);
            }
        }

        self.hits = hits;
    }

    /// Middle of every item, for `state`.
    pub fn state(&self, s: f32) -> String {
        self.hits.iter().map(|(r, h)| format!("menubar {h:?} x={}\n", self.surf.x + ((r.x + r.w / 2.0) * s) as i32)).collect()
    }

    fn hit_at(&self, lx: f32, ly: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hit_at(lx, ly);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                let was_open = self.open;
                if was_open.is_some() && (was_open == hit || !matches!(hit, Some(Hit::Logo | Hit::App | Hit::Menu(_)))) {
                    env.actions.push(Action::ClosePopup);
                    if was_open == hit {
                        self.pressed = None;
                        return;
                    }
                }
                let Some(h) = hit else { return };
                let r = self.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r).unwrap();
                let s = env.scr.s;
                let px = self.surf.x + (r.x * s) as i32;
                let py = self.surf.y + ((self.h + 1.0) * s) as i32;
                let menu = match h {
                    Hit::Logo => Some(MenuKind::System),
                    Hit::App => Some(MenuKind::AppName),
                    Hit::Menu(i) => Some(MenuKind::App(i)),
                    _ => None,
                };
                if let Some(m) = menu {
                    self.open = Some(h);
                    self.pressed = None;
                    self.key.clear();
                    env.actions.push(Action::PopupMenu(m, px, py));
                }
            }
            WM_LBUTTONUP => {
                if hit.is_some() && hit == self.pressed {
                    match hit.unwrap() {
                        Hit::Cc | Hit::Wifi => env.actions.push(Action::ToggleCC),
                        h @ (Hit::Volume | Hit::Background) => {
                            let r = self.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r).unwrap();
                            let cx = self.surf.x + ((r.x + r.w / 2.0) * env.scr.s) as i32;
                            env.actions.push(Action::TogglePanel(if h == Hit::Volume { Kind::Sound } else { Kind::Tray }, cx));
                        }
                        Hit::Battery => env.actions.push(Action::Open("ms-settings:batterysaver".into())),
                        Hit::Speed => env.actions.push(Action::Open("ms-settings:network-status".into())),
                        Hit::Search => env.actions.push(Action::ToggleSearch),
                        Hit::Clock => env.actions.push(Action::ToggleNotifications),
                        _ => {}
                    }
                }
                self.pressed = None;
            }
            WM_RBUTTONUP => {
                env.actions.push(Action::ShowMenu(MenuKind::System));
            }
            _ => {}
        }
    }

    /// With a menu open, moving to another title switches menus like on macOS.
    pub fn slide(&mut self, env: &mut Env) {
        let Some(h) = self.hover.filter(|h| self.open.is_some() && Some(*h) != self.open) else { return };
        if matches!(h, Hit::Logo | Hit::App | Hit::Menu(_)) {
            let (lx, ly) = self.surf.local(env.cursor);
            self.mouse(env, WM_LBUTTONDOWN, lx, ly);
        }
    }

    /// For `--snapshot`: pretend a menu is open.
    pub fn demo_open(&mut self) {
        self.open = Some(Hit::Logo);
    }
}

/// Optional logo.png in the icons folder replaces the ⌘ symbol.
fn load_logo(env: &Env) -> Option<Icon> {
    let f = format!("{}\\logo.png", crate::config::expand_env(&env.cfg.dock.icons_dir));
    std::path::Path::new(&f).exists().then(|| crate::util::load_icon(&f, 128, true).map(Icon::new)).flatten()
}

fn short_date(c: &crate::util::Clock) -> String {
    const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}", D[(c.wday as usize).min(6)], c.day, M[(c.month as usize).clamp(1, 12) - 1])
}

fn battery(cv: &mut Canvas, x: f32, y: f32, pct: u8, charging: bool, fg: Rgba) {
    let (w, h) = (23.0, 11.0);
    cv.rrect_stroke(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.2, 1.0, fg.alpha(0.5));
    cv.rrect(x + w + 0.8, y + 3.5, 1.6, 4.0, 0.8, fg.alpha(0.5));
    let fill = (w - 4.0) * (pct as f32 / 100.0).clamp(0.0, 1.0);
    let col = if charging {
        GREEN
    } else if pct <= 20 {
        RED
    } else {
        fg
    };
    if fill > 0.5 {
        cv.rrect(x + 2.0, y + 2.0, fill, h - 4.0, 1.8, col);
    }
    if charging {
        cv.polygon(
            &[(x + w / 2.0 + 1.0, y + 1.0), (x + w / 2.0 - 3.0, y + h / 2.0 + 0.6), (x + w / 2.0, y + h / 2.0 + 0.6), (x + w / 2.0 - 1.0, y + h - 1.0), (x + w / 2.0 + 3.0, y + h / 2.0 - 0.6), (x + w / 2.0, y + h / 2.0 - 0.6)],
            fg,
        );
    }
}
