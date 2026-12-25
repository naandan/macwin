//! macOS-style Dock: squircle icon tiles, magnification, running indicators, running
//! (unpinned) apps section, bounce on launch, labels, Launchpad, drag-and-drop to add apps.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Instant;

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::HDROP;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::appicons;
use crate::browser::{self, Inst};
use crate::config::{self, AppEntry, Config};
use crate::gfx::*;
use crate::glass;
use crate::mission::Open;
use crate::switcher::Entry;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env, MenuKind};

pub const PAD: f32 = 7.0;
const SEP_W: f32 = 13.0;
const LABEL_H: f32 = 46.0;
const FLOAT_GAP: f32 = 6.0;
const ICON_PX: i32 = 192;

/// Processes never shown as "running apps".
const IGNORED: [&str; 6] =
    ["macwin.exe", "applicationframehost.exe", "textinputhost.exe", "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe"];

#[derive(Clone, PartialEq)]
pub enum Kind {
    App(usize),
    Running { path: String, args: String },
    Launchpad,
    Sep,
    Control,
    Trash,
}

#[derive(Clone)]
struct Item {
    kind: Kind,
    name: String,
    icon: Icon,
    /// Squircle-shaped: gets a soft shadow and darkens when pressed.
    tile: bool,
    process: Option<String>,
    /// Which windows belong to it (see `browser::assign`).
    key: Option<String>,
    /// Browser profile, shown as a badge while several profiles are in the Dock.
    profile: Option<String>,
    badge: Option<Icon>,
    running: bool,
    launched: Option<Instant>,
}

/// A running app that isn't pinned.
#[derive(Clone, PartialEq)]
struct Extra {
    key: String,
    exe: String,
    /// Executable or shell:AppsFolder path.
    path: String,
    args: String,
    name: String,
    icon: Option<String>,
    profile: Option<String>,
    hwnd: isize,
}

impl Item {
    fn simple(kind: Kind, name: &str, icon: Icon, tile: bool) -> Item {
        Item { kind, name: name.into(), icon, tile, process: None, key: None, profile: None, badge: None, running: false, launched: None }
    }
}

pub struct Dock {
    pub surf: Surface,
    cfg: Config,
    items: Vec<Item>,
    icon_cache: HashMap<String, (Icon, bool)>,
    running_extra: Vec<Extra>,
    windows: Vec<util::WinInfo>,
    /// Item key of each window.
    keys: Vec<String>,
    /// Item under the mouse and since when.
    rest: Option<(usize, Instant)>,
    /// Item whose window previews are showing: keeps the Dock up.
    pub previewing: Option<usize>,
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
    /// Day shown on the calendar icon.
    day: u16,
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

/// Lower-case process name of a pinned app, if it is known.
fn pin_process(a: &AppEntry) -> Option<String> {
    a.process.clone().map(|p| p.to_ascii_lowercase()).or_else(|| {
        let path = config::expand_env(&a.path);
        let p = path.to_ascii_lowercase();
        if p.ends_with(".exe") {
            p.rsplit('\\').next().map(String::from)
        } else if p.ends_with(".lnk") {
            util::resolve_lnk(&path).map(|t| t.to_ascii_lowercase().rsplit('\\').next().unwrap_or("").to_string())
        } else {
            None
        }
    })
}

fn id_key(aumid: &str) -> String {
    format!("id:{}", aumid.to_ascii_lowercase())
}

fn pin_key(a: &AppEntry) -> Option<String> {
    match pin_process(a) {
        Some(p) => Some(browser::key(&p, &browser::inst_of_args(&a.args))),
        None => a.path.to_ascii_lowercase().strip_prefix("shell:appsfolder\\").map(id_key),
    }
}

/// Name, icon and how to start another one, for a running app that isn't pinned.
fn describe(w: &util::WinInfo, key: &str, separate: bool) -> Extra {
    let mut e = Extra {
        key: key.into(),
        exe: w.exe.clone(),
        path: w.path.clone(),
        args: String::new(),
        name: util::app_display_name(&w.path),
        icon: None,
        profile: None,
        hwnd: w.hwnd.0 as isize,
    };
    if let Some(id) = &w.aumid {
        e.path = format!("shell:AppsFolder\\{id}");
        e.name = util::app_name(id).unwrap_or(e.name);
    }
    match &w.inst {
        Inst::Profile(p) if separate => {
            if let Some(x) = browser::profiles(&w.exe).into_iter().find(|x| &x.dir == p) {
                e.name = format!("{} – {}", e.name, x.name);
            }
            e.args = format!("--profile-directory=\"{p}\"");
            e.profile = Some(p.clone());
        }
        Inst::WebApp(a) if separate => {
            let r = w.relaunch.clone().unwrap_or_default();
            if !r.name.is_empty() && !r.name.starts_with('@') {
                e.name = r.name;
            } else {
                e.name = util::window_title(w.hwnd);
            }
            e.args = match r.command.find("--") {
                Some(i) => r.command[i..].to_string(),
                None => format!("--app-id={a}"),
            };
            let file = r.icon.rsplit_once(',').map_or(r.icon.as_str(), |x| x.0).trim_matches('"').to_string();
            e.icon = Some(file).filter(|f| !f.is_empty());
        }
        _ => {}
    }
    e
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
            keys: Vec::new(),
            rest: None,
            previewing: None,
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
            day: util::clock().day,
        };
        d.read_windows();
        d.compute_running_extra();
        d.build_items();
        d.layout();
        d.refresh_running();
        d
    }

    /// Icon of an app: our own artwork, else its Windows icon on a tile ("mac" style),
    /// or the plain Windows icon ("native"). The flag tells whether it is a squircle.
    fn icon_for(&mut self, name: &str, path: &str, process: Option<&str>, hwnd: isize) -> (Icon, bool) {
        let mac = self.cfg.dock.icon_style != "native";
        let make = || {
            if let Some(i) = process.filter(|_| mac).and_then(appicons::for_process) {
                return (i, true);
            }
            let window = || (hwnd != 0).then(|| util::window_icon(HWND(hwnd as *mut _))).flatten();
            match util::load_icon(path, ICON_PX, path.to_ascii_lowercase().ends_with(".ico")).or_else(window) {
                Some(pm) if mac => (appicons::tile(&pm), true),
                Some(pm) => (Icon::new(pm), false),
                None => (appicons::letter(name), true),
            }
        };
        self.icon_cache.entry(format!("{mac}|{}|{path}", hwnd != 0)).or_insert_with(make).clone()
    }

    /// Adopt changed settings without recreating the window.
    pub fn set_cfg(&mut self, cfg: Config, env: &Env) {
        let rebuild = {
            let (a, b) = (&self.cfg, &cfg);
            a.apps != b.apps
                || a.dock.icon_style != b.dock.icon_style
                || a.dock.icons_dir != b.dock.icons_dir
                || a.dock.show_launchpad != b.dock.show_launchpad
                || a.dock.show_running_apps != b.dock.show_running_apps
                || a.dock.show_control_center != b.dock.show_control_center
                || a.dock.show_trash != b.dock.show_trash
                || a.dock.separate_profiles != b.dock.separate_profiles
        };
        self.cfg = cfg;
        if rebuild {
            self.drag = None;
            self.pressed = None;
            self.previewing = None;
            self.compute_running_extra();
            self.build_items();
        }
        self.relayout(env);
    }

    fn gap(&self) -> f32 {
        self.cfg.dock.spacing.clamp(0.0, 40.0)
    }

    /// Distance between the panel and the screen edge.
    fn bottom_gap(&self) -> f32 {
        if self.cfg.dock.style == "floating" { FLOAT_GAP } else { 0.0 }
    }

    fn build_items(&mut self) {
        let mac = self.cfg.dock.icon_style != "native";
        let separator = || Item::simple(Kind::Sep, "", appicons::letter(""), false);
        let launchpad = || Item::simple(Kind::Launchpad, "Apps", appicons::launchpad(), true);
        let cfg = self.cfg.clone();
        let mut items = Vec::new();
        for (i, a) in cfg.apps.iter().enumerate() {
            let process = pin_process(a);
            let (icon, tile) = match custom_icon(&cfg, a, process.as_deref()) {
                Some(pm) => (Icon::new(pm), false),
                None => self.icon_for(&a.name, &a.path, process.as_deref(), 0),
            };
            let key = pin_key(a);
            let profile = match browser::inst_of_args(&a.args) {
                Inst::Profile(p) => Some(p),
                _ => None,
            };
            items.push(Item { kind: Kind::App(i), name: a.name.clone(), icon, tile, process, key, profile, badge: None, running: false, launched: None });
            if i == 0 && cfg.dock.show_launchpad {
                items.push(launchpad());
            }
        }
        if cfg.apps.is_empty() && cfg.dock.show_launchpad {
            items.push(launchpad());
        }
        if cfg.dock.show_running_apps && !self.running_extra.is_empty() {
            items.push(separator());
            for e in self.running_extra.clone() {
                let web = e.icon.as_ref().and_then(|i| util::load_icon(i, ICON_PX, true)).filter(|_| mac).map(|pm| (appicons::tile(&pm), true));
                let (icon, tile) = web.unwrap_or_else(|| self.icon_for(&e.name, &e.path, Some(&e.exe).filter(|_| e.icon.is_none()).map(|s| s.as_str()), e.hwnd));
                items.push(Item {
                    kind: Kind::Running { path: e.path, args: e.args },
                    name: e.name,
                    icon,
                    tile,
                    process: Some(e.exe),
                    key: Some(e.key),
                    profile: e.profile,
                    badge: None,
                    running: true,
                    launched: None,
                });
            }
        }
        if cfg.dock.show_control_center || cfg.dock.show_trash {
            items.push(separator());
        }
        if cfg.dock.show_control_center {
            items.push(Item::simple(Kind::Control, "Control Center", appicons::control_center(), true));
        }
        if cfg.dock.show_trash {
            let native = if mac { None } else { util::load_icon("::{645FF040-5081-101B-9F08-00AA002F954E}", ICON_PX, false) };
            let icon = native.map_or_else(appicons::trash, Icon::new);
            items.push(Item::simple(Kind::Trash, "Recycle Bin", icon, false));
        }
        // Keep running state across rebuilds.
        for it in &mut items {
            if let Some(k) = &it.key {
                it.running = self.keys.contains(k);
            }
        }
        self.items = items;
        self.update_badges();
    }

    /// Badges tell profiles apart, so they only appear once a browser has two or more icons.
    fn update_badges(&mut self) {
        for i in 0..self.items.len() {
            let Some(exe) = self.items[i].process.clone().filter(|e| browser::is_browser(e)) else { continue };
            // The plain browser icon stands for whichever profile its windows have.
            let dir = self.items[i].profile.clone().or_else(|| {
                let k = self.items[i].key.as_ref()?;
                let w = self.keys.iter().position(|x| x == k)?;
                match &self.windows[w].inst {
                    Inst::Profile(p) => Some(p.clone()),
                    _ => None,
                }
            });
            let shown = self.items.iter().filter(|o| o.process.as_ref() == Some(&exe) && !o.key.as_ref().is_some_and(|k| k.contains("|app|"))).count();
            let badge = dir.filter(|_| shown > 1).and_then(|d| browser::profiles(&exe).into_iter().find(|p| p.dir == d));
            let old = self.items[i].badge.is_some();
            if old != badge.is_some() {
                self.dirty = true;
            }
            self.items[i].badge = badge.map(|b| b.badge);
        }
    }

    fn read_windows(&mut self) {
        self.windows = util::app_windows();
        let pins: Vec<(String, Inst)> =
            self.cfg.apps.iter().filter_map(|a| pin_process(a).map(|p| (p, browser::inst_of_args(&a.args)))).collect();
        let wins: Vec<(String, Inst)> = self.windows.iter().map(|w| (w.exe.clone(), w.inst.clone())).collect();
        self.keys = browser::assign(&wins, &pins, self.cfg.dock.separate_profiles);
        // Store apps are known by their id; the process may be renamed by an update.
        let ids: Vec<(String, String)> = self
            .cfg
            .apps
            .iter()
            .filter_map(|a| Some((a.path.to_ascii_lowercase().strip_prefix("shell:appsfolder\\").map(id_key)?, pin_key(a)?)))
            .collect();
        for (k, w) in self.keys.iter_mut().zip(&self.windows) {
            let id = w.aumid.as_ref().map(|a| id_key(a));
            if let Some((_, pin)) = ids.iter().find(|x| Some(&x.0) == id.as_ref()) {
                *k = pin.clone();
            }
        }
    }

    fn size(&self) -> f32 {
        self.cfg.dock.icon_size.clamp(24.0, 128.0)
    }
    fn mag(&self) -> f32 {
        self.cfg.dock.magnification.clamp(1.0, 3.0)
    }

    /// Height (logical) the Dock needs reserved at the bottom of the screen.
    pub fn reserve_height(&self) -> f32 {
        self.size() + 2.0 * PAD + self.bottom_gap() + 4.0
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
            + self.gap() * (self.items.len().saturating_sub(1)) as f32;
        let extra_top = (sz * (self.mag() - 1.0)).max(sz * 0.6);
        self.ww = base + 2.0 * PAD + sz * (self.mag() - 1.0) * 2.6 + 60.0;
        if self.cfg.dock.style == "full" {
            self.ww = self.mon_w as f32 / s;
        }
        self.wh = LABEL_H + extra_top + sz + 2.0 * PAD + self.bottom_gap();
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
        let pinned: Vec<String> = self.cfg.apps.iter().filter_map(pin_key).collect();
        let mut extra: Vec<Extra> = Vec::new();
        for (w, key) in self.windows.iter().zip(&self.keys) {
            if pinned.contains(key) || IGNORED.contains(&w.exe.as_str()) || extra.iter().any(|e| &e.key == key) {
                continue;
            }
            extra.push(describe(w, key, self.cfg.dock.separate_profiles));
        }
        // Stable order: keep previously shown apps where they were.
        let mut ordered: Vec<Extra> = self.running_extra.iter().filter(|e| extra.iter().any(|x| x.key == e.key)).cloned().collect();
        for e in extra {
            if !ordered.iter().any(|x| x.key == e.key) {
                ordered.push(e);
            }
        }
        self.running_extra = ordered;
    }

    pub fn refresh_running(&mut self) {
        self.read_windows();
        let day = util::clock().day;
        if day != self.day && self.drag.is_none() {
            self.day = day;
            self.icon_cache.clear();
            self.build_items();
            self.layout();
        }
        if self.cfg.dock.show_running_apps {
            let before: Vec<String> = self.running_extra.iter().map(|e| e.key.clone()).collect();
            self.compute_running_extra();
            let after: Vec<String> = self.running_extra.iter().map(|e| e.key.clone()).collect();
            if before != after {
                self.previewing = None;
                self.build_items();
                self.layout();
                return;
            }
        }
        for it in &mut self.items {
            let r = it.key.as_ref().is_some_and(|k| self.keys.contains(k));
            if r != it.running {
                it.running = r;
                self.dirty = true;
            }
        }
        self.update_badges();
    }

    pub fn state(&self) -> String {
        let mut s = String::new();
        for (i, it) in self.items.iter().enumerate().filter(|x| x.1.key.is_some()) {
            s += &format!("dock {:?} key={} windows={} badge={} x={}\n", it.name, it.key.as_deref().unwrap_or(""), self.item_windows(i).len(), it.badge.is_some(), self.geo.get(i).map_or(0, |g| self.surf.x + ((g.0 + g.2 / 2.0) * self.s) as i32));
        }
        for (w, k) in self.windows.iter().zip(&self.keys) {
            s += &format!("window {:?} exe={} aumid={:?} inst={:?} relaunch={:?} key={k}\n", util::window_title(w.hwnd), w.exe, w.aumid, w.inst, w.relaunch.as_ref().map(|r| (&r.aumid, &r.command)));
        }
        s
    }

    /// Item the mouse has rested on: (index, centre x, top of the icon), physical pixels.
    pub fn resting(&self, secs: f32) -> Option<(usize, i32, i32)> {
        let (i, t) = self.rest?;
        if t.elapsed().as_secs_f32() < secs || self.pressed.is_some() || self.drag.is_some() {
            return None;
        }
        let &(x, _, sz) = self.geo.get(i)?;
        // Above the fully magnified icon, so the panel never covers it.
        let top = self.base_panel.y + PAD - self.size() * (self.mag() - 1.0);
        Some((i, self.surf.x + ((x + sz / 2.0) * self.s) as i32, self.surf.y + (top * self.s) as i32))
    }

    fn face(&self, k: usize) -> (String, Icon, Option<Icon>) {
        let (w, key) = (&self.windows[k], &self.keys[k]);
        match self.items.iter().find(|it| it.key.as_ref() == Some(key)) {
            Some(it) => (it.name.clone(), it.icon.clone(), it.badge.clone()),
            None => {
                let name = util::app_display_name(&w.path);
                let icon = util::load_icon(&w.path, 128, false).map(Icon::new).unwrap_or_else(|| appicons::letter(&name));
                (name, icon, None)
            }
        }
    }

    /// Open apps, the most recently used first.
    pub fn open_apps(&mut self) -> Vec<Entry> {
        self.read_windows();
        let mut order: Vec<usize> = (0..self.windows.len()).collect();
        order.sort_by_key(|i| util::is_minimized(self.windows[*i].hwnd));
        let mut out: Vec<(String, Entry)> = Vec::new();
        for i in order {
            let (k, h) = (&self.keys[i], self.windows[i].hwnd);
            match out.iter_mut().find(|e| e.0 == *k) {
                Some(e) => e.1.wins.push(h),
                None => {
                    let (name, icon, badge) = self.face(i);
                    out.push((k.clone(), Entry { name, icon, badge, wins: vec![h] }));
                }
            }
        }
        out.into_iter().map(|e| e.1).collect()
    }

    /// Windows that are on the screen, front to back.
    pub fn open_windows(&mut self, mon: RECT) -> Vec<Open> {
        self.read_windows();
        (0..self.windows.len())
            .filter_map(|i| {
                let hwnd = self.windows[i].hwnd;
                let r = util::frame_of(hwnd);
                let here = r.left < mon.right && r.right > mon.left && r.top < mon.bottom && r.bottom > mon.top;
                if util::is_minimized(hwnd) || !here {
                    return None;
                }
                let (_, icon, badge) = self.face(i);
                Some(Open { hwnd, title: util::window_title(hwnd), icon, badge, frame: r })
            })
            .collect()
    }

    /// Icon of the app that owns `h`, on the screen.
    pub fn icon_rect(&self, h: HWND) -> Option<RECT> {
        let i = (0..self.items.len()).find(|i| self.item_windows(*i).contains(&h))?;
        let &(x, _, sz) = self.geo.get(i)?;
        let px = |v: f32| (v * self.s) as i32;
        let bottom = self.surf.y + px(self.base_panel.y + self.base_panel.h - PAD);
        Some(RECT { left: self.surf.x + px(x), right: self.surf.x + px(x + sz), top: bottom - px(self.size()), bottom })
    }

    /// Program to start for another window or profile.
    pub fn item_exe(&self, i: usize) -> Option<String> {
        if let Some(h) = self.item_windows(i).first() {
            return util::window_process(*h).map(|x| x.1);
        }
        match self.item_kind(i)? {
            Kind::App(a) => {
                let p = config::expand_env(&self.cfg.apps[a].path);
                Some(if p.to_ascii_lowercase().ends_with(".lnk") { util::resolve_lnk(&p).unwrap_or(p) } else { p })
            }
            Kind::Running { path, .. } => Some(path),
            _ => None,
        }
    }

    pub fn item_icon(&self, i: usize) -> Option<(Icon, Option<Icon>)> {
        self.items.get(i).map(|it| (it.icon.clone(), it.badge.clone()))
    }

    fn compute(&mut self) {
        let gap = self.gap();
        let bottom = self.bottom_gap();
        let sz = self.size();
        let mag = self.mag();
        let n = self.items.len();
        let base: Vec<f32> = self.items.iter().map(|i| if i.kind == Kind::Sep { SEP_W } else { sz }).collect();
        let base_total: f32 = base.iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
        let mut x = (self.ww - base_total) / 2.0;
        let range = sz * 2.6;
        let mut sizes = Vec::with_capacity(n);
        for (i, b) in base.iter().enumerate() {
            let c = x + b / 2.0;
            x += b + gap;
            if self.items[i].kind == Kind::Sep {
                sizes.push(*b);
                continue;
            }
            let d = (self.mx - c).abs();
            let f = if d < range { (1.0 + (PI * d / range).cos()) / 2.0 } else { 0.0 };
            sizes.push(b * (1.0 + (mag - 1.0) * f * self.hover_t));
        }
        let total: f32 = sizes.iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
        let ph = sz + 2.0 * PAD;
        let hide_off = (1.0 - self.show_t) * (ph + bottom + 8.0);
        let py = self.wh - bottom - ph + hide_off;
        self.panel = Rect::new((self.ww - total) / 2.0 - PAD, py, total + 2.0 * PAD, ph);
        let mut x = self.panel.x + PAD;
        if self.cfg.dock.style == "full" {
            self.panel.x = 0.0;
            self.panel.w = self.ww;
        }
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
            x += size + gap;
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
        let bottom = self.bottom_gap();
        let inside = if self.hovering {
            let p = self.panel;
            let top = p.y - sz * (self.mag() - 1.0) * self.hover_t - 6.0;
            lx >= p.x && lx <= p.x + p.w && ly >= top && ly <= p.y + p.h + bottom
        } else {
            let p = self.base_panel;
            lx >= p.x && lx <= p.x + p.w && ly >= p.y && ly <= p.y + p.h + bottom
        };
        let visible = !self.hidden && (env.dock_up || self.auto_visible(env));
        let dragging = self.drag.as_ref().is_some_and(|d| d.active);
        self.hovering = (inside || dragging) && visible && self.show_t > 0.6;
        if self.hovering && ((lx - self.mx).abs() > 0.01 || (ly - self.my).abs() > 0.01) {
            self.mx = lx;
            self.my = ly;
            self.dirty = true;
        }
        let over = self.hovered_index().filter(|_| !dragging);
        if over != self.rest.map(|r| r.0) {
            self.rest = over.map(|i| (i, Instant::now()));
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
            let away = !self.hovering && self.previewing.is_none() && self.drag.is_none() && c.1 < ps.top - (30.0 * self.s) as i32;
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
            .find(|(i, g)| self.items[*i].kind != Kind::Sep && self.mx >= g.0 - self.gap() / 2.0 && self.mx < g.0 + g.2 + self.gap() / 2.0)
            .map(|(i, _)| i)
    }

    fn paint(&mut self, env: &Env) {
        let dark = env.dark;
        let th = theme(dark);
        let dragging = self.drag.as_ref().filter(|d| d.active).map(|d| d.idx);
        let hovered = if dragging.is_some() { None } else { self.hovered_index() };
        let pressed = self.pressed;
        let drag_out = dragging.is_some() && self.drag_out();
        let (mx, my) = (self.mx, self.my);
        let origin = (self.surf.x, self.surf.y);
        let cv = &mut self.surf.cv;
        cv.clear();
        let p = self.panel;
        let r = self.cfg.dock.corner_radius.clamp(0.0, p.h / 2.0);
        match self.cfg.dock.style.as_str() {
            "attached" | "full" => {
                let r = if self.cfg.dock.style == "full" { 0.0 } else { r };
                cv.shadow(p.x, p.y, p.w, p.h + 20.0, r, 12.0, 0.18, 0.0);
                if let Some(path) = corners_path(p.x, p.y, p.w, p.h + 1.0, [r, r, 0.0, 0.0]) {
                    glass::fill(cv, &env.glass.dock, origin, &path, dark, 1.0);
                }
                // Light edge on top; the sides run off the screen.
                if let Some(path) = corners_path(p.x + 0.5, p.y + 0.5, p.w - 1.0, p.h + 6.0, [r, r, 0.0, 0.0]) {
                    cv.stroke(&path, 1.0, WHITE.alpha(if dark { 0.16 } else { 0.5 }));
                }
            }
            _ => {
                cv.shadow(p.x, p.y, p.w, p.h, r, 14.0, 0.22, 5.0);
                glass::rrect(cv, &env.glass.dock, origin, p.x, p.y, p.w, p.h, r, dark);
            }
        }

        for (i, (it, &(x, y, sz))) in self.items.iter().zip(&self.geo).enumerate() {
            if dragging == Some(i) {
                continue;
            }
            match &it.kind {
                Kind::Sep => {
                    let c = if dark { WHITE.alpha(0.25) } else { BLACK.alpha(0.16) };
                    cv.rrect(x + SEP_W / 2.0 - 0.5, p.y + 10.0, 1.0, p.h - 20.0, 0.5, c);
                }
                _ => draw_icon(cv, it, x, y, sz, 1.0, pressed == Some(i)),
            }
            if let Some(b) = &it.badge {
                let d = sz * 0.42;
                cv.icon(b, x + sz - d * 0.86, y + sz - d * 0.86, d, 1.0);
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
            draw_icon(cv, it, mx - sz / 2.0, my - sz / 2.0, sz, a, false);
            if drag_out {
                let txt = "Remove";
                let tw = cv.measure(txt, 12.0, W::Semibold);
                let (bx, by) = (mx - tw / 2.0 - 10.0, my - sz / 2.0 - 30.0);
                glass::rrect(cv, &env.glass.menus, origin, bx, by, tw + 20.0, 22.0, 11.0, dark);
                cv.text(mx, by + 15.5, txt, 12.0, W::Semibold, th.text, Align::Center);
            }
        }

        if let Some(i) = hovered.filter(|i| self.previewing != Some(*i)) {
            let (x, y, sz) = self.geo[i];
            let name = self.items[i].name.clone();
            let tw = cv.measure(&name, 13.0, W::Regular);
            let (bw, bh) = (tw + 24.0, 26.0);
            let bx = (x + sz / 2.0 - bw / 2.0).clamp(2.0, self.ww - bw - 2.0);
            let by = y - bh - 14.0;
            cv.shadow(bx, by, bw, bh, 7.0, 6.0, 0.22, 2.0);
            // Bubble with a small arrow pointing at the icon.
            let ax = x + sz / 2.0;
            let mut pb = tiny_skia::PathBuilder::new();
            if let Some(body) = rrect_path(bx, by, bw, bh, 7.0) {
                pb.push_path(&body);
            }
            pb.move_to(ax + 6.5, by + bh);
            pb.line_to(ax, by + bh + 6.0);
            pb.line_to(ax - 6.5, by + bh);
            pb.close();
            if let Some(path) = pb.finish() {
                glass::fill(cv, &env.glass.menus, origin, &path, dark, 1.0);
            }
            cv.text(bx + bw / 2.0, by + 17.6, &name, 13.0, W::Regular, th.text, Align::Center);
        }
    }

    fn hit(&self, lx: f32, ly: f32) -> Option<usize> {
        self.geo.iter().enumerate().find_map(|(i, &(x, y, sz))| {
            let ok = self.items[i].kind != Kind::Sep
                && lx >= x - self.gap() / 2.0
                && lx < x + sz + self.gap() / 2.0
                && ly >= y.min(self.panel.y)
                && ly <= self.panel.y + self.panel.h + self.bottom_gap();
            ok.then_some(i)
        })
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        if msg != WM_MOUSEMOVE {
            // After a click, no preview until the mouse has left the icon.
            if let Some(r) = &mut self.rest {
                r.1 = Instant::now() + std::time::Duration::from_secs(3600);
            }
        }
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
        let Some(k) = self.items.get(i).and_then(|it| it.key.as_ref()) else { return vec![] };
        self.windows.iter().zip(&self.keys).filter(|(_, x)| *x == k).map(|(w, _)| w.hwnd).collect()
    }
    /// The running, unpinned item as something that can be pinned.
    pub fn item_entry(&self, i: usize) -> Option<AppEntry> {
        let it = self.items.get(i)?;
        let Kind::Running { path, args } = &it.kind else { return None };
        let icon = self.running_extra.iter().find(|e| Some(&e.key) == it.key.as_ref()).and_then(|e| e.icon.clone());
        Some(AppEntry { name: it.name.clone(), path: path.clone(), args: args.clone(), process: it.process.clone(), icon })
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
                    _ => {
                        if let Some(e) = self.item_entry(i) {
                            util::launch(&e);
                        }
                    }
                }
                self.items[i].launched = Some(Instant::now());
            }
            Kind::Launchpad => env.actions.push(Action::ToggleLaunchpad),
            Kind::Control => env.actions.push(Action::ToggleCC),
            Kind::Trash => util::shell_open("explorer.exe", "shell:RecycleBinFolder", None),
            Kind::Sep => {}
        }
    }

    pub fn drop_files(&mut self, drop: HDROP, env: &mut Env) {
        let mut added = Vec::new();
        {
            for path in util::dropped(drop) {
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
                // A browser's profile shortcut: remember which profile it is.
                let args = if lower.ends_with(".lnk") && process.as_deref().is_some_and(browser::is_browser) { util::lnk_args(&path) } else { String::new() };
                added.push(AppEntry { name, path, args, process, icon: None });
            }
        }
        if !added.is_empty() {
            env.actions.push(Action::AddApps(added));
        }
    }
}

fn draw_icon(cv: &mut Canvas, it: &Item, x: f32, y: f32, sz: f32, alpha: f32, pressed: bool) {
    if it.tile {
        cv.squircle_shadow(x, y, sz, sz, sz * 0.06, 0.28 * alpha, sz * 0.02);
    }
    cv.icon(&it.icon, x, y, sz, if pressed && !it.tile { alpha * 0.6 } else { alpha });
    if pressed {
        // macOS darkens the icon while the button is down.
        if let Some(p) = squircle_path(x, y, sz, sz).filter(|_| it.tile) {
            cv.fill(&p, BLACK.alpha(0.35));
        }
    }
}
