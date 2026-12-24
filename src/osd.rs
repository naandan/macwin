//! Volume indicator near the bottom of the screen, for when the notch can't show it.

use std::time::{Duration, Instant};

use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::win::Surface;
use crate::Env;

const PW: f32 = 250.0;
const PH: f32 = 46.0;
const M: f32 = 16.0;

pub struct Osd {
    pub surf: Surface,
    level: (f32, bool),
    until: Option<Instant>,
    t: f32,
    dirty: bool,
}

impl Osd {
    pub fn new(env: &Env) -> Osd {
        let mut o = Osd { surf: Surface::new("MacWin Volume", 1.0, 1.0, 1.0, false), level: (0.0, false), until: None, t: 0.0, dirty: false };
        o.relayout(env);
        o
    }

    pub fn relayout(&mut self, env: &Env) {
        let (s, m) = (env.scr.s, env.scr.mon);
        self.surf.resize(PW + 2.0 * M, PH + 2.0 * M, s);
        self.surf.x = m.left + ((m.right - m.left) as f32 - (PW + 2.0 * M) * s) as i32 / 2;
        self.surf.y = m.bottom - ((150.0 + PH + M) * s) as i32;
        self.dirty = true;
    }

    pub fn show(&mut self, v: f32, muted: bool) {
        self.level = (v, muted);
        self.until = Some(Instant::now() + Duration::from_millis(1600));
        self.dirty = true;
    }

    pub fn tick(&mut self, env: &Env, dt: f32) {
        let on = self.until.is_some_and(|u| Instant::now() < u);
        let moving = approach(&mut self.t, if on { 1.0 } else { 0.0 }, dt, if on { 24.0 } else { 10.0 });
        if self.t <= 0.01 {
            self.surf.set_visible(false);
            self.until = self.until.filter(|_| on);
            return;
        }
        if moving || std::mem::take(&mut self.dirty) {
            self.paint(env);
            self.surf.present(self.t, 0);
        }
    }

    pub fn snapshot(&mut self, env: &Env, v: f32) -> &tiny_skia::Pixmap {
        self.level = (v, false);
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let (v, muted) = self.level;
        let o = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, PW, PH, PH / 2.0, 12.0, 0.32, 4.0);
        glass::rrect(cv, &env.glass.cc, o, M, M, PW, PH, PH / 2.0, env.dark);
        let cy = M + PH / 2.0;
        cv.sym(M + 27.0, cy, Sym::speaker(v, muted), 20.0, th.text);
        let (x, w) = (M + 48.0, PW - 102.0);
        cv.rrect(x, cy - 3.5, w, 7.0, 3.5, th.fill);
        let v = if muted { 0.0 } else { v };
        if v > 0.0 {
            cv.rrect(x, cy - 3.5, (w * v).max(7.0), 7.0, 3.5, th.text);
        }
        cv.text(M + PW - 20.0, cy + 4.6, &format!("{}", (v * 100.0).round()), 13.0, W::Semibold, th.text, Align::Right);
    }
}
