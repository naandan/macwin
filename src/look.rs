//! Quick Look: Space on a file in Explorer shows what's in it, without opening an app.
//! Explorer keeps the keyboard, so the arrow keys go on to the next file and the picture follows.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dialog::traffic_light;
use crate::gfx::*;
use crate::glass;
use crate::keys;
use crate::sys;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env};

const M: f32 = 30.0;
const HEAD: f32 = 42.0;
const LINE: f32 = 17.0;
const PIXELS: u32 = 2000;

enum Content {
    Picture(Pixmap),
    Text(Vec<String>),
    /// Nothing to show: its icon.
    Icon(Option<Icon>),
}

struct Item {
    path: PathBuf,
    content: Content,
    info: String,
}

enum Reply {
    Same,
    Nothing,
    New(Box<Item>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Close,
    Open,
}

pub struct Look {
    pub surf: Surface,
    ask: Sender<(isize, bool)>,
    answers: Receiver<Reply>,
    waiting: bool,
    asked: Instant,
    item: Option<Item>,
    /// Explorer window it belongs to.
    owner: HWND,
    open: bool,
    t: f32,
    scroll: usize,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    size: (f32, f32),
    key: String,
}

impl Look {
    pub fn new(env: &Env) -> Look {
        let (ask, rx) = channel::<(isize, bool)>();
        let (tx, answers) = channel();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let mut last = PathBuf::new();
            while let Ok((h, fresh)) = rx.recv() {
                let r = match selected(HWND(h as *mut _)) {
                    Some(p) if p == last && !fresh => Reply::Same,
                    Some(p) => {
                        last = p.clone();
                        Reply::New(Box::new(load(p)))
                    }
                    None => Reply::Nothing,
                };
                if tx.send(r).is_err() {
                    break;
                }
            }
        });
        Look {
            surf: Surface::new("MacWin Quick Look", 1.0, 1.0, env.scr.s, false),
            ask,
            answers,
            waiting: false,
            asked: Instant::now(),
            item: None,
            owner: HWND::default(),
            open: false,
            t: 0.0,
            scroll: 0,
            hits: Vec::new(),
            hover: None,
            size: (0.0, 0.0),
            key: String::new(),
        }
    }

    pub fn toggle(&mut self, explorer: HWND) {
        if self.open {
            return self.close();
        }
        self.owner = explorer;
        self.open = true;
        self.item = None;
        while self.answers.try_recv().is_ok() {}
        self.request(true);
    }

    pub fn close(&mut self) {
        self.open = false;
        keys::LOOKING.store(false, Ordering::Relaxed);
    }

    fn request(&mut self, fresh: bool) {
        self.waiting = true;
        self.asked = Instant::now();
        let _ = self.ask.send((self.owner.0 as isize, fresh));
    }

    pub fn state(&self) -> String {
        let kind = match self.item.as_ref().map(|i| &i.content) {
            Some(Content::Picture(p)) => format!("picture {}x{}", p.width(), p.height()),
            Some(Content::Text(l)) => format!("text {} lines", l.len()),
            Some(Content::Icon(i)) => format!("icon {}", i.is_some()),
            None => "none".into(),
        };
        let name = self.item.as_ref().map(|i| i.path.to_string_lossy().to_string()).unwrap_or_default();
        format!("look open={} {kind} {name:?} {:?}\n", self.open, self.item.as_ref().map(|i| &i.info))
    }

    pub fn tick(&mut self, env: &Env, dt: f32) {
        while let Ok(r) = self.answers.try_recv() {
            self.waiting = false;
            match r {
                Reply::New(i) if self.open => {
                    self.scroll = 0;
                    self.item = Some(*i);
                    keys::LOOKING.store(true, Ordering::Relaxed);
                    self.layout(env);
                }
                Reply::Nothing if self.item.is_none() => self.open = false,
                _ => {}
            }
        }
        if self.open {
            if util::foreground() != self.owner && self.asked.elapsed().as_millis() > 100 {
                self.close();
            } else if !self.waiting && self.asked.elapsed().as_millis() > 160 {
                self.request(false);
            }
        }
        if self.item.is_none() {
            return;
        }
        let moving = approach(&mut self.t, if self.open { 1.0 } else { 0.0 }, dt, 24.0);
        if !self.open && self.t < 0.03 {
            self.t = 0.0;
            self.item = None;
            self.surf.set_visible(false);
            return;
        }
        let (lx, ly) = self.surf.local(env.cursor);
        self.hover = self.hits.iter().find(|h| h.0.contains(lx, ly)).map(|h| h.1);
        let key = format!("{:?}{}{}{}", self.hover, self.scroll, env.bd_gen, env.dark);
        if key != self.key {
            self.key = key;
            self.paint(env);
        } else if !moving {
            return;
        }
        self.surf.present(self.t, 0);
    }

    pub fn wheel(&mut self, d: i32) {
        if let Some(Content::Text(l)) = self.item.as_ref().map(|i| &i.content) {
            let page = ((self.size.1 - HEAD) / LINE) as usize;
            let last = l.len().saturating_sub(page.saturating_sub(2));
            self.scroll = (self.scroll as i32 - d.signum() * 3).clamp(0, last as i32) as usize;
        }
    }

    pub fn mouse(&mut self, env: &mut Env, msg: u32) {
        if msg == WM_LBUTTONUP {
            if self.hover == Some(Hit::Open) {
                if let Some(i) = &self.item {
                    env.actions.push(Action::Open(i.path.to_string_lossy().to_string()));
                }
            }
            if self.hover.is_some() {
                self.close();
            }
        }
    }

    fn layout(&mut self, env: &Env) {
        let Some(item) = &self.item else { return };
        let (s, m) = (env.scr.s, env.scr.mon);
        let (sw, sh) = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let (w, h) = match &item.content {
            Content::Picture(p) => {
                let (pw, ph) = (p.width() as f32 / s, p.height() as f32 / s);
                let k = (sw * 0.72 / pw).min((sh * 0.74 - HEAD) / ph).min(1.6);
                ((pw * k).max(360.0), (ph * k).max(120.0))
            }
            Content::Text(_) => ((sw * 0.6).min(760.0), (sh * 0.7).min(720.0)),
            Content::Icon(_) => (480.0, 190.0),
        };
        self.size = (w.round(), h.round() + HEAD);
        self.surf.resize(self.size.0 + 2.0 * M, self.size.1 + 2.0 * M, s);
        self.surf.x = m.left + (m.right - m.left - self.surf.cv.pm.width() as i32) / 2;
        self.surf.y = m.top + (m.bottom - m.top - self.surf.cv.pm.height() as i32) / 2;
        self.key.clear();
    }

    pub fn snapshot(&mut self, env: &Env, path: &str, text: &str) -> &Pixmap {
        self.item = Some(Item { path: path.into(), info: format!("{} bytes", text.len()), content: Content::Text(lines(text)) });
        self.layout(env);
        self.paint(env);
        &self.surf.cv.pm
    }

    fn paint(&mut self, env: &Env) {
        let Some(item) = &self.item else { return };
        let th = theme(env.dark);
        let (w, h) = self.size;
        let origin = (self.surf.x, self.surf.y);
        let hover = self.hover;
        let cv = &mut self.surf.cv;
        cv.clear();
        cv.shadow(M, M, w, h, 14.0, 26.0, 0.42, 8.0);
        glass::rrect(cv, &env.glass.menus, origin, M, M, w, h, 14.0, env.dark);
        let mut hits = Vec::new();
        let cy = M + HEAD / 2.0;
        traffic_light(cv, M + 21.0, cy, Rgba::rgb(255, 95, 87), hover == Some(Hit::Close));
        hits.push((Rect::new(M + 8.0, cy - 13.0, 26.0, 26.0), Hit::Close));
        let bw = cv.measure("Open", 12.5, W::Semibold) + 26.0;
        let b = Rect::new(M + w - bw - 10.0, cy - 13.0, bw, 26.0);
        glass::chip(cv, b.x, b.y, b.w, b.h, 7.0, env.dark, hover == Some(Hit::Open));
        cv.text(b.x + b.w / 2.0, cy + 4.5, "Open", 12.5, W::Semibold, th.text, Align::Center);
        hits.push((b, Hit::Open));
        let name = item.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let room = w - 2.0 * (bw + 24.0);
        let name = cv.elide(&name, 13.5, W::Semibold, room);
        cv.text(M + w / 2.0, cy + 1.0, &name, 13.5, W::Semibold, th.text, Align::Center);
        let info = cv.elide(&item.info, 10.5, W::Regular, room);
        cv.text(M + w / 2.0, cy + 14.0, &info, 10.5, W::Regular, th.sub, Align::Center);

        let (y, ch) = (M + HEAD, h - HEAD);
        let under = corners_path(M, y, w, ch, [0.0, 0.0, 14.0, 14.0]);
        match &item.content {
            Content::Picture(p) => {
                let k = (w / p.width() as f32).min(ch / p.height() as f32);
                let (iw, ih) = (p.width() as f32 * k, p.height() as f32 * k);
                if let Some(c) = under {
                    cv.fill(&c, if env.dark { BLACK.alpha(0.3) } else { WHITE.alpha(0.4) });
                    cv.image_path(p, &c, M + (w - iw) / 2.0, y + (ch - ih) / 2.0, iw, ih, 1.0);
                }
            }
            Content::Text(l) => {
                if let Some(c) = under {
                    cv.fill(&c, if env.dark { Rgba(24, 24, 27, 255).alpha(0.72) } else { WHITE.alpha(0.78) });
                }
                let n = ((ch - 20.0) / LINE) as usize;
                for (i, t) in l.iter().skip(self.scroll).take(n).enumerate() {
                    cv.text_fit(M + 20.0, y + 24.0 + i as f32 * LINE, t, 12.5, W::Regular, th.text, w - 40.0);
                }
            }
            Content::Icon(icon) => {
                if let Some(i) = icon {
                    cv.icon(i, M + 34.0, y + (ch - 112.0) / 2.0, 112.0, 1.0);
                }
                cv.text_fit(M + 172.0, y + ch / 2.0 - 4.0, &name, 17.0, W::Semibold, th.text, w - 196.0);
                cv.text_fit(M + 172.0, y + ch / 2.0 + 18.0, &item.info, 12.5, W::Regular, th.sub, w - 196.0);
            }
        }
        self.hits = hits;
    }
}

/// The file selected in an Explorer window or on the desktop.
fn selected(explorer: HWND) -> Option<PathBuf> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let of = |d: &IDispatch| -> Option<IShellBrowser> { d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok() };
        let browser = if util::class_of(explorer) == "CabinetWClass" {
            // One entry per tab; the tab on top is the first child.
            let tab = FindWindowExW(explorer, None, w!("ShellTabWindowClass"), None).ok();
            (0..all.Count().ok()?).find_map(|i| {
                let d = all.Item(&VARIANT::from(i)).ok()?;
                if d.cast::<IWebBrowser2>().ok()?.HWND().ok()?.0 != explorer.0 as isize {
                    return None;
                }
                let b = of(&d)?;
                (tab.is_none() || b.GetWindow().ok() == tab).then_some(b)
            })?
        } else {
            let (mut h, none) = (0, VARIANT::default());
            of(&all.FindWindowSW(&VARIANT::from(0i32), &none, SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH).ok()?)?
        };
        let view: IFolderView2 = browser.QueryActiveShellView().ok()?.cast().ok()?;
        let items: IShellItemArray = view.Items(SVGIO_SELECTION).ok()?;
        let name = items.GetItemAt(0).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let p = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        p.filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

pub fn size_text(b: u64) -> String {
    let (mut v, mut u) = (b as f64, 0);
    while v >= 1000.0 && u < 4 {
        v /= 1000.0;
        u += 1;
    }
    let unit = ["bytes", "KB", "MB", "GB", "TB"][u];
    if u == 0 { format!("{b} {unit}") } else { format!("{v:.1} {unit}") }
}

fn lines(t: &str) -> Vec<String> {
    t.lines().take(2000).map(|l| l.replace('\t', "    ").chars().filter(|c| !c.is_control()).take(400).collect()).collect()
}

/// Text of the first part of a file, unless it isn't text.
fn text_of(p: &Path) -> Option<String> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(p).ok()?.take(256 * 1024).read_to_end(&mut b).ok()?;
    if b.starts_with(&[0xFF, 0xFE]) {
        return Some(String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()));
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
    (!b.is_empty() && !b.contains(&0)).then(|| String::from_utf8_lossy(b).to_string())
}

fn load(path: PathBuf) -> Item {
    let ps = path.to_string_lossy().to_string();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let meta = std::fs::metadata(&path).ok();
    let mut info = match &meta {
        Some(m) if m.is_dir() => {
            let n = std::fs::read_dir(&path).map_or(0, |d| d.count());
            format!("Folder · {n} item{}", if n == 1 { "" } else { "s" })
        }
        Some(m) => size_text(m.len()),
        None => String::new(),
    };
    let dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let icon = || Content::Icon(util::load_icon(&ps, 256, false).map(Icon::new));
    let thumb = || util::thumbnail(&ps, PIXELS as i32).map(Content::Picture);
    let content = match ext.as_str() {
        _ if dir => icon(),
        // Their "text" says nothing.
        "exe" | "dll" | "lnk" | "url" | "msi" | "zip" | "7z" | "rar" | "iso" => icon(),
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "jfif" | "heic" | "heif" | "avif" | "ico" => match sys::picture(&ps, PIXELS) {
            Some((p, w, h)) => {
                info = format!("{w} × {h} · {info}");
                Content::Picture(p)
            }
            None => thumb().unwrap_or_else(icon),
        },
        "pdf" => match sys::pdf_page(&ps, PIXELS) {
            Some((p, n)) => {
                info = format!("Page 1 of {n} · {info}");
                Content::Picture(p)
            }
            None => icon(),
        },
        // Videos, documents ...: the picture Explorer has of them.
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "m4v" | "docx" | "xlsx" | "pptx" | "svg" | "psd" | "mp3" | "flac" | "m4a" => thumb().unwrap_or_else(icon),
        _ => match text_of(&path) {
            Some(t) => Content::Text(lines(&t)),
            None => thumb().unwrap_or_else(icon),
        },
    };
    Item { path, content, info }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_only() {
        let d = std::env::temp_dir();
        let (a, b, c) = (d.join("mw_a.txt"), d.join("mw_b.bin"), d.join("mw_c.txt"));
        std::fs::write(&a, "\u{feff}satu\n\tdua").unwrap();
        std::fs::write(&b, [1, 0, 2]).unwrap();
        std::fs::write(&c, [0xFF, 0xFE, b'h', 0, b'i', 0]).unwrap();
        assert_eq!(lines(&text_of(&a).unwrap()), ["satu", "    dua"]);
        assert_eq!((text_of(&b), text_of(&c).as_deref()), (None, Some("hi")));
        assert_eq!((size_text(999), size_text(1500), size_text(2_340_000_000)), ("999 bytes".into(), "1.5 KB".into(), "2.3 GB".into()));
    }
}
