//! macOS-style alert panels: shut down / restart / log out with countdown, emptying the
//! bin, and "About This PC".

use std::time::Instant;

use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::appicons;
use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env};

const M: f32 = 30.0;
/// Like macOS: carry on by itself when nobody answers.
const COUNTDOWN: u64 = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Shutdown,
    Restart,
    LogOut,
    EmptyTrash,
    About,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Cancel,
    Ok,
    Reopen,
    Close,
}

pub struct Dialog {
    pub surf: Surface,
    pub kind: Kind,
    icon: Icon,
    w: f32,
    h: f32,
    start: Instant,
    last_tick: Instant,
    t: f32,
    closing: bool,
    reopen: bool,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    key: String,
    info: Vec<(&'static str, String)>,
}

impl Dialog {
    pub fn new(env: &Env, kind: Kind) -> Dialog {
        let rgb = Rgba::rgb;
        let icon = match kind {
            Kind::Shutdown => appicons::power(Sym::Power, rgb(255, 106, 94), rgb(214, 40, 40)),
            Kind::Restart => appicons::power(Sym::Restart, rgb(255, 176, 64), rgb(240, 120, 10)),
            Kind::LogOut => appicons::power(Sym::LogOut, rgb(84, 172, 255), rgb(22, 100, 235)),
            Kind::EmptyTrash => appicons::trash(),
            Kind::About => appicons::macwin(),
        };
        let (w, h) = match kind {
            Kind::About => (300.0, 398.0),
            Kind::EmptyTrash => (272.0, 208.0),
            Kind::LogOut => (284.0, 226.0),
            _ => (284.0, 256.0),
        };
        let mut surf = Surface::window("MacWin Dialog", w + 2.0 * M, h + 2.0 * M, env.scr.s, true);
        surf.resize(w + 2.0 * M, h + 2.0 * M, env.scr.s);
        let m = env.scr.mon;
        surf.x = m.left + (m.right - m.left - surf.cv.pm.width() as i32) / 2;
        // Slightly above the middle, where macOS puts alerts.
        surf.y = m.top + ((m.bottom - m.top - surf.cv.pm.height() as i32) as f32 * 0.42) as i32;
        Dialog {
            surf,
            kind,
            icon,
            w,
            h,
            start: Instant::now(),
            last_tick: Instant::now(),
            t: 0.0,
            closing: false,
            reopen: true,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            key: String::new(),
            info: if kind == Kind::About { util::pc_info() } else { vec![] },
        }
    }

    fn timed(&self) -> bool {
        matches!(self.kind, Kind::Shutdown | Kind::Restart | Kind::LogOut)
    }

    fn remaining(&self) -> u64 {
        COUNTDOWN.saturating_sub(self.start.elapsed().as_secs())
    }

    /// Returns false once it has faded out.
    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, if self.closing { 26.0 } else { 18.0 });
        if self.closing && self.t < 0.02 {
            return false;
        }
        // The PC slept meanwhile: never shut down right after waking up.
        if self.last_tick.elapsed().as_secs() >= 5 {
            self.start = Instant::now();
        }
        self.last_tick = Instant::now();
        if self.timed() && !self.closing && self.remaining() == 0 {
            self.accept(env);
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        let key = format!("{:?}{:?}{}{}{}{}", self.hover, self.pressed, self.reopen, self.remaining(), env.dark, env.bd_gen);
        if key != self.key {
            self.key = key;
            self.paint(env);
        } else if !moving {
            return true;
        }
        self.surf.present(self.t, ((1.0 - self.t) * 10.0 * env.scr.s) as i32);
        true
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn accept(&mut self, env: &mut Env) {
        self.closing = true;
        env.actions.push(Action::Power(self.kind, self.reopen));
    }

    fn click(&mut self, env: &mut Env, h: Hit) {
        match h {
            Hit::Ok => self.accept(env),
            Hit::Cancel | Hit::Close => self.closing = true,
            Hit::Reopen => self.reopen = !self.reopen,
        }
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        if self.closing {
            return;
        }
        match k {
            VK_ESCAPE => self.closing = true,
            VK_RETURN if self.kind == Kind::About => self.closing = true,
            VK_RETURN => self.accept(env),
            _ => {}
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        if self.closing {
            return;
        }
        let hit = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => self.pressed = hit,
            WM_LBUTTONUP => {
                if let Some(h) = hit.filter(|h| Some(*h) == self.pressed) {
                    self.click(env, h);
                }
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let (w, h) = (self.w, self.h);
        let origin = (self.surf.x, self.surf.y);
        let (hover, pressed) = (self.hover, self.pressed);
        let secs = self.remaining();
        let cv = &mut self.surf.cv;
        let mut hits = Vec::new();
        cv.clear();
        cv.shadow(M, M, w, h, 22.0, 26.0, 0.45, 9.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, w, h, 22.0, env.dark);
        let cx = M + w / 2.0;

        if self.kind == Kind::About {
            let r = Rect::new(M + 13.0, M + 13.0, 13.0, 13.0);
            traffic_light(cv, r.x + 6.5, r.y + 6.5, Rgba(255, 95, 87, 255), hover == Some(Hit::Close));
            hits.push((r, Hit::Close));
            let sz = 104.0;
            cv.squircle_shadow(cx - sz / 2.0, M + 40.0, sz, sz, 9.0, 0.28, 3.0);
            cv.icon(&self.icon, cx - sz / 2.0, M + 40.0, sz, 1.0);
            let name = self.info.first().map(|i| i.1.clone()).unwrap_or_default();
            let name = cv.elide(&name, 22.0, W::Bold, w - 30.0);
            cv.text(cx, M + 180.0, &name, 22.0, W::Bold, th.text, Align::Center);
            cv.text(cx, M + 199.0, concat!("MacWin ", env!("CARGO_PKG_VERSION")), 11.5, W::Regular, th.sub, Align::Center);
            for (i, (k, v)) in self.info.iter().skip(1).enumerate() {
                let y = M + 230.0 + i as f32 * 20.0;
                cv.text(M + 88.0, y, k, 11.5, W::Semibold, th.text, Align::Right);
                cv.text_fit(M + 97.0, y, v, 11.5, W::Regular, th.sub, w - 110.0);
            }
            let b = Rect::new(cx - 58.0, M + h - 50.0, 116.0, 26.0);
            button(cv, b, "More Info…", false, hover == Some(Hit::Ok), pressed == Some(Hit::Ok), th);
            hits.push((b, Hit::Ok));
            self.hits = hits;
            return;
        }

        let (title, body, ok): ([&str; 2], [String; 2], &str) = match self.kind {
            Kind::Shutdown => (
                ["Are you sure you want to shut", "down your computer now?"],
                ["If you do nothing, the computer will shut".into(), format!("down automatically in {secs} seconds.")],
                "Shut Down",
            ),
            Kind::Restart => (
                ["Are you sure you want to restart", "your computer now?"],
                ["If you do nothing, the computer will restart".into(), format!("automatically in {secs} seconds.")],
                "Restart",
            ),
            Kind::LogOut => (
                ["Are you sure you want to quit all", "applications and log out now?"],
                ["If you do nothing, you will be logged out".into(), format!("automatically in {secs} seconds.")],
                "Log Out",
            ),
            _ => (
                ["Are you sure you want to empty", "the Recycle Bin?"],
                ["You can’t undo this action.".into(), String::new()],
                "Empty Bin",
            ),
        };
        let sz = 60.0;
        let iy = M + 20.0;
        if self.kind != Kind::EmptyTrash {
            cv.squircle_shadow(cx - sz / 2.0, iy, sz, sz, 6.0, 0.25, 2.0);
        }
        cv.icon(&self.icon, cx - sz / 2.0, iy, sz, 1.0);
        let mut y = iy + sz + 25.0;
        for t in title {
            cv.text(cx, y, t, 13.5, W::Bold, th.text, Align::Center);
            y += 17.5;
        }
        y += 4.0;
        for t in &body {
            if !t.is_empty() {
                cv.text(cx, y, t, 11.5, W::Regular, th.sub, Align::Center);
                y += 15.5;
            }
        }
        // Only a restart or shutdown can bring apps back (Windows' own restartable apps).
        if matches!(self.kind, Kind::Shutdown | Kind::Restart) {
            let label = "Reopen apps when logging back in";
            let tw = cv.measure(label, 11.5, W::Regular);
            let x = cx - (tw + 21.0) / 2.0;
            let r = Rect::new(x - 4.0, y - 5.0, tw + 29.0, 22.0);
            checkbox(cv, x, y - 1.0, self.reopen, th);
            cv.text(x + 21.0, y + 10.0, label, 11.5, W::Regular, th.text, Align::Left);
            hits.push((r, Hit::Reopen));
        }
        let bw = (w - 32.0 - 8.0) / 2.0;
        let by = M + h - 16.0 - 30.0;
        let cancel = Rect::new(M + 16.0, by, bw, 30.0);
        let go = Rect::new(M + 24.0 + bw, by, bw, 30.0);
        button(cv, cancel, "Cancel", false, hover == Some(Hit::Cancel), pressed == Some(Hit::Cancel), th);
        button(cv, go, ok, true, hover == Some(Hit::Ok), pressed == Some(Hit::Ok), th);
        hits.push((cancel, Hit::Cancel));
        hits.push((go, Hit::Ok));
        self.hits = hits;
    }
}

// ---------------------------------------------------------------- shared controls

pub fn traffic_light(cv: &mut Canvas, cx: f32, cy: f32, c: Rgba, hover: bool) {
    cv.circle(cx, cy, 6.2, c);
    cv.rrect_stroke(cx - 5.9, cy - 5.9, 11.8, 11.8, 5.9, 0.6, BLACK.alpha(0.16));
    if hover {
        let k = BLACK.alpha(0.55);
        cv.line(cx - 2.2, cy - 2.2, cx + 2.2, cy + 2.2, 1.3, k);
        cv.line(cx + 2.2, cy - 2.2, cx - 2.2, cy + 2.2, 1.3, k);
    }
}

pub fn button(cv: &mut Canvas, r: Rect, text: &str, primary: bool, hover: bool, pressed: bool, th: Theme) {
    let rad = (r.h * 0.28).min(8.0);
    let mut fill = if primary {
        accent()
    } else if th.dark {
        WHITE.alpha(if hover { 0.24 } else { 0.18 })
    } else {
        BLACK.alpha(if hover { 0.13 } else { 0.09 })
    };
    if primary && hover {
        fill = fill.mix(WHITE, 0.10);
    }
    cv.rrect(r.x, r.y, r.w, r.h, rad, fill);
    if pressed {
        cv.rrect(r.x, r.y, r.w, r.h, rad, BLACK.alpha(0.18));
    }
    let size = if r.h < 28.0 { 12.0 } else { 13.0 };
    let fg = if primary { WHITE } else { th.text };
    cv.text(r.x + r.w / 2.0, r.y + r.h / 2.0 + size * 0.36, text, size, W::Semibold, fg, Align::Center);
}

pub fn checkbox(cv: &mut Canvas, x: f32, y: f32, on: bool, th: Theme) {
    if on {
        cv.rrect(x, y, 14.0, 14.0, 4.0, accent());
        cv.sym(x + 7.0, y + 7.0, Sym::Check, 10.0, WHITE);
    } else {
        cv.rrect(x, y, 14.0, 14.0, 4.0, th.fill.alpha(0.6));
        cv.rrect_stroke(x + 0.5, y + 0.5, 13.0, 13.0, 3.6, 1.0, th.sub.alpha(0.6));
    }
}

/// macOS switch, 36x20.
pub fn switch(cv: &mut Canvas, x: f32, y: f32, on: bool, th: Theme) {
    let (w, h) = (36.0, 20.0);
    let c = if on { accent() } else if th.dark { WHITE.alpha(0.24) } else { BLACK.alpha(0.17) };
    cv.rrect(x, y, w, h, h / 2.0, c);
    let kx = if on { x + w - h / 2.0 } else { x + h / 2.0 };
    cv.circle(kx, y + h / 2.0 + 0.7, 8.6, BLACK.alpha(0.18));
    cv.circle(kx, y + h / 2.0, 8.4, WHITE);
}

/// Thin slider as in System Settings. `v` = 0..1.
pub fn slider(cv: &mut Canvas, r: Rect, v: f32, th: Theme) {
    let cy = r.y + r.h / 2.0;
    let kx = r.x + 8.0 + (r.w - 16.0) * v.clamp(0.0, 1.0);
    cv.rrect(r.x, cy - 2.0, r.w, 4.0, 2.0, if th.dark { WHITE.alpha(0.20) } else { BLACK.alpha(0.14) });
    cv.rrect(r.x, cy - 2.0, kx - r.x, 4.0, 2.0, accent());
    cv.circle(kx, cy + 0.9, 9.0, BLACK.alpha(0.20));
    cv.circle(kx, cy, 8.4, WHITE);
}
