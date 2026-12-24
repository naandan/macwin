//! Notifications: macOS-style banners and Notification Center in place of the Windows ones.
//!
//! Windows delivers them through UserNotificationListener. Its change event needs a packaged
//! app, so a thread polls. Windows still pops up its own banner; it is moved off the screen.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::*;
use windows::Foundation::Size;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use crate::appicons;
use crate::dialog::{button, switch};
use crate::gfx::*;
use crate::glass;
use crate::sys::image_from;
use crate::util;
use crate::win::Surface;
use crate::{Action, Env};

const M: f32 = 26.0;
const BW: f32 = 350.0;
const BH: f32 = 74.0;
const GAP: f32 = 10.0;
const MAX_BANNERS: usize = 3;

#[derive(Clone)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    pub icon: Option<Icon>,
    /// Seconds since 1601 (UTC), as Windows counts.
    pub time: i64,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Access {
    #[default]
    Unknown,
    Allowed,
    Denied,
}

#[derive(Default)]
struct Shared {
    access: Access,
    /// Newest first.
    notes: Vec<Note>,
    gen: u64,
}

enum Cmd {
    Enable(bool),
    Remove(Vec<u32>),
}

fn read(n: &UserNotification, icons: &mut HashMap<String, Option<Icon>>) -> Option<Note> {
    let id = n.Id().ok()?;
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default();
    let aumid = info.as_ref().and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let binding = n.Notification().ok()?.Visual().ok()?.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).ok()?;
    let mut texts: Vec<String> = Vec::new();
    for t in binding.GetTextElements().ok()? {
        let s = t.Text().map(|s| s.to_string()).unwrap_or_default();
        if !s.trim().is_empty() {
            texts.push(s.trim().replace(['\r', '\n'], " "));
        }
    }
    let title = if texts.is_empty() { app.clone() } else { texts.remove(0) };
    let icon = icons
        .entry(aumid.clone())
        .or_insert_with(|| {
            util::load_icon(&format!("shell:AppsFolder\\{aumid}"), 96, false)
                .or_else(|| {
                    let r = info.as_ref()?.DisplayInfo().ok()?.GetLogo(Size { Width: 96.0, Height: 96.0 }).ok()?;
                    image_from(&r, 96)
                })
                .map(|pm| appicons::tile(&pm))
        })
        .clone();
    Some(Note { id, app, aumid, title, body: texts.join(" "), icon, time: n.CreationTime().map(|t| t.UniversalTime / 10_000_000).unwrap_or(0) })
}

fn worker(st: Arc<Mutex<Shared>>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut on = false;
    let mut listener: Option<UserNotificationListener> = None;
    let mut icons = HashMap::new();
    let mut asked = Instant::now() - Duration::from_secs(3600);
    loop {
        match rx.recv_timeout(if on { Duration::from_millis(700) } else { Duration::from_secs(3600) }) {
            Ok(Cmd::Enable(b)) => {
                on = b;
                asked = Instant::now() - Duration::from_secs(3600);
            }
            Ok(Cmd::Remove(ids)) => {
                if let Some(l) = &listener {
                    for i in ids {
                        let _ = l.RemoveNotification(i);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !on {
            continue;
        }
        // Access can be given or taken in Windows Settings at any time.
        if asked.elapsed() > Duration::from_secs(10) {
            asked = Instant::now();
            let l = UserNotificationListener::Current();
            let r = l.as_ref().ok().and_then(|l| l.RequestAccessAsync().ok()?.get().ok());
            if std::env::var("MACWIN_STATE").is_ok() {
                eprintln!("notification access: {r:?} {:?}", l.as_ref().err());
            }
            let access = if r == Some(UserNotificationListenerAccessStatus::Allowed) { Access::Allowed } else { Access::Denied };
            listener = l.ok().filter(|_| access == Access::Allowed);
            let mut s = st.lock().unwrap();
            if s.access != access {
                s.access = access;
                s.gen += 1;
            }
        }
        let Some(l) = &listener else { continue };
        let Some(v) = l.GetNotificationsAsync(NotificationKinds::Toast).ok().and_then(|o| o.get().ok()) else { continue };
        let old = st.lock().unwrap().notes.clone();
        let mut notes: Vec<Note> = Vec::new();
        for n in v {
            let known = n.Id().ok().and_then(|id| old.iter().find(|o| o.id == id && n.CreationTime().is_ok_and(|t| t.UniversalTime / 10_000_000 == o.time)));
            if let Some(n) = known.cloned().or_else(|| read(&n, &mut icons)) {
                notes.push(n);
            }
        }
        notes.sort_by_key(|n| (std::cmp::Reverse(n.time), std::cmp::Reverse(n.id)));
        let same = old.len() == notes.len() && old.iter().zip(&notes).all(|(a, b)| a.id == b.id && a.time == b.time);
        if !same {
            let mut s = st.lock().unwrap();
            s.notes = notes;
            s.gen += 1;
        }
    }
}

struct Banner {
    note: Note,
    /// Slides in from the right: 0..1.
    t: f32,
    y: f32,
    until: Instant,
    leaving: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Open(u32),
    Dismiss(u32),
    Clear,
    Dnd,
    Allow,
}

pub struct Notifications {
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
    on: bool,
    gen: u64,
    pub access: Access,
    notes: Vec<Note>,
    seen: HashSet<(u32, i64)>,
    primed: bool,
    banners: Vec<Banner>,
    pub surf: Surface,
    hits: Vec<(Rect, Hit)>,
    /// Notification Center.
    pub center: Surface,
    open: bool,
    ct: f32,
    scroll: f32,
    max_scroll: f32,
    chits: Vec<(Rect, Hit)>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    key: String,
    ckey: String,
    sweep: Instant,
    /// Windows' banner and where it was.
    moved: Option<(isize, i32, i32)>,
}

impl Notifications {
    pub fn new(env: &Env) -> Notifications {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = channel();
        let st = shared.clone();
        std::thread::spawn(move || worker(st, rx));
        let s = env.scr.s;
        let mut n = Notifications {
            shared,
            tx,
            on: false,
            gen: 0,
            access: Access::Unknown,
            notes: Vec::new(),
            seen: HashSet::new(),
            primed: false,
            banners: Vec::new(),
            surf: Surface::new("MacWin Banners", 10.0, 10.0, s, false),
            hits: Vec::new(),
            center: Surface::new("MacWin Notification Center", 10.0, 10.0, s, false),
            open: false,
            ct: 0.0,
            scroll: 0.0,
            max_scroll: 0.0,
            chits: Vec::new(),
            hover: None,
            pressed: None,
            key: String::new(),
            ckey: String::new(),
            sweep: Instant::now(),
            moved: None,
        };
        n.relayout(env);
        n
    }

    pub fn relayout(&mut self, env: &Env) {
        let (s, m) = (env.scr.s, env.scr.mon);
        let w = BW + 2.0 * M;
        self.surf.resize(w, MAX_BANNERS as f32 * (BH + GAP) + 2.0 * M, s);
        let mh = (m.bottom - m.top) as f32 / s;
        self.center.resize(w, mh - env.mb_h, s);
        for f in [&mut self.surf, &mut self.center] {
            f.x = m.right - (w * s) as i32 + ((M - 12.0) * s) as i32;
            f.y = m.top + ((env.mb_h - M + 10.0) * s) as i32;
        }
        self.center.y = m.top + (env.mb_h * s) as i32;
        self.key.clear();
        self.ckey.clear();
    }

    pub fn state(&self) -> String {
        let mut s = format!("notifications access={:?} banners={} windows_banner_moved={}\n", self.access, self.banners.len(), self.moved.is_some());
        unsafe {
            let mut h = HWND::default();
            while let Ok(x) = FindWindowExW(None, h, w!("Windows.UI.Core.CoreWindow"), None) {
                if x.0.is_null() {
                    break;
                }
                h = x;
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                s += &format!("notcore {:?} visible={} {:?} {:?}\n", util::window_title(h), IsWindowVisible(h).as_bool(), (r.left, r.top, r.right, r.bottom), util::window_process(h).map(|p| p.0));
            }
        }
        for n in &self.notes {
            s += &format!("note {:?} {:?} {:?} icon={}\n", n.app, n.title, n.aumid, n.icon.is_some());
        }
        s
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.scroll = 0.0;
        if self.open {
            self.banners.clear();
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn remove(&mut self, ids: Vec<u32>) {
        self.notes.retain(|n| !ids.contains(&n.id));
        self.ckey.clear();
        let _ = self.tx.send(Cmd::Remove(ids));
    }

    pub fn tick(&mut self, env: &mut Env, dt: f32) {
        let cfg = env.cfg.notifications.clone();
        if cfg.enabled != self.on {
            self.on = cfg.enabled;
            let _ = self.tx.send(Cmd::Enable(self.on));
            if !self.on {
                self.banners.clear();
                self.open = false;
                self.restore();
            }
        }
        if self.on {
            let news = {
                let s = self.shared.lock().unwrap();
                (s.gen != self.gen).then(|| (s.gen, s.access, s.notes.clone()))
            };
            if let Some((gen, access, notes)) = news {
                (self.gen, self.access) = (gen, access);
                for n in notes.iter().rev() {
                    // What was already there when MacWin started is not news.
                    if self.seen.insert((n.id, n.time)) && self.primed && !cfg.dnd && !self.open && !env.fullscreen {
                        self.push(n.clone(), cfg.seconds);
                    }
                }
                self.primed |= access == Access::Allowed;
                self.notes = notes;
                self.ckey.clear();
            }
            if self.access == Access::Allowed && cfg.hide_windows && self.sweep.elapsed().as_millis() > 60 {
                self.sweep = Instant::now();
                self.sweep_native(env);
            } else if !cfg.hide_windows {
                self.restore();
            }
        }
        self.tick_banners(env, dt);
        self.tick_center(env, dt);
    }

    pub fn push(&mut self, note: Note, secs: f32) {
        while self.banners.iter().filter(|b| !b.leaving).count() >= MAX_BANNERS {
            if let Some(b) = self.banners.iter_mut().find(|b| !b.leaving) {
                b.leaving = true;
            }
        }
        self.banners.push(Banner { note, t: 0.0, y: 0.0, until: Instant::now() + Duration::from_secs_f32(secs.clamp(2.0, 60.0)), leaving: false });
    }

    /// Windows' toast window: a small CoreWindow of the shell in the bottom right corner.
    fn sweep_native(&mut self, env: &Env) {
        unsafe {
            let mut h = HWND::default();
            for _ in 0..200 {
                h = match FindWindowExW(None, h, w!("Windows.UI.Core.CoreWindow"), None) {
                    Ok(x) if !x.0.is_null() => x,
                    _ => return,
                };
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() || r.left <= -20000 {
                    continue;
                }
                let title = util::window_title(h);
                let named = matches!(title.as_str(), "New notification" | "Notifikasi baru" | "Pemberitahuan baru");
                let (m, s) = (env.scr.mon, env.scr.s);
                let (w, ht) = ((r.right - r.left) as f32 / s, (r.bottom - r.top) as f32 / s);
                // Other display languages: go by size and place.
                let shaped = w > 300.0 && w < 440.0 && ht > 40.0 && ht < 420.0 && m.right - r.right < (40.0 * s) as i32 && m.bottom - r.bottom < (90.0 * s) as i32;
                if named || (shaped && util::window_process(h).is_some_and(|p| p.0 == "shellexperiencehost.exe")) {
                    if self.moved.map(|m| m.0) != Some(h.0 as isize) {
                        self.moved = Some((h.0 as isize, r.left, r.top));
                    }
                    let _ = SetWindowPos(h, None, -30000, -30000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                }
            }
        }
    }

    fn restore(&mut self) {
        if let Some((h, x, y)) = self.moved.take() {
            unsafe {
                let _ = SetWindowPos(HWND(h as *mut _), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }

    fn tick_banners(&mut self, env: &Env, dt: f32) {
        if self.banners.is_empty() {
            self.surf.set_visible(false);
            return;
        }
        let (lx, ly) = self.surf.local(env.cursor);
        let hover = self.hits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        let now = Instant::now();
        let mut moving = false;
        // Newest on top.
        for (i, b) in self.banners.iter_mut().rev().enumerate() {
            if hover.is_some() {
                b.until = b.until.max(now + Duration::from_millis(1500));
            }
            b.leaving |= now > b.until;
            moving |= approach(&mut b.t, if b.leaving { 0.0 } else { 1.0 }, dt, 13.0);
            moving |= approach(&mut b.y, i as f32, dt, 14.0);
        }
        self.banners.retain(|b| !(b.leaving && b.t < 0.02));
        let key = format!("{:?}{:?}{}{}", hover, self.pressed, env.bd_gen, self.banners.len());
        if moving || key != self.key {
            self.key = key;
            self.hover = hover;
            self.paint_banners(env);
            self.surf.present(1.0, 0);
        }
    }

    fn paint_banners(&mut self, env: &Env) {
        let origin = (self.surf.x, self.surf.y);
        let mut hits = Vec::new();
        let cv = &mut self.surf.cv;
        cv.clear();
        for b in &self.banners {
            let r = Rect::new(M + (1.0 - b.t) * (BW + M), M + b.y * (BH + GAP), BW, BH);
            let hot = matches!(self.hover, Some(Hit::Open(i) | Hit::Dismiss(i)) if i == b.note.id);
            card(cv, env, origin, r, &b.note, hot, 1.0);
            let x = Rect::new(r.x - 7.0, r.y - 7.0, 20.0, 20.0);
            if hot {
                close_dot(cv, x, env.dark);
            }
            hits.push((x, Hit::Dismiss(b.note.id)));
            hits.push((r, Hit::Open(b.note.id)));
        }
        self.hits = hits;
    }

    fn tick_center(&mut self, env: &Env, dt: f32) {
        let moving = approach(&mut self.ct, if self.open { 1.0 } else { 0.0 }, dt, 16.0);
        if self.ct < 0.01 {
            self.center.set_visible(false);
            return;
        }
        let (lx, ly) = self.center.local(env.cursor);
        let hover = self.chits.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        let key = format!("{:?}{:?}{}{}{}{}{:?}{}", hover, self.pressed, env.bd_gen, env.dark, self.scroll, env.cfg.notifications.dnd, self.access, env.clock.m);
        if key != self.ckey || moving {
            if key != self.ckey {
                self.ckey = key;
                self.hover = hover;
                self.paint_center(env);
            }
            let x = self.center.x;
            self.center.x += ((1.0 - self.ct) * 60.0 * env.scr.s) as i32;
            self.center.present(self.ct, 0);
            self.center.x = x;
        }
    }

    fn paint_center(&mut self, env: &Env) {
        let th = theme(env.dark);
        let origin = (self.center.x, self.center.y);
        let h = self.center.cv.pm.height() as f32 / self.center.cv.s;
        let mut hits = Vec::new();
        let cv = &mut self.center.cv;
        cv.clear();
        // Header
        let r = Rect::new(M, 10.0, BW, 78.0);
        cv.shadow(r.x, r.y, r.w, r.h, 16.0, 14.0, 0.25, 4.0);
        glass::rrect(cv, &env.glass.cc, origin, r.x, r.y, r.w, r.h, 16.0, env.dark);
        cv.text(r.x + 16.0, r.y + 29.0, "Notifications", 15.0, W::Bold, th.text, Align::Left);
        cv.text(r.x + 16.0, r.y + 58.0, "Do Not Disturb", 13.0, W::Regular, th.text, Align::Left);
        switch(cv, r.x + r.w - 52.0, r.y + 43.0, env.cfg.notifications.dnd, th);
        hits.push((Rect::new(r.x, r.y + 38.0, r.w, 40.0), Hit::Dnd));
        if !self.notes.is_empty() {
            let b = Rect::new(r.x + r.w - 86.0, r.y + 12.0, 70.0, 24.0);
            button(cv, b, "Clear", false, self.hover == Some(Hit::Clear), self.pressed == Some(Hit::Clear), th);
            hits.push((b, Hit::Clear));
        }
        let top = r.y + r.h + GAP;
        let total = self.notes.len() as f32 * (BH + GAP);
        self.max_scroll = (total - (h - top - 110.0)).max(0.0);
        self.scroll = self.scroll.min(self.max_scroll);
        if self.notes.is_empty() {
            let r = Rect::new(M, top, BW, 96.0);
            cv.shadow(r.x, r.y, r.w, r.h, 16.0, 14.0, 0.25, 4.0);
            glass::rrect(cv, &env.glass.cc, origin, r.x, r.y, r.w, r.h, 16.0, env.dark);
            let cx = r.x + r.w / 2.0;
            if self.access == Access::Denied {
                cv.text(cx, r.y + 34.0, "Windows doesn’t share notifications with MacWin yet", 12.0, W::Regular, th.sub, Align::Center);
                let b = Rect::new(cx - 100.0, r.y + 50.0, 200.0, 28.0);
                button(cv, b, "Allow in Settings…", true, self.hover == Some(Hit::Allow), self.pressed == Some(Hit::Allow), th);
                hits.push((b, Hit::Allow));
            } else {
                cv.text(cx, r.y + 53.0, "No Notifications", 14.0, W::Semibold, th.sub, Align::Center);
            }
        }
        for (i, n) in self.notes.iter().enumerate() {
            let y = top + i as f32 * (BH + GAP) - self.scroll;
            if y < top - 4.0 - BH || y > h {
                continue;
            }
            // Cards fade out under the header.
            let a = ((y - (top - BH * 0.5)) / (BH * 0.5)).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let r = Rect::new(M, y, BW, BH);
            let hot = matches!(self.hover, Some(Hit::Open(i) | Hit::Dismiss(i)) if i == n.id);
            card(cv, env, origin, r, n, hot, a);
            if a > 0.9 {
                let x = Rect::new(r.x - 7.0, r.y - 7.0, 20.0, 20.0);
                if hot {
                    close_dot(cv, x, env.dark);
                }
                hits.push((x, Hit::Dismiss(n.id)));
                hits.push((r, Hit::Open(n.id)));
            }
        }
        self.chits = hits;
    }

    pub fn wheel(&mut self, delta: i32) {
        self.scroll = (self.scroll - delta as f32 * 0.6).clamp(0.0, self.max_scroll);
    }

    pub fn mouse(&mut self, env: &mut Env, center: bool, msg: u32, lx: f32, ly: f32) {
        let list = if center { &self.chits } else { &self.hits };
        let hit = list.iter().find(|(r, _)| r.contains(lx, ly)).map(|(_, h)| *h);
        match msg {
            WM_LBUTTONDOWN => self.pressed = hit,
            WM_LBUTTONUP => {
                let pressed = self.pressed.take();
                let Some(h) = hit.filter(|h| Some(*h) == pressed) else { return };
                match h {
                    Hit::Open(id) => {
                        let n = self.notes.iter().chain(self.banners.iter().map(|b| &b.note)).find(|n| n.id == id).cloned();
                        if let Some(n) = n {
                            env.actions.push(Action::OpenApp(n.aumid));
                        }
                        self.leave(id);
                        self.remove(vec![id]);
                        self.open = false;
                    }
                    Hit::Dismiss(id) => {
                        self.leave(id);
                        self.remove(vec![id]);
                    }
                    Hit::Clear => self.remove(self.notes.iter().map(|n| n.id).collect()),
                    Hit::Dnd => {
                        let mut c = env.cfg.clone();
                        c.notifications.dnd = !c.notifications.dnd;
                        env.actions.push(Action::Config(Box::new(c), true));
                    }
                    Hit::Allow => {
                        env.actions.push(Action::Open("ms-settings:privacy-notifications".into()));
                        self.open = false;
                    }
                }
            }
            _ => {}
        }
    }

    fn leave(&mut self, id: u32) {
        for b in self.banners.iter_mut().filter(|b| b.note.id == id) {
            b.leaving = true;
        }
    }

    /// Sample banner, so the look can be judged from Settings.
    pub fn test(&mut self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + 11_644_473_600;
        self.push(
            Note {
                id: u32::MAX,
                app: "MacWin".into(),
                aumid: String::new(),
                title: "Hello from MacWin".into(),
                body: "This is what a notification looks like. Click it to open the app, or × to dismiss it.".into(),
                icon: Some(appicons::macwin()),
                time: now,
            },
            6.0,
        );
    }

    /// For `--snapshot`.
    pub fn demo(&mut self, env: &Env, notes: Vec<Note>) -> [(&tiny_skia::Pixmap, i32, i32); 2] {
        self.banners.clear();
        for (i, n) in notes.iter().take(2).enumerate() {
            self.banners.push(Banner { note: n.clone(), t: 1.0, y: i as f32, until: Instant::now(), leaving: false });
        }
        self.notes = notes;
        self.access = Access::Allowed;
        self.paint_banners(env);
        self.paint_center(env);
        [(&self.surf.cv.pm, self.surf.x, self.surf.y), (&self.center.cv.pm, self.center.x, self.center.y)]
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        self.restore();
    }
}

fn close_dot(cv: &mut Canvas, r: Rect, dark: bool) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    cv.circle(cx, cy + 0.6, 10.0, BLACK.alpha(0.25));
    cv.circle(cx, cy, 9.4, if dark { Rgba::rgb(84, 84, 90) } else { Rgba::rgb(246, 246, 248) });
    let c = if dark { WHITE } else { BLACK.alpha(0.7) };
    cv.line(cx - 3.0, cy - 3.0, cx + 3.0, cy + 3.0, 1.5, c);
    cv.line(cx + 3.0, cy - 3.0, cx - 3.0, cy + 3.0, 1.5, c);
}

fn card(cv: &mut Canvas, env: &Env, origin: (i32, i32), r: Rect, n: &Note, hot: bool, a: f32) {
    let th = theme(env.dark);
    if a > 0.95 {
        cv.shadow(r.x, r.y, r.w, r.h, 16.0, 14.0, 0.28, 4.0);
        glass::rrect(cv, &env.glass.cc, origin, r.x, r.y, r.w, r.h, 16.0, env.dark);
    } else {
        cv.rrect(r.x, r.y, r.w, r.h, 16.0, th.fill.alpha(a));
    }
    if hot {
        cv.rrect(r.x, r.y, r.w, r.h, 16.0, th.hover);
    }
    let sz = 38.0;
    let iy = r.y + (r.h - sz) / 2.0;
    match &n.icon {
        Some(i) => cv.icon(i, r.x + 13.0, iy, sz, a),
        None => cv.icon(&appicons::letter(&n.app), r.x + 13.0, iy, sz, a),
    }
    let x = r.x + 62.0;
    let w = r.w - 76.0;
    let when = ago(n.time);
    let tw = cv.measure(&when, 11.0, W::Regular);
    cv.text(r.x + r.w - 14.0, r.y + 21.5, &when, 11.0, W::Regular, th.sub.alpha(a), Align::Right);
    let lines = wrap(cv, &n.body, 12.5, w, 2);
    // Vertically centred: a title alone sits in the middle.
    let mut y = r.y + match lines.len() {
        0 => 42.0,
        1 => 33.0,
        _ => 25.5,
    } - if lines.len() < 2 { 0.0 } else { 1.0 };
    cv.text_fit(x, y, &n.title, 13.0, W::Bold, th.text.alpha(a), w - tw - 8.0);
    for l in &lines {
        y += 16.5;
        cv.text(x, y, l, 12.5, W::Regular, th.text.alpha(0.86 * a), Align::Left);
    }
}

/// Break text into at most `max` lines; the last one is elided.
fn wrap(cv: &Canvas, text: &str, size: f32, w: f32, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while words.peek().is_some() && out.len() + 1 < max {
        let mut line = String::new();
        while let Some(x) = words.peek() {
            let next = if line.is_empty() { x.to_string() } else { format!("{line} {x}") };
            if !line.is_empty() && cv.measure(&next, size, W::Regular) > w {
                break;
            }
            line = next;
            words.next();
        }
        out.push(cv.elide(&line, size, W::Regular, w));
    }
    let rest: Vec<&str> = words.collect();
    if !rest.is_empty() {
        out.push(cv.elide(&rest.join(" "), size, W::Regular, w));
    }
    out
}

fn ago(time: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + 11_644_473_600;
    match (now - time).max(0) / 60 {
        0 => "now".into(),
        m if m < 60 => format!("{m}m ago"),
        m if m < 1440 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}
