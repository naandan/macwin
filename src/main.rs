#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod control;
mod dock;
mod gfx;
mod glass;
mod island;
mod menubar;
mod sys;
mod taskbar;
mod util;
mod widgets;
mod win;

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ABE_BOTTOM, ABE_TOP, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{AppEntry, Config, WidgetCfg, WIDGET_KINDS};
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
}

/// Things surfaces ask the app to do.
pub enum Action {
    ToggleCC,
    HideCC,
    Quit,
    Sys(Cmd),
    SetVolume(f32),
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
    WidgetMoved(usize, f32, f32),
    /// New order of pinned apps (indices into cfg.apps).
    ReorderApps(Vec<usize>),
    RemoveApp(usize),
}

/// Shared, per-tick snapshot of the world handed to every surface.
pub struct Env {
    pub scr: Screen,
    pub cfg: Config,
    pub dark: bool,
    pub sys: SysState,
    pub vol: Option<(f32, bool)>,
    pub battery: Option<Battery>,
    pub clock: Clock,
    pub cursor: (i32, i32),
    pub fullscreen: bool,
    pub cc_open: bool,
    pub actions: Vec<Action>,
    pub active_name: String,
    pub active_hwnd: HWND,
    /// (cpu 0..1, ram 0..1, ram used GB, ram total GB)
    pub stats: (f32, f32, f32, f32),
    /// Menu bar height (logical), 0 when disabled.
    pub mb_h: f32,
    /// Physical y of the Dock's bottom edge.
    pub dock_bottom: i32,
    /// Blurred wallpaper the glass surfaces refract.
    pub backdrop: Option<std::rc::Rc<glass::Backdrop>>,
    /// Bumped whenever the backdrop changes.
    pub bd_gen: u64,
    /// Visible frame of the foreground app window (physical), None for desktop / minimized.
    pub fg_rect: Option<RECT>,
}

struct App {
    cfg: Config,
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
    cpu: util::CpuMeter,
    last_frame: Instant,
    last_vol_poll: Instant,
    last_slow: Instant,
    last_fg: HWND,
    lbtn_was_down: bool,
    bd_key: String,
    last_fg_rect: Instant,
}

const HK_CC: i32 = 1;
const HK_QUIT: i32 = 2;
const HK_DOCK: i32 = 3;

impl App {
    fn new(host: win::Surface) -> App {
        let (sys, tx) = sys::spawn();
        let cfg = config::load();
        let mut env = Env {
            scr: util::screen(),
            cfg: cfg.clone(),
            dark: util::is_dark(),
            sys: SysState::default(),
            vol: None,
            battery: util::battery(),
            clock: util::clock(),
            cursor: (0, 0),
            fullscreen: false,
            cc_open: false,
            actions: Vec::new(),
            active_name: "File Explorer".into(),
            active_hwnd: HWND::default(),
            stats: (0.0, 0.0, 0.0, 0.0),
            mb_h: 0.0,
            dock_bottom: 0,
            backdrop: None,
            bd_gen: 0,
            fg_rect: None,
        };
        let dock = dock::Dock::new(cfg.clone(), &mut env);
        let cc = control::Control::new(&env);
        let mut app = App {
            cfg,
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
            cpu: util::CpuMeter::default(),
            last_frame: Instant::now(),
            last_vol_poll: Instant::now(),
            last_slow: Instant::now() - Duration::from_secs(10),
            last_fg: HWND::default(),
            lbtn_was_down: false,
            bd_key: String::new(),
            last_fg_rect: Instant::now(),
        };
        app.env.vol = app.audio.get();
        app.rebuild();
        app
    }

    /// Recreate every surface from `self.cfg`.
    fn rebuild(&mut self) {
        self.widgets.clear();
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
        self.compute_layout();
        if self.cfg.menubar.enabled {
            self.menubar = Some(menubar::MenuBar::new(&self.env));
        }
        self.dock = dock::Dock::new(self.cfg.clone(), &mut self.env);
        if self.cfg.dock.dynamic_island {
            self.island = Some(island::Island::new(&self.env));
        }
        self.cc.relayout(&self.env);
        for (i, w) in self.cfg.widgets.iter().enumerate() {
            self.widgets.push(widgets::Widget::new(&self.env, i, w));
        }
        self.update_appbars();
        let _ = self.tx.send(Cmd::SetLocation(self.cfg.weather.latitude, self.cfg.weather.longitude));
    }

    fn compute_layout(&mut self) {
        self.env.scr = util::screen();
        self.env.mb_h = if self.cfg.menubar.enabled { menubar::MB_H } else { 0.0 };
        let mon = self.env.scr.mon;
        self.env.dock_bottom = taskbar::visible_bottom_taskbar_top(mon.bottom).unwrap_or(mon.bottom);
        self.refresh_backdrop();
    }

    /// Rebuild the glass backdrop when the wallpaper or monitor changed.
    fn refresh_backdrop(&mut self) {
        let m = self.env.scr.mon;
        let key = format!("{}|{},{},{},{}", glass::wallpaper_key(), m.left, m.top, m.right, m.bottom);
        if key == self.bd_key {
            return;
        }
        self.bd_key = key;
        self.env.backdrop = glass::build(m).map(std::rc::Rc::new);
        self.env.bd_gen += 1;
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
        let mut v = vec![self.dock.surf.hwnd, self.cc.surf.hwnd, self.host.hwnd];
        if let Some(i) = &self.island {
            v.push(i.surf.hwnd);
        }
        if let Some(m) = &self.menubar {
            v.push(m.surf.hwnd);
        }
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
        }

        if now - self.last_vol_poll > Duration::from_millis(120) {
            self.last_vol_poll = now;
            let v = self.audio.get();
            if let (Some(old), Some(new)) = (self.env.vol, v) {
                let changed = (old.0 - new.0).abs() > 0.004 || old.1 != new.1;
                if changed && !self.cc.is_open() {
                    if let Some(i) = &mut self.island {
                        i.volume_hud(new.0, new.1);
                    }
                }
            }
            self.env.vol = v;
        }

        if now - self.last_slow > Duration::from_secs(1) {
            self.last_slow = now;
            self.env.dark = util::is_dark();
            self.env.battery = util::battery();
            self.env.fullscreen = util::foreground_fullscreen(&self.own_hwnds());
            let (ram, used, total) = util::memory();
            self.env.stats = (self.cpu.sample(), ram, used, total);
            self.dock.refresh_running();
            if self.cfg.dock.hide_taskbar {
                taskbar::hide(); // re-hide if Explorer restarted or showed it
            }
            for w in &self.widgets {
                w.surf.place_above_desktop();
            }
            if self.env.clock.sec % 5 == 0 {
                self.refresh_backdrop();
            }
        }

        // Click outside the Control Center closes it.
        let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000 != 0;
        if down && !self.lbtn_was_down && self.cc.is_open() {
            let c = self.env.cursor;
            let on_bar = self.menubar.as_ref().is_some_and(|m| m.surf.contains_screen(c));
            if !self.cc.contains_screen(c) && !self.dock.cc_button_contains(c) && !on_bar {
                self.cc.set_open(false);
            }
        }
        self.lbtn_was_down = down;

        self.dock.tick(&mut self.env, dt);
        if let Some(m) = &mut self.menubar {
            m.tick(&mut self.env, dt);
        }
        if let Some(i) = &mut self.island {
            i.tick(&mut self.env, dt);
        }
        self.cc.tick(&mut self.env, dt);
        for w in &mut self.widgets {
            w.tick(&mut self.env);
        }
        self.run_actions();
    }

    fn mouse(&mut self, hwnd: HWND, msg: u32, x: i32, y: i32) {
        let s = self.env.scr.s;
        let (lx, ly) = (x as f32 / s, y as f32 / s);
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        self.env.cursor = (p.x, p.y);
        if hwnd == self.dock.surf.hwnd {
            self.dock.mouse(&mut self.env, msg, lx, ly);
        } else if hwnd == self.cc.surf.hwnd {
            self.cc.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(m) = self.menubar.as_mut().filter(|m| m.surf.hwnd == hwnd) {
            m.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(i) = self.island.as_mut().filter(|i| i.surf.hwnd == hwnd) {
            i.mouse(&mut self.env, msg, lx, ly);
        } else if let Some(w) = self.widgets.iter_mut().find(|w| w.surf.hwnd == hwnd) {
            w.mouse(&mut self.env, msg);
        }
        self.run_actions();
    }

    fn hotkey(&mut self, id: i32) {
        match id {
            HK_CC => self.cc.toggle(),
            HK_QUIT => unsafe { PostQuitMessage(0) },
            HK_DOCK => self.dock.toggle_hidden(),
            _ => {}
        }
    }

    fn relayout(&mut self) {
        self.compute_layout();
        self.dock.relayout(&self.env);
        if let Some(m) = &mut self.menubar {
            m.relayout(&self.env);
        }
        if let Some(i) = &mut self.island {
            i.relayout(&self.env);
        }
        self.cc.relayout(&self.env);
        self.update_appbars();
    }

    fn save_and_rebuild(&mut self) {
        config::save(&self.cfg);
        self.rebuild();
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
            Action::ToggleCC => self.cc.toggle(),
            Action::HideCC => self.cc.set_open(false),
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
            Action::ToggleDark => {
                self.env.dark = !self.env.dark;
                util::set_dark(self.env.dark);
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
                self.menu(kind, x, y, false);
                if let Some(m) = &mut self.menubar {
                    m.close_menu();
                }
            }
            Action::AddApps(apps) => {
                self.cfg.apps.extend(apps);
                self.save_and_rebuild();
            }
            Action::ReorderApps(order) => {
                let n = self.cfg.apps.len();
                if order.len() == n && order.iter().all(|&i| i < n) {
                    self.cfg.apps = order.iter().map(|&i| self.cfg.apps[i].clone()).collect();
                    self.save_and_rebuild();
                }
            }
            Action::RemoveApp(i) => {
                if i < self.cfg.apps.len() {
                    self.cfg.apps.remove(i);
                    self.save_and_rebuild();
                }
            }
            Action::WidgetMoved(i, x, y) => {
                if let Some(w) = self.cfg.widgets.get_mut(i) {
                    w.x = x;
                    w.y = y;
                    config::save(&self.cfg);
                    self.env.cfg = self.cfg.clone();
                }
            }
        }
    }

    // ------------------------------------------------------------------ menus

    fn menu(&mut self, kind: MenuKind, x: i32, y: i32, at_cursor: bool) {
        let owner = self.host.hwnd;
        let m = Menu::new();
        match kind {
            MenuKind::System => self.system_menu(&m),
            MenuKind::AppName => {
                let n = self.env.active_name.clone();
                m.item(ID_APP_SHOW_IN_EXPLORER, "Show in File Explorer", false);
                m.sep();
                m.item(ID_APP_HIDE, &format!("Hide {n}"), false);
                m.item(ID_APP_QUIT, &format!("Quit {n}\tAlt+F4"), false);
            }
            MenuKind::App(i) => app_menu(&m, i),
            MenuKind::Dock(item) => {
                if let Some(i) = item {
                    self.dock_item_menu(&m, i);
                }
                m.sub("Dock Settings", dock_settings_menu(&self.cfg));
                m.sub("MacWin Settings", settings_menu(&self.cfg));
                m.sep();
                m.item(ID_QUIT_MACWIN, "Quit MacWin\tCtrl+Alt+Q", false);
            }
            MenuKind::Widget(_) => {
                m.item(ID_WIDGET_REMOVE, "Remove Widget", false);
                m.sub("Add Widget", widgets_menu(&self.cfg));
                m.sub("Weather City", city_menu(&self.cfg));
                m.item(ID_RESET_WIDGETS, "Reset Widget Positions", false);
            }
        }
        let cmd = m.track(owner, x, y, at_cursor);
        if cmd != 0 {
            self.exec(cmd, kind);
        }
    }

    fn system_menu(&self, m: &Menu) {
        m.item(ID_ABOUT, "About This PC", false);
        m.item(ID_SYS_SETTINGS, "System Settings…", false);
        m.sep();
        m.sub("MacWin Settings", settings_menu(&self.cfg));
        m.sep();
        m.item(ID_FORCE_QUIT, "Force Quit…\tCtrl+Shift+Esc", false);
        m.sep();
        m.item(ID_SLEEP, "Sleep", false);
        m.item(ID_RESTART, "Restart…", false);
        m.item(ID_SHUTDOWN, "Shut Down…", false);
        m.sep();
        m.item(ID_LOCK, "Lock Screen\tWin+L", false);
        m.item(ID_LOGOUT, "Log Out…", false);
        m.sep();
        m.item(ID_QUIT_MACWIN, "Quit MacWin\tCtrl+Alt+Q", false);
    }

    fn dock_item_menu(&self, m: &Menu, i: usize) {
        use dock::Kind;
        let Some(kind) = self.dock.item_kind(i) else { return };
        match kind {
            Kind::App(_) | Kind::Running { .. } => {
                let running = self.dock.item_running(i);
                m.item(ID_DOCK_OPEN, if running { "Show" } else { "Open" }, false);
                m.item(ID_DOCK_NEW, "New Window", false);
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
                m.item(ID_EMPTY_TRASH, "Empty Recycle Bin", false);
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
            ID_ABOUT => util::shell_open("ms-settings:about", "", None),
            ID_SYS_SETTINGS => util::shell_open("ms-settings:", "", None),
            ID_FORCE_QUIT => util::shell_open("taskmgr.exe", "", None),
            ID_SLEEP => util::sleep_pc(),
            ID_RESTART => util::restart_pc(),
            ID_SHUTDOWN => util::shutdown_pc(),
            ID_LOCK => util::lock_screen(),
            ID_LOGOUT => util::log_out(),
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
                    self.cfg.apps.remove(ai);
                    self.save_and_rebuild();
                }
            }
            ID_DOCK_LEFT | ID_DOCK_RIGHT => {
                if let Some(dock::Kind::App(ai)) = dock_item.and_then(|i| self.dock.item_kind(i)) {
                    let j = if cmd == ID_DOCK_LEFT { ai.wrapping_sub(1) } else { ai + 1 };
                    if j < self.cfg.apps.len() {
                        self.cfg.apps.swap(ai, j);
                        self.save_and_rebuild();
                    }
                }
            }
            ID_AUTOHIDE_SMART | ID_AUTOHIDE_ALWAYS | ID_AUTOHIDE_NEVER => {
                self.cfg.dock.autohide = match cmd {
                    ID_AUTOHIDE_SMART => "smart",
                    ID_AUTOHIDE_ALWAYS => "always",
                    _ => "never",
                }
                .into();
                self.save_and_rebuild();
            }
            ID_DOCK_KEEP => {
                if let Some(i) = dock_item {
                    if let Some(dock::Kind::Running { path }) = self.dock.item_kind(i) {
                        let name = self.dock.item_name(i);
                        let process = self.dock.item_process(i);
                        self.cfg.apps.push(AppEntry { name, path, args: String::new(), process, icon: None });
                        self.save_and_rebuild();
                    }
                }
            }
            ID_DOCK_SHOW_IN_EXPLORER => {
                if let Some(i) = dock_item {
                    let path = match self.dock.item_kind(i) {
                        Some(dock::Kind::App(ai)) => Some(config::expand_env(&self.cfg.apps[ai].path)),
                        Some(dock::Kind::Running { path }) => Some(path),
                        _ => None,
                    };
                    if let Some(p) = path.filter(|p| !p.starts_with("shell:")) {
                        util::shell_open("explorer.exe", &format!("/select,\"{p}\""), None);
                    }
                }
            }
            ID_EMPTY_TRASH => util::empty_recycle_bin(),

            // ---- settings
            ID_MAGNIFY => {
                self.cfg.dock.magnification = if self.cfg.dock.magnification > 1.01 { 1.0 } else { 1.7 };
                self.save_and_rebuild();
            }
            ID_SIZE_S | ID_SIZE_M | ID_SIZE_L => {
                self.cfg.dock.icon_size = match cmd {
                    ID_SIZE_S => 40.0,
                    ID_SIZE_M => 50.0,
                    _ => 64.0,
                };
                self.save_and_rebuild();
            }
            ID_STYLE_MAC | ID_STYLE_NATIVE => {
                self.cfg.dock.icon_style = if cmd == ID_STYLE_MAC { "mac" } else { "native" }.into();
                self.save_and_rebuild();
            }
            ID_LAUNCHPAD | ID_RUNNING | ID_TRASH | ID_CC_ICON | ID_HIDE_TASKBAR | ID_RESERVE | ID_ISLAND | ID_MENUBAR => {
                let d = &mut self.cfg.dock;
                let f = match cmd {
                    ID_LAUNCHPAD => &mut d.show_launchpad,
                    ID_RUNNING => &mut d.show_running_apps,
                    ID_TRASH => &mut d.show_trash,
                    ID_CC_ICON => &mut d.show_control_center,
                    ID_HIDE_TASKBAR => &mut d.hide_taskbar,
                    ID_RESERVE => &mut d.reserve_space,
                    ID_ISLAND => &mut d.dynamic_island,
                    _ => &mut self.cfg.menubar.enabled,
                };
                *f = !*f;
                self.save_and_rebuild();
            }
            ID_MB_BATTERY | ID_MB_DATE | ID_MB_SECONDS | ID_MB_24H | ID_FAHRENHEIT => {
                let f = match cmd {
                    ID_MB_BATTERY => &mut self.cfg.menubar.show_battery_percent,
                    ID_MB_DATE => &mut self.cfg.menubar.show_date,
                    ID_MB_SECONDS => &mut self.cfg.menubar.show_seconds,
                    ID_MB_24H => &mut self.cfg.menubar.use_24h,
                    _ => &mut self.cfg.weather.fahrenheit,
                };
                *f = !*f;
                config::save(&self.cfg);
                self.env.cfg = self.cfg.clone();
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
                        self.cfg.widgets.remove(i);
                        self.save_and_rebuild();
                    }
                }
            }
            ID_RESET_WIDGETS => {
                let defaults = config::default_widgets();
                for (i, w) in self.cfg.widgets.iter_mut().enumerate() {
                    let d = defaults.iter().find(|d| d.kind == w.kind).cloned().unwrap_or(WidgetCfg {
                        kind: w.kind.clone(),
                        x: 24.0 + (i % 2) as f32 * 176.0,
                        y: 52.0 + (i / 2) as f32 * 176.0,
                    });
                    w.x = d.x;
                    w.y = d.y;
                }
                self.save_and_rebuild();
            }
            c if (ID_WIDGET_KIND..ID_WIDGET_KIND + WIDGET_KINDS.len()).contains(&c) => {
                let kind = WIDGET_KINDS[c - ID_WIDGET_KIND].0;
                if self.cfg.widgets.iter().any(|w| w.kind == kind) {
                    self.cfg.widgets.retain(|w| w.kind != kind);
                } else {
                    let d = config::default_widgets().into_iter().find(|d| d.kind == kind).unwrap();
                    self.cfg.widgets.push(d);
                }
                self.save_and_rebuild();
            }
            c if (ID_CITY..ID_CITY + CITIES.len()).contains(&c) => {
                let (name, lat, lon) = CITIES[c - ID_CITY];
                self.cfg.weather.city = name.into();
                self.cfg.weather.latitude = lat;
                self.cfg.weather.longitude = lon;
                config::save(&self.cfg);
                self.env.cfg = self.cfg.clone();
                self.sys.lock().unwrap().weather = None;
                let _ = self.tx.send(Cmd::SetLocation(lat, lon));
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
const ID_SIZE_S: usize = 202;
const ID_SIZE_M: usize = 203;
const ID_SIZE_L: usize = 204;
const ID_HIDE_TASKBAR: usize = 205;
const ID_RESERVE: usize = 206;
const ID_STYLE_MAC: usize = 207;
const ID_STYLE_NATIVE: usize = 208;
const ID_LAUNCHPAD: usize = 209;
const ID_ISLAND: usize = 210;
const ID_MENUBAR: usize = 211;
const ID_EDIT_CONFIG: usize = 212;
const ID_RELOAD_MACWIN: usize = 213;
const ID_OPEN_ICONS: usize = 214;
const ID_RUNNING: usize = 215;
const ID_TRASH: usize = 216;
const ID_CC_ICON: usize = 217;
const ID_MB_BATTERY: usize = 218;
const ID_MB_DATE: usize = 219;
const ID_MB_SECONDS: usize = 220;
const ID_MB_24H: usize = 221;

const ID_WIDGET_KIND: usize = 300;
const ID_CITY: usize = 350;
const ID_FAHRENHEIT: usize = 370;
const ID_RESET_WIDGETS: usize = 371;
const ID_WIDGET_REMOVE: usize = 501;

const CITIES: [(&str, f64, f64); 14] = [
    ("Jakarta", -6.2088, 106.8456),
    ("Bandung", -6.9175, 107.6191),
    ("Surabaya", -7.2575, 112.7521),
    ("Yogyakarta", -7.7956, 110.3695),
    ("Semarang", -6.9667, 110.4167),
    ("Medan", 3.5952, 98.6722),
    ("Makassar", -5.1477, 119.4327),
    ("Denpasar", -8.6705, 115.2126),
    ("Balikpapan", -1.2379, 116.8529),
    ("Singapore", 1.3521, 103.8198),
    ("Kuala Lumpur", 3.1390, 101.6869),
    ("Tokyo", 35.6762, 139.6503),
    ("London", 51.5072, -0.1276),
    ("New York", 40.7128, -74.0060),
];

struct Menu(HMENU);

impl Menu {
    fn new() -> Menu {
        Menu(unsafe { CreatePopupMenu().expect("CreatePopupMenu") })
    }
    fn item(&self, id: usize, text: &str, checked: bool) {
        let t = HSTRING::from(text);
        let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
        unsafe {
            let _ = AppendMenuW(self.0, flags, id, &t);
        }
    }
    fn sep(&self) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_SEPARATOR, 0, PCWSTR::null());
        }
    }
    /// Attach a submenu (owned by this menu afterwards).
    fn sub(&self, text: &str, m: Menu) {
        let t = HSTRING::from(text);
        unsafe {
            let _ = AppendMenuW(self.0, MF_POPUP, m.0 .0 as usize, &t);
        }
        std::mem::forget(m);
    }
    fn track(self, owner: HWND, x: i32, y: i32, at_cursor: bool) -> usize {
        unsafe {
            let _ = SetForegroundWindow(owner);
            let mut flags = TPM_RETURNCMD | TPM_LEFTBUTTON | TPM_RIGHTBUTTON;
            if at_cursor {
                flags |= TPM_BOTTOMALIGN;
            }
            let r = TrackPopupMenu(self.0, flags, x, y, 0, owner, None);
            let _ = PostMessageW(owner, WM_NULL, WPARAM(0), LPARAM(0));
            r.0 as usize
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

fn app_menu(m: &Menu, i: usize) {
    match i {
        0 => {
            m.item(ID_NEW_WINDOW, "New Window\tCtrl+N", false);
            m.item(ID_NEW_TAB, "New Tab\tCtrl+T", false);
            m.item(ID_OPEN, "Open…\tCtrl+O", false);
            m.sep();
            m.item(ID_SAVE, "Save\tCtrl+S", false);
            m.item(ID_SAVE_AS, "Save As…\tCtrl+Shift+S", false);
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
            m.item(ID_TASK_VIEW, "Mission Control (Task View)\tWin+Tab", false);
            m.item(ID_SHOW_DESKTOP, "Show Desktop\tWin+D", false);
        }
        _ => {
            m.item(ID_HELP, "Help\tF1", false);
            m.item(ID_TIPS, "Windows Tips", false);
        }
    }
}

fn dock_settings_menu(cfg: &Config) -> Menu {
    let d = &cfg.dock;
    let m = Menu::new();
    m.item(ID_MAGNIFY, "Magnification", d.magnification > 1.01);
    let size = Menu::new();
    size.item(ID_SIZE_S, "Small", d.icon_size < 45.0);
    size.item(ID_SIZE_M, "Medium", (45.0..58.0).contains(&d.icon_size));
    size.item(ID_SIZE_L, "Large", d.icon_size >= 58.0);
    m.sub("Size", size);
    let style = Menu::new();
    style.item(ID_STYLE_MAC, "macOS Tiles", d.icon_style != "native");
    style.item(ID_STYLE_NATIVE, "Windows Icons", d.icon_style == "native");
    m.sub("Icon Style", style);
    let hide = Menu::new();
    hide.item(ID_AUTOHIDE_SMART, "When a Window Overlaps (Smart)", d.autohide == "smart");
    hide.item(ID_AUTOHIDE_ALWAYS, "Always", d.autohide == "always");
    hide.item(ID_AUTOHIDE_NEVER, "Never (only full screen)", d.autohide == "never");
    m.sub("Automatically Hide Dock", hide);
    m.sep();
    m.item(ID_LAUNCHPAD, "Show Launchpad", d.show_launchpad);
    m.item(ID_RUNNING, "Show Running Apps", d.show_running_apps);
    m.item(ID_CC_ICON, "Show Control Center", d.show_control_center);
    m.item(ID_TRASH, "Show Recycle Bin", d.show_trash);
    m.sep();
    m.item(ID_HIDE_TASKBAR, "Hide Windows Taskbar", d.hide_taskbar);
    if d.autohide == "never" {
        m.item(ID_RESERVE, "Keep Windows Clear of Dock", d.reserve_space);
    }
    m
}

fn widgets_menu(cfg: &Config) -> Menu {
    let m = Menu::new();
    for (i, (kind, label)) in WIDGET_KINDS.iter().enumerate() {
        m.item(ID_WIDGET_KIND + i, label, cfg.widgets.iter().any(|w| w.kind == *kind));
    }
    m
}

fn city_menu(cfg: &Config) -> Menu {
    let m = Menu::new();
    for (i, (name, _, _)) in CITIES.iter().enumerate() {
        m.item(ID_CITY + i, name, cfg.weather.city == *name);
    }
    m.sep();
    m.item(ID_FAHRENHEIT, "Use Fahrenheit", cfg.weather.fahrenheit);
    m
}

fn settings_menu(cfg: &Config) -> Menu {
    let m = Menu::new();
    m.sub("Dock", dock_settings_menu(cfg));
    let mb = Menu::new();
    mb.item(ID_MENUBAR, "Show Menu Bar", cfg.menubar.enabled);
    mb.sep();
    mb.item(ID_MB_BATTERY, "Show Battery Percentage", cfg.menubar.show_battery_percent);
    mb.item(ID_MB_DATE, "Show Date", cfg.menubar.show_date);
    mb.item(ID_MB_SECONDS, "Show Seconds", cfg.menubar.show_seconds);
    mb.item(ID_MB_24H, "24-Hour Time", cfg.menubar.use_24h);
    m.sub("Menu Bar", mb);
    m.item(ID_ISLAND, "Dynamic Island", cfg.dock.dynamic_island);
    let w = widgets_menu(cfg);
    w.sep();
    w.sub("Weather City", city_menu(cfg));
    w.item(ID_RESET_WIDGETS, "Reset Widget Positions", false);
    m.sub("Widgets", w);
    m.sep();
    m.item(ID_OPEN_ICONS, "Open Custom Icons Folder…", false);
    m.item(ID_EDIT_CONFIG, "Edit Config File…", false);
    m.item(ID_RELOAD_MACWIN, "Reload MacWin", false);
    m
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            with_app(|a| a.tick());
            return LRESULT(0);
        }
        WM_HOTKEY => {
            with_app(|a| a.hotkey(wp.0 as i32));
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
            with_app(|a| {
                if let Some(i) = a.island.as_mut().filter(|i| i.surf.hwnd == hwnd) {
                    i.wheel(d);
                }
            });
            return LRESULT(0);
        }
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as *mut _);
            with_app(|a| {
                a.dock.drop_files(drop, &mut a.env);
                a.run_actions();
            });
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
        WM_DISPLAYCHANGE | WM_DPICHANGED => with_app(|a| a.relayout()),
        WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => with_app(|a| a.relayout()),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Debug aid: render every surface in several states to PNG files and exit.
fn snapshot(dir: &str) {
    let _ = std::fs::create_dir_all(dir);
    let host = win::Surface::create("MacWin Snapshot", 1.0, 1.0, 1.0, false, false);
    let mut cfg = config::load();
    cfg.dock.hide_taskbar = false;
    let (sys, tx) = sys::spawn();
    let _ = tx.send(Cmd::SetLocation(cfg.weather.latitude, cfg.weather.longitude));
    let mut env = Env {
        scr: util::screen(),
        cfg: cfg.clone(),
        dark: true,
        sys: SysState::default(),
        vol: audio::Audio::new().get(),
        battery: util::battery(),
        clock: util::clock(),
        cursor: (-9999, -9999),
        fullscreen: false,
        cc_open: false,
        actions: Vec::new(),
        active_name: "Google Chrome".into(),
        active_hwnd: HWND::default(),
        stats: (0.0, 0.0, 0.0, 0.0),
        mb_h: menubar::MB_H,
        dock_bottom: 0,
        backdrop: None,
        bd_gen: 1,
        fg_rect: None,
    };
    env.backdrop = glass::build(env.scr.mon).map(std::rc::Rc::new);
    let mut cpu = util::CpuMeter::default();
    cpu.sample();
    std::thread::sleep(Duration::from_secs(3));
    for _ in 0..30 {
        if sys.lock().unwrap().weather.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let (ram, used, total) = util::memory();
    env.stats = (cpu.sample(), ram, used, total);
    env.sys = sys.lock().unwrap().clone();
    let save = |pm: &tiny_skia::Pixmap, name: &str| {
        let _ = pm.save_png(format!("{dir}\\{name}.png"));
    };
    let mut dock = dock::Dock::new(cfg.clone(), &mut env);
    let mut mb = menubar::MenuBar::new(&env);
    let mut cc = control::Control::new(&env);
    let mut island = island::Island::new(&env);
    for dark in [true, false] {
        let tag = if dark { "dark" } else { "light" };
        env.dark = dark;
        save(dock.snapshot(&env, None), &format!("dock_{tag}"));
        save(dock.snapshot(&env, Some(3)), &format!("dock_hover_{tag}"));
        save(mb.snapshot(&env), &format!("menubar_{tag}"));
        save(cc.snapshot(&env), &format!("cc_{tag}"));
        for (i, (kind, _)) in WIDGET_KINDS.iter().enumerate() {
            let mut w = widgets::Widget::new(&env, i, &WidgetCfg { kind: kind.to_string(), x: 0.0, y: 0.0 });
            save(w.snapshot(&env), &format!("widget_{kind}_{tag}"));
        }
    }
    env.dark = true;
    for m in 0..7u8 {
        save(island.snapshot(&env, m), &format!("island_{m}"));
    }
    drop(host);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--restore-taskbar") {
        taskbar::force_restore();
        return;
    }
    if args.iter().any(|a| a == "--quit") {
        unsafe {
            if let Ok(h) = FindWindowW(win::CLASS, w!("MacWin Host")) {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        win::register_class(Some(wndproc));

        if let Some(i) = args.iter().position(|a| a == "--snapshot") {
            let dir = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
            snapshot(&dir);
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
        SetTimer(host_hwnd, 1, 15, None);
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let _ = RegisterHotKey(host_hwnd, HK_CC, mods, b'C' as u32);
        let _ = RegisterHotKey(host_hwnd, HK_QUIT, mods, b'Q' as u32);
        let _ = RegisterHotKey(host_hwnd, HK_DOCK, mods, b'D' as u32);
        APP.with(|a| *a.borrow_mut() = Some(app));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|a| a.borrow_mut().take());
        taskbar::restore();
    }
}
