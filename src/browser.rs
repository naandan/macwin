//! Chromium browsers: which profile or installed web app a window belongs to, the profiles
//! that exist, and how to split the windows of one browser over several Dock icons.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::time::SystemTime;

use tiny_skia::Pixmap;

use crate::config::expand_env;
use crate::gfx::*;
use crate::util;

/// (process, "User Data" folder)
const BROWSERS: [(&str, &str); 7] = [
    ("chrome.exe", r"%LOCALAPPDATA%\Google\Chrome\User Data"),
    ("msedge.exe", r"%LOCALAPPDATA%\Microsoft\Edge\User Data"),
    ("brave.exe", r"%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data"),
    ("vivaldi.exe", r"%LOCALAPPDATA%\Vivaldi\User Data"),
    ("chromium.exe", r"%LOCALAPPDATA%\Chromium\User Data"),
    ("opera.exe", r"%APPDATA%\Opera Software\Opera Stable"),
    ("thorium.exe", r"%LOCALAPPDATA%\Thorium\User Data"),
];

pub fn is_browser(exe: &str) -> bool {
    BROWSERS.iter().any(|b| b.0 == exe)
}

/// What a browser window (or a pinned entry's arguments) stands for.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Inst {
    /// No specific profile.
    Any,
    /// Profile directory, e.g. "Profile 1".
    Profile(String),
    /// Installed web app id.
    WebApp(String),
}

fn option(cmd: &str, name: &str) -> Option<String> {
    let rest = &cmd[cmd.find(name)? + name.len()..];
    let v = match rest.strip_prefix('"') {
        Some(q) => q.split('"').next()?,
        // --opt=Profile 1 quoted as a whole: "--opt=Profile 1"
        None if cmd[..cmd.len() - rest.len() - name.len()].ends_with('"') => rest.split('"').next()?,
        None => rest.split(' ').next()?,
    };
    (!v.is_empty()).then(|| v.to_string())
}

/// From a command line such as `--profile-directory="Profile 1"`.
pub fn inst_of_args(args: &str) -> Inst {
    if let Some(a) = option(args, "--app-id=") {
        return Inst::WebApp(a);
    }
    option(args, "--profile-directory=").map_or(Inst::Any, Inst::Profile)
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// From the window's AppUserModelID ("Chrome.UserData.Profile1") and relaunch command.
/// `dirs`: the known profile folders.
pub fn inst_of_window(aumid: &str, relaunch: &str, dirs: &[String]) -> Inst {
    if let Some(a) = option(relaunch, "--app-id=") {
        return Inst::WebApp(a);
    }
    if let Some(i) = aumid.find("_crx_") {
        return Inst::WebApp(aumid[i + 5..].split('.').next().unwrap_or("").trim_start_matches('_').to_string());
    }
    if let Some(p) = option(relaunch, "--profile-directory=") {
        return Inst::Profile(p);
    }
    // Chromium drops spaces and punctuation; the default profile has no suffix at all.
    match aumid.split_once("UserData.").map(|x| squash(x.1)) {
        Some(p) => Inst::Profile(dirs.iter().find(|d| squash(d) == p).cloned().unwrap_or(p)),
        None => Inst::Profile("Default".into()),
    }
}

/// Dock icon key for every window. `pins`: (process, instance) of the pinned apps.
///
/// A pin without a profile stands for the browser: it takes the default profile, or the first
/// one running if the default isn't. Other profiles and web apps get keys of their own.
pub fn assign(wins: &[(String, Inst)], pins: &[(String, Inst)], separate: bool) -> Vec<String> {
    let claimed = |w: &(String, Inst)| pins.contains(w);
    let mut primary: HashMap<&str, &Inst> = HashMap::new();
    for (exe, _) in pins.iter().filter(|p| p.1 == Inst::Any) {
        let free: BTreeSet<&Inst> =
            wins.iter().filter(|w| &w.0 == exe && matches!(w.1, Inst::Profile(_)) && !claimed(w)).map(|w| &w.1).collect();
        let default = free.iter().find(|i| ***i == Inst::Profile("Default".into()));
        if let Some(i) = default.or(free.first()) {
            primary.insert(exe, i);
        }
    }
    wins.iter()
        .map(|w| {
            if claimed(w) {
                return key(&w.0, &w.1);
            }
            if !separate || w.1 == Inst::Any || primary.get(w.0.as_str()) == Some(&&w.1) {
                return w.0.clone();
            }
            key(&w.0, &w.1)
        })
        .collect()
}

pub fn key(exe: &str, i: &Inst) -> String {
    match i {
        Inst::Any => exe.to_string(),
        Inst::Profile(p) => format!("{exe}|profile|{p}"),
        Inst::WebApp(a) => format!("{exe}|app|{a}"),
    }
}

#[derive(Clone)]
pub struct Profile {
    pub dir: String,
    pub name: String,
    /// Round profile picture (or coloured initial) worn on the Dock icon.
    pub badge: Icon,
}

thread_local! {
    static CACHE: RefCell<HashMap<String, (Option<SystemTime>, Vec<Profile>)>> = Default::default();
}

/// Profiles of a browser, from its "Local State" file.
pub fn profiles(exe: &str) -> Vec<Profile> {
    let Some((_, dir)) = BROWSERS.iter().find(|b| b.0 == exe) else { return vec![] };
    let dir = expand_env(dir);
    let file = format!("{dir}\\Local State");
    let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    if let Some(v) = CACHE.with(|c| c.borrow().get(exe).filter(|(t, _)| *t == stamp).map(|(_, v)| v.clone())) {
        return v;
    }
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let v: Vec<Profile> = parse_profiles(&text)
        .into_iter()
        .map(|(d, name)| {
            let pic = ["Google Profile Picture.png", "Edge Profile Picture.png"]
                .iter()
                .find_map(|f| std::fs::read(format!("{dir}\\{d}\\{f}")).ok())
                .and_then(|b| Pixmap::decode_png(&b).ok());
            Profile { badge: badge(&name, pic.as_ref()), dir: d, name }
        })
        .collect();
    CACHE.with(|c| c.borrow_mut().insert(exe.into(), (stamp, v.clone())));
    v
}

/// (folder, display name), the default profile first.
fn parse_profiles(local_state: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(local_state) else { return vec![] };
    let Some(m) = v["profile"]["info_cache"].as_object() else { return vec![] };
    let mut out: Vec<(String, String)> = m
        .iter()
        .map(|(d, p)| {
            let get = |k: &str| p[k].as_str().filter(|s| !s.is_empty()).map(String::from);
            // An untouched profile is called "Person 1": the account's name says more.
            let own = p["is_using_default_name"].as_bool() != Some(true);
            let name = get("name").filter(|_| own).or_else(|| get("gaia_given_name")).or_else(|| get("name"));
            (d.clone(), name.unwrap_or_else(|| d.clone()))
        })
        .collect();
    out.sort_by_key(|(d, _)| (d != "Default", d.trim_start_matches("Profile ").parse::<u32>().unwrap_or(0)));
    out
}

pub fn badge(name: &str, pic: Option<&Pixmap>) -> Icon {
    const N: f32 = 96.0;
    let mut cv = Canvas::new(N, N, 1.0);
    cv.circle(N / 2.0, N / 2.0, N / 2.0, WHITE);
    let r = N / 2.0 - 6.0;
    match pic {
        Some(p) => cv.image(p, 6.0, 6.0, 2.0 * r, 2.0 * r, r, 1.0),
        None => {
            let h = name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            cv.circle(N / 2.0, N / 2.0, r, ACCENTS[(h % 7) as usize].1);
            let l: String = name.chars().take(1).collect::<String>().to_uppercase();
            cv.text(N / 2.0, N / 2.0 + 17.0, &l, 48.0, W::Bold, WHITE, Align::Center);
        }
    }
    Icon::new(cv.pm)
}

/// Shell properties a browser puts on its windows: (AppUserModelID, relaunch command, name, icon).
pub fn window_info(exe: &str, hwnd: windows::Win32::Foundation::HWND) -> (Inst, Option<util::Relaunch>) {
    let p = util::window_props(hwnd);
    let dirs: Vec<String> = profiles(exe).into_iter().map(|p| p.dir).collect();
    let inst = inst_of_window(&p.aumid, &p.command, &dirs);
    (inst, (!p.command.is_empty()).then_some(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Inst {
        Inst::Profile(s.into())
    }

    #[test]
    fn reads_arguments() {
        assert_eq!(inst_of_args(r#"--profile-directory="Profile 1""#), p("Profile 1"));
        assert_eq!(inst_of_args(r#""--profile-directory=Profile 2" --x"#), p("Profile 2"));
        assert_eq!(inst_of_args("--profile-directory=Default --app-id=abc"), Inst::WebApp("abc".into()));
        assert_eq!(inst_of_args(""), Inst::Any);
    }

    #[test]
    fn reads_windows() {
        let dirs = ["Default".to_string(), "Profile 1".to_string()];
        assert_eq!(inst_of_window("Chrome", "", &dirs), p("Default"));
        assert_eq!(inst_of_window("Chrome.UserData.Profile1", "", &dirs), p("Profile 1"));
        assert_eq!(inst_of_window("Chrome._crx_abcd.UserData.Profile1", "", &dirs), Inst::WebApp("abcd".into()));
    }

    #[test]
    fn splits_profiles() {
        let c = |i: Inst| ("chrome.exe".to_string(), i);
        let wins = [c(p("Default")), c(p("Profile 1")), c(p("Profile 1")), c(Inst::WebApp("w".into())), ("code.exe".into(), Inst::Any)];
        let pins = [c(Inst::Any)];
        assert_eq!(
            assign(&wins, &pins, true),
            ["chrome.exe", "chrome.exe|profile|Profile 1", "chrome.exe|profile|Profile 1", "chrome.exe|app|w", "code.exe"]
        );
        assert!(assign(&wins[..4], &pins, false).iter().all(|k| k == "chrome.exe"));
        // Only one profile open: the plain pin is it, whatever its name.
        assert_eq!(assign(&wins[1..2], &pins, true), ["chrome.exe"]);
        // A pinned profile keeps its own icon.
        let pins = [c(Inst::Any), c(p("Profile 1"))];
        assert_eq!(assign(&wins[..2], &pins, true), ["chrome.exe", "chrome.exe|profile|Profile 1"]);
        assert_eq!(assign(&wins[1..2], &pins, true), ["chrome.exe|profile|Profile 1"]);
    }

    #[test]
    fn profile_names() {
        let s = r#"{"profile":{"info_cache":{"Profile 2":{"name":"Work"},"Default":{"name":"Person 1","is_using_default_name":true,"gaia_given_name":"Ana"}}}}"#;
        assert_eq!(parse_profiles(s), [("Default".to_string(), "Ana".to_string()), ("Profile 2".into(), "Work".into())]);
    }
}
