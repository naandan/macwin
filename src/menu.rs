//! macOS-style menus, drawn by us instead of the Win32 popup menu: glass panel, accent
//! highlight, checkmarks, shortcuts in macOS notation and cascading submenus.
//! Menus never take the keyboard focus, so commands still reach the active app.

use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

use crate::gfx::*;
use crate::glass;
use crate::symbols::{shortcut, Sym};
use crate::win::Surface;
use crate::{Env, MenuKind};

const M: f32 = 16.0; // shadow margin
const PAD: f32 = 5.0;
const ROW: f32 = 24.0;
const SEP: f32 = 11.0;
const R: f32 = 10.0;
const FONT: f32 = 13.0;

enum Entry {
    Item { id: usize, text: String, keys: String, checked: bool },
    Sub { text: String, menu: Menu },
    Sep,
}

#[derive(Default)]
pub struct Menu(Vec<Entry>);

impl Menu {
    pub fn new() -> Menu {
        Menu::default()
    }
    /// `text` may carry a shortcut after a tab, e.g. "Copy\tCtrl+C".
    pub fn item(&mut self, id: usize, text: &str, checked: bool) {
        let (t, k) = text.split_once('\t').unwrap_or((text, ""));
        self.0.push(Entry::Item { id, text: t.into(), keys: k.into(), checked });
    }
    pub fn sep(&mut self) {
        self.0.push(Entry::Sep);
    }
    pub fn sub(&mut self, text: &str, menu: Menu) {
        self.0.push(Entry::Sub { text: text.into(), menu });
    }
}

struct Level {
    surf: Surface,
    /// Indices leading from the root menu to this one.
    path: Vec<usize>,
    rows: Vec<Rect>,
    hover: Option<usize>,
    w: f32,
    h: f32,
}

pub struct Popup {
    root: Menu,
    pub kind: MenuKind,
    levels: Vec<Level>,
    /// Ignore the click that opened the menu until the button was released or moved into it.
    opened: Instant,
    sub_since: Option<(usize, usize, Instant)>,
    dirty: bool,
    esc_down: bool,
    look: (u64, bool),
}

/// Where a menu opens (physical pixels).
#[derive(Clone, Copy)]
pub enum Anchor {
    /// Top-left corner here (menu bar).
    Below(i32, i32),
    /// Bottom-left corner here (Dock, context menus near the bottom).
    Above(i32, i32),
}

fn entries<'a>(root: &'a Menu, path: &[usize]) -> &'a [Entry] {
    let mut m = root;
    for &i in path {
        if let Some(Entry::Sub { menu, .. }) = m.0.get(i) {
            m = menu;
        }
    }
    &m.0
}

impl Popup {
    pub fn open(env: &Env, root: Menu, kind: MenuKind, at: Anchor) -> Popup {
        let mut p = Popup {
            root,
            kind,
            levels: Vec::new(),
            opened: Instant::now(),
            sub_since: None,
            dirty: true,
            esc_down: true,
            look: (env.bd_gen, env.dark),
        };
        let mut l = p.level(env, vec![]);
        let s = env.scr.s;
        let (m, h) = ((M * s) as i32, (l.h * s) as i32);
        let (x, y) = match at {
            Anchor::Below(x, y) => (x, y),
            Anchor::Above(x, y) => (x, y - h),
        };
        place(env, &mut l, x - m, y - m);
        p.levels.push(l);
        p.paint(env);
        p
    }

    fn level(&self, env: &Env, path: Vec<usize>) -> Level {
        let items = entries(&self.root, &path);
        let probe = Canvas::new(1.0, 1.0, env.scr.s);
        let mut w: f32 = 140.0;
        let mut rows = Vec::new();
        let mut y = PAD;
        for e in items {
            let (rw, rh) = match e {
                Entry::Item { text, keys, .. } => {
                    let k = if keys.is_empty() { 0.0 } else { 34.0 + shortcut(&mut Canvas::new(1.0, 1.0, env.scr.s), 0.0, 0.0, keys, FONT, WHITE, false) };
                    (probe.measure(text, FONT, W::Regular) + k, ROW)
                }
                Entry::Sub { text, .. } => (probe.measure(text, FONT, W::Regular) + 30.0, ROW),
                Entry::Sep => (0.0, SEP),
            };
            w = w.max(rw + indent(items) + 12.0 + 2.0 * PAD);
            rows.push(Rect::new(PAD, y, 0.0, rh));
            y += rh;
        }
        let h = y + PAD;
        for r in &mut rows {
            r.w = w - 2.0 * PAD;
        }
        let mut surf = Surface::new("MacWin Menu", w + 2.0 * M, h + 2.0 * M, env.scr.s, false);
        surf.resize(w + 2.0 * M, h + 2.0 * M, env.scr.s);
        Level { surf, path, rows, hover: None, w, h }
    }

    pub fn hwnd_level(&self, hwnd: windows::Win32::Foundation::HWND) -> Option<usize> {
        self.levels.iter().position(|l| l.surf.hwnd == hwnd)
    }

    fn locate(&self, p: (i32, i32)) -> Option<(usize, Option<usize>)> {
        for (li, l) in self.levels.iter().enumerate().rev() {
            let (x, y) = l.surf.local(p);
            let (x, y) = (x - M, y - M);
            if Rect::new(0.0, 0.0, l.w, l.h).contains(x, y) {
                return Some((li, l.rows.iter().position(|r| r.contains(x, y))));
            }
        }
        None
    }

    pub fn contains(&self, p: (i32, i32)) -> bool {
        self.locate(p).is_some()
    }

    /// Returns false when the menu should close.
    pub fn tick(&mut self, env: &Env) -> bool {
        let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } as u16 & 0x8000 != 0;
        if esc && !self.esc_down {
            return false;
        }
        self.esc_down = esc;
        if let Some((li, row)) = self.locate(env.cursor) {
            let row = row.filter(|&r| !matches!(entries(&self.root, &self.levels[li].path)[r], Entry::Sep));
            if self.levels[li].hover != row {
                // Leaving towards an open submenu keeps its parent row lit for a moment.
                self.levels[li].hover = row;
                self.dirty = true;
                self.sub_since = row.map(|r| (li, r, Instant::now()));
            }
            // Re-entering a submenu lights the path that leads to it.
            for k in 0..li {
                let want = self.levels[k + 1].path.last().copied();
                if self.levels[k].hover != want {
                    self.levels[k].hover = want;
                    self.dirty = true;
                }
            }
        }
        if let Some((li, r, t)) = self.sub_since {
            if t.elapsed() > Duration::from_millis(110) {
                self.sub_since = None;
                self.open_sub(env, li, r);
            }
        }
        if self.look != (env.bd_gen, env.dark) {
            self.look = (env.bd_gen, env.dark);
            self.dirty = true;
        }
        if self.dirty {
            self.paint(env);
        }
        true
    }

    /// Show row `r` of level `li` as a submenu (or just drop deeper levels).
    fn open_sub(&mut self, env: &Env, li: usize, r: usize) {
        if li >= self.levels.len() {
            return;
        }
        let mut path = self.levels[li].path.clone();
        path.push(r);
        if self.levels.get(li + 1).is_some_and(|l| l.path == path) {
            return;
        }
        self.levels.truncate(li + 1);
        if matches!(entries(&self.root, &self.levels[li].path)[r], Entry::Sub { .. }) {
            let mut l = self.level(env, path);
            let s = env.scr.s;
            let p = &self.levels[li];
            let right = p.surf.x + ((p.w - 2.0) * s) as i32;
            let y = p.surf.y + ((p.rows[r].y - PAD) * s) as i32;
            let x = if right + ((l.w + M) * s) as i32 > env.scr.mon.right { p.surf.x - ((l.w - 2.0) * s) as i32 } else { right };
            place(env, &mut l, x, y);
            self.levels.push(l);
        }
        self.dirty = true;
    }

    /// Mouse button released over a menu: the chosen command, if any.
    pub fn release(&mut self, env: &Env) -> Option<usize> {
        // A quick click on a menu title opens the menu and leaves it open.
        if self.opened.elapsed() < Duration::from_millis(150) {
            return None;
        }
        let (li, row) = self.locate(env.cursor)?;
        let r = row?;
        match &entries(&self.root, &self.levels[li].path)[r] {
            Entry::Item { id, .. } => Some(*id),
            Entry::Sub { .. } => {
                self.open_sub(env, li, r);
                None
            }
            Entry::Sep => None,
        }
    }

    /// For `--snapshot`: light one row and open it if it is a submenu.
    pub fn demo(&mut self, env: &Env, row: usize) -> Vec<(&tiny_skia::Pixmap, i32, i32)> {
        self.levels[0].hover = Some(row);
        self.open_sub(env, 0, row);
        self.paint(env);
        self.levels.iter().map(|l| (&l.surf.cv.pm, l.surf.x, l.surf.y)).collect()
    }

    fn paint(&mut self, env: &Env) {
        self.dirty = false;
        let th = theme(env.dark);
        for li in 0..self.levels.len() {
            let sub_open = self.levels.get(li + 1).and_then(|l| l.path.last().copied());
            let l = &mut self.levels[li];
            let items = entries(&self.root, &l.path);
            let ind = indent(items);
            let origin = (l.surf.x, l.surf.y);
            let hover = l.hover;
            let cv = &mut l.surf.cv;
            cv.clear();
            cv.shadow(M, M, l.w, l.h, R, 13.0, 0.32, 4.0);
            glass::rrect(cv, &env.glass.menus, origin, M, M, l.w, l.h, R, env.dark);
            for (i, (e, r)) in items.iter().zip(&l.rows).enumerate() {
                let (x, y) = (M + r.x, M + r.y);
                let lit = hover == Some(i) || sub_open == Some(i);
                if lit && !matches!(e, Entry::Sep) {
                    cv.rrect(x, y, r.w, r.h, 5.5, accent());
                }
                let fg = if lit { WHITE } else { th.text };
                let dim = if lit { WHITE.alpha(0.85) } else { th.sub };
                let base = y + r.h / 2.0 + 4.6;
                match e {
                    Entry::Item { text, keys, checked, .. } => {
                        if *checked {
                            cv.sym(x + 12.0, y + r.h / 2.0, Sym::Check, 11.0, fg);
                        }
                        cv.text(x + ind, base, text, FONT, W::Regular, fg, Align::Left);
                        if !keys.is_empty() {
                            shortcut(cv, x + r.w - 10.0, base, keys, FONT, dim, true);
                        }
                    }
                    Entry::Sub { text, .. } => {
                        cv.text(x + ind, base, text, FONT, W::Regular, fg, Align::Left);
                        cv.sym(x + r.w - 12.0, y + r.h / 2.0, Sym::ChevronRight, 10.0, fg);
                    }
                    Entry::Sep => cv.rrect(x + 9.0, y + r.h / 2.0 - 0.5, r.w - 18.0, 1.0, 0.0, th.sep),
                }
            }
            l.surf.present(1.0, 0);
        }
    }
}

/// Text indent: menus with checkable items reserve a column for the checkmark.
fn indent(items: &[Entry]) -> f32 {
    if items.iter().any(|e| matches!(e, Entry::Item { checked: true, .. })) {
        22.0
    } else {
        10.0
    }
}

/// Move a level to (x, y) (window corner, physical), kept on the monitor.
fn place(env: &Env, l: &mut Level, x: i32, y: i32) {
    let s = env.scr.s;
    let m = env.scr.mon;
    let pad = ((M - 4.0) * s) as i32;
    let (w, h) = (((l.w + 2.0 * M) * s) as i32, ((l.h + 2.0 * M) * s) as i32);
    l.surf.x = x.min(m.right - w + pad).max(m.left - pad);
    l.surf.y = y.min(m.bottom - h + pad).max(m.top - pad);
}
