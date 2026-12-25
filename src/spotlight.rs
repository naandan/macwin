//! Search panel (Ctrl+Space): apps, files, settings, commands, sums and the web.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::appicons;
use crate::apps;
use crate::gfx::*;
use crate::glass;
use crate::symbols::Sym;
use crate::textfield::TextField;
use crate::util;
use crate::win::Surface;
use crate::*;

const M: f32 = 34.0;
const WW: f32 = 640.0;
const FIELD: f32 = 58.0;
const ROW: f32 = 44.0;
const MAX: usize = 8;

/// name, extra search words, ms-settings page
const PAGES: [(&str, &str, &str); 24] = [
    ("Wi-Fi", "wifi internet wireless", "network-wifi"),
    ("Bluetooth & Devices", "bluetooth", "bluetooth"),
    ("Display", "screen resolution layar", "display"),
    ("Night Light", "blue light", "nightlight"),
    ("Sound", "audio speaker microphone suara", "sound"),
    ("Notifications", "", "notifications"),
    ("Power & Battery", "sleep baterai", "powersleep"),
    ("Storage", "disk space penyimpanan", "storagesense"),
    ("Apps & Features", "uninstall program", "appsfeatures"),
    ("Default Apps", "browser", "defaultapps"),
    ("Startup Apps", "", "startupapps"),
    ("Background", "wallpaper personalization", "personalization-background"),
    ("Colors", "theme dark light tema", "colors"),
    ("Mouse", "pointer", "mousetouchpad"),
    ("Touchpad", "gestures", "devices-touchpad"),
    ("Keyboard & Typing", "", "typing"),
    ("Printers & Scanners", "print", "printers"),
    ("Date & Time", "clock timezone jam", "dateandtime"),
    ("Language & Region", "bahasa", "regionlanguage"),
    ("Windows Update", "", "windowsupdate"),
    ("VPN", "", "network-vpn"),
    ("Accounts", "user password", "yourinfo"),
    ("Privacy & Security", "", "privacy"),
    ("System About", "specs version", "about"),
];

/// name, extra search words, menu command
const COMMANDS: [(&str, &str, usize, Sym); 7] = [
    ("Shut Down…", "shutdown turn off matikan", ID_SHUTDOWN, Sym::Power),
    ("Restart…", "reboot", ID_RESTART, Sym::Restart),
    ("Sleep", "suspend tidur", ID_SLEEP, Sym::Moon),
    ("Lock Screen", "kunci", ID_LOCK, Sym::Lock),
    ("Log Out…", "sign out keluar", ID_LOGOUT, Sym::LogOut),
    ("Empty Recycle Bin…", "trash sampah", ID_EMPTY_TRASH, Sym::Tray),
    ("MacWin Settings…", "preferences pengaturan", ID_SETTINGS, Sym::Gear),
];

#[derive(Clone, PartialEq)]
enum Act {
    App(String),
    Open(String),
    Copy(String),
    Command(usize),
}

#[derive(Clone)]
struct Row {
    group: &'static str,
    title: String,
    sub: String,
    icon: Option<Icon>,
    sym: Option<(Sym, Rgba)>,
    act: Act,
}

type Files = Arc<Mutex<Vec<(String, PathBuf)>>>;

/// Files the search knows, read in the background.
#[derive(Clone, Default)]
pub struct FileIndex {
    list: Files,
    last: Option<Instant>,
}

impl FileIndex {
    pub fn refresh(&mut self) {
        if self.last.is_some_and(|t| t.elapsed().as_secs() < 180) {
            return;
        }
        self.last = Some(Instant::now());
        let list = self.list.clone();
        std::thread::spawn(move || {
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            let mut roots: Vec<PathBuf> = Vec::new();
            for base in [home.clone(), std::env::var("OneDrive").unwrap_or_default()].iter().filter(|b| !b.is_empty()) {
                roots.extend(["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].iter().map(|d| Path::new(base).join(d)));
            }
            let mut out = Vec::new();
            for r in roots {
                walk(&r, 0, &mut out);
            }
            *list.lock().unwrap() = out;
        });
    }
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= 40_000 {
            return;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('~') || matches!(name.as_str(), "node_modules" | "target" | "desktop.ini" | "Thumbs.db" | "__pycache__") {
            continue;
        }
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        let p = e.path();
        out.push((name, p.clone()));
        if is_dir && depth < 5 {
            walk(&p, depth + 1, out);
        }
    }
}

pub struct Spotlight {
    pub surf: Surface,
    field: TextField,
    rows: Vec<Row>,
    sel: usize,
    files: Files,
    /// Icons by file extension (or path, where each file has its own).
    icons: HashMap<String, Icon>,
    hits: Vec<(Rect, usize)>,
    mouse: (i32, i32),
    key: String,
    gen: u64,
    /// Exchange rates have arrived, and the currency of this PC.
    rates: bool,
    home: String,
    t: f32,
    closing: bool,
    start: Instant,
}

impl Spotlight {
    pub fn new(env: &Env, files: &FileIndex) -> Spotlight {
        let h = FIELD + MAX as f32 * ROW + 5.0 * 24.0 + 20.0;
        let mut surf = Surface::window("MacWin Search", WW + 2.0 * M, h + 2.0 * M, env.scr.s, true);
        surf.resize(WW + 2.0 * M, h + 2.0 * M, env.scr.s);
        let m = env.scr.mon;
        surf.x = m.left + (m.right - m.left - surf.cv.pm.width() as i32) / 2;
        surf.y = m.top + ((m.bottom - m.top) as f32 * 0.17) as i32;
        Spotlight {
            surf,
            field: TextField::default(),
            rows: Vec::new(),
            sel: 0,
            files: files.list.clone(),
            icons: HashMap::new(),
            hits: Vec::new(),
            mouse: env.cursor,
            key: String::new(),
            gen: 0,
            rates: env.rates.ready(),
            home: util::home_currency(),
            t: 0.0,
            closing: false,
            start: Instant::now(),
        }
    }

    pub fn state(&self) -> String {
        let r: Vec<(&str, &str)> = self.rows.iter().map(|r| (r.group, r.title.as_str())).collect();
        format!("search {:?} -> {r:?}\n", self.field.text)
    }

    pub fn close(&mut self) {
        self.closing = true;
    }

    fn search(&mut self, env: &Env) {
        self.sel = 0;
        self.gen = env.apps.gen();
        self.rows.clear();
        let q = self.field.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        let clip = |t: &String| Row { group: "Clipboard", title: clip::line(t), sub: String::new(), icon: None, sym: Some((Sym::Copy, Rgba::rgb(110, 110, 118))), act: Act::Copy(t.clone()) };
        let has = |t: &str, q: &str| t.to_lowercase().contains(&q.to_lowercase());
        if let Some(rest) = clip::query(&q).filter(|_| env.cfg.search.clipboard) {
            self.rows.extend(env.clips.iter().filter(|t| has(t, rest)).take(MAX).map(clip));
            if !self.rows.is_empty() {
                return;
            }
        }
        if let Some(a) = env.rates.answer(&q, &self.home) {
            let sub = format!("{} · Rates By Exchange Rate API", a.note);
            self.rows.push(Row { group: "Currency", title: a.text, sub, icon: None, sym: Some((Sym::Coin, Rgba::rgb(52, 170, 90))), act: Act::Copy(a.copy) });
        }
        if let Some(v) = calc(&q) {
            let v = number(v);
            self.rows.push(Row { group: "Calculator", title: v.clone(), sub: "Enter copies the result".into(), icon: appicons::for_process("calculatorapp.exe"), sym: None, act: Act::Copy(v) });
        }
        let hidden = &env.cfg.launchpad.hidden;
        let mut found: Vec<_> = env
            .apps
            .get()
            .into_iter()
            .filter(|a| !hidden.contains(&a.id))
            .filter_map(|a| Some((apps::score(&a.name, &q)? + a.system as u32 * 3, u32::MAX - env.used.get(&a.id).copied().unwrap_or(0), a)))
            .collect();
        found.sort_by(|a, b| (a.0, a.1, a.2.name.len()).cmp(&(b.0, b.1, b.2.name.len())));
        self.rows.extend(found.into_iter().take(5).map(|(_, _, a)| Row { group: "Applications", title: a.name, sub: String::new(), icon: a.icon, sym: None, act: Act::App(a.id) }));

        let word = |name: &str, more: &str| {
            let l = q.to_lowercase();
            apps::score(name, &q).is_some_and(|s| s < 4) || (l.len() > 2 && more.split(' ').any(|w| w.starts_with(&l)))
        };
        for (n, more, id, sym) in COMMANDS {
            if word(n, more) {
                self.rows.push(Row { group: "Actions", title: n.into(), sub: String::new(), icon: None, sym: Some((sym, Rgba::rgb(110, 110, 118))), act: Act::Command(id) });
            }
        }
        for (n, more, page) in PAGES {
            if word(n, more) && self.rows.iter().filter(|r| r.group == "System Settings").count() < 3 {
                self.rows.push(Row { group: "System Settings", title: n.into(), sub: String::new(), icon: appicons::for_process("systemsettings.exe"), sym: None, act: Act::Open(format!("ms-settings:{page}")) });
            }
        }
        if env.cfg.search.files && q.chars().count() > 1 {
            let list = self.files.lock().unwrap();
            let mut f: Vec<(u32, usize, &(String, PathBuf))> =
                list.iter().filter_map(|f| Some((apps::score(&f.0, &q)?, f.1.components().count(), f))).collect();
            f.sort_by(|a, b| (a.0, a.1, &a.2 .0).cmp(&(b.0, b.1, &b.2 .0)));
            let room = (MAX - 1).saturating_sub(self.rows.len()).clamp(1, 4);
            let f: Vec<(String, PathBuf)> = f.into_iter().take(room).map(|x| x.2.clone()).collect();
            drop(list);
            for (name, path) in f {
                let icon = self.file_icon(&path);
                let sub = path.parent().and_then(|p| p.file_name()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                self.rows.push(Row { group: "Files", title: name, sub, icon, sym: None, act: Act::Open(path.to_string_lossy().to_string()) });
            }
        }
        if q.chars().count() > 2 {
            self.rows.extend(env.clips.iter().filter(|t| has(t, &q)).take(2).map(clip));
        }
        self.rows.truncate(MAX - env.cfg.search.web as usize);
        if env.cfg.search.web {
            let url = if looks_like_url(&q) { if q.contains("://") { q.clone() } else { format!("https://{q}") } } else { format!("https://www.google.com/search?q={}", encode(&q)) };
            let title = if looks_like_url(&q) { format!("Open {q}") } else { format!("Search the web for “{q}”") };
            self.rows.push(Row { group: "Web", title, sub: String::new(), icon: None, sym: Some((Sym::Globe, Rgba::rgb(10, 122, 255))), act: Act::Open(url) });
        }
    }

    fn file_icon(&mut self, p: &Path) -> Option<Icon> {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let own = matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url");
        let k = if own { p.to_string_lossy().to_string() } else if p.is_dir() { "<dir>".into() } else { ext };
        if !self.icons.contains_key(&k) {
            let i = util::load_icon(&p.to_string_lossy(), 96, false).map(Icon::new)?;
            self.icons.insert(k.clone(), i);
        }
        self.icons.get(&k).cloned()
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) -> bool {
        if self.start.elapsed().as_millis() > 500 && util::foreground() != self.surf.hwnd {
            self.closing = true;
        }
        let moving = approach(&mut self.t, if self.closing { 0.0 } else { 1.0 }, dt, 28.0);
        if self.closing && self.t < 0.03 {
            return false;
        }
        let ready = env.rates.ready();
        if (self.gen != env.apps.gen() || ready != self.rates) && !self.field.text.is_empty() {
            self.rates = ready;
            let s = self.sel;
            self.search(env);
            self.sel = s.min(self.rows.len().saturating_sub(1));
            self.key.clear();
        }
        if env.cursor != self.mouse {
            self.mouse = env.cursor;
            let (lx, ly) = self.surf.local(env.cursor);
            if let Some((_, i)) = self.hits.iter().find(|(r, _)| r.contains(lx, ly)) {
                self.sel = *i;
            }
        }
        let blink = self.start.elapsed().as_millis() / 530 % 2 == 0;
        let key = format!("{}{}{}{}{}{}", self.field.text, self.sel, blink, env.dark, env.bd_gen, self.rows.len());
        if key != self.key {
            self.key = key;
            self.paint(env, blink);
        } else if !moving {
            return true;
        }
        self.surf.present(self.t, 0);
        true
    }

    pub fn snapshot(&mut self, env: &Env, q: &str) -> &tiny_skia::Pixmap {
        self.field.set(q);
        self.search(env);
        self.paint(env, true);
        &self.surf.cv.pm
    }

    fn run(&mut self, env: &mut Env, i: usize) {
        let Some(r) = self.rows.get(i) else { return };
        self.closing = true;
        env.actions.push(match r.act.clone() {
            Act::App(id) => Action::LaunchApp(id),
            Act::Open(p) => Action::Open(p),
            Act::Copy(t) => Action::Copy(t),
            Act::Command(id) => Action::Command(id),
        });
    }

    pub fn char(&mut self, env: &Env, c: char) {
        if self.field.char(c) {
            self.search(env);
        }
        self.key.clear();
        self.start = Instant::now();
    }

    pub fn key(&mut self, env: &mut Env, k: VIRTUAL_KEY) {
        match k {
            VK_ESCAPE if self.field.text.is_empty() => self.closing = true,
            VK_ESCAPE => {
                self.field.set("");
                self.search(env);
            }
            VK_RETURN => self.run(env, self.sel),
            VK_DOWN | VK_TAB => self.sel = (self.sel + 1).min(self.rows.len().saturating_sub(1)),
            VK_UP => self.sel = self.sel.saturating_sub(1),
            k => {
                if self.field.key(k) {
                    self.search(env);
                }
            }
        }
        self.key.clear();
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32, lx: f32, ly: f32) {
        if msg == WM_LBUTTONUP {
            if let Some(i) = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|h| h.1) {
                self.run(env, i);
            }
        }
    }

    fn paint(&mut self, env: &Env, blink: bool) {
        let th = theme(env.dark);
        let origin = (self.surf.x, self.surf.y);
        let groups = self.rows.windows(2).filter(|w| w[0].group != w[1].group).count() + !self.rows.is_empty() as usize;
        let h = FIELD + if self.rows.is_empty() { 0.0 } else { self.rows.len() as f32 * ROW + groups as f32 * 24.0 + 10.0 };
        let mut hits = Vec::new();
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, WW, h, 18.0, 30.0, 0.45, 10.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, WW, h, 18.0, env.dark);
        cv.sym(M + 30.0, M + FIELD / 2.0, Sym::Search, 23.0, th.sub);
        self.field.paint(cv, M + 54.0, M + FIELD / 2.0 + 8.0, WW - 80.0, 23.0, "Search", th.text, th.sub, blink);
        let mut y = M + FIELD;
        let mut group = "";
        for (i, r) in self.rows.iter().enumerate() {
            if group.is_empty() {
                cv.rrect(M + 14.0, y, WW - 28.0, 1.0, 0.0, th.sep);
            }
            if r.group != group {
                group = r.group;
                cv.text(M + 20.0, y + 17.5, group, 11.0, W::Semibold, th.sub, Align::Left);
                y += 24.0;
            }
            let rr = Rect::new(M + 9.0, y, WW - 18.0, ROW - 2.0);
            let on = i == self.sel;
            if on {
                cv.rrect(rr.x, rr.y, rr.w, rr.h, 9.0, accent());
            }
            let (c, s) = if on { (WHITE, WHITE.alpha(0.8)) } else { (th.text, th.sub) };
            let iy = y + (ROW - 2.0 - 30.0) / 2.0;
            match (&r.icon, r.sym) {
                (Some(ic), _) => cv.icon(ic, rr.x + 10.0, iy, 30.0, 1.0),
                (None, Some((sym, col))) => {
                    cv.squircle_vgrad(rr.x + 10.0, iy, 30.0, 30.0, col.mix(WHITE, 0.2), col);
                    cv.sym(rr.x + 25.0, iy + 15.0, sym, 18.0, WHITE);
                }
                _ => cv.rrect(rr.x + 10.0, iy, 30.0, 30.0, 7.0, th.fill),
            }
            let sw = if r.sub.is_empty() { 0.0 } else { cv.measure(&r.sub, 12.0, W::Regular).min(200.0) + 14.0 };
            let big = r.group == "Calculator";
            cv.text_fit(rr.x + 52.0, y + 26.0, &r.title, if big { 18.0 } else { 14.0 }, if big { W::Semibold } else { W::Regular }, c, rr.w - 70.0 - sw);
            if sw > 0.0 {
                let t = cv.elide(&r.sub, 12.0, W::Regular, 200.0);
                cv.text(rr.x + rr.w - 14.0, y + 25.5, &t, 12.0, W::Regular, s, Align::Right);
            }
            hits.push((rr, i));
            y += ROW;
        }
        self.hits = hits;
    }
}

fn looks_like_url(q: &str) -> bool {
    if q.contains(' ') {
        return false;
    }
    if q.starts_with("http://") || q.starts_with("https://") {
        return true;
    }
    let host = q.split('/').next().unwrap_or("");
    host.rsplit_once('.').is_some_and(|(a, tld)| {
        !a.is_empty() && ["com", "org", "net", "id", "io", "dev", "co", "me", "app", "ai", "edu", "gov", "tv", "info"].contains(&tld)
    })
}

fn encode(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn number(v: f64) -> String {
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Evaluate "2*(3+4)^2", "15% * 80", "7 x 8" ... Plain numbers are not a sum.
fn calc(q: &str) -> Option<f64> {
    let t: Vec<char> = q.replace(['×', 'x', 'X'], "*").replace('÷', "/").chars().filter(|c| !c.is_whitespace() && *c != '=').collect();
    if !t.iter().any(|c| c.is_ascii_digit()) || !t.iter().skip(1).any(|c| "+-*/^%".contains(*c)) {
        return None;
    }
    let mut p = Calc { t, i: 0 };
    let v = p.sum(0)?;
    (p.i == p.t.len() && v.is_finite()).then_some(v)
}

struct Calc {
    t: Vec<char>,
    i: usize,
}

impl Calc {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn eat(&mut self, set: &str) -> Option<char> {
        let c = self.peek().filter(|c| set.contains(*c))?;
        self.i += 1;
        Some(c)
    }
    fn sum(&mut self, depth: u32) -> Option<f64> {
        let mut v = self.product(depth)?;
        while let Some(o) = self.eat("+-") {
            let r = self.product(depth)?;
            v = if o == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self, depth: u32) -> Option<f64> {
        let mut v = self.unary(depth)?;
        while let Some(o) = self.eat("*/") {
            let r = self.unary(depth)?;
            v = if o == '*' { v * r } else { v / r };
        }
        Some(v)
    }
    fn unary(&mut self, depth: u32) -> Option<f64> {
        if depth > 50 {
            return None;
        }
        if self.eat("-").is_some() {
            return Some(-self.unary(depth + 1)?);
        }
        let b = self.atom(depth)?;
        if self.eat("^").is_some() {
            return Some(b.powf(self.unary(depth + 1)?));
        }
        Some(b)
    }
    fn atom(&mut self, depth: u32) -> Option<f64> {
        let mut v = if self.eat("(").is_some() {
            let v = self.sum(depth + 1)?;
            self.eat(")")?;
            v
        } else {
            let s = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
                self.i += 1;
            }
            self.t[s..self.i].iter().map(|c| if *c == ',' { '.' } else { *c }).collect::<String>().parse().ok()?
        };
        while self.eat("%").is_some() {
            v /= 100.0;
        }
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        for (q, v) in [("2+3*4", 14.0), ("(2+3)*4", 20.0), ("2^3^2", 512.0), ("-2^2", -4.0), ("15% * 80", 12.0), ("7 x 8", 56.0), ("1,5+1", 2.5), ("10/4=", 2.5)] {
            assert_eq!(calc(q), Some(v), "{q}");
        }
        for q in ["42", "chrome", "1/0", "2+", "(1+2", "c++", "7-zip", ""] {
            assert_eq!(calc(q), None, "{q}");
        }
        assert_eq!(number(0.1 + 0.2), "0.3");
    }

    #[test]
    fn urls() {
        assert!(looks_like_url("github.com/foo") && looks_like_url("https://x.y"));
        assert!(!looks_like_url("report.docx") && !looks_like_url("hello world.com"));
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
