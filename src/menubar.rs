//! macOS-style menu bar: ⌘ system menu, active app name, working app menus
//! (File/Edit/View/Window/Help send standard shortcuts), status icons and clock.

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

pub const MB_H: f32 = 28.0;
pub const APP_MENUS: [&str; 5] = ["File", "Edit", "View", "Window", "Help"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Logo,
    App,
    Menu(usize),
    Battery,
    Wifi,
    Volume,
    Search,
    Cc,
    Clock,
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
    blur_dark: Option<bool>,
}

impl MenuBar {
    pub fn new(env: &Env) -> MenuBar {
        let w = (env.scr.mon.right - env.scr.mon.left) as f32 / env.scr.s;
        let mut m = MenuBar {
            surf: Surface::new("MacWin Menu Bar", w, MB_H, env.scr.s, false),
            hits: Vec::new(),
            open: None,
            hover: None,
            pressed: None,
            key: String::new(),
            show_t: 1.0,
            w,
            blur_dark: None,
        };
        m.relayout(env);
        m
    }

    pub fn relayout(&mut self, env: &Env) {
        self.w = (env.scr.mon.right - env.scr.mon.left) as f32 / env.scr.s;
        self.surf.resize(self.w, MB_H, env.scr.s);
        self.surf.x = env.scr.mon.left;
        self.surf.y = env.scr.mon.top;
        self.key.clear();
    }

    /// Physical height.
    pub fn height_px(env: &Env) -> i32 {
        (MB_H * env.scr.s).round() as i32
    }

    pub fn close_menu(&mut self) {
        self.open = None;
        self.key.clear();
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let moving = approach(&mut self.show_t, if env.fullscreen { 0.0 } else { 1.0 }, dt, 12.0);
        if self.blur_dark != Some(env.dark) {
            self.blur_dark = Some(env.dark);
            self.key.clear();
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = if ly >= 0.0 && ly < MB_H {
            self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
        } else {
            None
        };
        let c = &env.clock;
        let key = format!(
            "{}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{}",
            env.bd_gen,
            env.active_name,
            c.hm(),
            if env.cfg.menubar.show_seconds { c.sec } else { 0 },
            env.dark,
            env.battery,
            env.vol.map(|v| v.1),
            env.sys.wifi,
            (self.open, self.hover, self.pressed),
            env.cc_open,
            c.day,
            self.w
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
        self.surf.present(self.show_t, (-(1.0 - self.show_t) * MB_H * env.scr.s) as i32);
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let dark = env.dark;
        let fg = if dark { WHITE.alpha(0.95) } else { Rgba(20, 20, 22, 255) };
        let hl = if dark { WHITE.alpha(0.20) } else { BLACK.alpha(0.10) };
        let w = self.w;
        let (open, hover, pressed) = (self.open, self.hover, self.pressed);
        let mut hits = Vec::new();
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        // Glass bar: refracted wallpaper, light tint, soft sheen and a hairline at the bottom.
        if let (Some(b), Some(path)) = (env.backdrop.as_deref(), rrect_path(0.0, 0.0, w, MB_H, 0.0)) {
            cv.backdrop_fill(&b.pm, b.rect, origin, &path, 1.0);
            cv.rrect(0.0, 0.0, w, MB_H, 0.0, if dark { BLACK.alpha(0.30) } else { WHITE.alpha(0.40) });
        } else {
            cv.rrect(0.0, 0.0, w, MB_H, 0.0, if dark { Rgba(28, 28, 32, 230) } else { Rgba(246, 246, 250, 235) });
        }
        cv.rrect_vgrad(0.0, 0.0, w, MB_H, 0.0, WHITE.alpha(if dark { 0.06 } else { 0.25 }), WHITE.alpha(0.0));
        cv.rrect(0.0, MB_H - 1.0, w, 1.0, 0.0, if dark { WHITE.alpha(0.10) } else { WHITE.alpha(0.6) });

        let cy = MB_H / 2.0;
        let base = cy + 4.7;
        let item = |cv: &mut Canvas, hits: &mut Vec<(Rect, Hit)>, x: f32, wd: f32, h: Hit| {
            let r = Rect::new(x, 3.0, wd, MB_H - 6.0);
            if open == Some(h) || pressed == Some(h) {
                cv.rrect(r.x, r.y, r.w, r.h, 5.0, hl);
            } else if hover == Some(h) {
                cv.rrect(r.x, r.y, r.w, r.h, 5.0, hl.alpha(0.5));
            }
            hits.push((r, h));
        };

        // Left: ⌘, app name (bold), app menus.
        let mut x = 10.0;
        item(cv, &mut hits, x, 30.0, Hit::Logo);
        cv.text(x + 15.0, base + 1.0, "⌘", 15.0, W::Semibold, fg, Align::Center);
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
            cv.rrect(rx, 3.0, 32.0, MB_H - 6.0, 5.0, hl);
        }
        cc_glyph(cv, rx + 16.0, cy, fg);

        rx -= 32.0;
        item(cv, &mut hits, rx, 30.0, Hit::Search);
        cv.glyph(rx + 15.0, cy, '\u{E721}', 13.0, fg);

        if env.sys.wifi.is_some() {
            rx -= 32.0;
            item(cv, &mut hits, rx, 30.0, Hit::Wifi);
            let on = env.sys.wifi == Some(true);
            cv.glyph(rx + 15.0, cy, if on { ico::WIFI } else { '\u{F384}' }, 14.0, if on { fg } else { fg.alpha(0.45) });
        }

        if let Some((_, muted)) = env.vol {
            rx -= 32.0;
            item(cv, &mut hits, rx, 30.0, Hit::Volume);
            cv.glyph(rx + 15.0, cy, if muted { ico::MUTE } else { ico::VOLUME }, 14.0, fg);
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

        self.hits = hits;
    }

    fn hit_at(&self, lx: f32, ly: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hit_at(lx, ly);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                let Some(h) = hit else { return };
                let r = self.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r).unwrap();
                let s = env.scr.s;
                let px = self.surf.x + (r.x * s) as i32;
                let py = self.surf.y + (MB_H * s) as i32;
                let menu = match h {
                    Hit::Logo => Some(MenuKind::System),
                    Hit::App => Some(MenuKind::AppName),
                    Hit::Menu(i) => Some(MenuKind::App(i)),
                    _ => None,
                };
                if let Some(m) = menu {
                    // Show the highlight before the (modal) menu opens.
                    self.open = Some(h);
                    self.pressed = None;
                    self.paint(env);
                    self.surf.present(1.0, 0);
                    env.actions.push(Action::PopupMenu(m, px, py));
                }
            }
            WM_LBUTTONUP => {
                if hit.is_some() && hit == self.pressed {
                    match hit.unwrap() {
                        Hit::Cc | Hit::Wifi | Hit::Volume => env.actions.push(Action::ToggleCC),
                        Hit::Battery => env.actions.push(Action::Open("ms-settings:batterysaver".into())),
                        Hit::Search => env.actions.push(Action::Keys(vec![VK_LWIN], VK_S)),
                        Hit::Clock => env.actions.push(Action::Keys(vec![VK_LWIN], VK_N)),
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
}

fn short_date(c: &crate::util::Clock) -> String {
    const D: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}", D[(c.wday as usize).min(6)], c.day, M[(c.month as usize).clamp(1, 12) - 1])
}

fn cc_glyph(cv: &mut Canvas, cx: f32, cy: f32, c: Rgba) {
    let (w, h) = (15.0, 5.6);
    let x = cx - w / 2.0;
    cv.rrect_stroke(x + 0.5, cy - 7.0 + 0.5, w - 1.0, h - 1.0, h / 2.0, 1.1, c);
    cv.circle(x + h / 2.0, cy - 7.0 + h / 2.0, 1.6, c);
    cv.rrect(x, cy + 1.4, w, h, h / 2.0, c);
    cv.circle(x + w - h / 2.0, cy + 1.4 + h / 2.0, 1.6, Rgba(128, 128, 128, 255));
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
