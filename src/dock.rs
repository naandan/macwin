//! macOS-style Dock: squircle icon tiles, magnification, running indicators, running
//! (unpinned) apps section, bounce on launch, labels, Launchpad, drag-and-drop to add apps.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Instant;

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_LWIN};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{self, AppEntry, Config};
use crate::gfx::*;
use crate::glass;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

pub const PAD: f32 = 7.0;
const GAP: f32 = 6.0;
const SEP_W: f32 = 13.0;
const LABEL_H: f32 = 46.0;
pub const BOTTOM: f32 = 6.0;
const ICON_PX: i32 = 192;

/// Processes never shown as "running apps".
const IGNORED: [&str; 6] =
    ["macwin.exe", "applicationframehost.exe", "textinputhost.exe", "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe"];

#[derive(Clone, PartialEq)]
pub enum Kind {
    App(usize),
    Running { path: String },
    Launchpad,
    Sep,
    Control,
    Trash,
}

#[derive(Clone)]
struct Item {
    kind: Kind,
    name: String,
    icon: Option<Pixmap>,
    /// Draw the icon on a squircle tile (Windows icons in "mac" style).
    tile: bool,
    process: Option<String>,
    running: bool,
    launched: Option<Instant>,
}

impl Item {
    fn simple(kind: Kind, name: &str, icon: Option<Pixmap>) -> Item {
        Item { kind, name: name.into(), icon, tile: false, process: None, running: false, launched: None }
    }
}

pub struct Dock {
    pub surf: Surface,
    cfg: Config,
    items: Vec<Item>,
    icon_cache: HashMap<String, Option<Pixmap>>,
    running_extra: Vec<(String, String)>,
    windows: Vec<util::WinInfo>,
    ww: f32,
    wh: f32,
    hover_t: f32,
    hovering: bool,
    mx: f32,
    show_t: f32,
    hidden: bool,
    pressed: Option<usize>,
    dirty: bool,
    geo: Vec<(f32, f32, f32)>,
    panel: Rect,
    base_panel: Rect,
    last_dark: bool,
    bottom: i32,
    s: f32,
    mon_left: i32,
    mon_w: i32,
    revealed: bool,
    edge_since: Option<Instant>,
    leave_since: Option<Instant>,
    drag: Option<Drag>,
    my: f32,
    bd_gen: u64,
}

/// Dragging a pinned app to reorder it (or out of the Dock to remove it).
struct Drag {
    idx: usize,
    down: (f32, f32),
    active: bool,
}

fn custom_icon(cfg: &Config, a: &AppEntry, process: Option<&str>) -> Option<Pixmap> {
    if let Some(p) = &a.icon {
        if let Some(pm) = util::load_icon(p, ICON_PX, true) {
            return Some(pm);
        }
    }
    let dir = config::expand_env(&cfg.dock.icons_dir);
    let mut names = vec![a.name.clone()];
    if let Some(p) = process {
        names.push(p.trim_end_matches(".exe").to_string());
    }
    for n in names {
        for ext in ["png", "ico"] {
            let f = format!("{dir}\\{n}.{ext}");
            if std::path::Path::new(&f).exists() {
                if let Some(pm) = util::load_icon(&f, ICON_PX, true) {
                    return Some(pm);
                }
            }
        }
    }
    None
}

impl Dock {
    pub fn new(cfg: Config, env: &mut Env) -> Dock {
        let mut d = Dock {
            surf: Surface::new("MacWin Dock", 10.0, 10.0, env.scr.s, true),
            cfg,
            items: Vec::new(),
            icon_cache: HashMap::new(),
            running_extra: Vec::new(),
            windows: Vec::new(),
            ww: 0.0,
            wh: 0.0,
            hover_t: 0.0,
            hovering: false,
            mx: 0.0,
            show_t: 0.0,
            hidden: false,
            pressed: None,
            dirty: true,
            geo: Vec::new(),
            panel: Rect::default(),
            base_panel: Rect::default(),
            last_dark: env.dark,
            bottom: env.dock_bottom,
            s: env.scr.s,
            mon_left: env.scr.mon.left,
            mon_w: env.scr.mon.right - env.scr.mon.left,
            revealed: false,
            edge_since: None,
            leave_since: None,
            drag: None,
            my: 0.0,
            bd_gen: env.bd_gen,
        };
        d.windows = util::app_windows();
        d.compute_running_extra();
        d.build_items();
        d.layout();
        d.refresh_running();
        d
    }

    fn icon_for_path(&mut self, path: &str) -> Option<Pixmap> {
        self.icon_cache.entry(path.to_string()).or_insert_with(|| util::load_icon(path, ICON_PX, false)).clone()
    }

    fn build_items(&mut self) {
        let mac = self.cfg.dock.icon_style != "native";
        let cfg = self.cfg.clone();
        let mut items = Vec::new();
        for (i, a) in cfg.apps.iter().enumerate() {
            let process = a.process.clone().map(|p| p.to_ascii_lowercase()).or_else(|| {
                let p = config::expand_env(&a.path).to_ascii_lowercase();
                if p.ends_with(".exe") {
                    p.rsplit('\\').next().map(String::from)
                } else if p.ends_with(".lnk") {
                    util::resolve_lnk(&config::expand_env(&a.path))
                        .map(|t| t.to_ascii_lowercase().rsplit('\\').next().unwrap_or("").to_string())
                } else {
                    None
                }
            });
            let custom = custom_icon(&cfg, a, process.as_deref());
            let tile = custom.is_none() && mac;
            let icon = custom.or_else(|| self.icon_for_path(&a.path));
            items.push(Item { kind: Kind::App(i), name: a.name.clone(), icon, tile, process, running: false, launched: None });
            if i == 0 && cfg.dock.show_launchpad {
                items.push(Item::simple(Kind::Launchpad, "Launchpad", None));
            }
        }
        if cfg.apps.is_empty() && cfg.dock.show_launchpad {
            items.push(Item::simple(Kind::Launchpad, "Launchpad", None));
        }
        if cfg.dock.show_running_apps && !self.running_extra.is_empty() {
            items.push(Item::simple(Kind::Sep, "", None));
            for (exe, path) in self.running_extra.clone() {
                let icon = self.icon_for_path(&path);
                items.push(Item {
                    kind: Kind::Running { path: path.clone() },
                    name: util::app_display_name(&path),
                    icon,
                    tile: mac,
                    process: Some(exe),
                    running: true,
                    launched: None,
                });
            }
        }
        if cfg.dock.show_control_center || cfg.dock.show_trash {
            items.push(Item::simple(Kind::Sep, "", None));
        }
        if cfg.dock.show_control_center {
            items.push(Item::simple(Kind::Control, "Control Center", None));
        }
        if cfg.dock.show_trash {
            let icon = self.icon_for_path("::{645FF040-5081-101B-9F08-00AA002F954E}");
            items.push(Item::simple(Kind::Trash, "Recycle Bin", icon));
        }
        // Keep running state across rebuilds.
        for it in &mut items {
            if let Some(p) = &it.process {
                it.running = self.windows.iter().any(|w| &w.exe == p);
            }
        }
        self.items = items;
    }

    fn size(&self) -> f32 {
        self.cfg.dock.icon_size.clamp(24.0, 128.0)
    }
    fn mag(&self) -> f32 {
        self.cfg.dock.magnification.clamp(1.0, 3.0)
    }

    /// Height (logical) the Dock needs reserved at the bottom of the screen.
    pub fn reserve_height(&self) -> f32 {
        self.size() + 2.0 * PAD + BOTTOM + 4.0
    }

    pub fn relayout(&mut self, env: &Env) {
        self.s = env.scr.s;
        self.bottom = env.dock_bottom;
        self.mon_left = env.scr.mon.left;
        self.mon_w = env.scr.mon.right - env.scr.mon.left;
        self.layout();
    }

    fn layout(&mut self) {
        let s = self.s;
        let sz = self.size();
        let base: f32 = self.items.iter().map(|i| if i.kind == Kind::Sep { SEP_W } else { sz }).sum::<f32>()
            + GAP * (self.items.len().saturating_sub(1)) as f32;
        let extra_top = (sz * (self.mag() - 1.0)).max(sz * 0.6);
        self.ww = base + 2.0 * PAD + sz * (self.mag() - 1.0) * 2.6 + 60.0;
        self.wh = LABEL_H + extra_top + sz + 2.0 * PAD + BOTTOM;
        self.surf.resize(self.ww, self.wh, s);
        self.surf.x = self.mon_left + (self.mon_w as f32 - self.ww * s) as i32 / 2;
        self.surf.y = self.bottom - (self.wh * s).ceil() as i32;
        // Resting rect: no magnification, fully shown.
        let (ht, st) = (self.hover_t, self.show_t);
        self.hover_t = 0.0;
        self.show_t = 1.0;
        self.compute();
        self.base_panel = self.panel;
        self.hover_t = ht;
        self.show_t = st;
        self.compute();
        self.dirty = true;
    }

    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        self.dirty = true;
    }

    fn compute_running_extra(&mut self) {
        let pinned: Vec<String> = self
            .cfg
            .apps
            .iter()
            .filter_map(|a| {
                a.process.clone().map(|p| p.to_ascii_lowercase()).or_else(|| {
                    let p = config::expand_env(&a.path).to_ascii_lowercase();
                    p.ends_with(".exe").then(|| p.rsplit('\\').next().unwrap_or("").to_string())
                })
            })
            .collect();
        let mut extra: Vec<(String, String)> = Vec::new();
        for w in &self.windows {
            if pinned.contains(&w.exe) || IGNORED.contains(&w.exe.as_str()) || extra.iter().any(|(e, _)| e == &w.exe) {
                continue;
            }
            extra.push((w.exe.clone(), w.path.clone()));
        }
        // Stable order: keep previously shown apps where they were.
        let mut ordered: Vec<(String, String)> =
            self.running_extra.iter().filter(|(e, _)| extra.iter().any(|(x, _)| x == e)).cloned().collect();
        for e in extra {
            if !ordered.iter().any(|(x, _)| x == &e.0) {
                ordered.push(e);
            }
        }
        self.running_extra = ordered;
    }

    pub fn refresh_running(&mut self) {
        self.windows = util::app_windows();
        if self.cfg.dock.show_running_apps {
            let before: Vec<String> = self.running_extra.iter().map(|(e, _)| e.clone()).collect();
            self.compute_running_extra();
            let after: Vec<String> = self.running_extra.iter().map(|(e, _)| e.clone()).collect();
            if before != after {
                self.build_items();
                self.layout();
                return;
            }
        }
        for it in &mut self.items {
            let r = it.process.as_ref().is_some_and(|p| self.windows.iter().any(|w| &w.exe == p));
            if r != it.running {
                it.running = r;
                self.dirty = true;
            }
        }
    }

    fn compute(&mut self) {
        let sz = self.size();
        let mag = self.mag();
        let n = self.items.len();
        let base: Vec<f32> = self.items.iter().map(|i| if i.kind == Kind::Sep { SEP_W } else { sz }).collect();
        let base_total: f32 = base.iter().sum::<f32>() + GAP * n.saturating_sub(1) as f32;
        let mut x = (self.ww - base_total) / 2.0;
        let range = sz * 2.6;
        let mut sizes = Vec::with_capacity(n);
        for (i, b) in base.iter().enumerate() {
            let c = x + b / 2.0;
            x += b + GAP;
            if self.items[i].kind == Kind::Sep {
                sizes.push(*b);
                continue;
            }
            let d = (self.mx - c).abs();
            let f = if d < range { (1.0 + (PI * d / range).cos()) / 2.0 } else { 0.0 };
            sizes.push(b * (1.0 + (mag - 1.0) * f * self.hover_t));
        }
        let total: f32 = sizes.iter().sum::<f32>() + GAP * n.saturating_sub(1) as f32;
        let ph = sz + 2.0 * PAD;
        let hide_off = (1.0 - self.show_t) * (ph + BOTTOM + 8.0);
        let py = self.wh - BOTTOM - ph + hide_off;
        self.panel = Rect::new((self.ww - total) / 2.0 - PAD, py, total + 2.0 * PAD, ph);
        let mut x = self.panel.x + PAD;
        self.geo.clear();
        let now = Instant::now();
        for (i, size) in sizes.iter().enumerate() {
            let mut y = py + ph - PAD - size;
            if let Some(t) = self.items[i].launched {
                let e = (now - t).as_secs_f32();
                if e < 1.6 {
                    y -= (e * PI * 1.9).sin().abs() * sz * 0.38 * (1.0 - e / 1.6);
                }
            }
            self.geo.push((x, y, *size));
            x += size + GAP;
        }
    }

    pub fn cc_button_contains(&self, p: (i32, i32)) -> bool {
        let (lx, ly) = self.surf.local(p);
        self.items
            .iter()
            .zip(&self.geo)
            .any(|(it, g)| it.kind == Kind::Control && lx >= g.0 && lx <= g.0 + g.2 && ly >= g.1 && ly <= self.panel.y + self.panel.h)
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let (lx, ly) = self.surf.local(env.cursor);
        let sz = self.size();
        let inside = if self.hovering {
            let p = self.panel;
            let top = p.y - sz * (self.mag() - 1.0) * self.hover_t - 6.0;
            lx >= p.x && lx <= p.x + p.w && ly >= top && ly <= p.y + p.h + BOTTOM
        } else {
            let p = self.base_panel;
            lx >= p.x && lx <= p.x + p.w && ly >= p.y && ly <= p.y + p.h + BOTTOM
        };
        let visible = !self.hidden && self.auto_visible(env);
        let dragging = self.drag.as_ref().is_some_and(|d| d.active);
        self.hovering = (inside || dragging) && visible && self.show_t > 0.6;
        if self.hovering && ((lx - self.mx).abs() > 0.01 || (ly - self.my).abs() > 0.01) {
            self.mx = lx;
            self.my = ly;
            self.dirty = true;
        }
        if dragging {
            self.drag_reorder();
        }
        if env.bd_gen != self.bd_gen {
            self.bd_gen = env.bd_gen;
            self.dirty = true;
        }
        if approach(&mut self.hover_t, if self.hovering { 1.0 } else { 0.0 }, dt, 14.0) {
            self.dirty = true;
        }
        if approach(&mut self.show_t, if visible { 1.0 } else { 0.0 }, dt, 12.0) {
            self.dirty = true;
        }
        let now = Instant::now();
        for it in &mut self.items {
            if let Some(t) = it.launched {
                self.dirty = true;
                if (now - t).as_secs_f32() > 1.6 {
                    it.launched = None;
                }
            }
        }
        if env.dark != self.last_dark {
            self.last_dark = env.dark;
            self.dirty = true;
        }
        if self.dirty {
            self.dirty = false;
            self.compute();
            if self.show_t <= 0.001 {
                self.surf.set_visible(false);
                return;
            }
            self.paint(env);
            self.surf.present(self.show_t.min(1.0), 0);
        }
    }

    /// Screen rect (physical) of the resting Dock panel.
    fn panel_screen(&self) -> RECT {
        let s = self.s;
        let p = self.base_panel;
        RECT {
            left: self.surf.x + (p.x * s) as i32,
            top: self.surf.y + (p.y * s) as i32,
            right: self.surf.x + ((p.x + p.w) * s) as i32,
            bottom: self.surf.y + ((p.y + p.h) * s) as i32,
        }
    }

    /// Auto-hide: hide when a window overlaps the Dock (or full screen), reveal at the bottom edge.
    fn auto_visible(&mut self, env: &Env) -> bool {
        let ps = self.panel_screen();
        let mode = self.cfg.dock.autohide.as_str();
        let overlapped = env.fullscreen
            || mode == "always"
            || (mode != "never"
                && env.fg_rect.is_some_and(|r| r.left < ps.right && r.right > ps.left && r.top < ps.bottom && r.bottom > ps.top));
        if !overlapped {
            self.revealed = false;
            self.edge_since = None;
            self.leave_since = None;
            return true;
        }
        let now = Instant::now();
        let c = env.cursor;
        let at_edge = c.1 >= env.scr.mon.bottom - 3 && c.0 >= ps.left - 80 && c.0 <= ps.right + 80;
        if at_edge && !self.revealed {
            let since = *self.edge_since.get_or_insert(now);
            let dwell = if env.fullscreen { 0.35 } else { 0.06 };
            if (now - since).as_secs_f32() >= dwell {
                self.revealed = true;
            }
        } else if !at_edge {
            self.edge_since = None;
        }
        if self.revealed {
            let away = !self.hovering && self.drag.is_none() && c.1 < ps.top - (30.0 * self.s) as i32;
            if away {
                let since = *self.leave_since.get_or_insert(now);
                if (now - since).as_secs_f32() > 0.5 {
                    self.revealed = false;
                    self.leave_since = None;
                }
            } else {
                self.leave_since = None;
            }
        }
        self.revealed
    }

    fn app_slots(&self) -> Vec<usize> {
        self.items.iter().enumerate().filter(|(_, it)| matches!(it.kind, Kind::App(_))).map(|(i, _)| i).collect()
    }

    /// Move the dragged app to the slot nearest the cursor.
    fn drag_reorder(&mut self) {
        let Some(d) = &self.drag else { return };
        let slots = self.app_slots();
        let Some(k) = slots.iter().position(|&p| p == d.idx) else { return };
        let t = slots
            .iter()
            .enumerate()
            .min_by(|a, b| {
                let ca = self.geo[*a.1].0 + self.geo[*a.1].2 / 2.0;
                let cb = self.geo[*b.1].0 + self.geo[*b.1].2 / 2.0;
                (ca - self.mx).abs().total_cmp(&(cb - self.mx).abs())
            })
            .map(|(j, _)| j)
            .unwrap_or(k);
        if t == k {
            return;
        }
        let mut apps: Vec<Item> = slots.iter().map(|&p| self.items[p].clone()).collect();
        let it = apps.remove(k);
        apps.insert(t, it);
        for (j, &p) in slots.iter().enumerate() {
            self.items[p] = apps[j].clone();
        }
        if let Some(d) = &mut self.drag {
            d.idx = slots[t];
        }
        self.dirty = true;
    }

    fn drag_out(&self) -> bool {
        self.my < self.panel.y - 70.0
    }

    /// Render without presenting (for `--snapshot`).
    pub fn snapshot(&mut self, env: &Env, hover: Option<usize>) -> &Pixmap {
        self.show_t = 1.0;
        self.hovering = hover.is_some();
        self.hover_t = 0.0;
        self.compute();
        if let Some(i) = hover {
            let i = i.min(self.geo.len() - 1);
            self.mx = self.geo[i].0 + self.geo[i].2 / 2.0;
            self.hover_t = 1.0;
        }
        self.compute();
        self.paint(env);
        &self.surf.cv.pm
    }

    fn hovered_index(&self) -> Option<usize> {
        if !self.hovering {
            return None;
        }
        self.geo
            .iter()
            .enumerate()
            .find(|(i, g)| self.items[*i].kind != Kind::Sep && self.mx >= g.0 - GAP / 2.0 && self.mx < g.0 + g.2 + GAP / 2.0)
            .map(|(i, _)| i)
    }

    fn paint(&mut self, env: &Env) {
        let dark = env.dark;
        let dragging = self.drag.as_ref().filter(|d| d.active).map(|d| d.idx);
        let hovered = if dragging.is_some() { None } else { self.hovered_index() };
        let pressed = self.pressed;
        let drag_out = dragging.is_some() && self.drag_out();
        let (mx, my) = (self.mx, self.my);
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        let p = self.panel;
        let r = 24.0f32.min(p.h / 2.0);
        cv.shadow(p.x, p.y, p.w, p.h, r, 14.0, 0.22, 5.0);
        glass::rrect(cv, env.backdrop.as_deref(), origin, p.x, p.y, p.w, p.h, r, dark, glass::Tint::Clear);

        for (i, (it, &(x, y, sz))) in self.items.iter().zip(&self.geo).enumerate() {
            if dragging == Some(i) {
                continue;
            }
            let dim = if pressed == Some(i) { 0.6 } else { 1.0 };
            match &it.kind {
                Kind::Sep => {
                    let c = if dark { WHITE.alpha(0.25) } else { BLACK.alpha(0.16) };
                    cv.rrect(x + SEP_W / 2.0 - 0.5, p.y + 10.0, 1.0, p.h - 20.0, 0.5, c);
                }
                Kind::Control => draw_cc_icon(cv, x, y, sz, dim),
                Kind::Launchpad => draw_launchpad(cv, x, y, sz, dim),
                _ => draw_app_icon(cv, it.icon.as_ref(), &it.name, it.tile, x, y, sz, dim),
            }
            if it.running {
                let c = if dark { WHITE.alpha(0.9) } else { BLACK.alpha(0.7) };
                cv.circle(x + sz / 2.0, p.y + p.h - 3.2, 2.0, c);
            }
        }

        // The app being dragged follows the cursor.
        if let Some(i) = dragging {
            let it = &self.items[i];
            let sz = self.geo[i].2.max(self.cfg.dock.icon_size);
            let a = if drag_out { 0.55 } else { 1.0 };
            draw_app_icon(cv, it.icon.as_ref(), &it.name, it.tile, mx - sz / 2.0, my - sz / 2.0, sz, a);
            if drag_out {
                let txt = "Remove";
                let tw = cv.measure(txt, 12.0, W::Semibold);
                let (bx, by) = (mx - tw / 2.0 - 10.0, my - sz / 2.0 - 30.0);
                glass::rrect(cv, env.backdrop.as_deref(), origin, bx, by, tw + 20.0, 22.0, 11.0, dark, glass::Tint::Regular);
                cv.text(mx, by + 15.5, txt, 12.0, W::Semibold, if dark { WHITE } else { BLACK }, Align::Center);
            }
        }

        if let Some(i) = hovered {
            let (x, y, sz) = self.geo[i];
            let name = self.items[i].name.clone();
            let tw = cv.measure(&name, 13.0, W::Regular);
            let (bw, bh) = (tw + 24.0, 28.0);
            let bx = (x + sz / 2.0 - bw / 2.0).clamp(2.0, self.ww - bw - 2.0);
            let by = y - bh - 12.0;
            let fg = if dark { WHITE.alpha(0.95) } else { Rgba(24, 24, 26, 255) };
            cv.shadow(bx, by, bw, bh, 14.0, 6.0, 0.2, 2.0);
            glass::rrect(cv, env.backdrop.as_deref(), origin, bx, by, bw, bh, 14.0, dark, glass::Tint::Regular);
            cv.text(bx + bw / 2.0, by + 18.5, &name, 13.0, W::Regular, fg, Align::Center);
        }
    }

    fn hit(&self, lx: f32, ly: f32) -> Option<usize> {
        self.geo.iter().enumerate().find_map(|(i, &(x, y, sz))| {
            let ok = self.items[i].kind != Kind::Sep
                && lx >= x - GAP / 2.0
                && lx < x + sz + GAP / 2.0
                && ly >= y.min(self.panel.y)
                && ly <= self.panel.y + self.panel.h + BOTTOM;
            ok.then_some(i)
        })
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        match msg {
            WM_LBUTTONDOWN => {
                self.pressed = self.hit(lx, ly);
                if let Some(i) = self.pressed {
                    if matches!(self.items[i].kind, Kind::App(_)) {
                        self.drag = Some(Drag { idx: i, down: (lx, ly), active: false });
                        unsafe {
                            SetCapture(self.surf.hwnd);
                        }
                    }
                }
                self.dirty = true;
            }
            WM_MOUSEMOVE => {
                if let Some(d) = &mut self.drag {
                    if !d.active && ((lx - d.down.0).abs() > 6.0 || (ly - d.down.1).abs() > 6.0) {
                        d.active = true;
                        self.pressed = None;
                    }
                    if d.active {
                        self.mx = lx;
                        self.my = ly;
                        self.dirty = true;
                    }
                }
            }
            WM_LBUTTONUP => {
                let drag = self.drag.take();
                if drag.is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                match drag {
                    Some(d) if d.active => {
                        self.my = ly;
                        if self.drag_out() {
                            if let Kind::App(ai) = self.items[d.idx].kind {
                                env.actions.push(Action::RemoveApp(ai));
                            }
                        } else {
                            let order: Vec<usize> = self
                                .items
                                .iter()
                                .filter_map(|it| if let Kind::App(ai) = it.kind { Some(ai) } else { None })
                                .collect();
                            env.actions.push(Action::ReorderApps(order));
                        }
                    }
                    _ => {
                        let h = self.hit(lx, ly);
                        if h.is_some() && h == self.pressed {
                            self.activate(h.unwrap(), env, false);
                        }
                    }
                }
                self.pressed = None;
                self.dirty = true;
            }
            WM_MBUTTONUP => {
                if let Some(i) = self.hit(lx, ly) {
                    self.activate(i, env, true);
                }
            }
            WM_RBUTTONUP => {
                let h = self.hit(lx, ly);
                env.actions.push(Action::ShowMenu(MenuKind::Dock(h)));
            }
            _ => {}
        }
    }

    // ---- queries used by the app-level context menu

    pub fn item_kind(&self, i: usize) -> Option<Kind> {
        self.items.get(i).map(|it| it.kind.clone())
    }
    pub fn item_running(&self, i: usize) -> bool {
        self.items.get(i).is_some_and(|it| it.running)
    }
    pub fn item_name(&self, i: usize) -> String {
        self.items.get(i).map(|it| it.name.clone()).unwrap_or_default()
    }
    pub fn item_windows(&self, i: usize) -> Vec<HWND> {
        let Some(p) = self.items.get(i).and_then(|it| it.process.clone()) else { return vec![] };
        self.windows.iter().filter(|w| w.exe == p).map(|w| w.hwnd).collect()
    }
    pub fn item_process(&self, i: usize) -> Option<String> {
        self.items.get(i).and_then(|it| it.process.clone())
    }

    pub fn activate(&mut self, i: usize, env: &mut Env, new_instance: bool) {
        let Some(kind) = self.item_kind(i) else { return };
        match kind {
            Kind::App(_) | Kind::Running { .. } => {
                if !new_instance {
                    let wins = self.item_windows(i);
                    if !wins.is_empty() {
                        util::focus_app(&wins);
                        return;
                    }
                }
                match &kind {
                    Kind::App(ai) => util::launch(&self.cfg.apps[*ai]),
                    Kind::Running { path } => util::shell_open(path, "", None),
                    _ => {}
                }
                self.items[i].launched = Some(Instant::now());
            }
            Kind::Launchpad => util::send_keys(&[], VK_LWIN),
            Kind::Control => env.actions.push(Action::ToggleCC),
            Kind::Trash => util::shell_open("explorer.exe", "shell:RecycleBinFolder", None),
            Kind::Sep => {}
        }
    }

    pub fn drop_files(&mut self, drop: HDROP, env: &mut Env) {
        let mut added = Vec::new();
        unsafe {
            let n = DragQueryFileW(drop, u32::MAX, None);
            for i in 0..n {
                let mut buf = [0u16; 1024];
                let len = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                let path = String::from_utf16_lossy(&buf[..len]);
                let p = std::path::Path::new(&path);
                let lower = path.to_ascii_lowercase();
                let process = if lower.ends_with(".exe") {
                    p.file_name().map(|f| f.to_string_lossy().to_ascii_lowercase())
                } else if lower.ends_with(".lnk") {
                    util::resolve_lnk(&path).and_then(|t| {
                        std::path::Path::new(&t).file_name().map(|f| f.to_string_lossy().to_ascii_lowercase())
                    })
                } else {
                    None
                };
                let name = if lower.ends_with(".exe") {
                    util::app_display_name(&path)
                } else {
                    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| path.clone())
                };
                added.push(AppEntry { name, path, args: String::new(), process, icon: None });
            }
            DragFinish(drop);
        }
        if !added.is_empty() {
            env.actions.push(Action::AddApps(added));
        }
    }
}

fn draw_app_icon(cv: &mut Canvas, icon: Option<&Pixmap>, name: &str, tile: bool, x: f32, y: f32, sz: f32, dim: f32) {
    match icon {
        Some(img) if tile => {
            // Big Sur style: Windows icon centred on a light squircle.
            cv.squircle_shadow(x, y, sz, sz, sz * 0.06, 0.28, sz * 0.02);
            cv.squircle_vgrad(x, y, sz, sz, Rgba(255, 255, 255, 255).alpha(dim), Rgba(226, 228, 234, 255).alpha(dim));
            cv.squircle_stroke(x + 0.4, y + 0.4, sz - 0.8, sz - 0.8, 0.8, BLACK.alpha(0.10 * dim));
            let inner = sz * 0.68;
            let o = (sz - inner) / 2.0;
            cv.image(img, x + o, y + o, inner, inner, 0.0, dim);
        }
        Some(img) => cv.image(img, x, y, sz, sz, 0.0, dim),
        None => {
            cv.squircle_vgrad(x, y, sz, sz, Rgba(130, 140, 160, 255).alpha(dim), Rgba(74, 82, 100, 255).alpha(dim));
            let letter: String = name.chars().take(1).collect();
            cv.text(x + sz / 2.0, y + sz * 0.68, &letter, sz * 0.5, W::Semibold, WHITE.alpha(dim), Align::Center);
        }
    }
}

/// The Control Center glyph: two toggle switches on a grey squircle.
fn draw_cc_icon(cv: &mut Canvas, x: f32, y: f32, sz: f32, dim: f32) {
    cv.squircle_shadow(x, y, sz, sz, sz * 0.06, 0.28, sz * 0.02);
    cv.squircle_vgrad(x, y, sz, sz, Rgba(142, 142, 150, 255).alpha(dim), Rgba(84, 84, 92, 255).alpha(dim));
    let (pw, ph) = (sz * 0.56, sz * 0.2);
    let px = x + (sz - pw) / 2.0;
    let r = ph / 2.0;
    let y1 = y + sz * 0.27;
    let y2 = y + sz * 0.53;
    cv.rrect(px, y1, pw, ph, r, WHITE.alpha(0.35 * dim));
    cv.circle(px + r, y1 + r, r * 0.78, WHITE.alpha(dim));
    cv.rrect(px, y2, pw, ph, r, WHITE.alpha(0.92 * dim));
    cv.circle(px + pw - r, y2 + r, r * 0.78, Rgba(84, 84, 92, 255).alpha(dim));
}

/// Launchpad-style glyph: grid of colourful tiles on a dark squircle.
fn draw_launchpad(cv: &mut Canvas, x: f32, y: f32, sz: f32, dim: f32) {
    cv.squircle_shadow(x, y, sz, sz, sz * 0.06, 0.28, sz * 0.02);
    cv.squircle_vgrad(x, y, sz, sz, Rgba(70, 72, 84, 255).alpha(dim), Rgba(30, 30, 38, 255).alpha(dim));
    let colors = [
        Rgba(255, 95, 87, 255),
        Rgba(255, 189, 46, 255),
        Rgba(40, 201, 64, 255),
        Rgba(10, 132, 255, 255),
        Rgba(191, 90, 242, 255),
        Rgba(255, 55, 95, 255),
        Rgba(100, 210, 255, 255),
        Rgba(255, 159, 10, 255),
        Rgba(48, 209, 88, 255),
    ];
    let cell = sz * 0.17;
    let gap = sz * 0.07;
    let total = 3.0 * cell + 2.0 * gap;
    let ox = x + (sz - total) / 2.0;
    let oy = y + (sz - total) / 2.0;
    for (i, c) in colors.iter().enumerate() {
        let cx = ox + (i % 3) as f32 * (cell + gap);
        let cy = oy + (i / 3) as f32 * (cell + gap);
        cv.rrect(cx, cy, cell, cell, cell * 0.28, c.alpha(dim));
    }
}
