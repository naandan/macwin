//! Alt+Tab as on macOS: one large icon per app, the most recent ones first.

use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::glass;
use crate::win::Surface;
use crate::{genie, util, Env};

const M: f32 = 30.0;
const PAD: f32 = 20.0;
const NAME: f32 = 30.0;

pub struct Entry {
    pub name: String,
    pub icon: Icon,
    pub badge: Option<Icon>,
    /// Front to back.
    pub wins: Vec<HWND>,
}

pub struct Switcher {
    pub surf: Surface,
    apps: Vec<Entry>,
    sel: usize,
    cell: f32,
    mouse: (i32, i32),
    start: Instant,
    shown: bool,
    key: String,
    done: bool,
}

/// A quick tap switches without showing anything.
const DELAY: f32 = 0.11;

fn step(sel: usize, n: usize, back: bool) -> usize {
    if n == 0 {
        0
    } else if back {
        (sel + n - 1) % n
    } else {
        (sel + 1) % n
    }
}

impl Switcher {
    /// `current`: the first app is the one in front.
    pub fn new(env: &Env, apps: Vec<Entry>, current: bool, back: bool) -> Switcher {
        let (s, m) = (env.scr.s, env.scr.mon);
        let sw = (m.right - m.left) as f32 / s;
        let n = apps.len().max(1) as f32;
        let cell = ((sw - 160.0 - 2.0 * PAD) / n).clamp(40.0, 116.0);
        let (w, h) = (n * cell + 2.0 * PAD + 2.0 * M, cell + 2.0 * PAD + NAME + 2.0 * M);
        let mut surf = Surface::window("MacWin Switcher", w, h, s, true);
        surf.resize(w, h, s);
        surf.x = m.left + (m.right - m.left - surf.cv.pm.width() as i32) / 2;
        surf.y = m.top + (m.bottom - m.top - surf.cv.pm.height() as i32) / 2;
        let len = apps.len();
        let sel = if back { len.saturating_sub(1) } else { (current && len > 1) as usize };
        Switcher { surf, apps, sel, cell, mouse: env.cursor, start: Instant::now(), shown: false, key: String::new(), done: false }
    }

    pub fn step(&mut self, back: bool) {
        self.sel = step(self.sel, self.apps.len(), back);
    }

    pub fn state(&self) -> String {
        format!("switcher sel={} shown={} apps={:?}\n", self.sel, self.shown, self.apps.iter().map(|a| (&a.name, a.wins.len())).collect::<Vec<_>>())
    }

    /// Switch to the chosen app.
    fn commit(&mut self) {
        self.done = true;
        if let Some(h) = self.apps.get(self.sel).and_then(|a| a.wins.first()) {
            genie::open(*h);
        }
    }

    fn at(&self, env: &Env) -> Option<usize> {
        let (lx, ly) = self.surf.local(env.cursor);
        let i = ((lx - M - PAD) / self.cell).floor();
        (ly > M && ly < M + 2.0 * PAD + self.cell && i >= 0.0 && (i as usize) < self.apps.len()).then_some(i as usize)
    }

    pub fn tick(&mut self, env: &Env) -> bool {
        if self.done {
            return false;
        }
        if unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } as u16 & 0x8000 == 0 {
            self.commit();
            return false;
        }
        if env.cursor != self.mouse {
            self.mouse = env.cursor;
            if self.shown {
                self.sel = self.at(env).unwrap_or(self.sel);
            }
        }
        if !self.shown && self.start.elapsed().as_secs_f32() < DELAY {
            return true;
        }
        let key = format!("{}{}{}", self.sel, env.bd_gen, env.dark);
        if key != self.key {
            self.key = key;
            self.paint(env);
            self.surf.present(1.0, 0);
        }
        if !self.shown {
            self.shown = true;
            // For Esc and the arrow keys.
            self.surf.activate();
        }
        true
    }

    pub fn key(&mut self, k: VIRTUAL_KEY) {
        match k {
            VK_ESCAPE => self.done = true,
            VK_LEFT | VK_UP => self.step(true),
            VK_RIGHT | VK_DOWN => self.step(false),
            VK_RETURN => self.commit(),
            // macOS: Q quits the chosen app.
            VK_Q => {
                if self.sel < self.apps.len() {
                    let a = self.apps.remove(self.sel);
                    a.wins.iter().for_each(|h| util::close_window(*h));
                    self.sel = self.sel.min(self.apps.len().saturating_sub(1));
                    self.key.clear();
                    self.done = self.apps.is_empty();
                }
            }
            _ => {}
        }
    }

    pub fn mouse(&mut self, env: &Env, msg: u32) {
        if msg == WM_LBUTTONUP {
            if let Some(i) = self.at(env) {
                self.sel = i;
                self.commit();
            }
        }
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let c = self.cell;
        let (w, h) = (self.apps.len().max(1) as f32 * c + 2.0 * PAD, c + 2.0 * PAD + NAME);
        let full = w + 2.0 * M;
        let cv = &mut self.surf.cv;
        cv.clear();
        // Apps may have quit since the window was sized.
        let x0 = M + (cv.pm.width() as f32 / cv.s - full) / 2.0;
        cv.shadow(x0, M, w, h, 26.0, 26.0, 0.4, 8.0);
        glass::rrect(cv, &env.glass.menus, origin, x0, M, w, h, 26.0, env.dark);
        for (i, a) in self.apps.iter().enumerate() {
            let x = x0 + PAD + i as f32 * c;
            let on = i == self.sel;
            if on {
                cv.rrect(x + 2.0, M + PAD, c - 4.0, c, 16.0, th.text.alpha(0.16));
            }
            let sz = c - 24.0;
            cv.icon(&a.icon, x + 12.0, M + PAD + 12.0, sz, 1.0);
            if let Some(b) = &a.badge {
                cv.icon(b, x + 12.0 + sz * 0.62, M + PAD + 12.0 + sz * 0.62, sz * 0.4, 1.0);
            }
            if on {
                let name = cv.elide(&a.name, 14.0, W::Semibold, w - 30.0);
                let nw = cv.measure(&name, 14.0, W::Semibold);
                let cx = (x + c / 2.0).clamp(x0 + 15.0 + nw / 2.0, x0 + w - 15.0 - nw / 2.0);
                cv.text(cx, M + PAD + c + 26.0, &name, 14.0, W::Semibold, th.text, Align::Center);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn wraps_around() {
        assert_eq!((step(2, 3, false), step(0, 3, true), step(0, 0, false), step(0, 1, true)), (0, 2, 0, 0));
    }
}
