//! Launchpad: every installed app on a full-screen grid. Type to search, drag to arrange,
//! right-click to hide apps or change the sorting.

use std::collections::HashMap;
use std::time::Instant;

use tiny_skia::Pixmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::apps::{self, AppInfo};
use crate::config::LaunchpadCfg;
use crate::gfx::*;
use crate::glass;
use crate::pager::Pager;
use crate::symbols::Sym;
use crate::textfield::TextField;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

const COLS: usize = 7;
const ROWS: usize = 5;
const PER: usize = COLS * ROWS;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    /// Index into the visible list.
    App(usize),
    Page(usize),
    Field,
}

struct Drag {
    from: usize,
    down: (f32, f32),
    at: (f32, f32),
    active: bool,
    edge: Option<Instant>,
}

pub struct Launchpad {
    pub surf: Surface,
    bg: Pixmap,
    field: TextField,
    list: Vec<AppInfo>,
    gen: u64,
    cfg: LaunchpadCfg,
    pager: Pager,
    /// Drawn pages: (page, what it shows, picture).
    cache: Vec<(usize, String, Canvas)>,
    /// Bumped when the list changes.
    rev: u32,
    /// Icons on their way to a new cell: distance left to go.
    shifts: HashMap<String, (f32, f32)>,
    sel: Option<usize>,
    hits: Vec<(Rect, Hit)>,
    pressed: Option<Hit>,
    /// The button went down on empty space.
    armed: bool,
    hover: Option<Hit>,
    drag: Option<Drag>,
    key: String,
    t: f32,
    closing: bool,
    start: Instant,
    w: f32,
    h: f32,
    bd_gen: u64,
    /// App the context menu was opened on.
    pub menu_id: Option<String>,
}

/// Visible apps in the order the user wants.
pub fn arrange(all: Vec<AppInfo>, cfg: &LaunchpadCfg, used: &HashMap<String, u32>, query: &str) -> Vec<AppInfo> {
    let mut v: Vec<AppInfo> = all.into_iter().filter(|a| !cfg.hidden.contains(&a.id)).collect();
    if !query.trim().is_empty() {
        // A search also finds system apps: whoever types the name wants it.
        let mut s: Vec<(u32, u32, AppInfo)> = v
            .into_iter()
            .filter_map(|a| Some((apps::score(&a.name, query)? + a.system as u32 * 3, u32::MAX - used.get(&a.id).copied().unwrap_or(0), a)))
            .collect();
        s.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        return s.into_iter().map(|x| x.2).collect();
    }
    v.retain(|a| !(cfg.hide_system && a.system));
    v.sort_by_key(|a| a.name.to_lowercase());
    match cfg.sort.as_str() {
        "used" => v.sort_by_key(|a| std::cmp::Reverse(used.get(&a.id).copied().unwrap_or(0))),
        // New apps go last.
        "custom" => v.sort_by_key(|a| cfg.order.iter().position(|o| *o == a.id).unwrap_or(usize::MAX)),
        _ => {}
    }
    v
}

impl Launchpad {
    pub fn new(env: &Env) -> Launchpad {
        let (s, m) = (env.scr.s, env.scr.mon);
        let (w, h) = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let mut surf = Surface::window("MacWin Launchpad", w, h, s, true);
        surf.resize(w, h, s);
        surf.x = m.left;
        surf.y = m.top;
        let bg = surf.cv.pm.clone();
        let mut l = Launchpad {
            surf,
            bg,
            field: TextField::default(),
            list: Vec::new(),
            gen: 0,
            cfg: env.cfg.launchpad.clone(),
            pager: Pager::new(1),
            cache: Vec::new(),
            rev: 0,
            shifts: HashMap::new(),
            sel: None,
            hits: Vec::new(),
            pressed: None,
            armed: false,
            hover: None,
            drag: None,
            key: String::new(),
            t: 0.0,
            closing: false,
            start: Instant::now(),
            w,
            h,
            bd_gen: env.bd_gen,
            menu_id: None,
        };
        l.background(env);
        l.refill(env);
        l
    }

    /// The blurred wallpaper costs the most, so it is drawn once.
    fn background(&mut self, env: &Env) {
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        if let Some(p) = rrect_path(0.0, 0.0, self.w, self.h, 0.0) {
            let m = glass::Material { bd: env.glass.cc.bd.clone(), opacity: 0.38 };
            glass::fill(cv, &m, origin, &p, true, 1.0);
        }
        self.bg = cv.pm.clone();
    }

    fn refill(&mut self, env: &Env) {
        self.gen = env.apps.gen();
        self.cfg = env.cfg.launchpad.clone();
        self.list = arrange(env.apps.get(), &self.cfg, &env.used, &self.field.text);
        self.pager.set_len(self.pages());
        self.rev += 1;
        self.shifts.clear();
        self.key.clear();
    }

    fn pages(&self) -> usize {
        self.list.len().div_ceil(PER).max(1)
    }

    pub fn state(&self) -> String {
        format!("launchpad shown={} pages={} names={:?}\n", self.list.len(), self.pages(), self.list.iter().map(|a| &a.name).collect::<Vec<_>>())
    }

    pub fn close(&mut self) {
        self.closing = true;
    }

    fn icon_size(&self) -> f32 {
        // Small screens: whatever fits a row with its label.
        self.cfg.icon_size.clamp(48.0, 128.0).min((self.h - 270.0) / ROWS as f32 - 34.0).max(32.0)
    }

    /// Cell of the i-th app relative to its page.
    fn cell(&self, i: usize) -> Rect {
        let i = i % PER;
        let gw = (self.w - 200.0).min(self.icon_size() * 2.15 * COLS as f32);
        let (top, bottom) = (110.0, 140.0);
        let (cw, ch) = (gw / COLS as f32, (self.h - top - bottom) / ROWS as f32);
        Rect::new((self.w - gw) / 2.0 + (i % COLS) as f32 * cw, top + (i / COLS) as f32 * ch, cw, ch)
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        // Something else took the focus.
        if self.start.elapsed().as_millis() > 500 && util::foreground() != self.surf.hwnd {
            self.closing = true;
        }
        let mut moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, if self.closing { 22.0 } else { 14.0 });
        if self.closing && self.t < 0.03 {
            return false;
        }
        if env.bd_gen != self.bd_gen {
            self.bd_gen = env.bd_gen;
            self.background(env);
            self.key.clear();
        }
        if self.gen != env.apps.gen() || (self.cfg != env.cfg.launchpad && self.drag.is_none()) {
            self.refill(env);
        }
        moving |= self.pager.step(dt);
        if !self.shifts.is_empty() {
            self.shifts.retain(|_, d| {
                let k = (-16.0 * dt).exp();
                *d = (d.0 * k, d.1 * k);
                d.0.abs() + d.1.abs() > 0.4
            });
            self.rev += 1;
            moving = true;
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hit(lx, ly);
        self.drag_tick();
        let blink = self.start.elapsed().as_millis() / 530 % 2 == 0;
        let key = format!("{}{:?}{:?}{:?}{}{:?}", self.field.text, self.sel, self.hover, self.pressed, blink, self.drag.as_ref().map(|d| d.at));
        if key != self.key || moving {
            self.key = key;
            self.show(blink);
        } else {
            // Nothing to do: get the neighbours ready, so turning a page starts at once.
            let p = self.pager.page;
            let next = [p + 1, p.wrapping_sub(1)].into_iter().find(|&n| n < self.pages() && !self.cache.iter().any(|c| c.0 == n && c.1 == self.page_key(n)));
            if let Some(n) = next.filter(|_| self.t > 0.99) {
                self.draw_page(n);
            }
        }
        true
    }

    /// Live rearranging while an icon is dragged; at the screen's edge pages turn.
    fn drag_tick(&mut self) {
        let Some(d) = &mut self.drag else { return };
        if !d.active {
            return;
        }
        let (x, y) = d.at;
        let dir = if x < 50.0 { -1 } else if x > self.w - 50.0 { 1 } else { 0 };
        if dir == 0 {
            d.edge = None;
        } else if d.edge.get_or_insert_with(Instant::now).elapsed().as_millis() > 500 {
            d.edge = None;
            self.pager.flip(dir);
            return;
        }
        let from = d.from;
        if (self.pager.pos - self.pager.page as f32).abs() > 0.02 {
            return;
        }
        let first = self.pager.page * PER;
        let to = (first..(first + PER).min(self.list.len())).find(|&i| self.cell(i).contains(x, y));
        if let Some(to) = to.filter(|t| *t != from) {
            // The icons in between make room.
            let (lo, hi) = (from.min(to), from.max(to));
            let old: Vec<(String, usize)> = (lo..=hi).filter(|i| *i != from).map(|i| (self.list[i].id.clone(), i)).collect();
            let a = self.list.remove(from);
            self.list.insert(to, a);
            for (id, i) in old {
                let new = if to > from { i - 1 } else { i + 1 };
                if new / PER == i / PER {
                    let (a, b) = (self.cell(i), self.cell(new));
                    let d = self.shifts.entry(id).or_default();
                    *d = (d.0 + a.x - b.x, d.1 + a.y - b.y);
                }
            }
            self.rev += 1;
            if let Some(d) = &mut self.drag {
                d.from = to;
            }
        }
    }

    pub fn snapshot(&mut self) -> &Pixmap {
        self.paint(true);
        let p = self.pager.page;
        self.draw_page(p);
        if let Some(c) = self.cache.iter().find(|c| c.0 == p) {
            for l in [&c.2.pm, &self.surf.cv.pm] {
                self.bg.draw_pixmap(0, 0, l.as_ref(), &Default::default(), Default::default(), None);
            }
        }
        &self.bg
    }

    fn hit(&self, lx: f32, ly: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
    }

    fn open(&mut self, env: &mut Env, i: usize) {
        if let Some(a) = self.list.get(i) {
            env.actions.push(Action::LaunchApp(a.id.clone()));
            self.closing = true;
        }
    }

    fn searched(&mut self, env: &Env) {
        self.pager.jump(0);
        self.refill(env);
        self.sel = (!self.field.text.trim().is_empty() && !self.list.is_empty()).then_some(0);
        self.start = Instant::now();
    }

    pub fn char(&mut self, env: &Env, c: char) {
        if self.field.char(c) {
            self.searched(env);
        }
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        let last = self.list.len().saturating_sub(1);
        let step = |s: &mut Self, d: i32| {
            s.sel = Some(match s.sel {
                None => s.pager.page * PER,
                Some(i) => (i as i32 + d).clamp(0, last as i32) as usize,
            });
            s.pager.go(s.sel.unwrap() / PER);
        };
        match k {
            VK_ESCAPE if self.field.text.is_empty() => self.closing = true,
            VK_ESCAPE => {
                self.field.set("");
                self.searched(env);
            }
            VK_RETURN => {
                if let Some(i) = self.sel {
                    self.open(env, i);
                }
            }
            VK_LEFT => step(self, -1),
            VK_RIGHT => step(self, 1),
            VK_UP => step(self, -(COLS as i32)),
            VK_DOWN => step(self, COLS as i32),
            VK_PRIOR => self.pager.flip(-1),
            VK_NEXT => self.pager.flip(1),
            k => {
                if self.field.key(k) {
                    self.searched(env);
                }
            }
        }
    }

    pub fn wheel(&mut self, delta: i32) {
        self.pager.wheel(delta);
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        let hit = self.hit(lx, ly);
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = hit;
                self.armed = hit.is_none();
                if let Some(Hit::App(i)) = hit {
                    self.drag = Some(Drag { from: i, down: (lx, ly), at: (lx, ly), active: false, edge: None });
                }
                if hit.is_none() {
                    // Empty space: swipe between pages.
                    self.pager.grab(lx / self.w);
                }
                unsafe {
                    SetCapture(self.surf.hwnd);
                }
            }
            WM_MOUSEMOVE => {
                self.pager.drag_to(lx / self.w);
                let searching = !self.field.text.trim().is_empty();
                if let Some(d) = &mut self.drag {
                    d.at = (lx, ly);
                    if !d.active && (lx - d.down.0).hypot(ly - d.down.1) > 8.0 && !searching {
                        d.active = true;
                        self.pressed = None;
                        self.sel = None;
                    }
                }
            }
            WM_LBUTTONUP => {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let swiped = self.pager.release() * self.w > 6.0;
                match self.drag.take().filter(|d| d.active) {
                    Some(d) if ly > self.h - 100.0 => {
                        // Dropped on the Dock.
                        if let Some(a) = self.list.get(d.from) {
                            env.actions.push(Action::AddApps(vec![a.entry()]));
                        }
                        self.refill(env);
                    }
                    Some(_) => {
                        let mut c = env.cfg.clone();
                        c.launchpad.sort = "custom".into();
                        c.launchpad.order = self.list.iter().map(|a| a.id.clone()).collect();
                        self.cfg = c.launchpad.clone();
                        env.actions.push(Action::Config(Box::new(c), true));
                    }
                    None => match hit {
                        Some(Hit::App(i)) if self.pressed == hit => self.open(env, i),
                        Some(Hit::Page(p)) => self.pager.go(p),
                        None if self.armed && !swiped => self.closing = true,
                        _ => {}
                    },
                }
                self.pressed = None;
                self.armed = false;
                self.key.clear();
            }
            WM_RBUTTONUP => {
                self.menu_id = match hit {
                    Some(Hit::App(i)) => self.list.get(i).map(|a| a.id.clone()),
                    _ => None,
                };
                env.actions.push(Action::ShowMenu(MenuKind::Launchpad));
            }
            _ => {}
        }
    }

    /// Everything that changes how page `n` looks.
    fn page_key(&self, n: usize) -> String {
        let on = |i: Option<usize>| i.filter(|i| i / PER == n);
        let pressed = match self.pressed {
            Some(Hit::App(i)) => Some(i),
            _ => None,
        };
        let dragged = self.drag.as_ref().filter(|d| d.active).map(|d| d.from);
        format!("{}{:?}{:?}{:?}", self.rev, on(self.sel), on(pressed), on(dragged))
    }

    /// Draw page `n` into the cache, unless it is there already.
    fn draw_page(&mut self, n: usize) {
        let key = self.page_key(n);
        let old = self.cache.iter().position(|c| c.0 == n);
        if old.is_some_and(|i| self.cache[i].1 == key) {
            return;
        }
        // Reuse a picture: this page's old one, else the page furthest away.
        let mut cv = match old {
            Some(i) => self.cache.remove(i).2,
            None if self.cache.len() >= 3 => {
                let far = (0..self.cache.len()).max_by_key(|&i| self.cache[i].0.abs_diff(n)).unwrap();
                self.cache.remove(far).2
            }
            None => Canvas::new(self.w, self.h, self.surf.cv.s),
        };
        cv.clear();
        let sz = self.icon_size();
        let dragged = self.drag.as_ref().filter(|d| d.active).map(|d| d.from);
        for (i, a) in self.list.iter().enumerate().skip(n * PER).take(PER) {
            if dragged == Some(i) {
                continue;
            }
            let c = self.cell(i);
            let (dx, dy) = self.shifts.get(&a.id).copied().unwrap_or_default();
            let (cx, y) = (c.x + c.w / 2.0 + dx, c.y + (c.h - sz - 24.0) / 2.0 + dy);
            if self.sel == Some(i) {
                cv.rrect(cx - sz / 2.0 - 10.0, y - 8.0, sz + 20.0, sz + 40.0, 14.0, WHITE.alpha(0.17));
            }
            app_icon(&mut cv, a, cx - sz / 2.0, y, sz, self.pressed == Some(Hit::App(i)));
            let name = cv.elide(&a.name, 12.5, W::Regular, c.w - 14.0);
            cv.text(cx, y + sz + 21.0, &name, 12.5, W::Regular, BLACK.alpha(0.35), Align::Center);
            cv.text(cx, y + sz + 20.0, &name, 12.5, W::Regular, WHITE, Align::Center);
        }
        self.cache.push((n, key, cv));
    }

    fn show(&mut self, blink: bool) {
        self.paint(blink);
        let first = self.pager.pos.floor().max(0.0) as usize;
        let pages: Vec<usize> = [first, first + 1].into_iter().filter(|&n| n < self.pages() && (n as f32 - self.pager.pos).abs() < 1.0).collect();
        for &n in &pages {
            self.draw_page(n);
        }
        let w = self.surf.cv.pm.width() as f32;
        let layers: Vec<(&Pixmap, i32)> = self
            .cache
            .iter()
            .filter(|c| pages.contains(&c.0))
            .map(|c| (&c.2.pm, ((c.0 as f32 - self.pager.pos) * w).round() as i32))
            .collect();
        self.surf.present_layers(&self.bg, &layers, self.t);
    }

    /// What stays put while pages slide: search field, dots and the dragged icon.
    fn paint(&mut self, blink: bool) {
        let sz = self.icon_size();
        let (w, h) = (self.w, self.h);
        let mut hits = Vec::new();
        let page = self.pager.page;
        let cells: Vec<(usize, Rect)> =
            if self.pager.settled() { (page * PER..((page + 1) * PER).min(self.list.len())).map(|i| (i, self.cell(i))).collect() } else { vec![] };
        let cv = &mut self.surf.cv;
        cv.clear();

        // Search field
        let f = Rect::new(w / 2.0 - 130.0, 46.0, 260.0, 32.0);
        cv.rrect(f.x, f.y, f.w, f.h, 9.0, WHITE.alpha(0.13));
        cv.rrect_stroke(f.x + 0.5, f.y + 0.5, f.w - 1.0, f.h - 1.0, 8.5, 1.0, WHITE.alpha(0.22));
        cv.sym(f.x + 17.0, f.y + 16.0, Sym::Search, 14.0, WHITE.alpha(0.7));
        self.field.paint(cv, f.x + 31.0, f.y + 21.0, f.w - 44.0, 13.5, "Search", WHITE, WHITE.alpha(0.6), blink);
        hits.push((f, Hit::Field));
        for (i, c) in cells {
            let (cx, y) = (c.x + c.w / 2.0, c.y + (c.h - sz - 24.0) / 2.0);
            hits.push((Rect::new(cx - sz / 2.0 - 8.0, y - 6.0, sz + 16.0, sz + 32.0), Hit::App(i)));
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.active) {
            let s2 = sz * 1.12;
            app_icon(cv, &self.list[d.from], d.at.0 - s2 / 2.0, d.at.1 - s2 / 2.0, s2, false);
        }
        if self.list.is_empty() {
            let t = if self.field.text.trim().is_empty() { "Reading your apps…" } else { "No Results" };
            cv.text(w / 2.0, h / 2.0, t, 20.0, W::Semibold, WHITE.alpha(0.7), Align::Center);
        }
        let n = self.list.len().div_ceil(PER).max(1);
        if n > 1 {
            for p in 0..n {
                let x = w / 2.0 + (p as f32 - (n - 1) as f32 / 2.0) * 18.0;
                // The highlight glides along with the pages.
                let near = (1.0 - (p as f32 - self.pager.pos).abs()).clamp(0.0, 1.0);
                cv.circle(x, h - 118.0, 3.6, WHITE.alpha(0.35 + 0.6 * near));
                hits.push((Rect::new(x - 9.0, h - 128.0, 18.0, 20.0), Hit::Page(p)));
            }
        }
        self.hits = hits;
    }
}

fn app_icon(cv: &mut Canvas, a: &AppInfo, x: f32, y: f32, sz: f32, pressed: bool) {
    match &a.icon {
        Some(i) => {
            cv.icon(i, x, y, sz, 1.0);
            if pressed {
                if let Some(p) = squircle_path(x, y, sz, sz) {
                    cv.fill(&p, BLACK.alpha(0.35));
                }
            }
        }
        None => cv.rrect(x, y, sz, sz, sz * 0.23, WHITE.alpha(0.12)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(n: &str, system: bool) -> AppInfo {
        AppInfo { name: n.into(), id: n.into(), target: None, system, icon: None }
    }

    #[test]
    fn sorting_and_hiding() {
        let all = vec![a("Beta", false), a("alpha", false), a("Tool", true), a("Gamma", false)];
        let names = |c: &LaunchpadCfg, q: &str| -> Vec<String> {
            let used = HashMap::from([("Gamma".to_string(), 5)]);
            arrange(all.clone(), c, &used, q).into_iter().map(|a| a.name).collect()
        };
        let mut c = LaunchpadCfg::default();
        assert_eq!(names(&c, ""), ["alpha", "Beta", "Gamma"]);
        c.hide_system = false;
        c.sort = "used".into();
        assert_eq!(names(&c, ""), ["Gamma", "alpha", "Beta", "Tool"]);
        c.sort = "custom".into();
        c.order = vec!["Tool".into(), "Beta".into()];
        c.hidden = vec!["alpha".into()];
        assert_eq!(names(&c, ""), ["Tool", "Beta", "Gamma"]);
        c.hide_system = true;
        assert_eq!(names(&c, "too"), ["Tool"]);
    }
}
