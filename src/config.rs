use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 4;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub version: u32,
    /// Where the user is: shared by everything that needs it (weather, prayer times, ...).
    #[serde(default)]
    pub location: LocationCfg,
    #[serde(default)]
    pub appearance: AppearanceCfg,
    #[serde(default)]
    pub glass: GlassSet,
    #[serde(default)]
    pub dock: DockCfg,
    #[serde(default)]
    pub menubar: MenubarCfg,
    #[serde(default)]
    pub notch: NotchCfg,
    #[serde(default)]
    pub control_center: ControlCfg,
    #[serde(default)]
    pub sound: SoundCfg,
    #[serde(default)]
    pub launchpad: LaunchpadCfg,
    #[serde(default)]
    pub search: SearchCfg,
    #[serde(default)]
    pub windows: WindowsCfg,
    #[serde(default)]
    pub notifications: NotificationsCfg,
    #[serde(default)]
    pub weather: WeatherCfg,
    /// Size for new widgets, and the last size chosen for all of them.
    #[serde(default = "widget_size")]
    pub widget_size: f32,
    /// Dropped widgets line up on a grid instead of staying anywhere.
    #[serde(default = "yes")]
    pub widget_grid: bool,
    /// Folder of the Photos widget; empty for Pictures.
    #[serde(default)]
    pub photos: String,
    #[serde(default)]
    pub widgets: Vec<WidgetCfg>,
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

impl Default for Config {
    fn default() -> Self {
        toml::from_str("").expect("every field has a default")
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct AppearanceCfg {
    /// "system" follows the Windows theme, or force "light" / "dark".
    pub theme: String,
    /// blue | purple | pink | red | orange | yellow | green | graphite
    pub accent: String,
    /// "inter" (bundled, close to the macOS system font) or "segoe".
    pub font: String,
    /// Colour strength of the blurred wallpaper in percent (100 = unchanged).
    pub vibrancy: f32,
    /// Shadow strength in percent.
    pub shadow: f32,
}

impl Default for AppearanceCfg {
    fn default() -> Self {
        AppearanceCfg { theme: "system".into(), accent: "blue".into(), font: "inter".into(), vibrancy: 130.0, shadow: 100.0 }
    }
}

/// Glass material of one kind of surface, both in percent.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct GlassCfg {
    /// 0 = perfectly clear wallpaper, 100 = maximum blur.
    pub blur: f32,
    /// Tint strength: 0 = fully transparent glass, 100 = solid.
    pub opacity: f32,
}

impl Default for GlassCfg {
    fn default() -> Self {
        GlassCfg { blur: 50.0, opacity: 65.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct GlassSet {
    pub dock: GlassCfg,
    pub menubar: GlassCfg,
    pub control_center: GlassCfg,
    pub notch: GlassCfg,
    pub menus: GlassCfg,
    pub widgets: GlassCfg,
}

impl Default for GlassSet {
    fn default() -> Self {
        let g = |blur: f32, opacity: f32| GlassCfg { blur, opacity };
        GlassSet {
            dock: g(45.0, 45.0),
            menubar: g(55.0, 60.0),
            control_center: g(60.0, 65.0),
            notch: g(60.0, 45.0),
            menus: g(60.0, 78.0),
            widgets: g(55.0, 62.0),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct NotchCfg {
    /// "notch" = attached to the top edge like a MacBook, "island" = floating pill.
    pub style: String,
    /// "black" like the real (hardware) notch, or "glass".
    pub material: String,
    /// Resting width in logical pixels.
    pub width: f32,
    pub show_weather: bool,
    pub show_battery: bool,
    pub show_prayer: bool,
    /// CPU, memory and download speed.
    pub show_system: bool,
    /// Announce the next prayer 10 minutes ahead and when its time has come.
    pub prayer_alerts: bool,
    /// Charging, low battery, Wi-Fi, Bluetooth and Caps Lock.
    pub alerts: bool,
    /// Expand when the mouse rests on it (otherwise only on click).
    pub expand_on_hover: bool,
    /// Show volume changes in the notch (otherwise in a panel of their own).
    pub volume_hud: bool,
    /// Greet with an animated "hello" when MacWin starts.
    pub hello: bool,
    /// Announce the new track when the song changes.
    pub track_hud: bool,
}

impl Default for NotchCfg {
    fn default() -> Self {
        NotchCfg {
            style: "notch".into(),
            material: "black".into(),
            width: 220.0,
            show_weather: true,
            show_battery: true,
            show_prayer: true,
            show_system: true,
            prayer_alerts: true,
            alerts: true,
            expand_on_hover: true,
            volume_hud: true,
            hello: true,
            track_hud: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct ControlCfg {
    pub show_display: bool,
    pub show_sound: bool,
    pub show_media: bool,
    pub show_battery: bool,
}

impl Default for ControlCfg {
    fn default() -> Self {
        ControlCfg { show_display: true, show_sound: true, show_media: true, show_battery: true }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct SoundCfg {
    /// Show the volume on screen when it changes, e.g. with the keyboard.
    pub indicator: bool,
}

impl Default for SoundCfg {
    fn default() -> Self {
        SoundCfg { indicator: true }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct DockCfg {
    /// Icon size in logical pixels.
    pub icon_size: f32,
    /// Maximum hover magnification (1.0 = off).
    pub magnification: f32,
    /// "floating" = macOS today, "attached" = sits on the screen edge, "full" = edge to edge.
    pub style: String,
    /// Space between icons.
    pub spacing: f32,
    /// Corner radius of the Dock panel.
    pub corner_radius: f32,
    /// "mac" = macOS-style icons (built-in artwork, others on squircle tiles), "native" = as-is.
    pub icon_style: String,
    /// Folder with custom icons: <app name>.png / <process>.png override the app icon.
    pub icons_dir: String,
    pub show_launchpad: bool,
    pub show_running_apps: bool,
    pub show_control_center: bool,
    pub show_trash: bool,
    pub dynamic_island: bool,
    /// Hide the Windows taskbar while MacWin runs (restored on exit).
    pub hide_taskbar: bool,
    /// Keep maximized windows from covering the Dock (only with autohide = "never").
    pub reserve_space: bool,
    /// "smart" = hide when a window overlaps the Dock or an app is full screen,
    /// "always" = only show when the mouse touches the bottom edge, "never".
    pub autohide: String,
    /// One Dock icon per browser profile and web app instead of one per browser.
    pub separate_profiles: bool,
    /// Live window previews when the mouse rests on a running app.
    pub previews: bool,
    /// Minimized windows move to their icon: "genie", "scale" or "off" (Windows' own animation).
    pub minimize_effect: String,
}

impl Default for DockCfg {
    fn default() -> Self {
        DockCfg {
            icon_size: 50.0,
            magnification: 1.7,
            style: "floating".into(),
            spacing: 6.0,
            corner_radius: 22.0,
            icon_style: "mac".into(),
            icons_dir: r"%APPDATA%\MacWin\icons".into(),
            show_launchpad: true,
            show_running_apps: true,
            show_control_center: true,
            show_trash: true,
            dynamic_island: true,
            hide_taskbar: true,
            reserve_space: false,
            autohide: "smart".into(),
            separate_profiles: true,
            previews: true,
            minimize_effect: "genie".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct MenubarCfg {
    pub enabled: bool,
    /// Bar height in logical pixels.
    pub height: f32,
    pub show_wifi: bool,
    pub show_volume: bool,
    pub show_search: bool,
    /// Arrow with the icons of apps running in the background.
    pub show_background: bool,
    /// Download and upload speed.
    pub show_speed: bool,
    pub show_battery_percent: bool,
    pub show_date: bool,
    pub show_seconds: bool,
    pub use_24h: bool,
}

impl Default for MenubarCfg {
    fn default() -> Self {
        MenubarCfg {
            enabled: true,
            height: 28.0,
            show_wifi: true,
            show_volume: true,
            show_search: true,
            show_background: true,
            show_speed: true,
            show_battery_percent: true,
            show_date: true,
            show_seconds: false,
            use_24h: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
#[derive(Default)]
pub struct WeatherCfg {
    pub fahrenheit: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct LaunchpadCfg {
    /// "name", "used" (most opened first) or "custom" (drag to arrange).
    pub sort: String,
    /// Leave out uninstallers, help files and Windows' own tools.
    pub hide_system: bool,
    /// App ids hidden by hand.
    pub hidden: Vec<String>,
    /// App ids in the user's own order.
    pub order: Vec<String>,
    pub icon_size: f32,
}

impl Default for LaunchpadCfg {
    fn default() -> Self {
        LaunchpadCfg { sort: "name".into(), hide_system: true, hidden: vec![], order: vec![], icon_size: 80.0 }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct SearchCfg {
    /// "ctrl", "alt" (both + Space) or "off".
    pub hotkey: String,
    pub files: bool,
    pub web: bool,
    /// Remember copied texts (in memory) so "clip" finds them.
    pub clipboard: bool,
}

impl Default for SearchCfg {
    fn default() -> Self {
        SearchCfg { hotkey: "ctrl".into(), files: true, web: true, clipboard: true }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct WindowsCfg {
    /// Alt+Tab shows one icon per app, Alt+` the windows of one app. Off: Windows' own Alt+Tab.
    pub alt_tab: bool,
    /// Win+Tab opens Mission Control.
    pub win_tab: bool,
    /// Space on a file in Explorer shows it.
    pub quick_look: bool,
    /// Screen corners: "off", "mission", "desktop", "apps" or "lock".
    pub top_left: String,
    pub top_right: String,
    pub bottom_left: String,
    pub bottom_right: String,
}

impl Default for WindowsCfg {
    fn default() -> Self {
        let off = || "off".to_string();
        WindowsCfg { alt_tab: false, win_tab: true, quick_look: true, top_left: off(), top_right: off(), bottom_left: off(), bottom_right: off() }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct NotificationsCfg {
    pub enabled: bool,
    /// Keep Windows' own banner off the screen while MacWin shows its own.
    pub hide_windows: bool,
    /// Seconds a banner stays.
    pub seconds: f32,
    /// Collect notifications silently.
    pub dnd: bool,
}

impl Default for NotificationsCfg {
    fn default() -> Self {
        NotificationsCfg { enabled: true, hide_windows: true, seconds: 5.0, dnd: false }
    }
}

/// The one location MacWin knows about. `city` is only a label: the coordinates count, so any
/// place can be entered in config.toml.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct LocationCfg {
    pub city: String,
    /// What `city` belongs to, e.g. "Kota Bandung, Jawa Barat".
    pub region: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl Default for LocationCfg {
    fn default() -> Self {
        let (city, latitude, longitude) = CITIES[0];
        LocationCfg { city: city.into(), region: String::new(), latitude, longitude }
    }
}

pub const CITIES: [(&str, f64, f64); 22] = [
    ("Jakarta", -6.2088, 106.8456),
    ("Bandung", -6.9175, 107.6191),
    ("Surabaya", -7.2575, 112.7521),
    ("Yogyakarta", -7.7956, 110.3695),
    ("Semarang", -6.9667, 110.4167),
    ("Medan", 3.5952, 98.6722),
    ("Makassar", -5.1477, 119.4327),
    ("Denpasar", -8.6705, 115.2126),
    ("Balikpapan", -1.2379, 116.8529),
    ("Palembang", -2.9761, 104.7754),
    ("Pekanbaru", 0.5071, 101.4478),
    ("Banda Aceh", 5.5483, 95.3238),
    ("Padang", -0.9471, 100.4172),
    ("Malang", -7.9666, 112.6326),
    ("Mataram", -8.5833, 116.1167),
    ("Jayapura", -2.5337, 140.7181),
    ("Mecca", 21.3891, 39.8579),
    ("Singapore", 1.3521, 103.8198),
    ("Kuala Lumpur", 3.1390, 101.6869),
    ("Tokyo", 35.6762, 139.6503),
    ("London", 51.5072, -0.1276),
    ("New York", 40.7128, -74.0060),
];

pub const WIDGET_KINDS: [(&str, &str); 9] = [
    ("clock", "Clock"),
    ("calendar", "Calendar"),
    ("weather", "Weather"),
    ("battery", "Batteries"),
    ("system", "System Monitor"),
    ("prayer", "Prayer Times"),
    ("music", "Now Playing"),
    ("photo", "Photos"),
    ("notes", "Notes"),
];

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct WidgetCfg {
    /// clock | calendar | weather | battery | system | prayer | music | photo | notes
    pub kind: String,
    /// Position in logical pixels from the top-left of the primary monitor.
    pub x: f32,
    pub y: f32,
    /// Side length in logical pixels (widgets are always square).
    #[serde(default = "widget_size")]
    pub size: f32,
}

pub const WIDGET_SIZE: f32 = 164.0;
pub const WIDGET_MIN: f32 = 110.0;
pub const WIDGET_MAX: f32 = 400.0;

fn widget_size() -> f32 {
    WIDGET_SIZE
}

fn yes() -> bool {
    true
}

/// Space between widgets, and the first cell of the grid.
const WIDGET_GAP: f32 = 12.0;
const GRID: (f32, f32) = (24.0, 52.0);

/// The free grid cell closest to (x, y) for a widget of `size`. `area`: usable screen size.
pub fn snap_widget(others: &[WidgetCfg], cell: f32, (x, y): (f32, f32), size: f32, area: (f32, f32)) -> (f32, f32) {
    let pitch = cell.max(WIDGET_MIN) + WIDGET_GAP;
    let count = |len: f32, from: f32| (((len - from - size) / pitch).floor().max(0.0)) as i32;
    let near = |c: &(f32, f32)| (c.0 - x).powi(2) + (c.1 - y).powi(2);
    let mut cells: Vec<(f32, f32)> = (0..=count(area.0, GRID.0))
        .flat_map(|i| (0..=count(area.1, GRID.1)).map(move |j| (GRID.0 + i as f32 * pitch, GRID.1 + j as f32 * pitch)))
        .collect();
    cells.sort_by(|a, b| near(a).total_cmp(&near(b)));
    let free = |c: &&(f32, f32)| !others.iter().any(|o| c.0 < o.x + o.size && o.x < c.0 + size && c.1 < o.y + o.size && o.y < c.1 + size);
    // On a full screen widgets have to share.
    *cells.iter().find(free).unwrap_or(&cells[0])
}

/// Put every widget on the grid, one after the other.
pub fn tidy_widgets(c: &mut Config, area: (f32, f32)) {
    for i in 0..c.widgets.len() {
        let (done, rest) = c.widgets.split_at_mut(i);
        let w = &mut rest[0];
        (w.x, w.y) = snap_widget(done, c.widget_size, (w.x, w.y), w.size, area);
    }
}

/// Resize every widget. On the grid they keep their cells.
pub fn resize_widgets(c: &mut Config, size: f32, area: (f32, f32)) {
    let k = (size + WIDGET_GAP) / (c.widget_size.max(WIDGET_MIN) + WIDGET_GAP);
    c.widget_size = size;
    for w in &mut c.widgets {
        w.size = size;
        if c.widget_grid {
            (w.x, w.y) = (GRID.0 + (w.x - GRID.0) * k, GRID.1 + (w.y - GRID.1) * k);
        }
    }
    if c.widget_grid {
        tidy_widgets(c, area);
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct AppEntry {
    pub name: String,
    /// Executable, shortcut (.lnk), URI (ms-settings:) or `shell:AppsFolder\<AUMID>`.
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Process file name used for the "running" dot, e.g. "msedge.exe".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<String>,
    /// Optional custom icon file (.png/.ico/.exe).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

pub fn dir() -> PathBuf {
    crate::store::data_dir().unwrap_or_else(plain_dir)
}

fn plain_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base).join("MacWin")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn expand_env(s: &str) -> String {
    // Our own folder is elsewhere when installed from the Store.
    if let Some(rest) = s.strip_prefix(r"%APPDATA%\MacWin\") {
        return dir().join(rest).to_string_lossy().into_owned();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let name = &after[..j];
            match std::env::var(name) {
                Ok(v) => out.push_str(&v),
                Err(_) => {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
            }
            rest = &after[j + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn app(name: &str, path: &str, process: &str) -> AppEntry {
    AppEntry {
        name: name.into(),
        path: path.into(),
        args: String::new(),
        process: if process.is_empty() { None } else { Some(process.into()) },
        icon: None,
    }
}

pub fn default_widgets() -> Vec<WidgetCfg> {
    let w = |kind: &str, x: f32, y: f32| WidgetCfg { kind: kind.into(), x, y, size: WIDGET_SIZE };
    vec![
        w("clock", 24.0, 52.0),
        w("calendar", 200.0, 52.0),
        w("weather", 24.0, 228.0),
        w("battery", 200.0, 228.0),
        w("system", 24.0, 404.0),
        w("prayer", 200.0, 404.0),
    ]
}

fn default_config() -> Config {
    let exists = |p: &str| Path::new(&expand_env(p)).exists();
    let mut apps = vec![app("File Explorer", r"%WINDIR%\explorer.exe", "explorer.exe")];
    let candidates = [
        ("Microsoft Edge", r"%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe", "msedge.exe"),
        ("Google Chrome", r"%ProgramFiles%\Google\Chrome\Application\chrome.exe", "chrome.exe"),
        ("Firefox", r"%ProgramFiles%\Mozilla Firefox\firefox.exe", "firefox.exe"),
        ("Visual Studio Code", r"%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe", "code.exe"),
    ];
    for (n, p, pr) in candidates {
        if exists(p) {
            apps.push(app(n, p, pr));
        }
    }
    if exists(r"%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe") {
        apps.push(app(
            "Terminal",
            r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            "windowsterminal.exe",
        ));
    }
    apps.push(app("Notepad", r"%WINDIR%\System32\notepad.exe", "notepad.exe"));
    apps.push(app(
        "Calculator",
        r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        "calculatorapp.exe",
    ));
    apps.push(app(
        "Settings",
        r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
        "systemsettings.exe",
    ));
    Config {
        version: VERSION,
        widgets: default_widgets(),
        apps,
        ..Default::default()
    }
}

/// Parse a config file; the flag tells whether it came from an older version.
fn parse(text: &str) -> Result<(Config, bool), toml::de::Error> {
    let mut c = toml::from_str::<Config>(text)?;
    let upgraded = c.version < VERSION;
    if c.version < 2 {
        c.widgets = default_widgets();
    }
    if c.version < 3 {
        // The location used to live in [weather].
        #[derive(Deserialize)]
        struct Old {
            weather: Option<LocationCfg>,
        }
        if let Some(w) = toml::from_str::<Old>(text).ok().and_then(|o| o.weather) {
            c.location = w;
        }
    }
    if c.version < 4 {
        // A translucent notch used to be chosen by lowering its opacity.
        let old = toml::from_str::<toml::Value>(text)
            .ok()
            .and_then(|v| v.get("glass")?.get("notch")?.get("opacity").and_then(|o| o.as_float().or(o.as_integer().map(|i| i as f64))));
        match old {
            Some(o) if o < 99.5 => c.notch.material = "glass".into(),
            _ => c.glass.notch.opacity = GlassSet::default().notch.opacity,
        }
    }
    c.version = VERSION;
    Ok((c, upgraded))
}

pub fn load() -> Config {
    let _ = std::fs::create_dir_all(expand_env(&DockCfg::default().icons_dir));
    let p = path();
    if !p.exists() && crate::store::packaged() {
        // Take over the settings of a macwin.exe used before.
        let _ = std::fs::copy(plain_dir().join("config.toml"), &p);
    }
    if let Ok(text) = std::fs::read_to_string(&p) {
        match parse(&text) {
            Ok((c, upgraded)) => {
                if upgraded {
                    save(&c);
                }
                return c;
            }
            Err(e) => {
                eprintln!("config error in {}: {e}", p.display());
                // The next change made in Settings overwrites the file: keep the broken one.
                let _ = std::fs::copy(&p, p.with_extension("toml.bak"));
                return default_config();
            }
        }
    }
    let c = default_config();
    save(&c);
    c
}

pub fn save(c: &Config) {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(text) = toml::to_string_pretty(c) {
        let header = "# MacWin configuration. Most options are also in the menu bar: click the ⌘ menu > MacWin Settings…\n\
                      # After editing by hand: Settings > General > Reload MacWin.\n\
                      # app path may be an .exe, .lnk, URI (ms-settings:) or shell:AppsFolder\\<AUMID>.\n\n";
        let _ = std::fs::write(path(), format!("{header}{text}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut c = Config { version: VERSION, widgets: default_widgets(), ..Default::default() };
        c.glass.dock.blur = 12.0;
        c.notch.style = "island".into();
        let text = toml::to_string_pretty(&c).unwrap();
        let (back, upgraded) = parse(&text).unwrap();
        assert!(!upgraded);
        assert!(back == c);
    }

    #[test]
    fn v2_keeps_user_settings_and_gains_defaults() {
        let old = "version = 2\n[dock]\nicon_size = 64.0\n[menubar]\nshow_seconds = true\n[[widgets]]\nkind = \"clock\"\nx = 8.0\ny = 16.0\n[weather]\ncity = \"Bandung\"\nlatitude = -6.9175\nlongitude = 107.6191\nfahrenheit = true\n";
        let (c, upgraded) = parse(old).unwrap();
        assert!(upgraded);
        assert_eq!(c.version, VERSION);
        assert_eq!(c.dock.icon_size, 64.0);
        assert!(c.menubar.show_seconds);
        assert_eq!(c.widgets.len(), 1);
        assert_eq!(c.widgets[0].size, WIDGET_SIZE);
        assert_eq!(c.location.city, "Bandung");
        assert!(c.weather.fahrenheit);
        assert_eq!(c.appearance.theme, "system");
        assert!(c.glass == GlassSet::default());
    }

    #[test]
    fn v3_notch_opacity_becomes_a_material() {
        let (c, _) = parse("version = 3\n[glass.notch]\nopacity = 100.0\n").unwrap();
        assert_eq!((c.notch.material.as_str(), c.glass.notch.opacity), ("black", 45.0));
        let (c, _) = parse("version = 3\n[glass.notch]\nopacity = 60.0\n").unwrap();
        assert_eq!((c.notch.material.as_str(), c.glass.notch.opacity), ("glass", 60.0));
    }

    #[test]
    fn widgets_line_up_without_overlap() {
        let area = (1440.0, 800.0);
        let mut c = Config { widgets: default_widgets(), ..Default::default() };
        let before = c.widgets.clone();
        tidy_widgets(&mut c, area);
        assert!(c.widgets == before, "the default layout is on the grid already");
        // Dropped near the clock: takes the free cell beside the first two columns.
        let p = snap_widget(&c.widgets, 164.0, (210.0, 60.0), 164.0, area);
        assert_eq!(p, (376.0, 52.0));
        // Off the screen: back in.
        assert_eq!(snap_widget(&[], 164.0, (9000.0, -50.0), 164.0, area), (24.0 + 7.0 * 176.0, 52.0));
        for size in [110.0, 200.0, 164.0] {
            resize_widgets(&mut c, size, area);
            for (i, a) in c.widgets.iter().enumerate() {
                assert!(a.x + a.size <= area.0 && a.y + a.size <= area.1);
                for b in &c.widgets[i + 1..] {
                    assert!(a.x + a.size <= b.x || b.x + b.size <= a.x || a.y + a.size <= b.y || b.y + b.size <= a.y, "{} on {}", a.kind, b.kind);
                }
            }
        }
        // Enlarging to a size that doesn't fit at all must not crash either.
        resize_widgets(&mut c, 400.0, (500.0, 500.0));
    }

    #[test]
    fn partial_glass_table_is_accepted() {
        let (c, _) = parse("version = 3\n[glass.dock]\nblur = 10.0\n").unwrap();
        assert_eq!(c.glass.dock.blur, 10.0);
        assert!(c.glass.menubar == GlassSet::default().menubar);
    }
}
