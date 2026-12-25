//! Monochrome interface symbols drawn as vectors on a 24x24 grid, in the spirit of the
//! symbols macOS uses in its menu bar and Control Center. No icon font needed.

use std::f32::consts::{PI, TAU};

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Stroke, Transform};

use crate::gfx::{Canvas, Rgba};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sym {
    Wifi,
    WifiOff,
    Bluetooth,
    Airplane,
    Moon,
    Sun,
    /// Speaker with 0..=3 waves.
    Speaker(u8),
    Mute,
    Search,
    Gear,
    Mirror,
    Viewfinder,
    Play,
    Pause,
    Next,
    Prev,
    Music,
    Plug,
    Check,
    ChevronRight,
    ChevronUpDown,
    ChevronDown,
    Location,
    Power,
    Restart,
    LogOut,
    DockPanel,
    MenuBar,
    Toggles,
    Notch,
    Widgets,
    Command,
    Lock,
    Tray,
    Globe,
    Timer,
    Home,
    Crescent,
    Bolt,
    CapsLock,
    Bell,
    Calendar,
    Cpu,
    Copy,
    Coin,
}

impl Sym {
    pub fn speaker(v: f32, muted: bool) -> Sym {
        if muted {
            Sym::Mute
        } else {
            Sym::Speaker(if v <= 0.001 { 0 } else if v < 0.34 { 1 } else if v < 0.67 { 2 } else { 3 })
        }
    }
}

/// Parse a small subset of SVG path data: absolute M L C Q Z, space or comma separated.
pub fn path(d: &str) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mut cmd = ' ';
    let mut n: Vec<f32> = Vec::with_capacity(6);
    for tok in d.split([' ', ',']).filter(|t| !t.is_empty()) {
        let first = tok.chars().next().unwrap();
        let num = if first.is_ascii_alphabetic() {
            cmd = first;
            n.clear();
            if first == 'Z' {
                pb.close();
            }
            &tok[1..]
        } else {
            tok
        };
        if num.is_empty() {
            continue;
        }
        n.push(num.parse().ok()?);
        match (cmd, n.len()) {
            ('M', 2) => {
                pb.move_to(n[0], n[1]);
                cmd = 'L';
                n.clear();
            }
            ('L', 2) => {
                pb.line_to(n[0], n[1]);
                n.clear();
            }
            ('Q', 4) => {
                pb.quad_to(n[0], n[1], n[2], n[3]);
                n.clear();
            }
            ('C', 6) => {
                pb.cubic_to(n[0], n[1], n[2], n[3], n[4], n[5]);
                n.clear();
            }
            _ => {}
        }
    }
    pb.finish()
}

fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, start: bool) {
    let steps = 32;
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * i as f32 / steps as f32;
        let (x, y) = (cx + r * a.sin(), cy - r * a.cos());
        if i == 0 && start {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
}

/// Ring segment between two radii; angles clockwise from 12 o'clock.
fn band(cx: f32, cy: f32, r0: f32, r1: f32, a: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    arc(&mut pb, cx, cy, r1, -a, a, true);
    if r0 > 0.0 {
        arc(&mut pb, cx, cy, r0, a, -a, false);
    } else {
        pb.line_to(cx, cy);
    }
    pb.close();
    pb.finish()
}

fn gear() -> Option<Path> {
    let mut pb = PathBuilder::new();
    let teeth = 8;
    for i in 0..teeth {
        let c = i as f32 / teeth as f32 * TAU;
        for (j, (da, r)) in [(-0.25, 7.6), (-0.16, 10.4), (0.16, 10.4), (0.25, 7.6)].into_iter().enumerate() {
            let a: f32 = c + da;
            let (x, y) = (12.0 + r * a.sin(), 12.0 - r * a.cos());
            if i == 0 && j == 0 {
                pb.move_to(x, y);
            } else {
                pb.line_to(x, y);
            }
        }
    }
    pb.close();
    pb.push_circle(12.0, 12.0, 3.5);
    pb.finish()
}

struct Pen<'a> {
    cv: &'a mut Canvas,
    ts: Transform,
    c: Rgba,
}

impl Pen<'_> {
    fn paint(&self) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(self.c.0, self.c.1, self.c.2, self.c.3);
        p.anti_alias = true;
        p
    }
    fn fill(&mut self, p: Option<Path>) {
        if let Some(p) = p {
            let paint = self.paint();
            self.cv.pm.fill_path(&p, &paint, FillRule::EvenOdd, self.ts, None);
        }
    }
    fn f(&mut self, d: &str) {
        self.fill(path(d));
    }
    fn stroke(&mut self, p: Option<Path>, width: f32) {
        if let Some(p) = p {
            let paint = self.paint();
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.cv.pm.stroke_path(&p, &paint, &st, self.ts, None);
        }
    }
    fn s(&mut self, d: &str, width: f32) {
        self.stroke(path(d), width);
    }
    fn circle(&mut self, x: f32, y: f32, r: f32) {
        self.fill(PathBuilder::from_circle(x, y, r));
    }
    fn ring(&mut self, x: f32, y: f32, r: f32, w: f32) {
        self.stroke(PathBuilder::from_circle(x, y, r), w);
    }
    fn rr(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.fill(crate::gfx::rrect_path(x, y, w, h, r));
    }
    fn rrs(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, sw: f32) {
        self.stroke(crate::gfx::rrect_path(x, y, w, h, r), sw);
    }
    fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32) {
        let mut pb = PathBuilder::new();
        arc(&mut pb, cx, cy, r, a0, a1, true);
        self.stroke(pb.finish(), w);
    }
}

impl Canvas {
    /// Draw `sym` centred at (cx, cy) in a `size` x `size` box (logical).
    pub fn sym(&mut self, cx: f32, cy: f32, sym: Sym, size: f32, c: Rgba) {
        if c.3 == 0 {
            return;
        }
        let k = size / 24.0 * self.s;
        let ts = Transform::from_row(k, 0.0, 0.0, k, cx * self.s - 12.0 * k, cy * self.s - 12.0 * k);
        let mut p = Pen { cv: self, ts, c };
        const SPEAKER: &str = "M2.6 9.8 C2.6 9 3.2 8.4 4 8.4 L6.6 8.4 L11 4.6 C11.8 4 12.8 4.5 12.8 5.5 L12.8 18.5 C12.8 19.5 11.8 20 11 19.4 L6.6 15.6 L4 15.6 C3.2 15.6 2.6 15 2.6 14.2 Z";
        match sym {
            Sym::Wifi | Sym::WifiOff => {
                let a = PI * 0.245;
                p.fill(band(12.0, 20.0, 0.0, 4.4, a));
                p.fill(band(12.0, 20.0, 6.6, 9.6, a));
                p.fill(band(12.0, 20.0, 11.8, 14.8, a));
                if sym == Sym::WifiOff {
                    p.s("M4 3.4 L20 20.6", 1.8);
                }
            }
            Sym::Bluetooth => p.s("M6.4 7.4 L17.4 16.6 L12 21.4 L12 2.6 L17.4 7.4 L6.4 16.6", 1.9),
            Sym::Airplane => p.f("M22 12 C22 10.9 20.4 10.3 18.8 10.3 L14.8 10.3 L9.8 2.8 L7.6 2.8 L10 10.3 L6 10.3 L4.2 8 L2.4 8 L3.5 12 L2.4 16 L4.2 16 L6 13.7 L10 13.7 L7.6 21.2 L9.8 21.2 L14.8 13.7 L18.8 13.7 C20.4 13.7 22 13.1 22 12 Z"),
            Sym::Moon => p.f("M20.6 14.9 C19.4 15.5 18 15.8 16.6 15.8 C11.7 15.8 8.2 12.3 8.2 7.4 C8.2 5.9 8.5 4.5 9.1 3.2 C5.3 4.7 2.8 8.3 2.8 12.4 C2.8 17.6 6.9 21.6 12 21.6 C16 21.6 19.3 18.8 20.6 14.9 Z"),
            Sym::Sun => {
                p.circle(12.0, 12.0, 4.6);
                for i in 0..8 {
                    let (s, c) = (i as f32 / 8.0 * TAU).sin_cos();
                    p.s(&format!("M{} {} L{} {}", 12.0 + s * 7.6, 12.0 - c * 7.6, 12.0 + s * 9.8, 12.0 - c * 9.8), 1.9);
                }
            }
            Sym::Speaker(n) => {
                p.f(SPEAKER);
                for i in 0..n.min(3) {
                    let r = 4.4 + i as f32 * 3.4;
                    p.arc(11.6, 12.0, r, PI * 0.5 - 0.72, PI * 0.5 + 0.72, 1.8);
                }
            }
            Sym::Mute => {
                p.f(SPEAKER);
                p.s("M16.4 9.2 L22 14.8 M22 9.2 L16.4 14.8", 1.8);
            }
            Sym::Search => {
                p.ring(10.2, 10.2, 6.7, 2.1);
                p.s("M15.3 15.3 L20.8 20.8", 2.5);
            }
            Sym::Gear => p.fill(gear()),
            Sym::Mirror => {
                p.rrs(2.6, 3.6, 13.6, 10.4, 2.2, 1.8);
                p.rr(8.4, 9.6, 13.8, 10.8, 2.4);
            }
            Sym::Viewfinder => {
                p.s("M3 8 L3 5.6 C3 4.2 4.2 3 5.6 3 L8 3 M16 3 L18.4 3 C19.8 3 21 4.2 21 5.6 L21 8 M21 16 L21 18.4 C21 19.8 19.8 21 18.4 21 L16 21 M8 21 L5.6 21 C4.2 21 3 19.8 3 18.4 L3 16", 1.9);
                p.circle(12.0, 12.0, 4.4);
            }
            Sym::Play => p.f("M6 4.6 C6 3.2 7.4 2.5 8.6 3.2 L20.4 10.5 C21.6 11.2 21.6 12.8 20.4 13.5 L8.6 20.8 C7.4 21.5 6 20.8 6 19.4 Z"),
            Sym::Pause => {
                p.rr(5.0, 3.4, 5.0, 17.2, 1.4);
                p.rr(14.0, 3.4, 5.0, 17.2, 1.4);
            }
            Sym::Next => p.f("M1.6 6.9 C1.6 5.8 2.7 5.2 3.6 5.8 L11.6 10.8 L11.6 6.9 C11.6 5.8 12.7 5.2 13.6 5.8 L21.8 10.9 C22.6 11.4 22.6 12.6 21.8 13.1 L13.6 18.2 C12.7 18.8 11.6 18.2 11.6 17.1 L11.6 13.2 L3.6 18.2 C2.7 18.8 1.6 18.2 1.6 17.1 Z"),
            Sym::Prev => p.f("M22.4 6.9 C22.4 5.8 21.3 5.2 20.4 5.8 L12.4 10.8 L12.4 6.9 C12.4 5.8 11.3 5.2 10.4 5.8 L2.2 10.9 C1.4 11.4 1.4 12.6 2.2 13.1 L10.4 18.2 C11.3 18.8 12.4 18.2 12.4 17.1 L12.4 13.2 L20.4 18.2 C21.3 18.8 22.4 18.2 22.4 17.1 Z"),
            Sym::Music => {
                p.f("M8.4 5.6 C8.4 4.9 8.9 4.3 9.6 4.2 L18.6 2.5 C19.5 2.3 20.2 2.9 20.2 3.7 L20.2 7.2 L10.2 9.1 L10.2 18 L8.4 18 Z M18.4 6 L20.2 6 L20.2 16 L18.4 16 Z");
                p.circle(6.9, 18.2, 3.2);
                p.circle(16.9, 16.2, 3.2);
            }
            Sym::Plug => p.f("M8 2.6 L10 2.6 L10 7.4 L14 7.4 L14 2.6 L16 2.6 L16 7.4 L18.4 7.4 L18.4 11 C18.4 14 16.2 16.4 13.2 16.9 L13.2 21.6 L10.8 21.6 L10.8 16.9 C7.8 16.4 5.6 14 5.6 11 L5.6 7.4 L8 7.4 Z"),
            Sym::Check => p.s("M4.8 12.8 L9.8 18 L19.2 6", 2.7),
            Sym::ChevronRight => p.s("M9 5.6 L15.6 12 L9 18.4", 2.6),
            Sym::ChevronUpDown => p.s("M7.6 9 L12 4.4 L16.4 9 M7.6 15 L12 19.6 L16.4 15", 2.3),
            Sym::ChevronDown => p.s("M5.4 8.8 L12 15.4 L18.6 8.8", 2.6),
            Sym::Location => p.f("M21 3 L13.4 21 L11.4 12.6 L3 10.6 Z"),
            Sym::Power => {
                p.arc(12.0, 13.0, 7.8, 0.62, TAU - 0.62, 2.2);
                p.s("M12 3 L12 11.6", 2.2);
            }
            Sym::Restart => {
                p.arc(12.0, 12.6, 7.8, 0.75, TAU - 0.1, 2.2);
                p.f("M10.6 0.9 L16.4 4.8 L10.6 8.7 Z");
            }
            Sym::LogOut => {
                p.s("M13 3.4 L6.6 3.4 C5.2 3.4 4.2 4.4 4.2 5.8 L4.2 18.2 C4.2 19.6 5.2 20.6 6.6 20.6 L13 20.6", 2.1);
                p.s("M10 12 L20.6 12 M16.4 7.4 L21 12 L16.4 16.6", 2.1);
            }
            Sym::DockPanel => {
                p.rrs(2.4, 4.0, 19.2, 16.0, 3.0, 1.8);
                p.rr(5.4, 14.2, 13.2, 3.4, 1.2);
            }
            Sym::MenuBar => {
                p.rrs(2.4, 4.0, 19.2, 16.0, 3.0, 1.8);
                p.rr(2.4, 4.0, 19.2, 5.0, 2.0);
            }
            Sym::Toggles => {
                p.rrs(3.0, 3.6, 18.0, 7.0, 3.5, 1.7);
                p.circle(6.6, 7.1, 2.1);
                p.fill({
                    let mut pb = PathBuilder::new();
                    if let Some(r) = crate::gfx::rrect_path(2.2, 12.8, 19.6, 8.6, 4.3) {
                        pb.push_path(&r);
                    }
                    pb.push_circle(17.4, 17.1, 2.5);
                    pb.finish()
                });
            }
            Sym::Notch => {
                p.rrs(2.4, 4.0, 19.2, 16.0, 3.0, 1.8);
                p.rr(7.4, 3.6, 9.2, 5.0, 1.8);
            }
            Sym::Widgets => {
                p.rr(3.0, 3.0, 8.0, 8.0, 2.4);
                p.rr(13.0, 3.0, 8.0, 8.0, 2.4);
                p.rr(3.0, 13.0, 8.0, 8.0, 2.4);
                p.rrs(13.9, 13.9, 6.2, 6.2, 1.8, 1.8);
            }
            Sym::Lock => {
                p.rr(4.6, 10.4, 14.8, 11.0, 2.8);
                p.s("M7.8 11 L7.8 7.4 C7.8 4.8 9.6 3 12 3 C14.4 3 16.2 4.8 16.2 7.4 L16.2 11", 2.1);
            }
            Sym::Tray => {
                p.s("M3 13.4 L3 17.6 C3 19.4 4.2 20.6 6 20.6 L18 20.6 C19.8 20.6 21 19.4 21 17.6 L21 13.4", 2.0);
                p.s("M12 3 L12 14.6 M7.4 10.2 L12 14.8 L16.6 10.2", 2.0);
            }
            Sym::Globe => {
                p.ring(12.0, 12.0, 9.0, 1.7);
                p.s("M3 12 L21 12 M12 3 C6.6 8 6.6 16 12 21 C17.4 16 17.4 8 12 3", 1.6);
            }
            Sym::Timer => {
                p.ring(12.0, 13.2, 8.0, 2.0);
                p.s("M9.6 2.6 L14.4 2.6 M12 13.2 L12 8.6 M18.4 5.6 L19.8 7", 2.0);
            }
            Sym::Home => p.f("M12 2.8 L22 11.2 L19.4 11.2 L19.4 19.4 C19.4 20.4 18.8 21 17.8 21 L14.4 21 L14.4 14.8 L9.6 14.8 L9.6 21 L6.2 21 C5.2 21 4.6 20.4 4.6 19.4 L4.6 11.2 L2 11.2 Z"),
            Sym::Crescent => {
                p.f("M15.4 19.8 C10.4 21.6 4.2 18 3.6 12 C3.2 7 7 3 11.6 2.6 C8.6 4.8 7.4 8.2 8.6 11.8 C9.6 15.2 12.2 18.4 15.4 19.8 Z");
                p.f("M17.2 5.4 L18.5 8.5 L21.8 8.8 L19.3 11 L20.1 14.3 L17.2 12.5 L14.3 14.3 L15.1 11 L12.6 8.8 L15.9 8.5 Z");
            }
            Sym::Bolt => p.f("M13.8 2 L4.6 13.4 L11 13.4 L10.2 22 L19.4 10.4 L13 10.4 Z"),
            Sym::CapsLock => {
                p.f("M12 2.8 L21 12.2 L16.4 12.2 L16.4 16.4 L7.6 16.4 L7.6 12.2 L3 12.2 Z");
                p.rr(7.6, 18.4, 8.8, 2.8, 1.0);
            }
            Sym::Bell => {
                p.f("M12 2.6 C8.4 2.6 6 5.2 6 8.8 L6 13 L4 16.2 C3.6 17 4 17.6 4.8 17.6 L19.2 17.6 C20 17.6 20.4 17 20 16.2 L18 13 L18 8.8 C18 5.2 15.6 2.6 12 2.6 Z");
                p.f("M9.4 19 L14.6 19 C14.4 20.6 13.4 21.6 12 21.6 C10.6 21.6 9.6 20.6 9.4 19 Z");
            }
            Sym::Copy => {
                p.s("M9.6 7.6 L17.8 7.6 C19 7.6 19.8 8.4 19.8 9.6 L19.8 18.8 C19.8 20 19 20.8 17.8 20.8 L9.6 20.8 C8.4 20.8 7.6 20 7.6 18.8 L7.6 9.6 C7.6 8.4 8.4 7.6 9.6 7.6 Z M4.2 15.4 L4.2 5.4 C4.2 4.2 5 3.4 6.2 3.4 L14.8 3.4", 1.9);
            }
            Sym::Coin => {
                p.ring(12.0, 12.0, 9.0, 1.9);
                p.s("M15 8.8 C14.4 7.6 9 7.2 9 9.8 C9 12.6 15 11.2 15 14.2 C15 17 9.4 16.6 8.8 15 M12 5.8 L12 18.2", 1.7);
            }
            Sym::Calendar => {
                p.s("M6.4 4.6 L17.6 4.6 C19.4 4.6 20.8 6 20.8 7.8 L20.8 17.8 C20.8 19.6 19.4 21 17.6 21 L6.4 21 C4.6 21 3.2 19.6 3.2 17.8 L3.2 7.8 C3.2 6 4.6 4.6 6.4 4.6 Z M3.4 9.6 L20.6 9.6 M8 2.6 L8 6 M16 2.6 L16 6", 1.9);
            }
            Sym::Cpu => {
                p.s("M7 5 L17 5 C18.2 5 19 5.8 19 7 L19 17 C19 18.2 18.2 19 17 19 L7 19 C5.8 19 5 18.2 5 17 L5 7 C5 5.8 5.8 5 7 5 Z M9 2.4 L9 5 M15 2.4 L15 5 M9 19 L9 21.6 M15 19 L15 21.6 M2.4 9 L5 9 M2.4 15 L5 15 M19 9 L21.6 9 M19 15 L21.6 15", 1.8);
                p.rr(9.0, 9.0, 6.0, 6.0, 1.2);
            }
            Sym::Command => {
                for (x, y) in [(6.2, 6.2), (17.8, 6.2), (6.2, 17.8), (17.8, 17.8)] {
                    p.ring(x, y, 2.8, 1.9);
                }
                p.s("M9 6.2 L9 17.8 M15 6.2 L15 17.8 M6.2 9 L17.8 9 M6.2 15 L17.8 15", 1.9);
            }
        }
    }
}

/// Keyboard shortcut such as "Ctrl+Shift+S" in macOS notation, right-aligned at `x`.
/// Returns its width. The keys stay the Windows ones, only the notation changes.
pub fn shortcut(cv: &mut Canvas, x: f32, baseline: f32, keys: &str, size: f32, c: Rgba, draw: bool) -> f32 {
    use crate::gfx::{Align, W};
    let mut parts: Vec<&str> = keys.split('+').collect();
    if keys.ends_with("++") {
        parts.truncate(parts.len() - 2);
        parts.push("+");
    }
    let mut w = 0.0;
    let cy = baseline - size * 0.36;
    for p in parts.iter().rev() {
        let d = match *p {
            "Ctrl" => Some("M5.5 13 L12 6.5 L18.5 13"),
            "Shift" => Some("M12 3.8 L20 12.4 L15.6 12.4 L15.6 19.6 L8.4 19.6 L8.4 12.4 L4 12.4 Z"),
            "Alt" => Some("M3.6 6.4 L8.8 6.4 L15.2 17.8 L20.6 17.8 M14.4 6.4 L20.6 6.4"),
            "Win" => Some("M4 4 L11 4 L11 11 L4 11 Z M13 4 L20 4 L20 11 L13 11 Z M4 13 L11 13 L11 20 L4 20 Z M13 13 L20 13 L20 20 L13 20 Z"),
            "Left" => Some("M20 12 L4.4 12 M10 6.4 L4.4 12 L10 17.6"),
            "Right" => Some("M4 12 L19.6 12 M14 6.4 L19.6 12 L14 17.6"),
            _ => None,
        };
        match d {
            Some(d) => {
                let sz = size * 1.02;
                w += sz;
                if draw {
                    let k = sz / 24.0 * cv.s;
                    let ts = Transform::from_row(k, 0.0, 0.0, k, (x - w) * cv.s, cy * cv.s - 12.0 * k);
                    let mut pen = Pen { cv, ts, c };
                    if *p == "Win" {
                        pen.f(d);
                    } else {
                        pen.s(d, 1.9);
                    }
                }
            }
            None => {
                let tw = cv.measure(p, size, W::Regular);
                w += tw + 1.0;
                if draw {
                    cv.text(x - w, baseline, p, size, W::Regular, c, Align::Left);
                }
            }
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths() {
        let b = path("M0 0 L10 0 10 5 L0 5 Z").unwrap().bounds();
        assert_eq!((b.width(), b.height()), (10.0, 5.0));
        assert!(path("M0 x").is_none());
        assert!(path("M2,2 C2,8 8,8 8,2 Z").is_some());
    }
}
