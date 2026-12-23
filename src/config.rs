use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Config {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub dock: DockCfg,
    #[serde(default)]
    pub menubar: MenubarCfg,
    #[serde(default)]
    pub weather: WeatherCfg,
    #[serde(default)]
    pub widgets: Vec<WidgetCfg>,
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct DockCfg {
    /// Icon size in logical pixels.
    pub icon_size: f32,
    /// Maximum hover magnification (1.0 = off).
    pub magnification: f32,
    /// "mac" = Windows icons placed on macOS-style squircle tiles, "native" = as-is.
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
}

impl Default for DockCfg {
    fn default() -> Self {
        DockCfg {
            icon_size: 50.0,
            magnification: 1.7,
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
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct MenubarCfg {
    pub enabled: bool,
    pub show_battery_percent: bool,
    pub show_date: bool,
    pub show_seconds: bool,
    pub use_24h: bool,
}

impl Default for MenubarCfg {
    fn default() -> Self {
        MenubarCfg { enabled: true, show_battery_percent: true, show_date: true, show_seconds: false, use_24h: true }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct WeatherCfg {
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub fahrenheit: bool,
}

impl Default for WeatherCfg {
    fn default() -> Self {
        WeatherCfg { city: "Jakarta".into(), latitude: -6.2088, longitude: 106.8456, fahrenheit: false }
    }
}

pub const WIDGET_KINDS: [(&str, &str); 5] = [
    ("clock", "Clock"),
    ("calendar", "Calendar"),
    ("weather", "Weather"),
    ("battery", "Batteries"),
    ("system", "System Monitor"),
];

#[derive(Serialize, Deserialize, Clone)]
pub struct WidgetCfg {
    /// clock | calendar | weather | battery | system
    pub kind: String,
    /// Position in logical pixels from the top-left of the primary monitor.
    pub x: f32,
    pub y: f32,
}

#[derive(Serialize, Deserialize, Clone)]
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
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    Path::new(&base).join("MacWin")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn expand_env(s: &str) -> String {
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
    let w = |kind: &str, x: f32, y: f32| WidgetCfg { kind: kind.into(), x, y };
    vec![
        w("clock", 24.0, 52.0),
        w("calendar", 200.0, 52.0),
        w("weather", 24.0, 228.0),
        w("battery", 200.0, 228.0),
        w("system", 24.0, 404.0),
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
        dock: DockCfg::default(),
        menubar: MenubarCfg::default(),
        weather: WeatherCfg::default(),
        widgets: default_widgets(),
        apps,
    }
}

pub fn load() -> Config {
    let _ = std::fs::create_dir_all(expand_env(&DockCfg::default().icons_dir));
    let p = path();
    if let Ok(text) = std::fs::read_to_string(&p) {
        match toml::from_str::<Config>(&text) {
            Ok(mut c) => {
                if c.version < VERSION {
                    // Upgrade older configs: keep the user's apps, adopt the new defaults.
                    c.version = VERSION;
                    c.widgets = default_widgets();
                    save(&c);
                }
                return c;
            }
            Err(e) => {
                eprintln!("config error in {}: {e}", p.display());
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
        let header = "# MacWin configuration. Most options are also in the menu bar: click the ⌘ menu > MacWin Settings.\n\
                      # After editing by hand: menu > Reload MacWin.\n\
                      # app path may be an .exe, .lnk, URI (ms-settings:) or shell:AppsFolder\\<AUMID>.\n\n";
        let _ = std::fs::write(path(), format!("{header}{text}"));
    }
}
