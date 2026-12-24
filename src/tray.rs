//! Icons of apps running in the background: what Windows keeps behind the arrow on its taskbar.
//!
//! Apps hand their icon to the window of class Shell_TrayWnd. While MacWin runs it owns a
//! window of that class above the taskbar's: it notes the icons and passes every message on,
//! so the Windows taskbar stays up to date and carries on alone when MacWin quits.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::Icon;
use crate::util;

const CLASS: PCWSTR = w!("Shell_TrayWnd");

/// Timer that asks for the icons.
const ASK: usize = 2;

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 0x20;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Id {
    Guid(u128),
    Window(isize, u32),
}

#[derive(Clone)]
pub struct Item {
    id: Id,
    hwnd: isize,
    uid: u32,
    callback: u32,
    version: u32,
    hidden: bool,
    /// Program name and the tooltip the app gave.
    pub name: String,
    pub tip: String,
    pub icon: Option<Icon>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Click {
    Left,
    Double,
    Right,
}

static LIST: OnceLock<Mutex<Vec<Item>>> = OnceLock::new();
static GEN: AtomicU64 = AtomicU64::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Our window steps aside while this is set.
static ASIDE: AtomicBool = AtomicBool::new(false);

fn list() -> std::sync::MutexGuard<'static, Vec<Item>> {
    LIST.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Changes whenever the icons do.
pub fn gen() -> u64 {
    GEN.load(Ordering::Relaxed)
}

pub fn items() -> Vec<Item> {
    list().iter().filter(|i| !i.hidden).cloned().collect()
}

/// For `--snapshot`.
pub fn demo(name: &str, tip: &str, icon: Option<Icon>) -> Item {
    Item { id: Id::Window(0, 0), hwnd: 0, uid: 0, callback: 0, version: 0, hidden: false, name: name.into(), tip: tip.into(), icon }
}

/// What Shell_NotifyIcon sends: the same 32-bit layout for every program.
#[derive(Debug, PartialEq)]
struct Notice {
    message: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    icon: u32,
    tip: String,
    state: u32,
    mask: u32,
    version: u32,
    guid: u128,
}

fn parse(d: &[u8]) -> Option<Notice> {
    let u = |at: usize| d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    if d.len() < 8 + 24 || u(0) != 0x3475_3423 {
        return None;
    }
    let n = 8; // NOTIFYICONDATAW
    let tip: Vec<u16> = d[n + 24..].chunks_exact(2).take(128).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some(Notice {
        message: u(4),
        hwnd: u(n + 4) as i32 as isize,
        uid: u(n + 8),
        flags: u(n + 12),
        callback: u(n + 16),
        icon: u(n + 20),
        tip: String::from_utf16_lossy(&tip),
        state: u(n + 280),
        mask: u(n + 284),
        version: u(n + 800),
        guid: d.get(n + 936..n + 952).map_or(0, |b| u128::from_le_bytes(b.try_into().unwrap())),
    })
}

/// Windows 10 shows volume, network, power and the like as tray icons of its own; the menu
/// bar already has them. GUIDs 7820AE73-... to 7820AE83-23E3-4229-82C1-E41CB67D5B9C.
fn of_windows(guid: u128) -> bool {
    (0x7820_ae73..=0x7820_ae83).contains(&(guid as u32)) && (guid >> 32) as u32 == 0x4229_23e3
}

/// Keeps the list. Returns whether we know the icon now.
fn note(v: &mut Vec<Item>, n: &Notice, describe: impl Fn(isize) -> String, load: impl Fn(u32) -> Option<Icon>) -> bool {
    let id = if n.flags & NIF_GUID != 0 { Id::Guid(n.guid) } else { Id::Window(n.hwnd, n.uid) };
    if let Id::Guid(g) = id {
        if of_windows(g) {
            return false;
        }
    }
    let at = v.iter().position(|i| i.id == id);
    match n.message {
        NIM_ADD | NIM_MODIFY => {
            let at = match at {
                Some(at) => at,
                None if n.message == NIM_ADD => {
                    let name = describe(n.hwnd);
                    v.push(Item { id, hwnd: n.hwnd, uid: n.uid, callback: 0, version: 0, hidden: false, name, tip: String::new(), icon: None });
                    v.len() - 1
                }
                None => return false,
            };
            let i = &mut v[at];
            if n.message == NIM_ADD {
                (i.hwnd, i.uid) = (n.hwnd, n.uid);
            }
            if n.flags & NIF_MESSAGE != 0 {
                i.callback = n.callback;
            }
            if n.flags & NIF_ICON != 0 {
                i.icon = load(n.icon);
            }
            if n.flags & NIF_TIP != 0 {
                i.tip = n.tip.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
            }
            if n.flags & NIF_STATE != 0 && n.mask & 1 != 0 {
                i.hidden = n.state & 1 != 0;
            }
            true
        }
        NIM_DELETE => at.map(|at| v.remove(at)).is_some(),
        NIM_SETVERSION => at.map(|at| v[at].version = n.version).is_some(),
        _ => false,
    }
}

/// The messages Windows' own tray sends for a click.
fn events(version: u32, click: Click) -> Vec<u32> {
    const NIN_SELECT: u32 = WM_USER;
    let mut v = match click {
        Click::Left => vec![WM_LBUTTONDOWN, WM_LBUTTONUP],
        Click::Double => vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        Click::Right => vec![WM_RBUTTONDOWN, WM_RBUTTONUP],
    };
    if version >= 3 {
        match click {
            Click::Left => v.push(NIN_SELECT),
            Click::Right => v.push(WM_CONTEXTMENU),
            Click::Double => {}
        }
    }
    v
}

impl Item {
    pub fn click(&self, click: Click, at: (i32, i32)) {
        let h = HWND(self.hwnd as *mut _);
        if self.callback == 0 {
            return;
        }
        unsafe {
            // The app's menu only closes by itself if the app may come to the front.
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let pair = |lo: i32, hi: i32| ((lo as u32 & 0xffff) | (hi as u32) << 16) as i32 as isize;
            for e in events(self.version, click) {
                let (w, l) = if self.version >= 4 {
                    (pair(at.0, at.1), pair(e as i32, self.uid as i32))
                } else {
                    (self.uid as isize, e as isize)
                };
                let _ = SendNotifyMessageW(h, self.callback, WPARAM(w as usize), LPARAM(l));
            }
        }
    }
}

/// The real taskbar, not our stand-in.
pub fn taskbar() -> Option<HWND> {
    unsafe {
        let mut h = HWND::default();
        loop {
            h = FindWindowExW(None, h, CLASS, None).ok().filter(|h| !h.0.is_null())?;
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != GetCurrentProcessId() {
                return Some(h);
            }
        }
    }
}

/// Talk to the real taskbar: Windows doesn't reserve screen space when we pass that request on.
pub fn direct<T>(f: impl FnOnce() -> T) -> T {
    let h = HWND(WINDOW.load(Ordering::SeqCst) as *mut _);
    if h.0.is_null() {
        return f();
    }
    let place = |after| unsafe {
        let _ = SetWindowPos(h, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    };
    ASIDE.store(true, Ordering::SeqCst);
    place(HWND_BOTTOM);
    let r = f();
    place(HWND_TOPMOST);
    ASIDE.store(false, Ordering::SeqCst);
    r
}

fn load_icon(h: u32) -> Option<Icon> {
    util::icon_pixmap(HICON(h as i32 as isize as *mut _)).map(Icon::new)
}

fn program(h: isize) -> String {
    util::window_process(HWND(h as *mut _)).map(|(_, p)| util::app_display_name(&p)).unwrap_or_default()
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == ASK => {
            let _ = KillTimer(hwnd, ASK);
            // Running apps answer this by handing in their icon again.
            let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        WM_TIMER => {
            // New messages go to the topmost window of the class.
            if !ASIDE.load(Ordering::SeqCst) && FindWindowW(CLASS, None).is_ok_and(|h| h != hwnd) {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let mut v = list();
            let n = v.len();
            v.retain(|i| IsWindow(HWND(i.hwnd as *mut _)).as_bool());
            if v.len() != n {
                GEN.fetch_add(1, Ordering::Relaxed);
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    if msg != WM_COPYDATA && msg != WM_COMMAND && msg < WM_USER {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let mut ours = false;
    if msg == WM_COPYDATA && lp.0 != 0 {
        let c = &*(lp.0 as *const COPYDATASTRUCT);
        if c.dwData == 1 && !c.lpData.is_null() {
            if let Some(n) = parse(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize)) {
                ours = note(&mut list(), &n, program, load_icon);
                GEN.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let mut r = 0usize;
    if let Some(t) = taskbar() {
        SendMessageTimeoutW(t, msg, wp, lp, SMTO_ABORTIFHUNG, 4000, Some(&mut r));
    }
    // An icon Windows already had is refused there, but new to us.
    LRESULT(if ours { 1 } else { r as isize })
}

/// Start or stop collecting icons.
pub fn enable(on: bool) {
    let h = WINDOW.load(Ordering::SeqCst);
    if on == (h != 0) {
        return;
    }
    if !on {
        WINDOW.store(0, Ordering::SeqCst);
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        list().clear();
        GEN.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    // A thread of its own: apps wait for the answer, whatever MacWin is busy with.
    std::thread::spawn(move || unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, None, WS_POPUP, 0, 0, 0, 0, None, None, hinst, None).unwrap_or_default();
        let _ = tx.send(h.0 as isize);
        if h.0.is_null() {
            return;
        }
        SetTimer(h, 1, 500, None);
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        // Once MacWin has set up its bars, or the answers could miss us.
        SetTimer(h, ASK, 1500, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    });
    WINDOW.store(rx.recv().unwrap_or(0), Ordering::SeqCst);
}

/// For `state`.
pub fn state() -> String {
    let v = list();
    let mut s = format!("tray icons={} window={}\n", v.len(), WINDOW.load(Ordering::SeqCst) != 0);
    for i in v.iter() {
        s += &format!("tray name={:?} tip={:?} image={} hidden={} version={}\n", i.name, i.tip, i.icon.is_some(), i.hidden, i.version);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(message: u32, uid: u32, flags: u32, tip: &str, version: u32) -> Vec<u8> {
        let mut d = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, message);
        put(8, 956);
        put(12, 0xffff_fff0); // window handles are sign-extended
        put(16, uid);
        put(20, flags);
        put(24, 0x8001);
        put(28, 77);
        put(8 + 800, version);
        for (i, c) in tip.encode_utf16().enumerate() {
            d[32 + i * 2..34 + i * 2].copy_from_slice(&c.to_le_bytes());
        }
        d
    }

    #[test]
    fn follows_the_life_of_an_icon() {
        let mut v = Vec::new();
        let mut send = |m, uid, f, tip: &str, ver| note(&mut v, &parse(&raw(m, uid, f, tip, ver)).unwrap(), |_| "App".into(), |_| None);
        assert!(!send(NIM_MODIFY, 1, NIF_TIP, "too early", 0));
        assert!(send(NIM_ADD, 1, NIF_MESSAGE | NIF_TIP, "Sync\r\nUp to date", 0));
        assert!(send(NIM_ADD, 2, NIF_TIP, "Other", 0));
        assert!(send(NIM_SETVERSION, 1, 0, "", 4));
        assert!(send(NIM_ADD, 1, 0, "", 0)); // handed in again: no second entry
        assert!(send(NIM_DELETE, 2, 0, "", 0));
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].tip.as_str(), v[0].version, v[0].callback, v[0].hwnd), ("Sync · Up to date", 4, 0x8001, -16));
    }

    #[test]
    fn odd_messages_are_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[0; 964]), None);
        assert!(parse(&raw(0, 1, 0, "x", 0)[..40]).is_some());
    }

    #[test]
    fn windows_own_icons_are_known() {
        // 7820AE74-23E3-4229-82C1-E41CB67D5B9C as it lies in memory
        let g = [0x74, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d, 0x5b, 0x9c];
        assert!(of_windows(u128::from_le_bytes(g)));
        assert!(!of_windows(0));
    }

    #[test]
    fn clicks_as_windows_sends_them() {
        assert_eq!(events(0, Click::Right), [WM_RBUTTONDOWN, WM_RBUTTONUP]);
        assert_eq!(events(4, Click::Right), [WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]);
        assert_eq!(events(4, Click::Left), [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_USER]);
        assert_eq!(events(4, Click::Double), [WM_LBUTTONDBLCLK, WM_LBUTTONUP]);
    }
}
