//! Mission Control: every open window side by side, live, with the virtual desktops above.

use std::time::Instant;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::*;
use crate::glass;
use crate::layer::Layer;
use crate::symbols::Sym;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env};

/// Room under a window for its title.
const LABEL: f32 = 34.0;
const GAP: f32 = 26.0;
const CARD: (f32, f32) = (132.0, 60.0);

/// An open window, for Mission Control and the app switcher.
pub struct Open {
    pub hwnd: HWND,
    pub title: String,
    pub icon: Icon,
    pub badge: Option<Icon>,
    /// Visible frame (physical).
    pub frame: RECT,
}

struct Card {
    win: Open,
    thumb: isize,
    from: Rect,
    to: Rect,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Window(usize),
    Space(usize),
    NewSpace,
}

pub struct Mission {
    pub surf: Surface,
    layer: Option<Layer>,
    cards: Vec<Card>,
    /// Names of the virtual desktops, and the one on screen.
    spaces: (Vec<String>, usize),
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    /// Window picked with the keyboard.
    sel: Option<usize>,
    mouse: (i32, i32),
    key: String,
    t: f32,
    closing: bool,
    start: Instant,
    w: f32,
}

/// Places windows of the given sizes in rows, all at the same scale and as large as they fit.
/// `at` are their centres: neighbours stay neighbours.
fn arrange(at: &[(f32, f32)], size: &[(f32, f32)], area: Rect) -> Vec<Rect> {
    let n = size.len();
    if n == 0 {
        return vec![];
    }
    let mut by_y: Vec<usize> = (0..n).collect();
    by_y.sort_by(|a, b| at[*a].1.total_cmp(&at[*b].1));
    let mut best: (f32, Vec<Vec<usize>>) = (0.0, vec![]);
    for rows in 1..=n.min(5) {
        let mut split: Vec<Vec<usize>> = (0..rows).map(|r| by_y[r * n / rows..(r + 1) * n / rows].to_vec()).collect();
        for r in &mut split {
            r.sort_by(|a, b| at[*a].0.total_cmp(&at[*b].0));
        }
        let high: f32 = split.iter().map(|r| r.iter().map(|i| size[*i].1).fold(0.0, f32::max)).sum();
        let mut k = (area.h - rows as f32 * LABEL - (rows - 1) as f32 * GAP) / high;
        for r in &split {
            k = k.min((area.w - (r.len() - 1) as f32 * GAP) / r.iter().map(|i| size[*i].0).sum::<f32>());
        }
        if k > best.0 {
            best = (k, split);
        }
    }
    let k = best.0.min(0.86);
    let rows = best.1;
    let highs: Vec<f32> = rows.iter().map(|r| r.iter().map(|i| size[*i].1 * k).fold(0.0, f32::max)).collect();
    let total: f32 = highs.iter().map(|h| h + LABEL).sum::<f32>() + rows.len().saturating_sub(1) as f32 * GAP;
    let mut out = vec![Rect::default(); n];
    let mut y = area.y + (area.h - total) / 2.0;
    for (r, h) in rows.iter().zip(highs) {
        let w: f32 = r.iter().map(|i| size[*i].0 * k).sum::<f32>() + (r.len() - 1) as f32 * GAP;
        let mut x = area.x + (area.w - w) / 2.0;
        for i in r {
            let (iw, ih) = (size[*i].0 * k, size[*i].1 * k);
            out[*i] = Rect::new(x, y + (h - ih) / 2.0, iw, ih);
            x += iw + GAP;
        }
        y += h + LABEL + GAP;
    }
    out
}

fn mix(a: Rect, b: Rect, t: f32) -> Rect {
    let m = |a: f32, b: f32| a + (b - a) * t;
    Rect::new(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w), m(a.h, b.h))
}

impl Mission {
    /// `wins` front to back.
    pub fn new(env: &Env, wins: Vec<Open>, spaces: (Vec<String>, usize), live: bool) -> Mission {
        let (s, m) = (env.scr.s, env.scr.mon);
        let (w, h) = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let mut surf = Surface::window("MacWin Mission Control", w, h, s, true);
        surf.resize(w, h, s);
        (surf.x, surf.y) = (m.left, m.top);
        let frames: Vec<Rect> = wins
            .iter()
            .map(|o| Rect::new((o.frame.left - m.left) as f32 / s, (o.frame.top - m.top) as f32 / s, (o.frame.right - o.frame.left) as f32 / s, (o.frame.bottom - o.frame.top) as f32 / s))
            .collect();
        let top = env.mb_h + CARD.1 + 42.0;
        let bottom = env.cfg.dock.icon_size + 44.0;
        let area = Rect::new(48.0, top, w - 96.0, h - top - bottom);
        let at: Vec<_> = frames.iter().map(|f| (f.x + f.w / 2.0, f.y + f.h / 2.0)).collect();
        let size: Vec<_> = frames.iter().map(|f| (f.w.max(40.0), f.h.max(40.0))).collect();
        let to = arrange(&at, &size, area);
        let mut layer = if live { Layer::new() } else { None };
        // Back to front: later pictures cover earlier ones.
        let mut cards: Vec<Card> = Vec::new();
        for (i, win) in wins.into_iter().enumerate().rev() {
            let thumb = layer.as_mut().and_then(|l| l.add(win.hwnd)).unwrap_or(0);
            cards.push(Card { win, thumb, from: frames[i], to: to[i] });
        }
        let m = Mission {
            surf,
            layer,
            cards,
            spaces,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            sel: None,
            mouse: env.cursor,
            key: String::new(),
            t: 0.0,
            closing: false,
            start: Instant::now(),
            w,
        };
        m.move_thumbs(0.0);
        m
    }

    /// Take the keyboard; the pictures go above our own window.
    pub fn open(&self, env: &Env) {
        unsafe { util::bring_front(self.surf.hwnd) };
        if let Some(l) = &self.layer {
            l.place(env.scr.mon);
        }
    }

    pub fn close(&mut self) {
        self.closing = true;
    }

    pub fn state(&self) -> String {
        let s = self.surf.cv.s;
        let mut o = format!("mission windows={} spaces={:?}\n", self.cards.len(), self.spaces);
        for c in &self.cards {
            o += &format!("mission {:?} at={},{}\n", c.win.title, self.surf.x + ((c.to.x + c.to.w / 2.0) * s) as i32, self.surf.y + ((c.to.y + c.to.h / 2.0) * s) as i32);
        }
        o
    }

    fn move_thumbs(&self, t: f32) {
        let Some(l) = &self.layer else { return };
        let e = t * t * (3.0 - 2.0 * t);
        for c in &self.cards {
            let r = mix(c.from, c.to, e);
            let s = self.surf.cv.s;
            let px = |v: f32| (v * s).round() as i32;
            l.set(c.thumb, RECT { left: px(r.x), top: px(r.y), right: px(r.x + r.w), bottom: px(r.y + r.h) });
        }
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        if self.start.elapsed().as_millis() > 500 && util::foreground() != self.surf.hwnd {
            self.closing = true;
        }
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 13.0);
        if self.closing && self.t < 0.015 {
            return false;
        }
        if env.cursor != self.mouse {
            self.mouse = env.cursor;
            let (lx, ly) = self.surf.local(env.cursor);
            self.hover = self.hit(lx, ly);
            if let Some(Hit::Window(i)) = self.hover {
                self.sel = Some(i);
            }
        }
        let key = format!("{:?}{:?}{:?}{}{}", self.hover, self.sel, self.pressed, env.bd_gen, env.dark);
        let changed = key != self.key;
        if changed {
            self.key = key;
            self.paint(env);
        }
        if changed || moving {
            self.surf.present(self.t, 0);
            self.move_thumbs(self.t);
        }
        true
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.sel = Some(0);
        self.paint(env);
        // No live pictures here: stand-ins.
        for c in &self.cards {
            self.surf.cv.rrect(c.to.x, c.to.y, c.to.w, c.to.h, 8.0, if env.dark { Rgba(44, 44, 48, 255) } else { WHITE });
        }
        &self.surf.cv.pm
    }

    fn hit(&self, lx: f32, ly: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|h| h.1)
    }

    fn run(&mut self, env: &mut Env, h: Hit) {
        self.closing = true;
        match h {
            Hit::Window(i) => {
                if let Some(c) = self.cards.get_mut(i) {
                    // On top of the others on its way back.
                    if let Some(id) = self.layer.as_mut().and_then(|l| l.lift(c.thumb, c.win.hwnd)) {
                        c.thumb = id;
                    }
                    unsafe { util::bring_front(c.win.hwnd) };
                }
            }
            Hit::Space(i) => {
                let n = i as i32 - self.spaces.1 as i32;
                for _ in 0..n.abs() {
                    env.actions.push(Action::Keys(vec![VK_LCONTROL, VK_LWIN], if n > 0 { VK_RIGHT } else { VK_LEFT }));
                }
            }
            Hit::NewSpace => env.actions.push(Action::Keys(vec![VK_LCONTROL, VK_LWIN], VK_D)),
        }
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        let n = self.cards.len();
        match k {
            VK_ESCAPE => self.closing = true,
            VK_RETURN | VK_SPACE => match self.sel {
                Some(i) => self.run(env, Hit::Window(i)),
                None => self.closing = true,
            },
            VK_TAB if n > 0 => self.sel = Some(self.sel.map_or(n - 1, |i| (i + n - 1) % n)),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if n > 0 => {
                let Some(i) = self.sel else {
                    self.sel = Some(n - 1);
                    return;
                };
                let mid = |c: &Card| (c.to.x + c.to.w / 2.0, c.to.y + c.to.h / 2.0);
                let a = mid(&self.cards[i]);
                // Closest one in that direction; sideways distance counts double.
                self.sel = (0..n)
                    .filter_map(|j| {
                        let b = mid(&self.cards[j]);
                        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                        let (along, side) = match k {
                            VK_LEFT => (-dx, dy),
                            VK_RIGHT => (dx, dy),
                            VK_UP => (-dy, dx),
                            _ => (dy, dx),
                        };
                        (along > 1.0).then_some((j, along + 2.0 * side.abs()))
                    })
                    .min_by(|x, y| x.1.total_cmp(&y.1))
                    .map(|x| x.0)
                    .or(Some(i));
            }
            _ => {}
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        match msg {
            WM_LBUTTONDOWN => self.pressed = self.hit(lx, ly),
            WM_LBUTTONUP => {
                let h = self.hit(lx, ly);
                match h.filter(|_| h == self.pressed) {
                    Some(h) => self.run(env, h),
                    None if h.is_none() && self.pressed.is_none() => self.closing = true,
                    None => {}
                }
                self.pressed = None;
            }
            // Middle click closes a window, as on browser tabs.
            WM_MBUTTONUP => {
                if let Some(Hit::Window(i)) = self.hit(lx, ly) {
                    util::close_window(self.cards[i].win.hwnd);
                    self.closing = true;
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, env: &Env) {
        let origin = (self.surf.x, self.surf.y);
        let (w, h) = (self.w, self.surf.cv.pm.height() as f32 / self.surf.cv.s);
        let mut hits = Vec::new();
        let cv = &mut self.surf.cv;
        cv.clear();
        if let Some(p) = rrect_path(0.0, 0.0, w, h, 0.0) {
            glass::fill(cv, &glass::Material { bd: env.glass.cc.bd.clone(), opacity: 0.3 }, origin, &p, true, 1.0);
        }

        // Desktops
        let n = self.spaces.0.len();
        let total = n as f32 * CARD.0 + (n.max(1) - 1) as f32 * 14.0;
        let y = env.mb_h + 14.0;
        let mut x = (w - total) / 2.0;
        for (i, name) in self.spaces.0.iter().enumerate() {
            let r = Rect::new(x, y, CARD.0, CARD.1);
            let on = i == self.spaces.1;
            cv.rrect(r.x, r.y, r.w, r.h, 10.0, WHITE.alpha(if on { 0.24 } else if self.hover == Some(Hit::Space(i)) { 0.18 } else { 0.1 }));
            if on {
                cv.rrect_stroke(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0, 9.0, 2.0, WHITE.alpha(0.85));
            }
            let name = cv.elide(name, 12.5, W::Semibold, r.w - 16.0);
            cv.text(r.x + r.w / 2.0, r.y + r.h / 2.0 + 4.5, &name, 12.5, W::Semibold, WHITE.alpha(if on { 1.0 } else { 0.8 }), Align::Center);
            hits.push((r, Hit::Space(i)));
            x += CARD.0 + 14.0;
        }
        if n > 0 {
            let r = Rect::new(x + 4.0, y + CARD.1 / 2.0 - 17.0, 34.0, 34.0);
            cv.circle(r.x + 17.0, r.y + 17.0, 17.0, WHITE.alpha(if self.hover == Some(Hit::NewSpace) { 0.24 } else { 0.12 }));
            cv.line(r.x + 11.0, r.y + 17.0, r.x + 23.0, r.y + 17.0, 2.0, WHITE);
            cv.line(r.x + 17.0, r.y + 11.0, r.x + 17.0, r.y + 23.0, 2.0, WHITE);
            hits.push((r, Hit::NewSpace));
        }

        for (i, c) in self.cards.iter().enumerate() {
            let r = c.to;
            if self.sel == Some(i) {
                cv.rrect(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + 10.0, 11.0, accent());
            } else {
                cv.shadow(r.x, r.y, r.w, r.h, 8.0, 16.0, 0.35, 5.0);
            }
            // Waits for the live picture.
            cv.rrect(r.x, r.y, r.w, r.h, 8.0, BLACK.alpha(0.25));
            let room = r.w.max(110.0);
            let t = cv.elide(&c.win.title, 12.5, W::Semibold, room - 26.0);
            let tw = cv.measure(&t, 12.5, W::Semibold) + 24.0;
            let (tx, ty) = (r.x + (r.w - tw) / 2.0, r.y + r.h + 9.0);
            cv.icon(&c.win.icon, tx, ty, 18.0, 1.0);
            if let Some(b) = &c.win.badge {
                cv.icon(b, tx + 10.0, ty + 10.0, 10.0, 1.0);
            }
            cv.text(tx + 24.0, ty + 13.6, &t, 12.5, W::Semibold, WHITE, Align::Left);
            hits.push((Rect::new(r.x - 5.0, r.y - 5.0, r.w + 10.0, r.h + LABEL), Hit::Window(i)));
        }
        if self.cards.is_empty() {
            cv.sym(w / 2.0, h / 2.0 - 26.0, Sym::Widgets, 40.0, WHITE.alpha(0.6));
            cv.text(w / 2.0, h / 2.0 + 20.0, "No Open Windows", 20.0, W::Semibold, WHITE.alpha(0.7), Align::Center);
        }
        self.hits = hits;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fit_without_overlap() {
        let area = Rect::new(48.0, 120.0, 1400.0, 700.0);
        for n in 1..=14usize {
            let size: Vec<_> = (0..n).map(|i| [(1200.0, 800.0), (500.0, 900.0), (1536.0, 830.0), (320.0, 240.0)][i % 4]).collect();
            let at: Vec<_> = (0..n).map(|i| ((i * 137 % 900) as f32, (i * 61 % 500) as f32)).collect();
            let r = arrange(&at, &size, area);
            for (i, a) in r.iter().enumerate() {
                assert!(a.w > 20.0 && a.x >= area.x - 0.5 && a.x + a.w <= area.x + area.w + 0.5, "{n}: {i}");
                assert!(a.y >= area.y - 0.5 && a.y + a.h + LABEL <= area.y + area.h + 0.5, "{n}: {i}");
                assert!((a.w / a.h - size[i].0 / size[i].1).abs() < 0.01);
                for b in &r[i + 1..] {
                    assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, "{n}");
                }
            }
        }
    }
}
