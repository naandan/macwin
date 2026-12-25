#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appicons;
mod apps;
mod audio;
mod bright;
mod browser;
mod clip;
mod config;
mod control;
mod dialog;
mod dock;
mod genie;
mod gfx;
mod glass;
mod hello;
mod http;
mod island;
mod layer;
mod look;
mod keys;
mod launchpad;
mod locpicker;
mod menu;
mod menubar;
mod meter;
mod mission;
mod notify;
mod osd;
mod pager;
mod panel;
mod places;
mod prayer;
mod rates;
mod preview;
mod settings;
mod snapshot;
mod spotlight;
mod store;
mod switcher;
mod symbols;
mod sys;
mod taskbar;
mod textfield;
mod tray;
mod util;
mod widgets;
mod win;
mod wmi;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_TOP, HDROP};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{AppEntry, Config, WIDGET_KINDS};
use crate::gfx::set_style;
use crate::menu::{Anchor, Menu, Popup};
use crate::settings::Pane;
use crate::sys::{Cmd, SysState};
use crate::taskbar::AppBar;
use crate::util::{Battery, Clock, Screen};

#[derive(Clone, Copy, Debug)]
pub enum MenuKind {
    System,
    AppName,
    App(usize),
    Dock(Option<usize>),
    Widget(usize),
    Launchpad,
}

/// Things surfaces ask the app to do.
pub enum Action {
    ToggleCC,
    HideCC,
    ClosePopup,
    Quit,
    Sys(Cmd),
    SetVolume(f32),
    /// Display, 0..1.
    SetBrightness(usize, f32),
    /// Panel under a menu bar icon, whose middle is at this physical x.
    TogglePanel(panel::Kind, i32),
    ToggleMute,
    ToggleDark,
    Lock,
    Screenshot,
    Open(String),
    Keys(Vec<VIRTUAL_KEY>, VIRTUAL_KEY),
    /// Context menu at the cursor.
    ShowMenu(MenuKind),
    /// Menu-bar menu at a physical position.
    PopupMenu(MenuKind, i32, i32),
    AddApps(Vec<AppEntry>),
    /// Index, x, y, size.
    WidgetMoved(usize, f32, f32, f32),
    /// New configuration to apply; the flag asks to save it (false while a slider moves).
    Config(Box<Config>, bool),
    /// Run a menu command by id.
    Command(usize),
    /// Confirmed in an alert (flag: reopen apps afterwards).
    Power(dialog::Kind, bool),
    /// New order of pinned apps (indices into cfg.apps).
    ReorderApps(Vec<usize>),
    RemoveApp(usize),
    ToggleLaunchpad,
    ToggleSearch,
    ToggleNotifications,
    PickLocation,
    /// Ask Windows where this PC is.
    Locate,
    /// Start an app by id and count it as used.
    LaunchApp(String),
    /// Bring an app forward, or start it.
    OpenApp(String),
    Copy(String),
    /// Let the user drag a file out of the notch.
    DragOut(String),
}

/// Shared, per-tick snapshot of the world handed to every surface.
pub struct Env {
    /// Copied texts, the newest first.
    pub clips: Vec<String>,
    pub rates: rates::Rates,
    pub scr: Screen,
    pub cfg: Config,
    pub dark: bool,
    pub sys: SysState,
    pub vol: Option<(f32, bool)>,
    /// Speakers or headphones in use.
    pub sound_name: String,
    /// Screens that can be dimmed.
    pub displays: Vec<bright::Display>,
    /// Open menu bar panel, and whether there are background apps to list.
    pub panel: Option<panel::Kind>,
    pub background: bool,
    pub battery: Option<Battery>,
    pub clock: Clock,
    pub cursor: (i32, i32),
    pub fullscreen: bool,
    /// Keep the Dock up: a window is on its way into it, or Mission Control is open.
    pub dock_up: bool,
    pub cc_open: bool,
    pub actions: Vec<Action>,
    pub active_name: String,
    pub active_hwnd: HWND,
    pub load: meter::Load,
    /// Menu bar height (logical), 0 when disabled.
    pub mb_h: f32,
    /// Physical y of the Dock's bottom edge.
    pub dock_bottom: i32,
    /// Glass of each kind of surface.
    pub glass: glass::Materials,
    /// Bumped whenever the look changes (wallpaper, theme, settings): repaint everything.
    pub bd_gen: u64,
    /// Visible frame of the foreground app window (physical), None for desktop / minimized.
    pub fg_rect: Option<RECT>,
    /// Installed apps.
    pub apps: apps::Apps,
    /// How often each app was started from Launchpad or Search.
    pub used: HashMap<String, u32>,
}

struct App {
    cfg: Config,
    /// Time between animation frames and time spent on each, for `state`.
    pace: Vec<(Duration, Duration)>,
    pace_at: Instant,
    env: Env,
    host: win::Surface,
    dock: dock::Dock,
    menubar: Option<menubar::MenuBar>,
    island: Option<island::Island>,
    cc: control::Control,
    widgets: Vec<widgets::Widget>,
    mb_bar: Option<AppBar>,
    dock_bar: Option<AppBar>,
    sys: Arc<Mutex<SysState>>,
    tx: Sender<Cmd>,
    audio: audio::Audio,
    bright: bright::Bright,
    osd: osd::Osd,
    panel: Option<panel::Panel>,
    meter: std::sync::Arc<std::sync::Mutex<meter::Load>>,
    /// The screen or the work area changed.
    new_screen: bool,
    genie: genie::Genie,
    mission: Option<mission::Mission>,
    switcher: Option<switcher::Switcher>,
    /// Corner the mouse is in, since when, and whether it has done its job.
    corner: Option<(usize, Instant, bool)>,
    /// Shortcuts Windows let us have, for `state`.
    keys_taken: String,
    look: look::Look,
    /// The clipboard changed: how often to try reading it.
    clip_tries: u8,
    last_frame: Instant,
    last_vol_poll: Instant,
    last_slow: Instant,
    last_fg: HWND,
    lbtn_was_down: bool,
    /// Either mouse button.
    btn_was_down: bool,
    store: glass::Store,
    last_fg_rect: Instant,
    popup: Option<Popup>,
    dialog: Option<dialog::Dialog>,
    settings: Option<settings::Settings>,
    launchpad: Option<launchpad::Launchpad>,
    spotlight: Option<spotlight::Spotlight>,
    picker: Option<locpicker::Picker>,
    preview: Option<preview::Preview>,
    notify: notify::Notifications,
    files: spotlight::FileIndex,
    apps_tx: Sender<()>,
    /// Last app list the pins were checked against.
    apps_gen: u64,
}

const HK_CC: i32 = 1;
const HK_QUIT: i32 = 2;
const HK_DOCK: i32 = 3;
const HK_SEARCH: i32 = 4;
const HK_SWITCH: i32 = 5;
const HK_SWITCH_BACK: i32 = 6;
const HK_NEXT_WINDOW: i32 = 7;
const HK_MISSION: i32 = 8;
const HK_WIN_TAB: i32 = 9;
/// Posted by the keyboard hook, with the key in lParam.
const HK_SWITCH_KEY: i32 = 10;
const HK_LOOK: i32 = 11;
const HK_ESCAPE_LOOK: i32 = 12;
/// Posted to start dragging a file out: it runs a message loop of its own.
const DRAG_OUT: u32 = WM_APP + 20;
/// Time for the next frame.
const FRAME: u32 = WM_APP + 22;
/// A FRAME is still in the queue / the last one showed something new.
static PENDING: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Menu command from a second `macwin.exe`.
const REMOTE: u32 = WM_APP + 21;

impl App {
    fn new(host: win::Surface) -> App {
        let (sys, tx) = sys::spawn();
        let (list, apps_tx) = apps::spawn();
        let cfg = config::load();
        let mut env = Env {
            scr: util::screen(),
            cfg: cfg.clone(),
            dark: effective_dark(&cfg),
            sys: SysState::default(),
            vol: None,
            sound_name: String::new(),
            displays: Vec::new(),
            panel: None,
            background: false,
            battery: util::battery(),
            clock: util::clock(),
            cursor: (0, 0),
            fullscreen: false,
            dock_up: false,
            cc_open: false,
            actions: Vec::new(),
            active_name: "File Explorer".into(),
            active_hwnd: HWND::default(),
            load: Default::default(),
            mb_h: 0.0,
            dock_bottom: 0,
            glass: Default::default(),
            bd_gen: 0,
            fg_rect: None,
            apps: list,
            used: load_used(),
            clips: Vec::new(),
            rates: Default::default(),
        };
        set_style(&cfg.appearance);
        let dock = dock::Dock::new(cfg.clone(), &mut env);
        let cc = control::Control::new(&env);
        let notify = notify::Notifications::new(&env);
        let osd = osd::Osd::new(&env);
        let look = look::Look::new(&env);
        let mut app = App {
            cfg,
            pace: Vec::new(),
            pace_at: Instant::now(),
            env,
            host,
            dock,
            menubar: None,
            island: None,
            cc,
            widgets: Vec::new(),
            mb_bar: None,
            dock_bar: None,
            sys,
            tx,
            audio: audio::Audio::new(),
            bright: bright::Bright::spawn(),
            osd,
            panel: None,
            meter: meter::spawn(),
            new_screen: false,
            genie: Default::default(),
            mission: None,
            switcher: None,
            corner: None,
            keys_taken: String::new(),
            look,
            clip_tries: 0,
            last_frame: Instant::now(),
            last_vol_poll: Instant::now(),
            last_slow: Instant::now() - Duration::from_secs(10),
            last_fg: HWND::default(),
            lbtn_was_down: false,
            btn_was_down: false,
            store: glass::Store::default(),
            last_fg_rect: Instant::now(),
            popup: None,
            dialog: None,
            settings: None,
            launchpad: None,
            spotlight: None,
            picker: None,
            preview: None,
            notify,
            files: Default::default(),
            apps_tx,
            apps_gen: 0,
        };
        app.env.vol = app.audio.get();
        app.rebuild();
        app.register_search();
        app.register_windows_keys();
        unsafe {
            let _ = AddClipboardFormatListener(app.host.hwnd);
        }
        if app.cfg.notch.hello {
            if let Some(i) = &mut app.island {
                i.say_hello();
            }
        }
        app
    }

    /// Recreate every surface from `self.cfg`.
    fn rebuild(&mut self) {
        self.popup = None;
        self.preview = None;
        self.panel = None;
        tray::enable(self.cfg.menubar.enabled && self.cfg.menubar.show_background);
        self.island = None;
        self.menubar = None;
        self.mb_bar = None;
        self.dock_bar = None;
        if self.cfg.dock.hide_taskbar {
            taskbar::hide();
        } else {
            taskbar::restore();
        }
        self.env.cfg = self.cfg.clone();
        self.genie.set(&self.cfg.dock.minimize_effect);
        set_style(&self.cfg.appearance);
        self.env.dark = effective_dark(&self.cfg);
        self.compute_layout();
        self.refresh_look();
        if self.cfg.menubar.enabled {
            self.menubar = Some(menubar::MenuBar::new(&self.env));
        }
        self.dock = dock::Dock::new(self.cfg.clone(), &mut self.env);
        if self.cfg.dock.dynamic_island {
            self.island = Some(island::Island::new(&self.env));
        }
        self.cc.relayout(&self.env);
        self.osd.relayout(&self.env);
        self.notify.relayout(&self.env);
        // Widgets that stay keep their window, or they would blink.
        let mut old = std::mem::take(&mut self.widgets);
        for (i, c) in self.cfg.widgets.iter().enumerate() {
            let w = match old.iter().position(|w| w.is(&c.kind)) {
                Some(n) => {
                    let mut w = old.swap_remove(n);
                    w.idx = i;
                    w.configure(&self.env, c);
                    w
                }
                None => widgets::Widget::new(&self.env, i, c),
            };
            self.widgets.push(w);
        }
        self.update_appbars();
        let _ = self.tx.send(Cmd::SetLocation(self.cfg.location.latitude, self.cfg.location.longitude));
    }

    /// (Re)claim the search shortcut.
    fn register_search(&self) {
        unsafe {
            let _ = UnregisterHotKey(self.host.hwnd, HK_SEARCH);
            let m = match self.cfg.search.hotkey.as_str() {
                "ctrl" => MOD_CONTROL,
                "alt" => MOD_ALT,
                _ => return,
            };
            let _ = RegisterHotKey(self.host.hwnd, HK_SEARCH, m | MOD_NOREPEAT, VK_SPACE.0 as u32);
        }
    }

    /// (Re)claim the window shortcuts.
    fn register_windows_keys(&mut self) {
        let w = &self.cfg.windows;
        let list = [
            (HK_NEXT_WINDOW, MOD_ALT, VK_OEM_3, w.alt_tab),
            (HK_MISSION, MOD_CONTROL | MOD_ALT, VK_UP, true),
        ];
        self.keys_taken.clear();
        for (id, m, k, on) in list {
            unsafe {
                let _ = UnregisterHotKey(self.host.hwnd, id);
                if on {
                    let ok = RegisterHotKey(self.host.hwnd, id, m, k.0 as u32).is_ok();
                    self.keys_taken += &format!("{id}={ok} ");
                }
            }
        }
        keys::update(self.host.hwnd, &self.cfg);
        self.keys_taken += &format!("hook={}", keys::active());
    }

    fn switch_apps(&mut self, back: bool) {
        if let Some(s) = &mut self.switcher {
            s.step(back);
            return;
        }
        let apps = self.dock.open_apps();
        if apps.is_empty() {
            return;
        }
        let current = apps[0].wins.contains(&util::foreground());
        self.switcher = Some(switcher::Switcher::new(&self.env, apps, current, back));
        keys::SWITCHING.store(true, Ordering::Relaxed);
    }

    /// Alt+`: the window of the front app that was used longest ago.
    fn next_window(&mut self) {
        // An unused key: without it the app in front takes the lone Alt as "open the menu".
        util::send_keys(&[], VIRTUAL_KEY(0xE8));
        let fg = util::foreground();
        if let Some(h) = self.dock.open_apps().iter().find(|a| a.wins.contains(&fg)).and_then(|a| a.wins.last()).filter(|h| **h != fg) {
            genie::open(*h);
        }
    }

    fn toggle_mission(&mut self) {
        if let Some(m) = &mut self.mission {
            m.close();
            return;
        }
        self.leave_panels();
        let wins = self.dock.open_windows(self.env.scr.mon);
        let mut m = mission::Mission::new(&self.env, wins, util::virtual_desktops(), true);
        m.tick(&mut self.env, 0.001);
        m.open(&self.env);
        // They stay usable, as on macOS.
        for s in [Some(&self.dock.surf), self.menubar.as_ref().map(|b| &b.surf), self.island.as_ref().map(|i| &i.surf)].into_iter().flatten() {
            s.raise();
        }
        self.mission = Some(m);
    }

    /// Hot Corners: the mouse rests in a corner of the screen for a moment.
    fn corners(&mut self) {
        let (c, m) = (self.env.cursor, self.env.scr.mon);
        let (l, r, t, b) = (c.0 <= m.left + 1, c.0 >= m.right - 2, c.1 <= m.top + 1, c.1 >= m.bottom - 2);
        let inside = c.0 >= m.left && c.0 < m.right && c.1 >= m.top && c.1 < m.bottom;
        let at = [l && t, r && t, l && b, r && b].iter().position(|x| *x).filter(|_| inside && !self.btn_was_down && !self.env.fullscreen);
        let Some(i) = at else {
            self.corner = None;
            return;
        };
        let (_, since, done) = *self.corner.get_or_insert((i, Instant::now(), false));
        if done || since.elapsed() < Duration::from_millis(180) {
            return;
        }
        self.corner = Some((i, since, true));
        let w = &self.cfg.windows;
        match [&w.top_left, &w.top_right, &w.bottom_left, &w.bottom_right][i].as_str() {
            "mission" => self.toggle_mission(),
            "desktop" => util::send_keys(&[VK_LWIN], VK_D),
            "apps" => self.toggle_launchpad(),
            "lock" => util::lock_screen(),
            _ => {}
        }
    }

    fn compute_layout(&mut self) {
        self.env.scr = util::screen();
        self.env.mb_h = if self.cfg.menubar.enabled { self.cfg.menubar.height.clamp(22.0, 48.0).round() } else { 0.0 };
        let mon = self.env.scr.mon;
        self.env.dock_bottom = taskbar::visible_bottom_taskbar_top(mon.bottom).unwrap_or(mon.bottom);
        self.refresh_backdrop();
    }

    /// Rebuild the glass when the wallpaper or monitor changed.
    fn refresh_backdrop(&mut self) {
        if self.store.refresh(self.env.scr.mon) {
            self.refresh_look();
        }
    }

    /// Recompute the glass materials and repaint every surface.
    fn refresh_look(&mut self) {
        self.env.glass = self.store.materials(self.env.scr.mon, &self.cfg);
        self.env.bd_gen += 1;
    }

    /// Switch to a new configuration, touching only what changed.
    fn apply(&mut self, mut new: Config, save: bool) {
        if new.widget_grid && !self.cfg.widget_grid {
            config::tidy_widgets(&mut new, widgets::area(&self.env));
        }
        let old = std::mem::replace(&mut self.cfg, new);
        if save {
            config::save(&self.cfg);
        }
        if old == self.cfg {
            if save {
                // End of a slider drag: the bars may have a new size.
                self.update_appbars();
            }
            return;
        }
        let (o, n) = (&old, &self.cfg);
        let kinds = |c: &Config| c.widgets.iter().map(|w| w.kind.clone()).collect::<Vec<_>>();
        if o.dock.hide_taskbar != n.dock.hide_taskbar
            || o.dock.dynamic_island != n.dock.dynamic_island
            || o.menubar.enabled != n.menubar.enabled
            || kinds(o) != kinds(n)
        {
            self.rebuild();
            return;
        }
        let (bar, notch) = (o.menubar.height != n.menubar.height, o.notch.style != n.notch.style);
        let dock = o.dock != n.dock || o.apps != n.apps;
        let widgets = o.widgets != n.widgets;
        let modules = o.control_center != n.control_center;
        let hotkey = o.search.hotkey != n.search.hotkey || o.windows != n.windows;
        if o.location != n.location {
            self.sys.lock().unwrap().weather = None;
            let _ = self.tx.send(Cmd::SetLocation(n.location.latitude, n.location.longitude));
        }
        tray::enable(n.menubar.enabled && n.menubar.show_background);
        set_style(&self.cfg.appearance);
        self.env.dark = effective_dark(&self.cfg);
        self.env.cfg = self.cfg.clone();
        self.genie.set(&self.cfg.dock.minimize_effect);
        if bar {
            self.compute_layout();
            if let Some(m) = &mut self.menubar {
                m.relayout(&self.env);
            }
        }
        if bar || notch {
            if let Some(i) = &mut self.island {
                i.relayout(&self.env);
            }
        }
        if !self.cfg.search.clipboard {
            self.env.clips.clear();
        }
        if hotkey {
            self.register_search();
            self.register_windows_keys();
        }
        if bar {
            self.notify.relayout(&self.env);
        }
        if bar || modules {
            self.cc.relayout(&self.env);
        }
        if dock {
            self.preview = None;
            self.dock.set_cfg(self.cfg.clone(), &self.env);
        }
        if widgets {
            for (w, c) in self.widgets.iter_mut().zip(&self.cfg.widgets) {
                w.configure(&self.env, c);
            }
        }
        if (bar || dock) && save {
            self.update_appbars();
        }
        self.refresh_look();
    }

    fn update_appbars(&mut self) {
        let mon = self.env.scr.mon;
        let s = self.env.scr.s;
        if let Some(mb) = &self.menubar {
            let bar = self.mb_bar.get_or_insert_with(|| AppBar::new(mb.surf.hwnd, ABE_TOP));
            bar.set(RECT { left: mon.left, top: mon.top, right: mon.right, bottom: mon.top + menubar::MenuBar::height_px(&self.env) });
        }
        if self.cfg.dock.reserve_space && self.cfg.dock.autohide == "never" && taskbar::is_hidden() {
            let h = (self.dock.reserve_height() * s).round() as i32;
            let hwnd = self.dock.surf.hwnd;
            let bar = self.dock_bar.get_or_insert_with(|| AppBar::new(hwnd, ABE_BOTTOM));
            bar.set(RECT { left: mon.left, top: self.env.dock_bottom - h, right: mon.right, bottom: self.env.dock_bottom });
        } else {
            self.dock_bar = None;
        }
    }

    fn own_hwnds(&self) -> Vec<HWND> {
        let mut v = vec![self.dock.surf.hwnd, self.cc.surf.hwnd, self.host.hwnd, self.notify.surf.hwnd, self.notify.center.hwnd];
        v.extend(self.launchpad.iter().map(|d| d.surf.hwnd));
        v.extend(self.spotlight.iter().map(|d| d.surf.hwnd));
        v.extend(self.mission.iter().map(|d| d.surf.hwnd));
        v.extend(self.switcher.iter().map(|d| d.surf.hwnd));
        v.extend(self.picker.iter().map(|d| d.surf.hwnd));
        v.extend(self.preview.iter().map(|d| d.surf.hwnd));
        v.extend(self.panel.iter().map(|d| d.surf.hwnd));
        v.push(self.osd.surf.hwnd);
        v.push(self.look.surf.hwnd);
        if let Some(i) = &self.island {
            v.push(i.surf.hwnd);
        }
        if let Some(m) = &self.menubar {
            v.push(m.surf.hwnd);
        }
        v.extend(self.dialog.iter().map(|d| d.surf.hwnd));
        v.extend(self.settings.iter().map(|d| d.surf.hwnd));
        v.extend(self.widgets.iter().map(|w| w.surf.hwnd));
        v
    }

    fn track_foreground(&mut self) {
        let fg = util::foreground();
        if fg == self.last_fg || fg.0.is_null() {
            return;
        }
        self.last_fg = fg;
        if self.own_hwnds().contains(&fg) {
            return;
        }
        let class = util::class_of(fg);
        if matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return;
        }
        self.env.active_hwnd = fg;
        self.env.active_name = if matches!(class.as_str(), "Progman" | "WorkerW") {
            "File Explorer".into()
        } else {
            util::window_process(fg).map(|(_, p)| util::app_display_name(&p)).unwrap_or_else(|| "File Explorer".into())
        };
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;

        self.env.sys = self.sys.lock().unwrap().clone();
        self.env.cc_open = self.cc.is_open();
        self.env.panel = self.panel.as_ref().filter(|p| !p.is_closing()).map(|p| p.kind);
        self.env.displays = self.bright.get();
        self.env.clock = util::clock();
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        self.env.cursor = (p.x, p.y);
        self.track_foreground();
        if now - self.last_fg_rect > Duration::from_millis(150) {
            self.last_fg_rect = now;
            let own = self.own_hwnds();
            self.env.fg_rect = util::foreground_rect(&own);
            if let Some(r) = self.env.fg_rect {
                self.genie.track(util::foreground(), r);
            }
        }

        // The keys count even when the volume can't go any further.
        let key = [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().fold(false, |a, k| a | (unsafe { GetAsyncKeyState(k.0 as i32) } != 0));
        if key || now - self.last_vol_poll > Duration::from_millis(120) {
            self.last_vol_poll = now;
            let v = self.audio.get();
            if let (Some(old), Some(new)) = (self.env.vol, v) {
                if key || (old.0 - new.0).abs() > 0.004 || old.1 != new.1 {
                    self.show_volume(new);
                }
            }
            self.env.vol = v;
        }

        if now - self.last_slow > Duration::from_secs(1) {
            self.last_slow = now;
            let dark = effective_dark(&self.cfg);
            if dark != self.env.dark {
                self.env.dark = dark;
                self.env.bd_gen += 1;
            }
            self.env.battery = util::battery();
            self.env.background = !tray::items().is_empty();
            if self.env.panel == Some(panel::Kind::Sound) {
                self.env.sound_name = self.audio.name();
            }
            self.env.fullscreen = util::foreground_fullscreen(&self.own_hwnds());
            self.env.load = self.meter.lock().unwrap().clone();
            self.dock.refresh_running();
            self.migrate_pins();
            if let Ok(p) = std::env::var("MACWIN_STATE") {
                let _ = std::fs::write(p, self.state());
            }
            if self.cfg.dock.hide_taskbar {
                taskbar::hide(); // re-hide if Explorer restarted or showed it
            }
            self.place_widgets(true);
            if self.env.clock.sec % 5 == 0 {
                self.refresh_backdrop();
            }
        }

        if std::mem::take(&mut self.new_screen) {
            self.relayout();
        }
        self.place_widgets(false);
        if let Some(h) = self.genie.wanted() {
            self.genie(h, true);
        }
        self.genie.tick();
        self.env.dock_up = self.genie.running() || self.mission.is_some();
        self.corners();
        if self.mission.as_mut().is_some_and(|m| !m.tick(&mut self.env, dt)) {
            self.mission = None;
        }
        if self.switcher.as_mut().is_some_and(|m| !m.tick(&self.env)) {
            self.switcher = None;
            keys::SWITCHING.store(false, Ordering::Relaxed);
        }
        self.look.tick(&self.env, dt);
        if self.clip_tries > 0 {
            self.clip_tries = if clip::add(&mut self.env.clips) { 0 } else { self.clip_tries - 1 };
        }

        // Click outside the Control Center closes it.
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
        if down && !self.lbtn_was_down && self.cc.is_open() {
            let c = self.env.cursor;
            let on_bar = self.menubar.as_ref().is_some_and(|m| m.surf.contains_screen(c));
            if !self.cc.contains_screen(c) && !self.dock.cc_button_contains(c) && !on_bar {
                self.cc.set_open(false);
                self.give_back(self.cc.surf.hwnd);
            }
        }
        if down && !self.lbtn_was_down {
            let c = self.env.cursor;
            let on_bar = self.menubar.as_ref().is_some_and(|m| m.surf.contains_screen(c));
            if let Some(p) = self.panel.as_mut().filter(|p| !on_bar && !p.contains_screen(c)) {
                p.close();
            }
        }
        if down && !self.lbtn_was_down && self.notify.is_open() {
            let c = self.env.cursor;
            let on_bar = self.menubar.as_ref().is_some_and(|m| m.surf.contains_screen(c));
            if !on_bar && !self.notify.center.contains_screen(c) {
                self.notify.close();
            }
        }
        // A click anywhere else closes the menu (the menu bar handles its own clicks).
        let right = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } as u16 & 0x8000 != 0;
        let any = down || right;
        if any && !self.btn_was_down {
            let c = self.env.cursor;
            let on_bar = self.menubar.as_ref().is_some_and(|m| m.surf.contains_screen(c));
            if !on_bar && self.popup.as_ref().is_some_and(|p| !p.contains(c)) {
                self.close_popup();
            }
        }
        self.btn_was_down = any;
        self.lbtn_was_down = down;

        self.dock.tick(&mut self.env, dt);
        self.tick_preview(dt);
        self.notify.tick(&mut self.env, dt);
        if let Some(m) = &mut self.menubar {
            m.tick(&mut self.env, dt);
        }
        if let Some(i) = &mut self.island {
            i.tick(&mut self.env, dt);
        }
        self.cc.tick(&mut self.env, dt);
        self.osd.tick(&self.env, dt);
        if self.panel.as_mut().is_some_and(|p| !p.tick(&self.env, dt)) {
            self.close_panel();
        }
        for w in &mut self.widgets {
            w.tick(&mut self.env);
        }
        if self.popup.is_some() {
            if let Some(m) = &mut self.menubar {
                m.slide(&mut self.env);
            }
        }
        if self.popup.as_mut().is_some_and(|p| !p.tick(&self.env)) {
            self.close_popup();
        }
        if self.dialog.as_mut().is_some_and(|d| !d.tick(&mut self.env, dt)) {
            self.dialog = None;
        }
        if self.settings.as_mut().is_some_and(|d| !d.tick(&mut self.env, dt)) {
            self.settings = None;
        }
        if self.launchpad.as_mut().is_some_and(|d| !d.tick(&mut self.env, dt)) {
            self.launchpad = None;
        }
        if self.spotlight.as_mut().is_some_and(|d| !d.tick(&mut self.env, dt)) {
            self.spotlight = None;
        }
        if self.picker.as_mut().is_some_and(|d| !d.tick(&mut self.env, dt)) {
            self.picker = None;
        }
        self.run_actions();
    }

    /// In the notch if it can, otherwise in a panel of its own.
    fn show_volume(&mut self, (v, muted): (f32, bool)) {
        // Their sliders show it already.
        if !self.cfg.sound.indicator || self.cc.is_open() || self.env.panel == Some(panel::Kind::Sound) {
            return;
        }
        match self.island.as_mut().filter(|i| self.cfg.notch.volume_hud && i.free(&self.env)) {
            Some(i) => i.volume_hud(v, muted),
            None => self.osd.show(v, muted),
        }
    }

    /// Control Center takes the keyboard while it's open, for the sliders.
    fn toggle_cc(&mut self) {
        let open = !self.cc.is_open();
        if open {
            self.leave_panels();
            self.bright.refresh();
            self.cc.set_open(true);
            self.cc.tick(&mut self.env, 0.016);
            self.cc.surf.activate();
        } else {
            self.cc.set_open(false);
            self.give_back(self.cc.surf.hwnd);
        }
    }

    fn toggle_panel(&mut self, kind: panel::Kind, cx: i32) {
        if self.panel.as_ref().is_some_and(|p| p.kind == kind && !p.is_closing()) {
            self.panel.as_mut().unwrap().close();
            return;
        }
        self.leave_panels();
        if kind == panel::Kind::Sound {
            self.env.sound_name = self.audio.name();
        }
        let mut p = panel::Panel::new(&self.env, kind, cx);
        p.tick(&self.env, 0.016);
        p.surf.activate();
        self.panel = Some(p);
    }

    fn close_panel(&mut self) {
        if let Some(p) = self.panel.take() {
            self.give_back(p.surf.hwnd);
        }
    }

    /// Return the keyboard to the app that had it before one of our panels.
    fn give_back(&self, from: HWND) {
        let to = self.env.active_hwnd;
        unsafe {
            if util::foreground() == from && IsWindowVisible(to).as_bool() && !IsIconic(to).as_bool() {
                let _ = SetForegroundWindow(to);
            }
        }
    }

    /// Window previews of the Dock item the mouse rests on.
    fn tick_preview(&mut self, dt: f32) {
        if self.popup.is_some() || !self.cfg.dock.previews {
            if let Some(p) = &mut self.preview {
                p.close();
            }
        } else if let Some((i, cx, top)) = self.dock.resting(if self.preview.is_some() { 0.12 } else { 0.45 }) {
            if self.preview.as_ref().is_none_or(|p| p.item != i || p.is_closing()) {
                let wins = self.dock.item_windows(i);
                if let Some(icon) = self.dock.item_icon(i).filter(|_| !wins.is_empty()) {
                    self.preview = Some(preview::Preview::new(&self.env, i, self.dock.item_name(i), icon, &wins, (cx, top)));
                } else if let Some(p) = &mut self.preview {
                    p.close();
                }
            }
        }
        if let Some(p) = &mut self.preview {
            // The Dock was rearranged or the app has quit.
            if !p.shows_any(&self.dock.item_windows(p.item)) {
                p.close();
            }
            let on_item = self.dock.resting(0.0).is_some_and(|r| r.0 == p.item);
            if !p.tick(&self.env, on_item, dt) {
                self.preview = None;
            }
        }
        self.dock.previewing = self.preview.as_ref().filter(|p| !p.is_closing()).map(|p| p.item);
    }

    /// Store apps pinned by their versioned folder lose icon and link on every update:
    /// point them to the app id instead.
    fn migrate_pins(&mut self) {
        let gen = self.env.apps.gen();
        if gen == self.apps_gen {
            return;
        }
        self.apps_gen = gen;
        if !self.cfg.apps.iter().any(|a| util::package_family(&a.path).is_some()) {
            return;
        }
        let list = self.env.apps.get();
        let mut c = self.cfg.clone();
        for a in &mut c.apps {
            let Some(f) = util::package_family(&a.path) else { continue };
            let f = format!("{}!", f.to_ascii_lowercase());
            if let Some(x) = list.iter().find(|x| x.id.to_ascii_lowercase().starts_with(&f)) {
                a.path = x.path();
                a.process = a.process.take().or_else(|| x.entry().process);
            }
        }
        if c != self.cfg {
            self.apply(c, true);
        }
    }

    /// What is going on, as text: for the live test and bug reports (--state <file>).
    fn state(&mut self) -> String {
        let a = self.env.apps.get();
        let mut s = format!(
            "apps={} icons={} system={} weather={} foreground={:?}\n",
            a.len(),
            a.iter().filter(|x| x.icon.is_some()).count(),
            a.iter().filter(|x| x.system).count(),
            self.env.sys.weather.as_ref().map_or(0, |w| w.hours.len()),
            util::window_title(util::foreground()),
        );
        s += &format!("package={:?} login={} config={}\n", store::family(), util::autostart(), config::path().display());
        // While something moved: frames, time between them and time spent on each, in ms.
        let pace = std::mem::take(&mut self.pace);
        if !pace.is_empty() {
            let part = |f: fn(&(Duration, Duration)) -> Duration| {
                let mut v: Vec<f32> = pace.iter().map(|x| f(x).as_secs_f32() * 1000.0).collect();
                v.sort_by(f32::total_cmp);
                format!("median {:.1} p95 {:.1} worst {:.1}", v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1])
            };
            s += &format!("pace frames={} gap {} work {}\n", pace.len(), part(|x| x.0), part(|x| x.1));
        }
        for d in &self.env.displays {
            s += &format!("display name={:?} level={:.2}\n", d.name, d.level);
        }
        s += &format!("volume={:?} output={:?} osd={}\n", self.env.vol, self.audio.name(), self.osd.surf.is_visible());
        s += &format!("genie={}\ngenie last={} pace={}\nspeed={:.0}/{:.0} cpu={:.2}\n", self.genie.note, self.genie.last, self.genie.pace, self.env.load.now.down, self.env.load.now.up, self.env.load.now.cpu);
        s += &format!("panel={:?} cc={} active={:?}\n", self.env.panel, self.cc.is_open(), util::window_title(self.env.active_hwnd));
        s += &tray::state();
        s += &self.menubar.as_ref().map(|m| m.state(self.env.scr.s)).unwrap_or_default();
        s += &self.dock.state();
        s += &self.notify.state();
        if let Some(p) = &self.preview {
            s += &p.state();
        }
        if let Some(l) = &self.launchpad {
            s += &l.state();
        }
        s += &format!("keys {}\n", self.keys_taken);
        s += &format!("clips {}\n", self.env.clips.len());
        s += &self.look.state();
        if let Some(m) = &self.mission {
            s += &m.state();
        }
        if let Some(m) = &self.switcher {
            s += &m.state();
        }
        if let Some(l) = &self.spotlight {
            s += &l.state();
        }
        s
    }

    fn char(&mut self, hwnd: HWND, c: char) {
        if let Some(d) = self.launchpad.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.char(&self.env, c);
        } else if let Some(d) = self.spotlight.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.char(&self.env, c);
        } else if let Some(d) = self.picker.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.char(c);
        }
    }

    fn wheel(&mut self, hwnd: HWND, d: i32) {
        if self.look.surf.hwnd == hwnd {
            self.look.wheel(d);
        } else if let Some(i) = self.island.as_mut().filter(|i| i.surf.hwnd == hwnd) {
            i.wheel(d);
        } else if let Some(s) = self.settings.as_mut().filter(|s| s.surf.hwnd == hwnd) {
            s.wheel(d);
        } else if let Some(s) = self.launchpad.as_mut().filter(|s| s.surf.hwnd == hwnd) {
            s.wheel(d);
        } else if let Some(s) = self.picker.as_mut().filter(|s| s.surf.hwnd == hwnd) {
            s.wheel(d);
        } else if let Some(p) = self.panel.as_mut().filter(|p| p.surf.hwnd == hwnd) {
            p.wheel(&mut self.env, d);
            self.run_actions();
        } else if self.cc.surf.hwnd == hwnd {
            self.cc.wheel(&mut self.env, d);
            self.run_actions();
        } else if self.notify.center.hwnd == hwnd {
            self.notify.wheel(d);
        }
    }

    fn drop_files(&mut self, hwnd: HWND, drop: HDROP) {
        match self.island.as_mut().filter(|i| i.surf.hwnd == hwnd) {
            Some(i) => i.drop_files(util::dropped(drop)),
            None => self.dock.drop_files(drop, &mut self.env),
        }
        self.run_actions();
    }

    fn toggle_launchpad(&mut self) {
        if let Some(l) = &mut self.launchpad {
            l.close();
            return;
        }
        self.leave_panels();
        let _ = self.apps_tx.send(());
        let mut l = launchpad::Launchpad::new(&self.env);
        l.tick(&mut self.env, 0.016);
        l.surf.activate();
        self.launchpad = Some(l);
    }

    fn toggle_search(&mut self) {
        if let Some(l) = &mut self.spotlight {
            l.close();
            return;
        }
        self.leave_panels();
        let _ = self.apps_tx.send(());
        if self.cfg.search.files {
            self.files.refresh();
        }
        let mut l = spotlight::Spotlight::new(&self.env, &self.files);
        l.tick(&mut self.env, 0.016);
        l.surf.activate();
        self.spotlight = Some(l);
    }

    fn pick_location(&mut self) {
        let mut l = locpicker::Picker::new(&self.env);
        l.tick(&mut self.env, 0.016);
        l.surf.activate();
        self.picker = Some(l);
    }

    fn leave_panels(&mut self) {
        self.cc.set_open(false);
        if let Some(p) = &mut self.panel {
            p.close();
        }
        self.notify.close();
        self.popup = None;
        if let Some(l) = &mut self.launchpad {
            l.close();
        }
        if let Some(m) = &mut self.mission {
            m.close();
        }
    }

    fn launch_app(&mut self, id: &str) {
        util::launch(&AppEntry { name: String::new(), path: format!("shell:AppsFolder\\{id}"), args: String::new(), process: None, icon: None });
        *self.env.used.entry(id.into()).or_default() += 1;
        save_used(&self.env.used);
    }

    fn open_app(&mut self, id: &str) {
        let target = self.env.apps.get().into_iter().find(|a| a.id.eq_ignore_ascii_case(id)).and_then(|a| a.entry().process);
        let win = util::app_windows().into_iter().find(|w| {
            w.aumid.as_ref().is_some_and(|a| a.eq_ignore_ascii_case(id)) || target.as_ref() == Some(&w.exe)
        });
        match win {
            Some(w) => genie::open(w.hwnd),
            None if !id.is_empty() => self.launch_app(id),
            None => {}
        }
    }

    fn mouse(&mut self, hwnd: HWND, msg: u32, x: i32, y: i32) {
        let s = self.env.scr.s;
        let (lx, ly) = (x as f32 / s, y as f32 / s);
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        self.env.cursor = (p.x, p.y);
        // Press on a menu title, drag into the menu, release: the release can land anywhere.
        if msg == WM_LBUTTONUP {
            let picked = self.popup.as_mut().filter(|p| p.contains(self.env.cursor)).map(|p| (p.release(&self.env), p.kind));
            if let Some((id, kind)) = picked {
                if let Some(id) = id {
                    self.close_popup();
                    self.exec(id, kind);
                }
                self.run_actions();
                return;
            }
        }
        if self.popup.as_ref().is_some_and(|p| p.hwnd_level(hwnd).is_some()) {
            return;
        }
        if let Some(d) = self.dialog.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(d) = self.settings.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(d) = self.launchpad.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            if self.popup.is_none() {
                d.mouse(&mut self.env, msg, lx, ly);
            }
        } else if let Some(d) = self.mission.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(d) = self.switcher.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&self.env, msg);
        } else if hwnd == self.look.surf.hwnd {
            self.look.mouse(&mut self.env, msg);
        } else if let Some(d) = self.spotlight.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(d) = self.picker.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(d) = self.preview.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.mouse(&self.env, msg, lx, ly);
        } else if hwnd == self.notify.surf.hwnd || hwnd == self.notify.center.hwnd {
            self.notify.mouse(&mut self.env, hwnd == self.notify.center.hwnd, msg, lx, ly);
        } else if hwnd == self.dock.surf.hwnd {
            if msg != WM_MOUSEMOVE {
                if let Some(p) = &mut self.preview {
                    p.close();
                }
            }
            self.dock.mouse(&mut self.env, msg, lx, ly);
        } else if hwnd == self.cc.surf.hwnd {
            self.cc.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(p) = self.panel.as_mut().filter(|p| p.surf.hwnd == hwnd) {
            p.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(m) = self.menubar.as_mut().filter(|m| m.surf.hwnd == hwnd) {
            m.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(i) = self.island.as_mut().filter(|i| i.surf.hwnd == hwnd) {
            i.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(w) = self.widgets.iter_mut().find(|w| w.surf.hwnd == hwnd) {
            w.mouse(&mut self.env, msg);
        }
        self.run_actions();
    }

    fn key(&mut self, hwnd: HWND, k: VIRTUAL_KEY) {
        if let Some(d) = self.dialog.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.key(&mut self.env, k);
        } else if let Some(d) = self.settings.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            if self.popup.is_none() {
                d.key(&mut self.env, k);
            }
        } else if let Some(d) = self.launchpad.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            if self.popup.is_some() {
                self.popup = None;
            } else {
                d.key(&mut self.env, k);
            }
        } else if let Some(d) = self.mission.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.key(&mut self.env, k);
        } else if let Some(d) = self.spotlight.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.key(&mut self.env, k);
        } else if let Some(d) = self.picker.as_mut().filter(|d| d.surf.hwnd == hwnd) {
            d.key(&mut self.env, k);
        } else if let Some(p) = self.panel.as_mut().filter(|p| p.surf.hwnd == hwnd) {
            p.key(&mut self.env, k);
        } else if hwnd == self.cc.surf.hwnd {
            self.cc.key(&mut self.env, k);
            if !self.cc.is_open() {
                self.give_back(hwnd);
            }
        }
        self.run_actions();
    }

    fn close_popup(&mut self) {
        self.popup = None;
        if let Some(m) = &mut self.menubar {
            m.close_menu();
        }
    }

    fn ask(&mut self, kind: dialog::Kind) {
        let mut d = dialog::Dialog::new(&self.env, kind);
        d.tick(&mut self.env, 0.016);
        d.surf.activate();
        self.dialog = Some(d);
    }

    fn open_settings(&mut self, pane: Pane) {
        self.cc.set_open(false);
        match &mut self.settings {
            Some(s) => s.show(pane),
            None => self.settings = Some(settings::Settings::new(&self.env, pane)),
        }
        // Must be on screen before it can take the focus.
        if let Some(s) = &mut self.settings {
            s.tick(&mut self.env, 0.016);
            s.surf.activate();
        }
    }

    fn hotkey(&mut self, id: i32, key: u16) {
        match id {
            HK_SWITCH_KEY => {
                if let Some(s) = &mut self.switcher {
                    s.key(VIRTUAL_KEY(key));
                }
            }
            HK_LOOK => self.look.toggle(util::foreground()),
            HK_ESCAPE_LOOK => self.look.close(),
            HK_CC => self.toggle_cc(),
            HK_QUIT => unsafe { PostQuitMessage(0) },
            HK_DOCK => self.dock.toggle_hidden(),
            HK_SEARCH => self.toggle_search(),
            HK_SWITCH => self.switch_apps(false),
            HK_SWITCH_BACK => self.switch_apps(true),
            HK_NEXT_WINDOW => self.next_window(),
            HK_MISSION | HK_WIN_TAB => self.toggle_mission(),
            _ => {}
        }
    }

    fn relayout(&mut self) {
        let old = (self.env.scr.mon, self.env.scr.s, self.env.dock_bottom);
        self.compute_layout();
        if old == (self.env.scr.mon, self.env.scr.s, self.env.dock_bottom) {
            return; // only the space left for other windows changed
        }
        self.popup = None;
        self.preview = None;
        self.launchpad = None;
        self.spotlight = None;
        self.mission = None;
        self.look.close();
        self.panel = None;
        self.refresh_look();
        for (w, c) in self.widgets.iter_mut().zip(&self.cfg.widgets) {
            w.configure(&self.env, c);
        }
        self.dock.relayout(&self.env);
        if let Some(m) = &mut self.menubar {
            m.relayout(&self.env);
        }
        if let Some(i) = &mut self.island {
            i.relayout(&self.env);
        }
        self.cc.relayout(&self.env);
        self.osd.relayout(&self.env);
        self.notify.relayout(&self.env);
        self.update_appbars();
    }

    /// Animate `h` into or out of its Dock icon.
    fn genie(&mut self, h: HWND, open: bool) {
        let icon = self.dock.icon_rect(h);
        self.genie.start(h, self.env.scr.mon, icon, open);
    }

    /// Keep the widgets just above the desktop. Show Desktop raises it: follow at the next frame.
    fn place_widgets(&self, all: bool) {
        let v: Vec<HWND> = self.widgets.iter().filter(|w| w.surf.is_visible()).map(|w| w.surf.hwnd).collect();
        match win::widget_order(&v) {
            win::Order::Right => {}
            win::Order::Loose if !all => {}
            _ => self.widgets.iter().for_each(|w| w.surf.place_above_desktop()),
        }
    }

    /// Change the configuration, save and apply it.
    fn edit(&mut self, f: impl FnOnce(&mut Config)) {
        let mut c = self.cfg.clone();
        f(&mut c);
        self.apply(c, true);
    }

    fn run_actions(&mut self) {
        while !self.env.actions.is_empty() {
            let acts = std::mem::take(&mut self.env.actions);
            for a in acts {
                self.run(a);
            }
        }
    }

    fn run(&mut self, a: Action) {
        match a {
            Action::ToggleCC => self.toggle_cc(),
            Action::TogglePanel(k, x) => self.toggle_panel(k, x),
            Action::SetBrightness(i, v) => self.bright.set(i, v),
            Action::HideCC => self.cc.set_open(false),
            Action::ClosePopup => self.close_popup(),
            Action::Quit => unsafe { PostQuitMessage(0) },
            Action::Sys(c) => {
                let _ = self.tx.send(c);
            }
            Action::SetVolume(v) => {
                self.audio.set(v);
                self.env.vol = self.audio.get();
            }
            Action::ToggleMute => {
                if let Some((_, m)) = self.env.vol {
                    self.audio.set_mute(!m);
                    self.env.vol = self.audio.get();
                }
            }
            // Out of reach for a packaged app: show the Windows page instead.
            Action::ToggleDark if store::packaged() => util::shell_open("ms-settings:colors", "", None),
            Action::ToggleDark => {
                let dark = !self.env.dark;
                util::set_dark(dark);
                // The switch drives Windows, so MacWin goes back to following it.
                let mut c = self.cfg.clone();
                c.appearance.theme = "system".into();
                self.apply(c, true);
                self.env.dark = dark;
                self.env.bd_gen += 1;
            }
            Action::Lock => {
                self.cc.set_open(false);
                util::lock_screen();
            }
            Action::Screenshot => {
                self.cc.set_open(false);
                util::shell_open("ms-screenclip:", "", None);
            }
            Action::Open(target) => {
                self.cc.set_open(false);
                util::shell_open(&target, "", None);
            }
            Action::Keys(mods, key) => {
                self.cc.set_open(false);
                util::send_keys(&mods, key);
            }
            Action::ShowMenu(kind) => {
                let mut p = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut p);
                }
                self.menu(kind, p.x, p.y, true);
            }
            Action::PopupMenu(kind, x, y) => {
                if let Some(p) = &mut self.panel {
                    p.close();
                }
                self.menu(kind, x, y, false);
            }
            Action::Config(c, save) => self.apply(*c, save),
            Action::Command(id) => self.exec(id, MenuKind::System),
            Action::Power(kind, reopen) => match kind {
                dialog::Kind::Shutdown => util::shutdown_pc(reopen),
                dialog::Kind::Restart => util::restart_pc(reopen),
                dialog::Kind::LogOut => util::log_out(),
                dialog::Kind::EmptyTrash => util::empty_recycle_bin(),
                dialog::Kind::About => util::shell_open("ms-settings:about", "", None),
            },
            Action::AddApps(apps) => {
                self.edit(|c| c.apps.extend(apps));
            }
            Action::ReorderApps(order) => {
                let n = self.cfg.apps.len();
                if order.len() == n && order.iter().all(|&i| i < n) {
                    self.edit(|c| c.apps = order.iter().map(|&i| c.apps[i].clone()).collect());
                }
            }
            Action::RemoveApp(i) => {
                if i < self.cfg.apps.len() {
                    self.edit(|c| {
                        c.apps.remove(i);
                    });
                }
            }
            Action::ToggleLaunchpad => self.toggle_launchpad(),
            Action::ToggleSearch => self.toggle_search(),
            Action::ToggleNotifications => {
                if self.cfg.notifications.enabled {
                    self.cc.set_open(false);
                    if let Some(p) = &mut self.panel {
                        p.close();
                    }
                    self.notify.toggle();
                } else {
                    util::send_keys(&[VK_LWIN], VK_N);
                }
            }
            Action::PickLocation => self.pick_location(),
            Action::Locate => {
                self.sys.lock().unwrap().locate = sys::Locate::Busy;
                self.env.sys.locate = sys::Locate::Busy;
                let _ = self.tx.send(Cmd::Locate);
            }
            Action::LaunchApp(id) => self.launch_app(&id),
            Action::OpenApp(id) => self.open_app(&id),
            Action::Copy(t) => util::set_clipboard_text(&t),
            Action::DragOut(p) => {
                DRAG.with(|d| *d.borrow_mut() = Some(p));
                unsafe {
                    let _ = PostMessageW(self.host.hwnd, DRAG_OUT, WPARAM(0), LPARAM(0));
                }
            }
            Action::WidgetMoved(i, x, y, size) => {
                if let Some(w) = self.cfg.widgets.get_mut(i) {
                    w.x = x;
                    w.y = y;
                    w.size = size;
                    config::save(&self.cfg);
                    self.env.cfg = self.cfg.clone();
                }
            }
        }
    }

    // ------------------------------------------------------------------ menus

    fn menu(&mut self, kind: MenuKind, x: i32, y: i32, at_cursor: bool) {
        let mut m = Menu::new();
        match kind {
            MenuKind::System => system_menu(&mut m),
            MenuKind::AppName => {
                let n = self.env.active_name.clone();
                m.item(ID_APP_SHOW_IN_EXPLORER, "Show in File Explorer", false);
                m.sep();
                m.item(ID_APP_HIDE, &format!("Hide {n}"), false);
                m.item(ID_APP_QUIT, &format!("Quit {n}\tAlt+F4"), false);
            }
            MenuKind::App(i) => app_menu(&mut m, i),
            MenuKind::Dock(item) => {
                if let Some(i) = item {
                    self.dock_item_menu(&mut m, i);
                }
                m.sub("Automatically Hide Dock", hide_menu(&self.cfg));
                m.item(ID_MAGNIFY, "Magnification", self.cfg.dock.magnification > 1.01);
                m.item(ID_DOCK_SETTINGS, "Dock Settings…", false);
                m.sep();
                m.item(ID_QUIT_MACWIN, "Quit MacWin\tAlt+Ctrl+Q", false);
            }
            MenuKind::Widget(_) => {
                m.item(ID_WIDGET_REMOVE, "Remove Widget", false);
                m.sub("Add Widget", widgets_menu(&self.cfg));
                m.item(ID_LOCATION, "Change Location…", false);
                m.item(ID_FAHRENHEIT, "Use Fahrenheit", self.cfg.weather.fahrenheit);
                m.sep();
                m.item(ID_WIDGET_SETTINGS, "Widget Settings…", false);
            }
            MenuKind::Launchpad => {
                let c = &self.cfg.launchpad;
                if self.launchpad.as_ref().is_some_and(|l| l.menu_id.is_some()) {
                    m.item(ID_LP_ADD, "Add to Dock", false);
                    m.item(ID_LP_HIDE, "Hide App", false);
                    m.sep();
                }
                let mut s = Menu::new();
                s.item(ID_LP_NAME, "Name", c.sort == "name");
                s.item(ID_LP_USED, "Most Used", c.sort == "used");
                s.item(ID_LP_CUSTOM, "My Own Order", c.sort == "custom");
                m.sub("Sort By", s);
                m.item(ID_LP_SYSTEM, "Hide System Apps", c.hide_system);
                if !c.hidden.is_empty() {
                    m.item(ID_LP_UNHIDE, &format!("Show {} Hidden App{}", c.hidden.len(), if c.hidden.len() == 1 { "" } else { "s" }), false);
                }
                m.sep();
                m.item(ID_LP_SETTINGS, "Apps Settings…", false);
            }
        }
        // Menus opened in the lower half of the screen grow upwards.
        let mon = self.env.scr.mon;
        let up = at_cursor && y > mon.top + (mon.bottom - mon.top) / 2;
        self.popup = Some(Popup::open(&self.env, m, kind, if up { Anchor::Above(x, y) } else { Anchor::Below(x, y) }));
    }

    fn dock_item_menu(&self, m: &mut Menu, i: usize) {
        use dock::Kind;
        let Some(kind) = self.dock.item_kind(i) else { return };
        match kind {
            Kind::App(_) | Kind::Running { .. } => {
                let running = self.dock.item_running(i);
                m.item(ID_DOCK_OPEN, if running { "Show" } else { "Open" }, false);
                m.item(ID_DOCK_NEW, "New Window", false);
                let p = self.dock.item_process(i).map(|e| browser::profiles(&e)).unwrap_or_default();
                if p.len() > 1 {
                    let mut s = Menu::new();
                    for (n, x) in p.iter().take(ID_PROFILES).enumerate() {
                        s.item(ID_PROFILE + n, &x.name, false);
                    }
                    m.sub("Open Profile", s);
                }
                m.sep();
                if let Kind::App(ai) = kind {
                    let n = self.cfg.apps.len();
                    if ai > 0 {
                        m.item(ID_DOCK_LEFT, "Move Left", false);
                    }
                    if ai + 1 < n {
                        m.item(ID_DOCK_RIGHT, "Move Right", false);
                    }
                    m.item(ID_DOCK_REMOVE, "Remove from Dock", false);
                } else {
                    m.item(ID_DOCK_KEEP, "Keep in Dock", false);
                }
                m.item(ID_DOCK_SHOW_IN_EXPLORER, "Show in File Explorer", false);
                if running {
                    m.sep();
                    m.item(ID_DOCK_QUIT, "Quit", false);
                }
                m.sep();
            }
            Kind::Trash => {
                m.item(ID_DOCK_OPEN, "Open", false);
                m.item(ID_EMPTY_TRASH, "Empty Recycle Bin…", false);
                m.sep();
            }
            _ => {}
        }
    }

    fn exec(&mut self, cmd: usize, kind: MenuKind) {
        let target = self.env.active_hwnd;
        let keys = |mods: &[VIRTUAL_KEY], k: VIRTUAL_KEY| util::send_keys_to(target, mods, k);
        let dock_item = match kind {
            MenuKind::Dock(i) => i,
            _ => None,
        };
        match cmd {
            // ---- active app
            ID_APP_SHOW_IN_EXPLORER => {
                if let Some((_, p)) = util::window_process(target) {
                    util::shell_open("explorer.exe", &format!("/select,\"{p}\""), None);
                }
            }
            ID_APP_HIDE => util::minimize(target),
            ID_APP_QUIT | ID_CLOSE_WINDOW => util::close_window(target),
            ID_NEW_WINDOW => keys(&[VK_CONTROL], VK_N),
            ID_NEW_TAB => keys(&[VK_CONTROL], VK_T),
            ID_OPEN => keys(&[VK_CONTROL], VK_O),
            ID_SAVE => keys(&[VK_CONTROL], VK_S),
            ID_SAVE_AS => keys(&[VK_CONTROL, VK_SHIFT], VK_S),
            ID_PRINT => keys(&[VK_CONTROL], VK_P),
            ID_UNDO => keys(&[VK_CONTROL], VK_Z),
            ID_REDO => keys(&[VK_CONTROL], VK_Y),
            ID_CUT => keys(&[VK_CONTROL], VK_X),
            ID_COPY => keys(&[VK_CONTROL], VK_C),
            ID_PASTE => keys(&[VK_CONTROL], VK_V),
            ID_SELECT_ALL => keys(&[VK_CONTROL], VK_A),
            ID_FIND => keys(&[VK_CONTROL], VK_F),
            ID_EMOJI => keys(&[VK_LWIN], VK_OEM_PERIOD),
            ID_ZOOM_IN => keys(&[VK_CONTROL], VK_OEM_PLUS),
            ID_ZOOM_OUT => keys(&[VK_CONTROL], VK_OEM_MINUS),
            ID_ZOOM_RESET => keys(&[VK_CONTROL], VK_0),
            ID_RELOAD => keys(&[], VK_F5),
            ID_FULLSCREEN => keys(&[], VK_F11),
            ID_MINIMIZE => util::minimize(target),
            ID_ZOOM_WINDOW => util::toggle_maximize(target),
            ID_TILE_LEFT => keys(&[VK_LWIN], VK_LEFT),
            ID_TILE_RIGHT => keys(&[VK_LWIN], VK_RIGHT),
            ID_TASK_VIEW => util::send_keys(&[VK_LWIN], VK_TAB),
            ID_SHOW_DESKTOP => util::send_keys(&[VK_LWIN], VK_D),
            ID_HELP => keys(&[], VK_F1),
            ID_TIPS => util::shell_open("ms-get-started:", "", None),

            // ---- system
            ID_ABOUT => self.ask(dialog::Kind::About),
            ID_SYS_SETTINGS => util::shell_open("ms-settings:", "", None),
            ID_FORCE_QUIT => util::shell_open("taskmgr.exe", "", None),
            ID_SLEEP => util::sleep_pc(),
            ID_RESTART => self.ask(dialog::Kind::Restart),
            ID_SHUTDOWN => self.ask(dialog::Kind::Shutdown),
            ID_LOCK => util::lock_screen(),
            ID_LOGOUT => self.ask(dialog::Kind::LogOut),
            ID_QUIT_MACWIN => unsafe { PostQuitMessage(0) },

            // ---- dock item
            ID_DOCK_OPEN | ID_DOCK_NEW => {
                if let Some(i) = dock_item {
                    self.dock.activate(i, &mut self.env, cmd == ID_DOCK_NEW);
                }
            }
            ID_DOCK_QUIT => {
                if let Some(i) = dock_item {
                    for h in self.dock.item_windows(i) {
                        util::close_window(h);
                    }
                }
            }
            ID_DOCK_REMOVE => {
                if let Some(dock::Kind::App(ai)) = dock_item.and_then(|i| self.dock.item_kind(i)) {
                    self.edit(|c| {
                        c.apps.remove(ai);
                    });
                }
            }
            ID_DOCK_LEFT | ID_DOCK_RIGHT => {
                if let Some(dock::Kind::App(ai)) = dock_item.and_then(|i| self.dock.item_kind(i)) {
                    let j = if cmd == ID_DOCK_LEFT { ai.wrapping_sub(1) } else { ai + 1 };
                    if j < self.cfg.apps.len() {
                        self.edit(|c| c.apps.swap(ai, j));
                    }
                }
            }
            ID_AUTOHIDE_SMART | ID_AUTOHIDE_ALWAYS | ID_AUTOHIDE_NEVER => {
                let mode = match cmd {
                    ID_AUTOHIDE_SMART => "smart",
                    ID_AUTOHIDE_ALWAYS => "always",
                    _ => "never",
                };
                self.edit(|c| c.dock.autohide = mode.into());
            }
            ID_DOCK_KEEP => {
                if let Some(i) = dock_item {
                    if let Some(e) = self.dock.item_entry(i) {
                        self.edit(|c| c.apps.push(e));
                    }
                }
            }
            ID_DOCK_SHOW_IN_EXPLORER => {
                if let Some(i) = dock_item {
                    let path = match self.dock.item_kind(i) {
                        Some(dock::Kind::App(ai)) => Some(config::expand_env(&self.cfg.apps[ai].path)),
                        Some(dock::Kind::Running { path, .. }) => Some(path),
                        _ => None,
                    };
                    if let Some(p) = path.filter(|p| !p.starts_with("shell:")) {
                        util::shell_open("explorer.exe", &format!("/select,\"{p}\""), None);
                    }
                }
            }
            ID_EMPTY_TRASH => self.ask(dialog::Kind::EmptyTrash),

            // ---- settings
            ID_MAGNIFY => self.edit(|c| c.dock.magnification = if c.dock.magnification > 1.01 { 1.0 } else { 1.7 }),
            ID_FAHRENHEIT => self.edit(|c| c.weather.fahrenheit = !c.weather.fahrenheit),
            ID_SETTINGS => self.open_settings(Pane::General),
            ID_DOCK_SETTINGS => self.open_settings(Pane::Dock),
            ID_WIDGET_SETTINGS => self.open_settings(Pane::Widgets),
            ID_RESET_GLASS => self.edit(|c| {
                let d = config::AppearanceCfg::default();
                c.glass = Default::default();
                c.appearance.vibrancy = d.vibrancy;
                c.appearance.shadow = d.shadow;
            }),
            ID_HELLO => {
                if let Some(i) = &mut self.island {
                    i.say_hello();
                }
            }
            ID_OPEN_ICONS => {
                let d = config::expand_env(&self.cfg.dock.icons_dir);
                let _ = std::fs::create_dir_all(&d);
                util::shell_open("explorer.exe", &format!("\"{d}\""), None);
            }
            ID_EDIT_CONFIG => util::shell_open("notepad.exe", &format!("\"{}\"", config::path().display()), None),
            ID_RELOAD_MACWIN => {
                self.cfg = config::load();
                self.rebuild();
            }
            ID_WIDGET_REMOVE => {
                if let MenuKind::Widget(i) = kind {
                    if i < self.cfg.widgets.len() {
                        self.edit(|c| {
                            c.widgets.remove(i);
                        });
                    }
                }
            }
            ID_LOCATION => self.pick_location(),
            ID_LAUNCHPAD => self.toggle_launchpad(),
            ID_SEARCH => self.toggle_search(),
            ID_MISSION => self.toggle_mission(),
            ID_TEST_NOTE => self.notify.test(),
            ID_NOTE_ACCESS => util::shell_open("ms-settings:privacy-notifications", "", None),
            ID_LP_NAME | ID_LP_USED | ID_LP_CUSTOM => {
                let s = match cmd {
                    ID_LP_NAME => "name",
                    ID_LP_USED => "used",
                    _ => "custom",
                };
                self.edit(|c| c.launchpad.sort = s.into());
            }
            ID_LP_SYSTEM => self.edit(|c| c.launchpad.hide_system = !c.launchpad.hide_system),
            ID_LP_UNHIDE => self.edit(|c| c.launchpad.hidden.clear()),
            ID_LP_SETTINGS => {
                if let Some(l) = &mut self.launchpad {
                    l.close();
                }
                self.open_settings(Pane::Launchpad);
            }
            ID_LP_ADD | ID_LP_HIDE => {
                if let Some(id) = self.launchpad.as_ref().and_then(|l| l.menu_id.clone()) {
                    if cmd == ID_LP_HIDE {
                        self.edit(|c| c.launchpad.hidden.push(id));
                    } else if let Some(a) = self.env.apps.get().into_iter().find(|a| a.id == id) {
                        self.edit(|c| c.apps.push(a.entry()));
                    }
                }
            }
            c if (ID_PROFILE..ID_PROFILE + ID_PROFILES).contains(&c) => {
                let Some(i) = dock_item else { return };
                let list = self.dock.item_process(i).map(|e| browser::profiles(&e)).unwrap_or_default();
                if let (Some(p), Some(exe)) = (list.get(c - ID_PROFILE), self.dock.item_exe(i)) {
                    util::shell_open(&exe, &format!("--profile-directory=\"{}\"", p.dir), None);
                }
            }
            ID_TIDY => {
                let area = widgets::area(&self.env);
                self.edit(|c| config::tidy_widgets(c, area));
            }
            ID_RESET_WIDGETS => self.edit(|c| {
                let defaults = config::default_widgets();
                c.widget_size = config::WIDGET_SIZE;
                for w in &mut c.widgets {
                    if let Some(d) = defaults.iter().find(|d| d.kind == w.kind) {
                        *w = d.clone();
                    }
                }
            }),
            c if (ID_WIDGET_KIND..ID_WIDGET_KIND + WIDGET_KINDS.len()).contains(&c) => {
                let area = widgets::area(&self.env);
                self.edit(|cfg| settings::toggle_widget(cfg, WIDGET_KINDS[c - ID_WIDGET_KIND].0, area));
            }
            _ => {}
        }
    }
}

// Menu command ids.
const ID_APP_SHOW_IN_EXPLORER: usize = 600;
const ID_APP_HIDE: usize = 601;
const ID_APP_QUIT: usize = 602;
const ID_NEW_WINDOW: usize = 610;
const ID_NEW_TAB: usize = 611;
const ID_OPEN: usize = 612;
const ID_SAVE: usize = 613;
const ID_SAVE_AS: usize = 614;
const ID_PRINT: usize = 615;
const ID_CLOSE_WINDOW: usize = 616;
const ID_UNDO: usize = 620;
const ID_REDO: usize = 621;
const ID_CUT: usize = 622;
const ID_COPY: usize = 623;
const ID_PASTE: usize = 624;
const ID_SELECT_ALL: usize = 625;
const ID_FIND: usize = 626;
const ID_EMOJI: usize = 627;
const ID_ZOOM_IN: usize = 630;
const ID_ZOOM_OUT: usize = 631;
const ID_ZOOM_RESET: usize = 632;
const ID_RELOAD: usize = 633;
const ID_FULLSCREEN: usize = 634;
const ID_MINIMIZE: usize = 640;
const ID_ZOOM_WINDOW: usize = 641;
const ID_TILE_LEFT: usize = 642;
const ID_TILE_RIGHT: usize = 643;
const ID_TASK_VIEW: usize = 644;
const ID_SHOW_DESKTOP: usize = 645;
const ID_HELP: usize = 650;
const ID_TIPS: usize = 651;

const ID_ABOUT: usize = 401;
const ID_SYS_SETTINGS: usize = 402;
const ID_SLEEP: usize = 403;
const ID_RESTART: usize = 404;
const ID_SHUTDOWN: usize = 405;
const ID_LOCK: usize = 406;
const ID_LOGOUT: usize = 407;
const ID_QUIT_MACWIN: usize = 408;
const ID_FORCE_QUIT: usize = 409;

const ID_DOCK_OPEN: usize = 101;
const ID_DOCK_NEW: usize = 102;
const ID_DOCK_REMOVE: usize = 103;
const ID_DOCK_KEEP: usize = 104;
const ID_DOCK_QUIT: usize = 105;
const ID_DOCK_SHOW_IN_EXPLORER: usize = 106;
const ID_EMPTY_TRASH: usize = 107;
const ID_DOCK_LEFT: usize = 108;
const ID_DOCK_RIGHT: usize = 109;
const ID_AUTOHIDE_SMART: usize = 230;
const ID_AUTOHIDE_ALWAYS: usize = 231;
const ID_AUTOHIDE_NEVER: usize = 232;

const ID_MAGNIFY: usize = 201;
pub const ID_SETTINGS: usize = 202;
const ID_DOCK_SETTINGS: usize = 203;
const ID_WIDGET_SETTINGS: usize = 204;
pub const ID_RESET_GLASS: usize = 205;
pub const ID_HELLO: usize = 206;
const ID_EDIT_CONFIG: usize = 212;
const ID_RELOAD_MACWIN: usize = 213;
const ID_OPEN_ICONS: usize = 214;

const ID_WIDGET_KIND: usize = 300;
const ID_FAHRENHEIT: usize = 390;
const ID_RESET_WIDGETS: usize = 391;
pub const ID_TIDY: usize = 392;
const ID_WIDGET_REMOVE: usize = 501;
const ID_LOCATION: usize = 510;
pub const ID_LAUNCHPAD: usize = 511;
pub const ID_SEARCH: usize = 512;
pub const ID_MISSION: usize = 515;
pub const ID_TEST_NOTE: usize = 513;
pub const ID_NOTE_ACCESS: usize = 514;
const ID_LP_NAME: usize = 520;
const ID_LP_USED: usize = 521;
const ID_LP_CUSTOM: usize = 522;
const ID_LP_SYSTEM: usize = 523;
pub const ID_LP_UNHIDE: usize = 524;
const ID_LP_SETTINGS: usize = 525;
const ID_LP_ADD: usize = 526;
const ID_LP_HIDE: usize = 527;
const ID_PROFILE: usize = 700;
const ID_PROFILES: usize = 40;

fn used_path() -> std::path::PathBuf {
    config::dir().join("usage.json")
}

fn load_used() -> HashMap<String, u32> {
    std::fs::read_to_string(used_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_used(u: &HashMap<String, u32>) {
    if let Ok(t) = serde_json::to_string(u) {
        let _ = std::fs::write(used_path(), t);
    }
}

/// Theme after the user's override.
fn effective_dark(cfg: &Config) -> bool {
    match cfg.appearance.theme.as_str() {
        "light" => false,
        "dark" => true,
        _ => util::is_dark(),
    }
}

fn system_menu(m: &mut Menu) {
    m.item(ID_ABOUT, "About This PC", false);
    m.item(ID_SYS_SETTINGS, "System Settings…", false);
    m.item(ID_SETTINGS, "MacWin Settings…", false);
    m.sep();
    m.item(ID_FORCE_QUIT, "Force Quit…\tShift+Ctrl+Esc", false);
    m.sep();
    m.item(ID_SLEEP, "Sleep", false);
    m.item(ID_RESTART, "Restart…", false);
    m.item(ID_SHUTDOWN, "Shut Down…", false);
    m.sep();
    m.item(ID_LOCK, "Lock Screen\tWin+L", false);
    m.item(ID_LOGOUT, "Log Out…", false);
    m.sep();
    m.item(ID_QUIT_MACWIN, "Quit MacWin\tAlt+Ctrl+Q", false);
}

fn app_menu(m: &mut Menu, i: usize) {
    match i {
        0 => {
            m.item(ID_NEW_WINDOW, "New Window\tCtrl+N", false);
            m.item(ID_NEW_TAB, "New Tab\tCtrl+T", false);
            m.item(ID_OPEN, "Open…\tCtrl+O", false);
            m.sep();
            m.item(ID_SAVE, "Save\tCtrl+S", false);
            m.item(ID_SAVE_AS, "Save As…\tShift+Ctrl+S", false);
            m.sep();
            m.item(ID_PRINT, "Print…\tCtrl+P", false);
            m.sep();
            m.item(ID_CLOSE_WINDOW, "Close Window", false);
        }
        1 => {
            m.item(ID_UNDO, "Undo\tCtrl+Z", false);
            m.item(ID_REDO, "Redo\tCtrl+Y", false);
            m.sep();
            m.item(ID_CUT, "Cut\tCtrl+X", false);
            m.item(ID_COPY, "Copy\tCtrl+C", false);
            m.item(ID_PASTE, "Paste\tCtrl+V", false);
            m.item(ID_SELECT_ALL, "Select All\tCtrl+A", false);
            m.sep();
            m.item(ID_FIND, "Find…\tCtrl+F", false);
            m.sep();
            m.item(ID_EMOJI, "Emoji & Symbols\tWin+.", false);
        }
        2 => {
            m.item(ID_ZOOM_IN, "Zoom In\tCtrl++", false);
            m.item(ID_ZOOM_OUT, "Zoom Out\tCtrl+-", false);
            m.item(ID_ZOOM_RESET, "Actual Size\tCtrl+0", false);
            m.sep();
            m.item(ID_RELOAD, "Reload\tF5", false);
            m.item(ID_FULLSCREEN, "Enter Full Screen\tF11", false);
        }
        3 => {
            m.item(ID_MINIMIZE, "Minimize", false);
            m.item(ID_ZOOM_WINDOW, "Zoom", false);
            m.sep();
            m.item(ID_TILE_LEFT, "Tile Window to Left of Screen\tWin+Left", false);
            m.item(ID_TILE_RIGHT, "Tile Window to Right of Screen\tWin+Right", false);
            m.sep();
            m.item(ID_TASK_VIEW, "Task View\tWin+Tab", false);
            m.item(ID_SHOW_DESKTOP, "Show Desktop\tWin+D", false);
        }
        _ => {
            m.item(ID_HELP, "Help\tF1", false);
            m.item(ID_TIPS, "Windows Tips", false);
        }
    }
}

fn hide_menu(cfg: &Config) -> Menu {
    let d = &cfg.dock;
    let mut m = Menu::new();
    m.item(ID_AUTOHIDE_SMART, "When a Window Overlaps", d.autohide == "smart");
    m.item(ID_AUTOHIDE_ALWAYS, "Always", d.autohide == "always");
    m.item(ID_AUTOHIDE_NEVER, "Only in Full Screen", d.autohide == "never");
    m
}

fn widgets_menu(cfg: &Config) -> Menu {
    let mut m = Menu::new();
    for (i, (kind, label)) in WIDGET_KINDS.iter().enumerate() {
        m.item(ID_WIDGET_KIND + i, label, cfg.widgets.iter().any(|w| w.kind == *kind));
    }
    m
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// File being dragged out of the notch.
    static DRAG: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|cell| {
        // Re-entrant messages (sent while we're inside a handler) fall through to DefWindowProc.
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(a) = g.as_mut() {
                f(a);
            }
        }
    });
}

/// Ticks in step with the screen while something moves (WM_TIMER is too coarse and irregular
/// for that), and about 60 times a second otherwise.
fn frame_clock(host: isize) {
    let mut last = Instant::now();
    loop {
        let t = Instant::now();
        let ok = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_ok();
        if !ok || t.elapsed() < Duration::from_millis(1) {
            std::thread::sleep(Duration::from_millis(4));
        }
        let min = if BUSY.load(Ordering::Relaxed) { 7 } else { 14 };
        if last.elapsed() < Duration::from_millis(min) || PENDING.swap(true, Ordering::AcqRel) {
            continue;
        }
        last = Instant::now();
        if unsafe { PostMessageW(HWND(host as *mut _), FRAME, WPARAM(0), LPARAM(0)) }.is_err() {
            PENDING.store(false, Ordering::Release);
        }
    }
}

/// Some window is being minimized.
unsafe extern "system" fn minimized(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_app(|a| a.genie(hwnd, false));
}

/// Sent to every window when Explorer has started its taskbar.
fn taskbar_created() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE if !win::Surface::takes_focus(hwnd) => return LRESULT(MA_NOACTIVATE as isize),
        FRAME => {
            let n = win::PRESENTS.load(Ordering::Relaxed);
            let t = Instant::now();
            with_app(|a| a.tick());
            let shown = win::PRESENTS.load(Ordering::Relaxed) != n;
            if BUSY.swap(shown, Ordering::Relaxed) && shown {
                with_app(|a| {
                    if a.pace.len() < 1000 {
                        a.pace.push((t - a.pace_at, t.elapsed()));
                    }
                });
            }
            with_app(|a| a.pace_at = t);
            PENDING.store(false, Ordering::Release);
            return LRESULT(0);
        }
        WM_TIMER => {
            with_app(|a| a.tick());
            return LRESULT(0);
        }
        WM_HOTKEY => {
            with_app(|a| a.hotkey(wp.0 as i32, lp.0 as u16));
            return LRESULT(0);
        }
        WM_CLIPBOARDUPDATE => {
            with_app(|a| a.clip_tries = if a.cfg.search.clipboard { 30 } else { 0 });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            with_app(|a| a.key(hwnd, VIRTUAL_KEY(wp.0 as u16)));
            return LRESULT(0);
        }
        WM_CHAR => {
            // UTF-16 surrogates (emoji) aren't worth searching for.
            if let Some(c) = char::from_u32(wp.0 as u32) {
                with_app(|a| a.char(hwnd, c));
            }
            return LRESULT(0);
        }
        REMOTE if matches!(wp.0, ID_LAUNCHPAD | ID_SEARCH | ID_MISSION) => {
            with_app(|a| a.exec(wp.0, MenuKind::System));
            return LRESULT(0);
        }
        DRAG_OUT => {
            // Not inside with_app: the timer keeps running during the drag.
            if let Some(p) = DRAG.with(|d| d.borrow_mut().take()) {
                util::drag_file(hwnd, &p);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEMOVE => {
            let x = (lp.0 & 0xffff) as u16 as i16 as i32;
            let y = ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32;
            with_app(|a| a.mouse(hwnd, msg, x, y));
            return LRESULT(0);
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let d = ((wp.0 >> 16) & 0xffff) as u16 as i16 as i32;
            // Horizontal scroll right = next page, like a touchpad swipe.
            let d = if msg == WM_MOUSEHWHEEL { -d } else { d };
            with_app(|a| a.wheel(hwnd, d));
            return LRESULT(0);
        }
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as *mut _);
            with_app(|a| a.drop_files(hwnd, drop));
            return LRESULT(0);
        }
        WM_CLOSE if win::Surface::takes_focus(hwnd) => {
            // Alt+F4 on the settings window or an alert closes just that.
            with_app(|a| a.key(hwnd, VK_ESCAPE));
            return LRESULT(0);
        }
        WM_CLOSE | WM_ENDSESSION => {
            taskbar::restore();
            PostQuitMessage(0);
            return LRESULT(0);
        }
        taskbar::APPBAR_MSG => {
            // ABN_POSCHANGED: another appbar (e.g. the taskbar) moved.
            if wp.0 == 1 {
                with_app(|a| {
                    if let Some(b) = &mut a.mb_bar {
                        b.reapply();
                    }
                    if let Some(b) = &mut a.dock_bar {
                        b.reapply();
                    }
                });
            }
            return LRESULT(0);
        }
        // Every window of ours gets this one: act once.
        m if m == taskbar_created() => with_app(|a| {
            if hwnd == a.host.hwnd {
                a.mb_bar.iter_mut().chain(&mut a.dock_bar).for_each(|b| b.register_again());
            }
        }),
        // Every window of ours gets these: handled once, at the next frame.
        WM_DISPLAYCHANGE | WM_DPICHANGED => with_app(|a| {
            a.new_screen = true;
            if msg == WM_DISPLAYCHANGE && hwnd == a.host.hwnd {
                a.bright.refresh();
            }
        }),
        // Theme switched in Windows Settings: react at once instead of at the next poll.
        WM_SETTINGCHANGE if wp.0 == 0 => with_app(|a| a.last_slow = Instant::now() - Duration::from_secs(5)),
        WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => with_app(|a| a.new_screen = true),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--restore-taskbar") {
        taskbar::force_restore();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--login") {
        util::set_autostart(args.get(i + 1).is_some_and(|a| a == "on"));
        return;
    }
    if let Some(f) = args.iter().position(|a| a == "--state").and_then(|i| args.get(i + 1)) {
        std::env::set_var("MACWIN_STATE", f);
    }
    // Commands for the running instance.
    let remote = [("--quit", WM_CLOSE, 0), ("--launchpad", REMOTE, ID_LAUNCHPAD), ("--search", REMOTE, ID_SEARCH), ("--mission", REMOTE, ID_MISSION)];
    if let Some((_, msg, id)) = remote.iter().find(|r| args.iter().any(|a| a == r.0)) {
        unsafe {
            if let Ok(h) = FindWindowW(win::CLASS, w!("MacWin Host")) {
                // Lets the running instance take the keyboard focus.
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(h, *msg, WPARAM(*id), LPARAM(0));
            }
        }
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
        win::register_class(Some(wndproc));

        if let Some(i) = args.iter().position(|a| a == "--snapshot") {
            let dir = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
            let scale = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(1.5);
            snapshot::run(&dir, scale);
            return;
        }

        // Single instance.
        let _mutex = CreateMutexW(None, true, w!("Local\\MacWin.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        // Never leave the user without a taskbar, even on a crash.
        std::panic::set_hook(Box::new(|info| {
            taskbar::restore();
            eprintln!("{info}");
        }));

        let host = win::Surface::create("MacWin Host", 1.0, 1.0, 1.0, false, false);
        let host_hwnd = host.hwnd;
        let app = App::new(host);
        // The timer only covers for the frame clock.
        SetTimer(host_hwnd, 1, 250, None);
        let host_id = host_hwnd.0 as isize;
        std::thread::spawn(move || frame_clock(host_id));
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let _ = RegisterHotKey(host_hwnd, HK_CC, mods, b'C' as u32);
        let _ = RegisterHotKey(host_hwnd, HK_QUIT, mods, b'Q' as u32);
        let _ = RegisterHotKey(host_hwnd, HK_DOCK, mods, b'D' as u32);
        APP.with(|a| *a.borrow_mut() = Some(app));

        let hook = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, None, Some(minimized), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(hook);
        APP.with(|a| a.borrow_mut().take());
        taskbar::restore();
    }
}
