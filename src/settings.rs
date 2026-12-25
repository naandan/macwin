//! MacWin Settings: a System Settings-style window. Every change applies live.

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{self, Config, WidgetCfg, WIDGET_KINDS, WIDGET_MAX, WIDGET_MIN, WIDGET_SIZE};
use crate::dialog::{button, slider, switch, traffic_light};
use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::win::Surface;
use crate::*;

const WW: f32 = 740.0;
const WH: f32 = 560.0;
const M: f32 = 30.0;
const R: f32 = 16.0;
const SIDE: f32 = 196.0;
const HEAD: f32 = 52.0;
const ROW: f32 = 42.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pane {
    General,
    Dock,
    MenuBar,
    Control,
    Notch,
    Launchpad,
    Windows,
    Notifications,
    Widgets,
}

const PANES: [(Pane, &str, Sym, Rgba); 9] = [
    (Pane::General, "General", Sym::Gear, Rgba::rgb(142, 142, 147)),
    (Pane::Dock, "Dock", Sym::DockPanel, Rgba::rgb(50, 50, 56)),
    (Pane::MenuBar, "Menu Bar", Sym::MenuBar, Rgba::rgb(10, 122, 255)),
    (Pane::Control, "Control Center", Sym::Toggles, Rgba::rgb(120, 120, 128)),
    (Pane::Notch, "Notch", Sym::Notch, Rgba::rgb(20, 20, 22)),
    (Pane::Launchpad, "Apps & Search", Sym::Search, Rgba::rgb(88, 86, 214)),
    (Pane::Windows, "Windows & Corners", Sym::Mirror, Rgba::rgb(48, 176, 199)),
    (Pane::Notifications, "Notifications", Sym::Bell, Rgba::rgb(255, 59, 48)),
    (Pane::Widgets, "Widgets", Sym::Widgets, Rgba::rgb(255, 149, 0)),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Num {
    Vibrancy,
    Shadow,
    MenusBlur,
    MenusOpacity,
    IconSize,
    Magnification,
    Spacing,
    Corner,
    DockBlur,
    DockOpacity,
    BarHeight,
    BarBlur,
    BarOpacity,
    CcBlur,
    CcOpacity,
    NotchWidth,
    NotchBlur,
    NotchOpacity,
    WidgetSize,
    WidgetBlur,
    WidgetOpacity,
    LaunchpadIcons,
    NoteSeconds,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Flag {
    Login,
    HideTaskbar,
    Reserve,
    Launchpad,
    Running,
    CcIcon,
    Trash,
    BarOn,
    BarBattery,
    BarDate,
    BarSeconds,
    Bar24h,
    BarWifi,
    BarVolume,
    BarSearch,
    BarBackground,
    BarSpeed,
    SoundIndicator,
    WidgetGrid,
    CcDisplay,
    CcSound,
    CcMedia,
    CcBattery,
    NotchOn,
    NotchWeather,
    NotchBattery,
    NotchHover,
    NotchVolume,
    NotchTrack,
    NotchHello,
    Fahrenheit,
    Profiles,
    Previews,
    NotchPrayer,
    NotchSystem,
    AltTab,
    QuickLook,
    Clipboard,
    WinTab,
    NotchPrayerAlerts,
    NotchAlerts,
    HideSystem,
    SearchFiles,
    SearchWeb,
    Notes,
    NotesHideWindows,
    NotesDnd,
    Widget(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Choice {
    Theme,
    Font,
    DockStyle,
    IconStyle,
    AutoHide,
    NotchStyle,
    NotchMaterial,
    Sort,
    Hotkey,
    Minimize,
    /// Screen corner: top left, top right, bottom left, bottom right.
    Corner(u8),
}

#[derive(Clone, Copy)]
enum Ctl {
    Toggle(Flag),
    /// min, max, unit
    Slider(Num, f32, f32, &'static str),
    Seg(Choice, &'static [(&'static str, &'static str)]),
    Accent,
    City,
    /// Button label, menu command id
    Button(&'static str, usize),
}

struct RowDef(&'static str, &'static str, Ctl);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Close,
    Pane(usize),
    Toggle(Flag),
    Slider(Num),
    Seg(Choice, usize),
    Accent(usize),
    City,
    Button(usize),
}

fn num(c: &mut Config, n: Num) -> &mut f32 {
    match n {
        Num::Vibrancy => &mut c.appearance.vibrancy,
        Num::Shadow => &mut c.appearance.shadow,
        Num::MenusBlur => &mut c.glass.menus.blur,
        Num::MenusOpacity => &mut c.glass.menus.opacity,
        Num::IconSize => &mut c.dock.icon_size,
        Num::Magnification => &mut c.dock.magnification,
        Num::Spacing => &mut c.dock.spacing,
        Num::Corner => &mut c.dock.corner_radius,
        Num::DockBlur => &mut c.glass.dock.blur,
        Num::DockOpacity => &mut c.glass.dock.opacity,
        Num::BarHeight => &mut c.menubar.height,
        Num::BarBlur => &mut c.glass.menubar.blur,
        Num::BarOpacity => &mut c.glass.menubar.opacity,
        Num::CcBlur => &mut c.glass.control_center.blur,
        Num::CcOpacity => &mut c.glass.control_center.opacity,
        Num::NotchWidth => &mut c.notch.width,
        Num::NotchBlur => &mut c.glass.notch.blur,
        Num::NotchOpacity => &mut c.glass.notch.opacity,
        Num::WidgetSize => &mut c.widget_size,
        Num::WidgetBlur => &mut c.glass.widgets.blur,
        Num::WidgetOpacity => &mut c.glass.widgets.opacity,
        Num::LaunchpadIcons => &mut c.launchpad.icon_size,
        Num::NoteSeconds => &mut c.notifications.seconds,
    }
}

fn flag(c: &mut Config, f: Flag) -> Option<&mut bool> {
    Some(match f {
        Flag::HideTaskbar => &mut c.dock.hide_taskbar,
        Flag::Reserve => &mut c.dock.reserve_space,
        Flag::Launchpad => &mut c.dock.show_launchpad,
        Flag::Running => &mut c.dock.show_running_apps,
        Flag::CcIcon => &mut c.dock.show_control_center,
        Flag::Trash => &mut c.dock.show_trash,
        Flag::BarOn => &mut c.menubar.enabled,
        Flag::BarBattery => &mut c.menubar.show_battery_percent,
        Flag::BarDate => &mut c.menubar.show_date,
        Flag::BarSeconds => &mut c.menubar.show_seconds,
        Flag::Bar24h => &mut c.menubar.use_24h,
        Flag::BarWifi => &mut c.menubar.show_wifi,
        Flag::BarVolume => &mut c.menubar.show_volume,
        Flag::BarSearch => &mut c.menubar.show_search,
        Flag::BarBackground => &mut c.menubar.show_background,
        Flag::BarSpeed => &mut c.menubar.show_speed,
        Flag::SoundIndicator => &mut c.sound.indicator,
        Flag::WidgetGrid => &mut c.widget_grid,
        Flag::CcDisplay => &mut c.control_center.show_display,
        Flag::CcSound => &mut c.control_center.show_sound,
        Flag::CcMedia => &mut c.control_center.show_media,
        Flag::CcBattery => &mut c.control_center.show_battery,
        Flag::NotchOn => &mut c.dock.dynamic_island,
        Flag::NotchWeather => &mut c.notch.show_weather,
        Flag::NotchBattery => &mut c.notch.show_battery,
        Flag::NotchHover => &mut c.notch.expand_on_hover,
        Flag::NotchVolume => &mut c.notch.volume_hud,
        Flag::NotchTrack => &mut c.notch.track_hud,
        Flag::NotchHello => &mut c.notch.hello,
        Flag::Fahrenheit => &mut c.weather.fahrenheit,
        Flag::Profiles => &mut c.dock.separate_profiles,
        Flag::Previews => &mut c.dock.previews,
        Flag::NotchPrayer => &mut c.notch.show_prayer,
        Flag::NotchSystem => &mut c.notch.show_system,
        Flag::QuickLook => &mut c.windows.quick_look,
        Flag::Clipboard => &mut c.search.clipboard,
        Flag::AltTab => &mut c.windows.alt_tab,
        Flag::WinTab => &mut c.windows.win_tab,
        Flag::NotchPrayerAlerts => &mut c.notch.prayer_alerts,
        Flag::NotchAlerts => &mut c.notch.alerts,
        Flag::HideSystem => &mut c.launchpad.hide_system,
        Flag::SearchFiles => &mut c.search.files,
        Flag::SearchWeb => &mut c.search.web,
        Flag::Notes => &mut c.notifications.enabled,
        Flag::NotesHideWindows => &mut c.notifications.hide_windows,
        Flag::NotesDnd => &mut c.notifications.dnd,
        Flag::Login | Flag::Widget(_) => return None,
    })
}

fn choice(c: &mut Config, k: Choice) -> &mut String {
    match k {
        Choice::Theme => &mut c.appearance.theme,
        Choice::Font => &mut c.appearance.font,
        Choice::DockStyle => &mut c.dock.style,
        Choice::IconStyle => &mut c.dock.icon_style,
        Choice::AutoHide => &mut c.dock.autohide,
        Choice::NotchStyle => &mut c.notch.style,
        Choice::NotchMaterial => &mut c.notch.material,
        Choice::Sort => &mut c.launchpad.sort,
        Choice::Hotkey => &mut c.search.hotkey,
        Choice::Minimize => &mut c.dock.minimize_effect,
        Choice::Corner(0) => &mut c.windows.top_left,
        Choice::Corner(1) => &mut c.windows.top_right,
        Choice::Corner(2) => &mut c.windows.bottom_left,
        Choice::Corner(_) => &mut c.windows.bottom_right,
    }
}

type Section = (&'static str, Vec<RowDef>);

fn sections(p: Pane, cfg: &Config) -> Vec<Section> {
    use Ctl::*;
    let blur = "How strongly the wallpaper behind is blurred";
    let clear = "Lower is clearer glass, higher is more solid";
    match p {
        Pane::General => vec![
            (
                "Appearance",
                vec![
                    RowDef("Theme", "", Seg(Choice::Theme, &[("system", "Auto"), ("light", "Light"), ("dark", "Dark")])),
                    RowDef("Accent colour", "", Accent),
                    RowDef("Font", "", Seg(Choice::Font, &[("inter", "Inter"), ("segoe", "Segoe UI")])),
                ],
            ),
            (
                "Location",
                vec![
                    RowDef("Place", "City or kecamatan, for weather and prayer times", City),
                    RowDef("Use Fahrenheit", "", Toggle(Flag::Fahrenheit)),
                ],
            ),
            (
                "Glass",
                vec![
                    RowDef("Vibrancy", "Colour strength, all surfaces", Slider(Num::Vibrancy, 0.0, 200.0, "%")),
                    RowDef("Shadows", "", Slider(Num::Shadow, 0.0, 200.0, "%")),
                    RowDef("Menu blur", "Menus, alerts and this window", Slider(Num::MenusBlur, 0.0, 100.0, "%")),
                    RowDef("Menu opacity", clear, Slider(Num::MenusOpacity, 0.0, 100.0, "%")),
                    RowDef("Glass defaults", "", Button("Reset", ID_RESET_GLASS)),
                ],
            ),
            (
                "System",
                vec![
                    RowDef("Open at login", "Start MacWin together with Windows", Toggle(Flag::Login)),
                    RowDef("Hide Windows taskbar", "", Toggle(Flag::HideTaskbar)),
                    RowDef("Custom icons", "PNG files named after an app", Button("Open Folder", ID_OPEN_ICONS)),
                    RowDef("Config file", "", Button("Edit", ID_EDIT_CONFIG)),
                    RowDef("Reload MacWin", "", Button("Reload", ID_RELOAD_MACWIN)),
                ],
            ),
        ],
        Pane::Dock => {
            let mut behave = vec![RowDef(
                "Automatically hide",
                "",
                Seg(Choice::AutoHide, &[("smart", "Smart"), ("always", "Always"), ("never", "Never")]),
            )];
            if cfg.dock.autohide == "never" {
                behave.push(RowDef("Keep windows clear of the Dock", "", Toggle(Flag::Reserve)));
            }
            behave.extend([
                RowDef("Minimize effect", "Windows shrink into their Dock icon", Seg(Choice::Minimize, &[("genie", "Genie"), ("scale", "Scale"), ("off", "Off")])),
                RowDef("Window previews", "Rest the mouse on a running app", Toggle(Flag::Previews)),
                RowDef("Separate browser profiles", "One icon per Chrome profile and web app", Toggle(Flag::Profiles)),
                RowDef("Show Apps button", "", Toggle(Flag::Launchpad)),
                RowDef("Show running apps", "", Toggle(Flag::Running)),
                RowDef("Show Control Center", "", Toggle(Flag::CcIcon)),
                RowDef("Show Recycle Bin", "", Toggle(Flag::Trash)),
            ]);
            vec![
                (
                    "Style",
                    vec![
                        RowDef("Dock style", "", Seg(Choice::DockStyle, &[("floating", "Floating"), ("attached", "Attached"), ("full", "Full Width")])),
                        RowDef("Icon style", "", Seg(Choice::IconStyle, &[("mac", "Rounded"), ("native", "Windows")])),
                        RowDef("Size", "", Slider(Num::IconSize, 28.0, 96.0, " px")),
                        RowDef("Magnification", "", Slider(Num::Magnification, 1.0, 2.5, "x")),
                        RowDef("Icon spacing", "", Slider(Num::Spacing, 0.0, 20.0, " px")),
                        RowDef("Corner radius", "", Slider(Num::Corner, 0.0, 40.0, " px")),
                    ],
                ),
                (
                    "Glass",
                    vec![
                        RowDef("Blur", blur, Slider(Num::DockBlur, 0.0, 100.0, "%")),
                        RowDef("Opacity", clear, Slider(Num::DockOpacity, 0.0, 100.0, "%")),
                    ],
                ),
                ("Behaviour", behave),
            ]
        }
        Pane::MenuBar => vec![
            (
                "",
                vec![
                    RowDef("Show menu bar", "", Toggle(Flag::BarOn)),
                    RowDef("Height", "", Slider(Num::BarHeight, 24.0, 40.0, " px")),
                    RowDef("Blur", blur, Slider(Num::BarBlur, 0.0, 100.0, "%")),
                    RowDef("Opacity", clear, Slider(Num::BarOpacity, 0.0, 100.0, "%")),
                ],
            ),
            (
                "Items",
                vec![
                    RowDef("Wi-Fi", "", Toggle(Flag::BarWifi)),
                    RowDef("Sound", "", Toggle(Flag::BarVolume)),
                    RowDef("Search", "", Toggle(Flag::BarSearch)),
                    RowDef("Background apps", "The arrow with icons of running background apps", Toggle(Flag::BarBackground)),
                    RowDef("Internet speed", "Download and upload", Toggle(Flag::BarSpeed)),
                    RowDef("Battery percentage", "", Toggle(Flag::BarBattery)),
                ],
            ),
            (
                "Clock",
                vec![
                    RowDef("Show date", "", Toggle(Flag::BarDate)),
                    RowDef("Show seconds", "", Toggle(Flag::BarSeconds)),
                    RowDef("24-hour time", "", Toggle(Flag::Bar24h)),
                ],
            ),
        ],
        Pane::Control => vec![
            (
                "Glass",
                vec![
                    RowDef("Blur", blur, Slider(Num::CcBlur, 0.0, 100.0, "%")),
                    RowDef("Opacity", clear, Slider(Num::CcOpacity, 0.0, 100.0, "%")),
                ],
            ),
            (
                "Modules",
                vec![
                    RowDef("Display brightness", "Monitors need DDC/CI switched on in their own menu", Toggle(Flag::CcDisplay)),
                    RowDef("Sound", "The speaker in the menu bar has a panel of its own", Toggle(Flag::CcSound)),
                    RowDef("Now Playing", "", Toggle(Flag::CcMedia)),
                    RowDef("Battery", "", Toggle(Flag::CcBattery)),
                ],
            ),
            ("Keyboard", vec![RowDef("Volume indicator", "When the volume changes, in the notch or at the bottom", Toggle(Flag::SoundIndicator))]),
        ],
        Pane::Notch => {
            let mut style = vec![
                    RowDef("Show notch", "", Toggle(Flag::NotchOn)),
                    RowDef("Style", "", Seg(Choice::NotchStyle, &[("notch", "Attached"), ("island", "Floating")])),
                    RowDef("Width", "", Slider(Num::NotchWidth, 140.0, 340.0, " px")),
                    RowDef("Material", "Real notches are black: it’s the camera housing", Seg(Choice::NotchMaterial, &[("black", "Black"), ("glass", "Glass")])),
            ];
            if cfg.notch.material == "glass" {
                style.push(RowDef("Blur", blur, Slider(Num::NotchBlur, 0.0, 100.0, "%")));
                style.push(RowDef("Opacity", "Never fully clear, so text stays readable", Slider(Num::NotchOpacity, 0.0, 100.0, "%")));
            }
            vec![
            ("Style", style),
            (
                "Content",
                vec![
                    RowDef("Weather", "These take turns while nothing else is going on", Toggle(Flag::NotchWeather)),
                    RowDef("Battery", "", Toggle(Flag::NotchBattery)),
                    RowDef("Next prayer", "", Toggle(Flag::NotchPrayer)),
                    RowDef("System monitor", "CPU, memory and download speed", Toggle(Flag::NotchSystem)),
                    RowDef("Expand on hover", "Otherwise it opens on click", Toggle(Flag::NotchHover)),
                    RowDef("Volume changes", "Otherwise at the bottom of the screen", Toggle(Flag::NotchVolume)),
                    RowDef("Song changes", "", Toggle(Flag::NotchTrack)),
                    RowDef("System alerts", "Charging, low battery, Wi-Fi, Bluetooth, Caps Lock", Toggle(Flag::NotchAlerts)),
                    RowDef("Prayer alerts", "10 minutes before and when it’s time", Toggle(Flag::NotchPrayerAlerts)),
                ],
            ),
            (
                "Greeting",
                vec![
                    RowDef("Say hello at startup", "", Toggle(Flag::NotchHello)),
                    RowDef("Preview", "", Button("Play Hello", ID_HELLO)),
                ],
            ),
            ]
        }
        Pane::Launchpad => {
            let mut lp = vec![
                RowDef("Sort by", "Or drag icons in Apps", Seg(Choice::Sort, &[("name", "Name"), ("used", "Most Used"), ("custom", "Custom")])),
                RowDef("Hide system apps", "Uninstallers, help files, Windows tools", Toggle(Flag::HideSystem)),
                RowDef("Icon size", "", Slider(Num::LaunchpadIcons, 48.0, 128.0, " px")),
            ];
            if !cfg.launchpad.hidden.is_empty() {
                lp.push(RowDef("Apps you have hidden", "", Button("Show Again", ID_LP_UNHIDE)));
            }
            lp.push(RowDef("Preview", "", Button("Open Apps", ID_LAUNCHPAD)));
            let note = if cfg.search.hotkey == "ctrl" { "Also taken by code editors for suggestions" } else { "" };
            vec![
                ("Apps", lp),
                (
                    "Search",
                    vec![
                        RowDef("Shortcut", note, Seg(Choice::Hotkey, &[("ctrl", "Ctrl+Space"), ("alt", "Alt+Space"), ("off", "Off")])),
                        RowDef("Find files", "Desktop, Documents, Downloads, Pictures, Music, Videos", Toggle(Flag::SearchFiles)),
                        RowDef("Clipboard history", "Type “clip” to see it. Never saved to disk", Toggle(Flag::Clipboard)),
                        RowDef("Offer a web search", "", Toggle(Flag::SearchWeb)),
                        RowDef("Preview", "", Button("Open Search", ID_SEARCH)),
                    ],
                ),
            ]
        }
        Pane::Windows => {
            const DO: &[(&str, &str)] = &[("off", "Off"), ("mission", "Windows"), ("desktop", "Desktop"), ("apps", "Apps"), ("lock", "Lock")];
            vec![
                (
                    "Mission Control",
                    vec![
                        RowDef("Open with Win+Tab", "Every open window and your desktops. Ctrl+Alt+Up works too", Toggle(Flag::WinTab)),
                        RowDef("Preview", "", Button("Open Mission Control", ID_MISSION)),
                    ],
                ),
                ("App Switcher", vec![RowDef("Mac-style Alt+Tab", "One icon per app, Alt+` for its windows. Off: every window, as in Windows", Toggle(Flag::AltTab))]),
                ("Quick Look", vec![RowDef("Space shows the selected file", "In File Explorer and on the desktop", Toggle(Flag::QuickLook))]),
                (
                    "Hot Corners",
                    vec![
                        RowDef("Top left", "", Seg(Choice::Corner(0), DO)),
                        RowDef("Top right", "", Seg(Choice::Corner(1), DO)),
                        RowDef("Bottom left", "", Seg(Choice::Corner(2), DO)),
                        RowDef("Bottom right", "", Seg(Choice::Corner(3), DO)),
                    ],
                ),
            ]
        }
        Pane::Notifications => vec![
            (
                "",
                vec![
                    RowDef("MacWin notifications", "Banners top right, history behind the clock", Toggle(Flag::Notes)),
                    RowDef("Hide Windows’ own banners", "", Toggle(Flag::NotesHideWindows)),
                    RowDef("Show banners for", "", Slider(Num::NoteSeconds, 2.0, 20.0, " s")),
                    RowDef("Do Not Disturb", "Collect silently", Toggle(Flag::NotesDnd)),
                    RowDef("Preview", "", Button("Show Banner", ID_TEST_NOTE)),
                ],
            ),
            ("Permission", vec![RowDef("Notification access", "Windows has to allow it once", Button("Open Windows Settings", ID_NOTE_ACCESS))]),
        ],
        Pane::Widgets => vec![
            (
                "Size and glass",
                vec![
                    RowDef("Size of all widgets", "Or drag a widget’s bottom-right corner", Slider(Num::WidgetSize, WIDGET_MIN, WIDGET_MAX, " px")),
                    RowDef("Blur", blur, Slider(Num::WidgetBlur, 0.0, 100.0, "%")),
                    RowDef("Opacity", clear, Slider(Num::WidgetOpacity, 0.0, 100.0, "%")),
                    RowDef("Snap to grid", "Dropped widgets line up and never overlap", Toggle(Flag::WidgetGrid)),
                    RowDef("Line up all widgets", "", Button("Tidy Up", ID_TIDY)),
                    RowDef("Positions and sizes", "", Button("Reset", ID_RESET_WIDGETS)),
                ],
            ),
            ("Show on desktop", WIDGET_KINDS.iter().enumerate().map(|(i, (_, l))| RowDef(l, "", Toggle(Flag::Widget(i)))).collect()),
        ],
    }
}

pub struct Settings {
    pub surf: Surface,
    body: Canvas,
    pane: usize,
    scroll: f32,
    max_scroll: f32,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    drag_slider: Option<Num>,
    /// Slider the arrow keys move, and whether to mark it.
    focus: Option<Num>,
    ring: bool,
    /// Changed by a key and not saved yet.
    unsaved: Option<std::time::Instant>,
    drag_win: Option<(i32, i32)>,
    login: bool,
    key: String,
    t: f32,
    closing: bool,
}

impl Settings {
    pub fn new(env: &Env, pane: Pane) -> Settings {
        let mut surf = Surface::window("MacWin Settings", WW + 2.0 * M, WH + 2.0 * M, env.scr.s, false);
        surf.resize(WW + 2.0 * M, WH + 2.0 * M, env.scr.s);
        let m = env.scr.mon;
        surf.x = m.left + (m.right - m.left - surf.cv.pm.width() as i32) / 2;
        surf.y = (m.top + (m.bottom - m.top - surf.cv.pm.height() as i32) / 2).max(m.top);
        Settings {
            surf,
            body: Canvas::new(WW + 2.0 * M, WH + 2.0 * M, env.scr.s),
            pane: PANES.iter().position(|p| p.0 == pane).unwrap_or(0),
            scroll: 0.0,
            max_scroll: 0.0,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            drag_slider: None,
            focus: None,
            ring: false,
            unsaved: None,
            drag_win: None,
            login: util::autostart(),
            key: String::new(),
            t: 0.0,
            closing: false,
        }
    }

    pub fn show(&mut self, pane: Pane) {
        self.pane = PANES.iter().position(|p| p.0 == pane).unwrap_or(0);
        self.scroll = 0.0;
        self.closing = false;
        self.key.clear();
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 22.0);
        if self.closing && self.t < 0.02 {
            return false;
        }
        // Key repeat is fast: write the file once it's over.
        if self.unsaved.is_some_and(|t| self.closing || t.elapsed().as_millis() > 500) {
            self.unsaved = None;
            env.actions.push(Action::Config(Box::new(env.cfg.clone()), true));
        }
        if self.drag_slider.is_none() && self.drag_win.is_none() {
            let (lx, ly) = self.surf.local(env.cursor);
            self.hover = self.hit(lx, ly);
        }
        let key = format!(
            "{:?}{}{}{}{:?}{:?}{:?}{}{}",
            self.focus.filter(|_| self.ring), self.pane, self.scroll, env.bd_gen, self.hover, self.pressed, self.drag_slider, env.dark, self.login
        );
        if key != self.key {
            self.key = key;
            self.paint(env);
        } else if !moving {
            return true;
        }
        self.surf.present(self.t, 0);
        true
    }

    pub fn snapshot(&mut self, env: &Env) -> &tiny_skia::Pixmap {
        self.paint(env);
        &self.surf.cv.pm
    }

    fn hit(&self, lx: f32, ly: f32) -> Option<Hit> {
        self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h)
    }

    pub fn wheel(&mut self, delta: i32) {
        self.scroll = (self.scroll - delta as f32 * 0.5).clamp(0.0, self.max_scroll);
    }

    /// Left and right move the slider under the mouse (or the last one used), up, down and
    /// Tab go to the next one.
    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        if k == VK_ESCAPE {
            self.closing = true;
            return;
        }
        // Each slider with its row's top edge, unscrolled.
        let mut all = Vec::new();
        let mut y = 0.0;
        for (title, rows) in sections(PANES[self.pane].0, &env.cfg) {
            y += if title.is_empty() { 14.0 } else { 38.0 };
            for r in rows {
                if let Ctl::Slider(n, ..) = r.2 {
                    all.push((n, y));
                }
                y += ROW;
            }
        }
        if all.is_empty() || !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_TAB) {
            return;
        }
        let under = match self.hover {
            Some(Hit::Slider(n)) if !self.ring => Some(n),
            _ => self.focus,
        };
        self.ring = true;
        let at = under.and_then(|n| all.iter().position(|x| x.0 == n));
        let len = all.len();
        let (n, y) = all[match (k, at) {
            (_, None) => 0,
            (VK_UP, Some(i)) => (i + len - 1) % len,
            (VK_DOWN | VK_TAB, Some(i)) => (i + 1) % len,
            (_, Some(i)) => i,
        }];
        self.focus = Some(n);
        self.scroll = self.scroll.clamp((y + ROW + 8.0 - (WH - HEAD)).max(0.0), (y - 8.0).max(0.0)).min(self.max_scroll);
        if matches!(k, VK_LEFT | VK_RIGHT) {
            let (a, b) = self.range(&env.cfg, n);
            let step = if b - a < 5.0 { 0.05 } else { 1.0 };
            let v = *num(&mut env.cfg.clone(), n) + if k == VK_LEFT { -step } else { step };
            self.set(env, n, v.clamp(a, b), false);
            self.unsaved = Some(std::time::Instant::now());
        }
    }

    fn range(&self, cfg: &Config, n: Num) -> (f32, f32) {
        sections(PANES[self.pane].0, cfg)
            .iter()
            .flat_map(|s| s.1.iter())
            .find_map(|r| match r.2 {
                Ctl::Slider(k, a, b, _) if k == n => Some((a, b)),
                _ => None,
            })
            .unwrap_or((0.0, 100.0))
    }

    fn slide(&mut self, env: &mut Env, lx: f32, last: bool) {
        let Some(n) = self.drag_slider else { return };
        let Some((r, _)) = self.hits.iter().find(|(_, h)| *h == Hit::Slider(n)) else { return };
        let v = ((lx - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
        let (a, b) = self.range(&env.cfg, n);
        self.set(env, n, a + (b - a) * v, last);
    }

    fn set(&mut self, env: &mut Env, n: Num, v: f32, last: bool) {
        let (a, b) = self.range(&env.cfg, n);
        let v = if b - a < 5.0 { (v * 20.0).round() / 20.0 } else { v.round() };
        let mut c = env.cfg.clone();
        if *num(&mut c, n) == v && !last {
            return;
        }
        if n == Num::WidgetSize {
            config::resize_widgets(&mut c, v, crate::widgets::area(env));
        } else {
            *num(&mut c, n) = v;
        }
        env.actions.push(Action::Config(Box::new(c), last));
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        match msg {
            WM_LBUTTONDOWN => {
                let hit = self.hit(lx, ly);
                self.pressed = hit;
                match hit {
                    Some(Hit::Slider(n)) => {
                        self.drag_slider = Some(n);
                        self.focus = Some(n);
                        self.ring = false;
                        self.slide(env, lx, false);
                    }
                    None if ly < M + HEAD || lx < M + SIDE => {
                        self.drag_win = Some((env.cursor.0 - self.surf.x, env.cursor.1 - self.surf.y));
                    }
                    _ => {}
                }
                unsafe {
                    SetCapture(self.surf.hwnd);
                }
            }
            WM_MOUSEMOVE => {
                if self.drag_slider.is_some() {
                    self.slide(env, lx, false);
                } else if let Some((ox, oy)) = self.drag_win {
                    self.surf.x = env.cursor.0 - ox;
                    self.surf.y = env.cursor.1 - oy;
                    self.key.clear(); // the glass shows another part of the wallpaper
                }
            }
            WM_LBUTTONUP => {
                unsafe {
                    let _ = ReleaseCapture();
                }
                if self.drag_slider.is_some() {
                    self.slide(env, lx, true);
                    self.drag_slider = None;
                } else if self.drag_win.take().is_none() {
                    if let Some(h) = self.hit(lx, ly).filter(|h| Some(*h) == self.pressed) {
                        self.click(env, h);
                    }
                }
                self.pressed = None;
            }
            _ => {}
        }
    }

    fn click(&mut self, env: &mut Env, h: Hit) {
        let mut c = env.cfg.clone();
        match h {
            Hit::Close => self.closing = true,
            Hit::Pane(i) => {
                self.pane = i;
                self.scroll = 0.0;
            }
            Hit::Toggle(Flag::Login) => {
                util::set_autostart(!self.login);
                self.login = util::autostart();
            }
            Hit::Toggle(Flag::Widget(i)) => {
                let kind = WIDGET_KINDS[i].0;
                toggle_widget(&mut c, kind, crate::widgets::area(env));
                env.actions.push(Action::Config(Box::new(c), true));
            }
            Hit::Toggle(f) => {
                if let Some(b) = flag(&mut c, f) {
                    *b = !*b;
                    env.actions.push(Action::Config(Box::new(c), true));
                }
            }
            Hit::Seg(k, i) => {
                let opts = sections(PANES[self.pane].0, &c).into_iter().flat_map(|s| s.1).find_map(|r| match r.2 {
                    Ctl::Seg(x, o) if x == k => Some(o),
                    _ => None,
                });
                if let Some(o) = opts {
                    *choice(&mut c, k) = o[i].0.into();
                    env.actions.push(Action::Config(Box::new(c), true));
                }
            }
            Hit::Accent(i) => {
                c.appearance.accent = ACCENTS[i].0.into();
                env.actions.push(Action::Config(Box::new(c), true));
            }
            Hit::City => {
                env.actions.push(Action::PickLocation);
            }
            Hit::Button(id) => env.actions.push(Action::Command(id)),
            Hit::Slider(_) => {}
        }
    }

    fn paint(&mut self, env: &Env) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let mut cfg = env.cfg.clone();
        let (hover, pressed) = (self.hover, self.pressed);
        let focus = self.focus.filter(|_| self.ring);
        let mut hits = Vec::new();
        let secs = sections(PANES[self.pane].0, &cfg);

        // ---- scrolling content, drawn on its own layer and clipped below the header
        let b = &mut self.body;
        b.clear();
        let cx = M + SIDE + 20.0;
        let cw = WW - SIDE - 40.0;
        let view = Rect::new(M + SIDE, M + HEAD, WW - SIDE, WH - HEAD);
        let total: f32 = secs.iter().map(|(t, r)| if t.is_empty() { 14.0 } else { 38.0 } + r.len() as f32 * ROW).sum::<f32>() + 18.0;
        self.max_scroll = (total - view.h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll);
        let mut y = M + HEAD - self.scroll;
        let clip = |r: Rect| -> Option<Rect> {
            let top = r.y.max(view.y);
            let bot = (r.y + r.h).min(view.y + view.h);
            (bot > top).then(|| Rect::new(r.x, top, r.w, bot - top))
        };
        for (title, rows) in &secs {
            if title.is_empty() {
                y += 14.0;
            } else {
                b.text(cx + 4.0, y + 27.0, title, 13.0, W::Bold, th.text, Align::Left);
                y += 38.0;
            }
            let ch = rows.len() as f32 * ROW;
            b.rrect(cx, y, cw, ch, 10.0, if th.dark { WHITE.alpha(0.055) } else { WHITE.alpha(0.62) });
            b.rrect_stroke(cx + 0.5, y + 0.5, cw - 1.0, ch - 1.0, 9.5, 1.0, if th.dark { WHITE.alpha(0.07) } else { BLACK.alpha(0.06) });
            for (i, RowDef(label, note, ctl)) in rows.iter().enumerate() {
                let r = Rect::new(cx + 14.0, y + i as f32 * ROW, cw - 28.0, ROW);
                if i > 0 {
                    b.rrect(r.x, r.y - 0.5, r.w, 1.0, 0.0, th.sep.alpha(0.7));
                }
                let cy = r.y + ROW / 2.0;
                if note.is_empty() {
                    b.text(r.x, cy + 4.7, label, 13.0, W::Regular, th.text, Align::Left);
                } else {
                    b.text(r.x, cy - 1.5, label, 13.0, W::Regular, th.text, Align::Left);
                    b.text(r.x, cy + 12.5, note, 10.5, W::Regular, th.sub, Align::Left);
                }
                let right = r.x + r.w;
                let mut push = |hr: Rect, h: Hit| {
                    if let Some(c) = clip(hr) {
                        hits.push((c, h));
                    }
                };
                match *ctl {
                    Ctl::Toggle(f) => {
                        let on = match f {
                            Flag::Login => self.login,
                            Flag::Widget(i) => cfg.widgets.iter().any(|w| w.kind == WIDGET_KINDS[i].0),
                            f => flag(&mut cfg, f).is_some_and(|b| *b),
                        };
                        switch(b, right - 36.0, cy - 10.0, on, th);
                        push(Rect::new(right - 42.0, r.y, 42.0, ROW), Hit::Toggle(f));
                    }
                    Ctl::Slider(n, lo, hi, unit) => {
                        let v = *num(&mut cfg, n);
                        let txt = if hi - lo < 5.0 { format!("{v:.2}{unit}") } else { format!("{v:.0}{unit}") };
                        b.text(right, cy + 4.3, &txt, 12.0, W::Regular, th.sub, Align::Right);
                        let sr = Rect::new(right - 52.0 - 190.0, cy - 12.0, 190.0, 24.0);
                        if focus == Some(n) {
                            b.rrect_stroke(sr.x - 5.0, sr.y, sr.w + 10.0, sr.h, 8.0, 2.0, accent().alpha(0.8));
                        }
                        slider(b, sr, (v - lo) / (hi - lo), th);
                        push(sr, Hit::Slider(n));
                    }
                    Ctl::Seg(k, opts) => {
                        let cur = choice(&mut cfg, k).clone();
                        let sel = opts.iter().position(|o| o.0 == cur).unwrap_or(0);
                        let ws: Vec<f32> = opts.iter().map(|o| b.measure(o.1, 12.0, W::Semibold) + 22.0).collect();
                        let tw: f32 = ws.iter().sum::<f32>() + 4.0;
                        let mut x = right - tw;
                        b.rrect(x, cy - 13.0, tw, 26.0, 7.0, th.fill.alpha(0.7));
                        x += 2.0;
                        for (i, (o, w)) in opts.iter().zip(&ws).enumerate() {
                            let on = i == sel;
                            if on {
                                b.rrect(x, cy - 10.2, *w, 22.0, 5.5, BLACK.alpha(0.10));
                                b.rrect(x, cy - 11.0, *w, 22.0, 5.5, if th.dark { Rgba(108, 108, 114, 255) } else { WHITE });
                            }
                            b.text(x + w / 2.0, cy + 4.3, o.1, 12.0, if on { W::Semibold } else { W::Regular }, th.text, Align::Center);
                            push(Rect::new(x, cy - 13.0, *w, 26.0), Hit::Seg(k, i));
                            x += w;
                        }
                    }
                    Ctl::Accent => {
                        let n = ACCENTS.len();
                        for (i, (name, col)) in ACCENTS.iter().enumerate() {
                            let x = right - 10.0 - (n - 1 - i) as f32 * 26.0;
                            b.circle(x, cy, 8.5, *col);
                            b.rrect_stroke(x - 8.2, cy - 8.2, 16.4, 16.4, 8.2, 0.7, BLACK.alpha(0.18));
                            if cfg.appearance.accent == *name {
                                b.circle(x, cy, 3.2, WHITE);
                            }
                            push(Rect::new(x - 13.0, cy - 13.0, 26.0, 26.0), Hit::Accent(i));
                        }
                    }
                    Ctl::City => {
                        let pr = Rect::new(right - 150.0, cy - 13.0, 150.0, 26.0);
                        b.rrect(pr.x, pr.y, pr.w, pr.h, 7.0, th.fill.alpha(if hover == Some(Hit::City) { 1.0 } else { 0.75 }));
                        b.text_fit(pr.x + 10.0, cy + 4.5, &cfg.location.city, 12.5, W::Regular, th.text, pr.w - 38.0);
                        b.rrect(pr.x + pr.w - 22.0, pr.y + 4.0, 18.0, 18.0, 5.0, accent());
                        b.sym(pr.x + pr.w - 13.0, cy, Sym::ChevronUpDown, 13.0, WHITE);
                        push(pr, Hit::City);
                    }
                    Ctl::Button(label, id) => {
                        let bw = b.measure(label, 12.0, W::Semibold) + 26.0;
                        let br = Rect::new(right - bw, cy - 12.0, bw, 24.0);
                        let h = Hit::Button(id);
                        button(b, br, label, false, hover == Some(h), pressed == Some(h), th);
                        push(br, h);
                    }
                }
            }
            y += ch;
        }

        // ---- window
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, WW, WH, R, 26.0, 0.42, 9.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, WW, WH, R, env.dark);
        // The content side is more solid than the sidebar.
        if let Some(p) = corners_path(M + SIDE, M, WW - SIDE, WH, [0.0, R, R, 0.0]) {
            cv.fill(&p, if th.dark { Rgba(30, 30, 33, 150) } else { Rgba(243, 243, 246, 170) });
        }
        cv.rrect(M + SIDE, M + 1.0, 1.0, WH - 2.0, 0.0, th.sep);
        if let Some(p) = corners_path(view.x, view.y, view.w, view.h, [0.0, 0.0, R, 0.0]) {
            cv.layer(&self.body.pm, &p, 1.0);
        }
        if self.scroll > 0.5 {
            cv.rrect(view.x + 1.0, view.y, view.w - 1.0, 1.0, 0.0, th.sep);
        }
        if self.max_scroll > 0.0 {
            let len = view.h * view.h / total;
            let ty = view.y + 4.0 + (view.h - 8.0 - len) * self.scroll / self.max_scroll;
            cv.rrect(view.x + view.w - 9.0, ty, 5.0, len, 2.5, th.text.alpha(0.28));
        }
        cv.text(cx + 4.0, M + 33.0, PANES[self.pane].1, 16.0, W::Bold, th.text, Align::Left);

        for (i, c) in [Rgba(255, 95, 87, 255), th.fill, th.fill].into_iter().enumerate() {
            traffic_light(cv, M + 22.0 + i as f32 * 20.0, M + 22.0, c, i == 0 && hover == Some(Hit::Close));
        }
        hits.push((Rect::new(M + 13.0, M + 13.0, 18.0, 18.0), Hit::Close));
        for (i, (_, name, sym, col)) in PANES.iter().enumerate() {
            let r = Rect::new(M + 10.0, M + 50.0 + i as f32 * 33.0, SIDE - 20.0, 31.0);
            let on = i == self.pane;
            if on {
                cv.rrect(r.x, r.y, r.w, r.h, 7.0, accent());
            } else if hover == Some(Hit::Pane(i)) {
                cv.rrect(r.x, r.y, r.w, r.h, 7.0, th.hover);
            }
            cv.squircle_vgrad(r.x + 8.0, r.y + 5.0, 21.0, 21.0, col.mix(WHITE, 0.18), *col);
            cv.sym(r.x + 18.5, r.y + 15.5, *sym, 14.0, WHITE);
            cv.text(r.x + 38.0, r.y + 20.2, name, 13.0, W::Regular, if on { WHITE } else { th.text }, Align::Left);
            hits.push((r, Hit::Pane(i)));
        }
        self.hits = hits;
    }
}

/// Turn a widget kind on or off.
pub fn toggle_widget(c: &mut Config, kind: &str, area: (f32, f32)) {
    if c.widgets.iter().any(|w| w.kind == kind) {
        c.widgets.retain(|w| w.kind != kind);
    } else if let Some(d) = config::default_widgets().into_iter().find(|d| d.kind == kind) {
        let mut w = WidgetCfg { size: if c.widget_size > 0.0 { c.widget_size } else { WIDGET_SIZE }, ..d };
        if c.widget_grid {
            (w.x, w.y) = config::snap_widget(&c.widgets, c.widget_size, (w.x, w.y), w.size, area);
        }
        c.widgets.push(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row must point at a value that fits its control.
    #[test]
    fn rows_match_the_default_config() {
        let mut c = Config::default();
        for (p, ..) in PANES {
            for (_, rows) in sections(p, &c.clone()) {
                for RowDef(label, _, ctl) in rows {
                    match ctl {
                        Ctl::Slider(n, a, b, _) => {
                            let v = *num(&mut c, n);
                            assert!(v >= a && v <= b, "{label}: {v} not in {a}..{b}");
                        }
                        Ctl::Seg(k, o) => {
                            let v = choice(&mut c, k).clone();
                            assert!(o.iter().any(|x| x.0 == v), "{label}: {v}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn widget_toggle_round_trips() {
        let mut c = Config { widgets: config::default_widgets(), ..Default::default() };
        let n = c.widgets.len();
        toggle_widget(&mut c, "prayer", (1440.0, 800.0));
        assert_eq!(c.widgets.len(), n - 1);
        toggle_widget(&mut c, "prayer", (1440.0, 800.0));
        assert_eq!(c.widgets.len(), n);
    }
}
