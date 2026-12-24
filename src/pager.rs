//! Sliding between pages: follows the finger, keeps its speed on release and settles softly.
//! Shared by the notch and Launchpad.

use std::time::{Duration, Instant};

/// Critically damped: as fast as possible without overshooting.
const K: f32 = 170.0;
const C: f32 = 26.08; // 2 * sqrt(K)

pub struct Pager {
    pub page: usize,
    n: usize,
    /// Position in pages.
    pub pos: f32,
    v: f32,
    /// Pointer position (in pages) at the last event, when that was, and the total travel.
    drag: Option<(f32, Instant, f32)>,
    /// Unlimited position while dragging, before the rubber band.
    raw: f32,
    wheel: i32,
    last_wheel: Option<Instant>,
    last_flip: Option<Instant>,
    /// This touchpad swipe already turned a page.
    spent: bool,
}

impl Pager {
    pub fn new(n: usize) -> Pager {
        Pager { page: 0, n: n.max(1), pos: 0.0, v: 0.0, drag: None, raw: 0.0, wheel: 0, last_wheel: None, last_flip: None, spent: false }
    }

    pub fn set_len(&mut self, n: usize) {
        self.n = n.max(1);
        self.page = self.page.min(self.n - 1);
    }

    pub fn go(&mut self, page: usize) {
        self.page = page.min(self.n - 1);
    }

    /// Without animation.
    pub fn jump(&mut self, page: usize) {
        self.go(page);
        self.pos = self.page as f32;
        self.v = 0.0;
    }

    pub fn flip(&mut self, d: i32) {
        self.page = (self.page as i32 + d).clamp(0, self.n as i32 - 1) as usize;
    }

    pub fn settled(&self) -> bool {
        self.drag.is_none() && (self.pos - self.page as f32).abs() < 0.01
    }

    /// Returns true while something moves.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.drag.is_some() {
            return true;
        }
        let target = self.page as f32;
        if self.pos == target {
            return false;
        }
        let mut t = dt;
        while t > 0.0 {
            let h = t.min(1.0 / 240.0);
            self.v += (K * (target - self.pos) - C * self.v) * h;
            self.pos += self.v * h;
            t -= h;
        }
        // Less than half a pixel, even on a 4K screen.
        if (target - self.pos).abs() < 0.0001 && self.v.abs() < 0.004 {
            self.pos = target;
            self.v = 0.0;
        }
        true
    }

    /// `x`: pointer position in pages (pixels / page width).
    pub fn grab(&mut self, x: f32) {
        self.drag = Some((x, Instant::now(), 0.0));
        self.raw = self.pos;
        self.v = 0.0;
    }

    pub fn drag_to(&mut self, x: f32) {
        let Some((last, at, travel)) = self.drag else { return };
        let dt = at.elapsed().as_secs_f32();
        self.moved(x - last, dt);
        self.drag = Some((x, Instant::now(), travel + (x - last).abs()));
    }

    fn moved(&mut self, dx: f32, dt: f32) {
        self.raw -= dx;
        let end = self.n as f32 - 1.0;
        // Rubber band past the first and last page.
        let over = self.raw - self.raw.clamp(0.0, end);
        let new = self.raw.clamp(0.0, end) + 0.35 * over / (1.0 + over.abs());
        // Smoothed over a few events; mouse messages arrive unevenly.
        if dt > 0.0005 {
            self.v += (((new - self.pos) / dt).clamp(-12.0, 12.0) - self.v) * (dt / 0.03).min(1.0);
        }
        self.pos = new;
    }

    /// Lets go. Returns how far the pointer travelled, in pages.
    pub fn release(&mut self) -> f32 {
        let Some((_, at, travel)) = self.drag.take() else { return 0.0 };
        // Held still before letting go: no throw.
        if at.elapsed() > Duration::from_millis(80) {
            self.v = 0.0;
        }
        self.settle();
        travel
    }

    /// Turn at most one page: the way it was thrown, else to the nearest.
    fn settle(&mut self) {
        let from = self.page as f32;
        let to = if self.v.abs() > 0.5 { self.pos + self.v.signum() * 0.5 } else { self.pos };
        let d = (to - from).clamp(-1.0, 1.0);
        if d.abs() > if self.v.abs() > 0.5 { 0.0 } else { 0.35 } && d.signum() == (self.pos - from).signum() {
            self.flip(d.signum() as i32);
        }
    }

    /// Mouse wheels turn a page per notch, touchpads one page per swipe.
    pub fn wheel(&mut self, delta: i32) {
        let now = Instant::now();
        if self.last_wheel.is_none_or(|t| now - t > Duration::from_millis(160)) {
            self.wheel = 0;
            self.spent = false;
        }
        self.last_wheel = Some(now);
        self.wheel += delta;
        let notch = delta.abs() >= 120;
        if self.wheel.abs() < 50 || (self.spent && !notch) || self.last_flip.is_some_and(|t| now - t < Duration::from_millis(140)) {
            return;
        }
        self.flip(-self.wheel.signum());
        self.wheel = 0;
        self.spent = true;
        self.last_flip = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glides_without_jumps_or_overshoot() {
        let mut p = Pager::new(3);
        p.go(1);
        let (mut last, mut frames) = (0.0, 0);
        while p.step(1.0 / 60.0) {
            assert!(p.pos >= last - 1e-6 && p.pos <= 1.001, "{}", p.pos);
            assert!(p.pos - last < 0.12, "jump of {}", p.pos - last);
            last = p.pos;
            frames += 1;
            assert!(frames < 90);
        }
        assert_eq!(p.pos, 1.0);
        // The last frame before resting is imperceptible.
        assert!(1.0 - last < 0.001);
    }

    #[test]
    fn dragging() {
        let mut p = Pager::new(3);
        p.grab(0.5);
        p.moved(-0.5, 0.2);
        p.v = 0.0;
        p.release();
        assert_eq!(p.page, 1);
        // A small nudge falls back, a quick flick doesn't.
        p.jump(1);
        p.grab(0.5);
        p.moved(-0.1, 0.2);
        p.v = 0.0;
        p.release();
        assert_eq!(p.page, 1);
        p.jump(1);
        p.grab(0.5);
        p.moved(-0.1, 0.03);
        p.release();
        assert_eq!(p.page, 2);
        // Rubber band at the end.
        p.jump(2);
        p.grab(0.5);
        p.moved(-1.0, 0.2);
        assert!(p.pos > 2.0 && p.pos < 2.3);
        p.release();
        assert_eq!(p.page, 2);
    }

    #[test]
    fn one_page_per_touchpad_swipe() {
        let mut p = Pager::new(5);
        (0..30).for_each(|_| p.wheel(-20));
        assert_eq!(p.page, 1);
    }
}
