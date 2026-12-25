//! Shortcuts Windows keeps to itself (Alt+Tab, Win+Tab) and Space in File Explorer.
//! A keyboard hook looks at those few keys only; everything else goes straight on and nothing
//! is recorded. It exists only while one of the features is switched on.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Config;
use crate::util;
use crate::{HK_ESCAPE_LOOK, HK_LOOK, HK_SWITCH, HK_SWITCH_BACK, HK_SWITCH_KEY, HK_WIN_TAB};

static HOST: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static ALT_TAB: AtomicBool = AtomicBool::new(false);
static WIN_TAB: AtomicBool = AtomicBool::new(false);
static LOOK: AtomicBool = AtomicBool::new(false);
/// The app switcher is open: it gets Esc, the arrows, Return and Q.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
/// Quick Look is open: Esc closes it.
pub static LOOKING: AtomicBool = AtomicBool::new(false);
/// Key we kept to ourselves and that is still down.
static HELD: AtomicU32 = AtomicU32::new(0);

/// Start or stop listening as the settings say.
pub fn update(host: HWND, cfg: &Config) {
    let w = &cfg.windows;
    HOST.store(host.0 as isize, Relaxed);
    ALT_TAB.store(w.alt_tab, Relaxed);
    WIN_TAB.store(w.win_tab, Relaxed);
    LOOK.store(w.quick_look, Relaxed);
    let on = w.alt_tab || w.win_tab || w.quick_look;
    let id = THREAD.load(Relaxed);
    if on && id == 0 {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
            let _ = tx.send(if hook.is_ok() { GetCurrentThreadId() } else { 0 });
            let Ok(hook) = hook else { return };
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
        });
        THREAD.store(rx.recv().unwrap_or(0), Relaxed);
    } else if !on && id != 0 {
        stop();
    }
}

pub fn stop() {
    let id = THREAD.swap(0, Relaxed);
    if id != 0 {
        unsafe {
            let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn active() -> bool {
    THREAD.load(Relaxed) != 0
}

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0 }
}

/// Shortcut a pressed key stands for.
fn wanted(k: VIRTUAL_KEY, alt: bool) -> Option<i32> {
    let win = || down(VK_LWIN) || down(VK_RWIN);
    let switching = SWITCHING.load(Relaxed);
    match k {
        VK_TAB if alt && !down(VK_CONTROL) && (switching || ALT_TAB.load(Relaxed)) => Some(if down(VK_SHIFT) { HK_SWITCH_BACK } else { HK_SWITCH }),
        VK_TAB if !alt && WIN_TAB.load(Relaxed) && !down(VK_CONTROL) && win() => Some(HK_WIN_TAB),
        VK_ESCAPE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN | VK_Q if switching && alt => Some(HK_SWITCH_KEY),
        VK_ESCAPE if LOOKING.load(Relaxed) => Some(HK_ESCAPE_LOOK),
        VK_SPACE if LOOK.load(Relaxed) && !alt && !down(VK_CONTROL) && !down(VK_SHIFT) && !win() && in_file_list() => Some(HK_LOOK),
        _ => None,
    }
}

/// Explorer has the keyboard, in its list of files rather than in a text field.
fn in_file_list() -> bool {
    let fg = util::foreground();
    let class = util::class_of(fg);
    if !matches!(class.as_str(), "CabinetWClass" | "Progman" | "WorkerW") {
        return false;
    }
    let mut g = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let t = GetWindowThreadProcessId(fg, None);
        GetGUIThreadInfo(t, &mut g).is_ok() && matches!(util::class_of(g.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32")
    }
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let i = &*(l.0 as *const KBDLLHOOKSTRUCT);
        let k = VIRTUAL_KEY(i.vkCode as u16);
        let held = HELD.load(Relaxed) == i.vkCode;
        match w.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if let Some(id) = wanted(k, i.flags.0 & LLKHF_ALTDOWN.0 != 0) {
                    HELD.store(i.vkCode, Relaxed);
                    // Holding Space must not make Quick Look flicker.
                    if !(held && matches!(id, HK_LOOK | HK_WIN_TAB)) {
                        if k == VK_TAB {
                            // An unused key: a lone Alt or Win would open a menu when let go.
                            util::send_keys(&[], VIRTUAL_KEY(0xE8));
                        }
                        let _ = PostMessageW(HWND(HOST.load(Relaxed) as *mut _), WM_HOTKEY, WPARAM(id as usize), LPARAM(i.vkCode as isize));
                    }
                    return LRESULT(1);
                }
            }
            _ if held => {
                HELD.store(0, Relaxed);
                return LRESULT(1);
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, w, l)
}
