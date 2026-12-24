//! Hiding the Windows taskbar while MacWin runs, and reserving screen edges (AppBars)
//! for the menu bar and Dock so maximized windows don't cover them.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const APPBAR_MSG: u32 = WM_APP + 10;

static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Taskbar ABM_GETSTATE value before we changed it (-1 = unknown).
static ORIGINAL_STATE: AtomicIsize = AtomicIsize::new(-1);

fn trays() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        v.extend(crate::tray::taskbar());
        let mut after = HWND::default();
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            if h.0.is_null() {
                break;
            }
            v.push(h);
            after = h;
        }
    }
    v
}

fn set_state(state: isize) {
    unsafe {
        let Some(tray) = crate::tray::taskbar() else { return };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray,
            lParam: LPARAM(state),
            ..Default::default()
        };
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

fn get_state() -> isize {
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
        SHAppBarMessage(ABM_GETSTATE, &mut abd) as isize
    }
}

/// Auto-hide + hide the taskbar windows. Safe to call repeatedly (re-hides if Explorer restarted).
pub fn hide() {
    if !HIDDEN.swap(true, Ordering::SeqCst) {
        if ORIGINAL_STATE.load(Ordering::SeqCst) < 0 {
            ORIGINAL_STATE.store(get_state(), Ordering::SeqCst);
        }
    }
    // Auto-hide frees the work area; if we die without cleanup the taskbar is only auto-hidden.
    for t in trays() {
        unsafe {
            if IsWindowVisible(t).as_bool() {
                // Explorer restarted: its new taskbar takes up space again.
                set_state(ABS_AUTOHIDE as isize);
                let _ = ShowWindow(t, SW_HIDE);
            }
        }
    }
}

pub fn restore() {
    if !HIDDEN.swap(false, Ordering::SeqCst) {
        return;
    }
    let orig = ORIGINAL_STATE.load(Ordering::SeqCst);
    set_state(if orig >= 0 { orig } else { ABS_ALWAYSONTOP as isize });
    for t in trays() {
        unsafe {
            let _ = ShowWindow(t, SW_SHOWNA);
        }
    }
}

/// For `--restore-taskbar`: unconditionally bring the taskbar back.
pub fn force_restore() {
    set_state(ABS_ALWAYSONTOP as isize);
    for t in trays() {
        unsafe {
            let _ = ShowWindow(t, SW_SHOWNA);
        }
    }
}

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

/// Taskbar top edge (physical) if it's visible at the bottom of the primary monitor.
pub fn visible_bottom_taskbar_top(mon_bottom: i32) -> Option<i32> {
    unsafe {
        let tray = crate::tray::taskbar()?;
        if !IsWindowVisible(tray).as_bool() || is_hidden() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(tray, &mut r).ok()?;
        (r.bottom >= mon_bottom && r.top > mon_bottom / 2).then_some(r.top)
    }
}

/// SHAppBarMessage to the real taskbar.
fn appbar(msg: u32, d: &mut APPBARDATA) {
    crate::tray::direct(|| unsafe {
        SHAppBarMessage(msg, d);
    });
}

pub struct AppBar {
    hwnd: HWND,
    edge: u32,
    rc: RECT,
    registered: bool,
}

impl AppBar {
    pub fn new(hwnd: HWND, edge: u32) -> AppBar {
        AppBar { hwnd, edge, rc: RECT::default(), registered: false }
    }

    /// Reserve `rc` (physical) on the given edge.
    pub fn set(&mut self, rc: RECT) {
        if self.registered && self.rc == rc {
            return;
        }
        self.force_set(rc);
    }

    fn force_set(&mut self, rc: RECT) {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: APPBAR_MSG,
            uEdge: self.edge,
            rc,
            ..Default::default()
        };
        if !self.registered {
            appbar(ABM_NEW, &mut abd);
            self.registered = true;
        }
        let h = rc.bottom - rc.top;
        appbar(ABM_QUERYPOS, &mut abd);
        if self.edge == ABE_TOP {
            abd.rc.bottom = abd.rc.top + h;
        } else {
            abd.rc.top = abd.rc.bottom - h;
        }
        appbar(ABM_SETPOS, &mut abd);
        self.rc = rc;
    }

    pub fn reapply(&mut self) {
        if self.registered {
            let rc = self.rc;
            self.force_set(rc);
        }
    }

    /// Explorer restarted and knows nothing of us.
    pub fn register_again(&mut self) {
        self.registered = false;
        self.force_set(self.rc);
    }

    pub fn remove(&mut self) {
        if !self.registered {
            return;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            ..Default::default()
        };
        appbar(ABM_REMOVE, &mut abd);
        self.registered = false;
    }

}

impl Drop for AppBar {
    fn drop(&mut self) {
        self.remove();
    }
}
