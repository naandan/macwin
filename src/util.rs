//! Win32 helpers: launching, window enumeration, icons, power, time, theme.

use std::ffi::c_void;

use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::browser::{self, Inst};
use crate::config::{expand_env, AppEntry};
use crate::gfx::pixmap_from_bgra;

fn pc(h: &HSTRING) -> PCWSTR {
    PCWSTR(h.as_ptr())
}

pub fn shell_open(file: &str, args: &str, dir: Option<&str>) {
    let f = HSTRING::from(file);
    let a = HSTRING::from(args);
    let d = dir.map(HSTRING::from);
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            pc(&f),
            if args.is_empty() { PCWSTR::null() } else { pc(&a) },
            d.as_ref().map(pc).unwrap_or(PCWSTR::null()),
            SW_SHOWNORMAL,
        );
    }
}

pub fn launch(e: &AppEntry) {
    let path = expand_env(&e.path);
    if path.to_ascii_lowercase().starts_with("shell:") || path.starts_with("::") {
        shell_open("explorer.exe", &path, None);
    } else {
        let dir = std::path::Path::new(&path).parent().map(|p| p.to_string_lossy().to_string());
        shell_open(&path, &expand_env(&e.args), dir.as_deref().filter(|d| !d.is_empty()));
    }
}

// ---------------------------------------------------------------- windows

#[derive(Clone)]
pub struct WinInfo {
    pub hwnd: HWND,
    /// Lower-case process file name, e.g. "msedge.exe".
    pub exe: String,
    /// Full image path of the process.
    pub path: String,
    /// AppUserModelID of a packaged (Store) app, `<family>!<app>`.
    pub aumid: Option<String>,
    /// Browser profile or web app.
    pub inst: Inst,
    pub relaunch: Option<Relaunch>,
}

/// What an app asks the taskbar to use for one of its windows.
#[derive(Clone, Default, PartialEq)]
pub struct Relaunch {
    pub aumid: String,
    pub command: String,
    pub name: String,
    /// "file" or "file,index"
    pub icon: String,
}

pub fn window_props(hwnd: HWND) -> Relaunch {
    use windows::Win32::Storage::EnhancedStorage::*;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    unsafe {
        let Ok(st) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) else { return Relaunch::default() };
        let get = |k| st.GetValue(k).ok().and_then(|v| BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default();
        Relaunch {
            aumid: get(&PKEY_AppUserModel_ID),
            command: get(&PKEY_AppUserModel_RelaunchCommand),
            name: get(&PKEY_AppUserModel_RelaunchDisplayNameResource),
            icon: get(&PKEY_AppUserModel_RelaunchIconResource),
        }
    }
}

/// AppUserModelID of a packaged process.
fn process_aumid(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r = GetApplicationUserModelId(h, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(h);
        (r.is_ok() && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
    }
}

pub fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn is_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd).as_bool() }
}


pub fn path_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

struct ChildSearch {
    parent_pid: u32,
    found: Option<(String, u32)>,
}

unsafe extern "system" fn child_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let cs = &mut *(lp.0 as *mut ChildSearch);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != cs.parent_pid {
        if let Some(p) = path_of_pid(pid) {
            cs.found = Some((p, pid));
            return FALSE;
        }
    }
    TRUE
}

fn file_name_lower(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase()
}

/// (lower-case exe name, full path) of the process that really owns a top-level window
/// (resolves UWP apps hosted by ApplicationFrameHost).
pub fn window_process(hwnd: HWND) -> Option<(String, String)> {
    window_owner(hwnd).map(|(e, p, _)| (e, p))
}

/// The same plus the process id.
fn window_owner(hwnd: HWND) -> Option<(String, String, u32)> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let path = path_of_pid(pid)?;
        let exe = file_name_lower(&path);
        if exe == "applicationframehost.exe" {
            let mut cs = ChildSearch { parent_pid: pid, found: None };
            let _ = EnumChildWindows(hwnd, Some(child_cb), LPARAM(&mut cs as *mut _ as isize));
            let (p, child) = cs.found?;
            return Some((file_name_lower(&p), p, child));
        }
        Some((exe, path, pid))
    }
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let out = &mut *(lp.0 as *mut Vec<WinInfo>);
    if !IsWindowVisible(hwnd).as_bool() {
        return TRUE;
    }
    if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
        if !owner.0.is_null() {
            return TRUE;
        }
    }
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if ex & WS_EX_TOOLWINDOW.0 != 0 {
        return TRUE;
    }
    if GetWindowTextLengthW(hwnd) == 0 {
        return TRUE;
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return TRUE;
    }
    let class = class_of(hwnd);
    if matches!(class.as_str(), "Progman" | "#32769" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return TRUE;
    }
    let Some((exe, path, pid)) = window_owner(hwnd) else { return TRUE };
    if exe == "explorer.exe" && class != "CabinetWClass" {
        return TRUE;
    }
    let aumid = if path.contains("\\WindowsApps\\") || path.contains("\\SystemApps\\") || exe == "systemsettings.exe" { process_aumid(pid) } else { None };
    let (inst, relaunch) = if browser::is_browser(&exe) { browser::window_info(&exe, hwnd) } else { (Inst::Any, None) };
    out.push(WinInfo { hwnd, exe, path, aumid, inst, relaunch });
    TRUE
}

/// Visible top-level app windows, front to back.
pub fn app_windows() -> Vec<WinInfo> {
    let mut v: Vec<WinInfo> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Visible frame of a window, without its invisible borders.
pub fn frame_of(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    r
}

/// Taskbar-like behaviour: focus the app's front window, or minimize it if already focused.
pub fn focus_app(wins: &[HWND]) {
    unsafe {
        let fg = GetForegroundWindow();
        if wins.contains(&fg) {
            if wins.len() > 1 {
                // Cycle to the backmost window of this app.
                let target = *wins.last().unwrap();
                crate::genie::open(target);
            } else {
                let _ = ShowWindow(fg, SW_MINIMIZE);
            }
            return;
        }
        crate::genie::open(wins[0]);
    }
}

pub unsafe fn bring_front(h: HWND) {
    if IsIconic(h).as_bool() {
        let _ = ShowWindow(h, SW_RESTORE);
    }
    if !SetForegroundWindow(h).as_bool() {
        // Foreground lock workaround: a synthetic Alt press grants us the right.
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        let _ = SetForegroundWindow(h);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

/// True if the foreground window covers the whole primary monitor (games, video, presentations).
pub fn foreground_fullscreen(own: &[HWND]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || own.contains(&fg) {
            return false;
        }
        let class = class_of(fg);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "#32769") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() || mi.dwFlags & MONITORINFOF_PRIMARY == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Visible frame (without the invisible resize borders) of the foreground app window.
/// Falls back to the topmost visible app window when the desktop or shell has focus.
pub fn foreground_rect(own: &[HWND]) -> Option<RECT> {
    unsafe {
        let fg = GetForegroundWindow();
        if let Some(r) = app_window_rect(fg, own) {
            return Some(r);
        }
        let mut h = GetTopWindow(None).unwrap_or_default();
        let mut n = 0;
        while !h.0.is_null() && n < 5000 {
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & (WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0) == 0 {
                let class = class_of(h);
                if matches!(class.as_str(), "Progman" | "#32769" | "WorkerW") {
                    return None; // reached the desktop: nothing covers it
                }
                if GetWindowTextLengthW(h) > 0 {
                    if let Some(r) = app_window_rect(h, own) {
                        return Some(r);
                    }
                }
            }
            h = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
            n += 1;
        }
        None
    }
}

fn app_window_rect(fg: HWND, own: &[HWND]) -> Option<RECT> {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    unsafe {
        if fg.0.is_null() || own.contains(&fg) || IsIconic(fg).as_bool() || !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let class = class_of(fg);
        if matches!(
            class.as_str(),
            "Progman" | "#32769" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow"
        ) {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(fg, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(fg, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            GetWindowRect(fg, &mut r).ok()?;
        }
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }
}

// ---------------------------------------------------------------- screen

pub struct Screen {
    pub s: f32,
    pub mon: RECT,
    pub work: RECT,
}

pub fn screen() -> Screen {
    unsafe {
        let mon = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        };
        let mut work = mon;
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let dpi = windows::Win32::UI::HiDpi::GetDpiForSystem();
        Screen { s: (dpi as f32 / 96.0).max(1.0), mon, work }
    }
}

// ---------------------------------------------------------------- icons

pub fn load_icon(path: &str, size: i32, allow_thumbnail: bool) -> Option<Pixmap> {
    let p = HSTRING::from(expand_env(path));
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(pc(&p), None).ok()?;
        let flags = if allow_thumbnail { SIIGBF_BIGGERSIZEOK } else { SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY };
        let hbmp = factory.GetImage(SIZE { cx: size, cy: size }, flags).ok()?;
        let pm = hbitmap_to_pixmap(hbmp);
        let _ = DeleteObject(hbmp);
        if size > 48 && pm.as_ref().is_some_and(framed) {
            // The app has small icons only: take that one as it is.
            return load_icon(path, 48, allow_thumbnail).or(pm);
        }
        pm
    }
}

/// Explorer's preview picture of a file; None if there is only an icon.
pub fn thumbnail(path: &str, size: i32) -> Option<Pixmap> {
    let p = HSTRING::from(path);
    unsafe {
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(pc(&p), None).ok()?;
        let hbmp = factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).ok()?;
        let pm = hbitmap_to_pixmap(hbmp);
        let _ = DeleteObject(hbmp);
        pm
    }
}

/// Currency of this PC's region, like "IDR".
pub fn home_currency() -> String {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SINTLSYMBOL};
    let mut b = [0u16; 16];
    let n = unsafe { GetLocaleInfoEx(None, LOCALE_SINTLSYMBOL, Some(&mut b)) };
    let s = String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    if s.len() == 3 { s } else { "USD".into() }
}

/// The user's Pictures folder.
pub fn pictures() -> Option<std::path::PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(std::path::PathBuf::from)
    }
}

/// Windows puts icons that are too small for the requested size in the middle of an empty
/// square with a thin frame: something along all four edges, then nothing, then the icon.
pub fn framed(pm: &Pixmap) -> bool {
    let (w, h) = (pm.width(), pm.height());
    if w != h || w < 48 {
        return false;
    }
    let (rim, gap) = ((w * 7).div_ceil(100), w / 5);
    let d = pm.data();
    let mut sides = [false; 4];
    for y in 0..h {
        for x in 0..w {
            let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            if edge >= gap || d[((y * w + x) * 4 + 3) as usize] == 0 {
                continue;
            }
            if edge >= rim {
                return false;
            }
            for (s, e) in sides.iter_mut().zip([x, y, w - 1 - x, h - 1 - y]) {
                *s |= e == edge;
            }
        }
    }
    sides.iter().all(|s| *s)
}

unsafe fn hbitmap_to_pixmap(hbmp: HBITMAP) -> Option<Pixmap> {
    let mut bm = BITMAP::default();
    if GetObjectW(hbmp, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let lines = GetDIBits(dc, hbmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut bmi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if lines == 0 {
        return None;
    }
    let has_alpha = buf.chunks_exact(4).any(|p| p[3] != 0);
    pixmap_from_bgra(&buf, w as u32, h as u32, !has_alpha)
}

/// The icon a window shows in its title bar: last resort when the file has none.
pub fn window_icon(hwnd: HWND) -> Option<Pixmap> {
    unsafe {
        let mut r = 0usize;
        for kind in [ICON_BIG, ICON_SMALL2] {
            SendMessageTimeoutW(hwnd, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut r));
            if r != 0 {
                break;
            }
        }
        if r == 0 {
            r = class_icon(hwnd);
        }
        if r == 0 {
            return None;
        }
        icon_pixmap(HICON(r as *mut c_void))
    }
}

pub fn icon_pixmap(h: HICON) -> Option<Pixmap> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(h, &mut info).ok()?;
        let pm = if info.hbmColor.is_invalid() { None } else { hbitmap_to_pixmap(info.hbmColor) };
        let _ = DeleteObject(info.hbmColor);
        let _ = DeleteObject(info.hbmMask);
        pm
    }
}

unsafe fn class_icon(hwnd: HWND) -> usize {
    #[cfg(target_pointer_width = "64")]
    return GetClassLongPtrW(hwnd, GCLP_HICON);
    #[cfg(not(target_pointer_width = "64"))]
    return GetClassLongW(hwnd, GCLP_HICON) as usize;
}

unsafe fn display_name(i: &IShellItem, kind: SIGDN) -> Option<String> {
    let p = i.GetDisplayName(kind).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

/// (name, AppUserModelID, shortcut target) of every app in the Applications folder.
pub fn apps_folder() -> Vec<(String, String, Option<String>)> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
    let mut out = Vec::new();
    unsafe {
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return out };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut one = [None];
            if items.Next(&mut one, None).is_err() {
                break;
            }
            let Some(i) = one[0].take() else { break };
            let (Some(name), Some(id)) = (display_name(&i, SIGDN_NORMALDISPLAY), display_name(&i, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let target = i.cast::<IShellItem2>().ok().and_then(|i| {
                let p = i.GetString(&PKEY_Link_TargetParsingPath).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const c_void));
                s
            });
            out.push((name, id, target.filter(|t| !t.is_empty())));
        }
    }
    out
}

/// Name Windows shows for an app id.
pub fn app_name(aumid: &str) -> Option<String> {
    unsafe {
        let p = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
        let i: IShellItem = SHCreateItemFromParsingName(pc(&p), None).ok()?;
        display_name(&i, SIGDN_NORMALDISPLAY)
    }
}

/// `...\WindowsApps\Vendor.App_1.2.3.0_x64__hash\App.exe` moves with every update and often has
/// no icon of its own: the package family (`Vendor.App_hash`) is what lasts.
pub fn package_family(path: &str) -> Option<String> {
    let dir = path.split_once("\\WindowsApps\\")?.1.split('\\').next()?;
    let (name, rest) = dir.split_once('_')?;
    let hash = rest.rsplit_once("__").map(|x| x.1).or_else(|| rest.rsplit_once('_').map(|x| x.1))?;
    (!name.is_empty() && !hash.is_empty()).then(|| format!("{name}_{hash}"))
}

pub fn clipboard_text() -> Option<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let s = std::slice::from_raw_parts(p, GlobalSize(g) / 2);
            let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            let t = String::from_utf16_lossy(&s[..n]);
            let _ = GlobalUnlock(g);
            Some(t)
        });
        let _ = CloseClipboard();
        text
    }
}

pub fn set_clipboard_text(t: &str) {
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let v: Vec<u16> = t.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(v.as_ptr(), p, v.len());
                let _ = GlobalUnlock(g);
                // The clipboard owns the memory from here.
                let _ = SetClipboardData(13, HANDLE(g.0));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Paths of a WM_DROPFILES message.
pub fn dropped(drop: HDROP) -> Vec<String> {
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, None);
        let v = (0..n)
            .map(|i| {
                let mut buf = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                String::from_utf16_lossy(&buf[..len])
            })
            .collect();
        DragFinish(drop);
        v
    }
}

/// Drag a file from our window to another app. Returns when the button is released.
pub fn drag_file(hwnd: HWND, path: &str) {
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};
    unsafe {
        let p = HSTRING::from(path);
        let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(pc(&p), None) else { return };
        if let Ok(d) = i.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) {
            let _ = SHDoDragDrop(hwnd, &d, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
        }
    }
}

/// Arguments stored in a .lnk shortcut.
pub fn lnk_args(path: &str) -> String {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return String::new() };
        let p = HSTRING::from(path);
        let mut buf = [0u16; 1024];
        if link.cast::<IPersistFile>().and_then(|f| f.Load(pc(&p), STGM_READ)).is_err() || link.GetArguments(&mut buf).is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)])
    }
}

/// Resolve a .lnk shortcut to its target path.
pub fn resolve_lnk(path: &str) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let p = HSTRING::from(path);
        pf.Load(pc(&p), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        if n == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

// ---------------------------------------------------------------- power & time

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: s.BatteryLifePercent, charging: s.ACLineStatus == 1 })
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Clock {
    pub h: u16,
    pub m: u16,
    pub wday: u16,
    pub day: u16,
    pub month: u16,
    pub year: u16,
    pub sec: u16,
}

pub fn clock() -> Clock {
    let t = unsafe { GetLocalTime() };
    Clock { h: t.wHour, m: t.wMinute, wday: t.wDayOfWeek, day: t.wDay, month: t.wMonth, year: t.wYear, sec: t.wSecond }
}

impl Clock {
    pub fn hm(&self) -> String {
        format!("{:02}:{:02}", self.h, self.m)
    }
    pub fn date(&self) -> String {
        const D: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!(
            "{}, {} {}",
            D[(self.wday as usize).min(6)],
            self.day,
            M[(self.month as usize).clamp(1, 12) - 1]
        )
    }
}

pub fn lock_screen() {
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

// ---------------------------------------------------------------- theme

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// The Windows mode (taskbar, Start) decides, since MacWin replaces exactly those parts.
pub fn is_dark() -> bool {
    light_flag(w!("SystemUsesLightTheme")).or_else(|| light_flag(w!("AppsUseLightTheme"))) == Some(false)
}

/// Names of the virtual desktops and the index of the current one.
pub fn virtual_desktops() -> (Vec<String>, usize) {
    let key = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
    let read = |sub: &str, name: &str, kind| {
        let (k, n) = (HSTRING::from(format!("{key}{sub}")), HSTRING::from(name));
        let mut buf = vec![0u8; 4096];
        let mut size = buf.len() as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, pc(&k), pc(&n), kind, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)) };
        r.is_ok().then(|| {
            buf.truncate(size as usize);
            buf
        })
    };
    let all = read("", "VirtualDesktopIDs", RRF_RT_REG_BINARY).unwrap_or_default();
    let current = read("", "CurrentVirtualDesktop", RRF_RT_REG_BINARY).unwrap_or_default();
    let ids: Vec<&[u8]> = all.chunks_exact(16).collect();
    let names = ids.iter().enumerate().map(|(i, id)| {
        let sub = format!("\\Desktops\\{{{}}}", guid_text(id));
        let own = read(&sub, "Name", RRF_RT_REG_SZ).map(|b| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).trim_end_matches('\0').to_string());
        own.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Desktop {}", i + 1))
    });
    let names: Vec<String> = names.collect();
    let at = ids.iter().position(|id| *id == current.as_slice()).unwrap_or(0);
    if names.is_empty() { (vec!["Desktop 1".into()], 0) } else { (names, at) }
}

/// A GUID as stored in memory, written as the registry names it.
fn guid_text(b: &[u8]) -> String {
    let h = |i: &[usize]| i.iter().map(|&i| format!("{:02X}", b[i])).collect::<String>();
    format!("{}-{}-{}-{}-{}", h(&[3, 2, 1, 0]), h(&[5, 4]), h(&[7, 6]), h(&[8, 9]), h(&[10, 11, 12, 13, 14, 15]))
}

fn light_flag(name: PCWSTR) -> Option<bool> {
    let mut v: u32 = 1;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(v != 0)
}

pub fn set_dark(dark: bool) {
    let v: u32 = if dark { 0 } else { 1 };
    unsafe {
        for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                name,
                REG_DWORD.0,
                Some(&v as *const u32 as *const c_void),
                4,
            );
        }
        let msg = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(msg.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

// ---------------------------------------------------------------- app names

thread_local! {
    static NAMES: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default();
}

/// Friendly app name from the executable's version info (FileDescription).
pub fn app_display_name(path: &str) -> String {
    if let Some(n) = NAMES.with(|c| c.borrow().get(path).cloned()) {
        return n;
    }
    let name = version_description(path).unwrap_or_else(|| {
        let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut c = stem.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    });
    let name = match file_name_lower(path).as_str() {
        "explorer.exe" => "File Explorer".to_string(),
        "windowsterminal.exe" => "Terminal".to_string(),
        "code.exe" => "Visual Studio Code".to_string(),
        _ => name,
    };
    NAMES.with(|c| c.borrow_mut().insert(path.to_string(), name.clone()));
    name
}

fn version_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    unsafe {
        let p = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(pc(&p), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(pc(&p), 0, size, buf.as_mut_ptr() as *mut c_void).ok()?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(buf.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool()
            || len < 4
        {
            return None;
        }
        let lang = *(ptr as *const u16);
        let cp = *(ptr as *const u16).add(1);
        let q = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
        if !VerQueryValueW(buf.as_ptr() as *const c_void, pc(&q), &mut ptr, &mut len).as_bool() || len <= 1 {
            return None;
        }
        let s = std::slice::from_raw_parts(ptr as *const u16, (len - 1) as usize);
        let name = String::from_utf16_lossy(s).trim().trim_end_matches('\0').to_string();
        (!name.is_empty()).then_some(name)
    }
}

// ---------------------------------------------------------------- input

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let ext = matches!(vk, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if ext {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Press `mods` + `key` and release them.
pub fn send_keys(mods: &[VIRTUAL_KEY], key: VIRTUAL_KEY) {
    let mut v: Vec<INPUT> = mods.iter().map(|m| key_input(*m, false)).collect();
    v.push(key_input(key, false));
    v.push(key_input(key, true));
    v.extend(mods.iter().rev().map(|m| key_input(*m, true)));
    unsafe {
        SendInput(&v, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Give focus back to `target`, then send a shortcut to it.
pub fn send_keys_to(target: HWND, mods: &[VIRTUAL_KEY], key: VIRTUAL_KEY) {
    unsafe {
        if !target.0.is_null() {
            bring_front(target);
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
    }
    send_keys(mods, key);
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn close_window(h: HWND) {
    unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn minimize(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_MINIMIZE);
    }
}

pub fn toggle_maximize(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

// ---------------------------------------------------------------- stats

#[derive(Default)]
pub struct CpuMeter {
    idle: u64,
    total: u64,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

impl CpuMeter {
    /// CPU usage 0..1 since the previous call.
    pub fn sample(&mut self) -> f32 {
        let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe {
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_err() {
                return 0.0;
            }
        }
        let idle = ft(i);
        let total = ft(k) + ft(u);
        let (di, dt) = (idle.saturating_sub(self.idle), total.saturating_sub(self.total));
        self.idle = idle;
        self.total = total;
        if dt == 0 {
            0.0
        } else {
            (1.0 - di as f32 / dt as f32).clamp(0.0, 1.0)
        }
    }
}

/// (used fraction, used GB, total GB)
pub fn memory() -> (f32, f32, f32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        if GlobalMemoryStatusEx(&mut m).is_err() {
            return (0.0, 0.0, 0.0);
        }
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total = m.ullTotalPhys as f32 / gb;
    let used = (m.ullTotalPhys - m.ullAvailPhys) as f32 / gb;
    (m.dwMemoryLoad as f32 / 100.0, used, total)
}

// ---------------------------------------------------------------- power

pub fn sleep_pc() {
    unsafe {
        let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
    }
}

/// `reopen`: let Windows restart the apps that registered for it.
pub fn restart_pc(reopen: bool) {
    shell_open("shutdown.exe", if reopen { "/g /t 0" } else { "/r /t 0" }, None);
}

pub fn shutdown_pc(reopen: bool) {
    shell_open("shutdown.exe", if reopen { "/sg /t 0" } else { "/s /t 0" }, None);
}

pub fn log_out() {
    shell_open("shutdown.exe", "/l", None);
}

pub fn empty_recycle_bin() {
    unsafe {
        let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION);
    }
}

// ---------------------------------------------------------------- start with Windows

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn autostart() -> bool {
    if crate::store::packaged() {
        return crate::store::autostart();
    }
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("MacWin"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_autostart(on: bool) {
    if crate::store::packaged() {
        return crate::store::set_autostart(on);
    }
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("MacWin"), REG_SZ.0, Some(v.as_ptr() as *const c_void), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("MacWin"));
        }
    }
}

// ---------------------------------------------------------------- about

fn reg_string(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut size = std::mem::size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)).ok().ok()?;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..n]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Computer name first, then label/value pairs for "About This PC".
pub fn pc_info() -> Vec<(&'static str, String)> {
    const NT: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    const BIOS: PCWSTR = w!("HARDWARE\\DESCRIPTION\\System\\BIOS");
    let build = reg_string(NT, w!("CurrentBuild")).unwrap_or_default();
    // Windows 11 still calls itself 10 in ProductName; the build number tells them apart.
    let mut os = reg_string(NT, w!("ProductName")).unwrap_or_else(|| "Windows".into());
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        os = os.replace("Windows 10", "Windows 11");
    }
    let mut v = vec![("Name", std::env::var("COMPUTERNAME").unwrap_or_else(|_| "This PC".into()))];
    if let Some(m) = reg_string(BIOS, w!("SystemProductName")) {
        v.push(("Model", m));
    }
    if let Some(c) = reg_string(w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), w!("ProcessorNameString")) {
        v.push(("Processor", c));
    }
    v.push(("Memory", format!("{:.0} GB", memory().2)));
    v.push(("Windows", os));
    let ver = reg_string(NT, w!("DisplayVersion")).unwrap_or_default();
    v.push(("Version", format!("{ver} ({build})").trim().to_string()));
    v
}

/// Local offset from UTC in hours.
pub fn utc_offset() -> f64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut t = TIME_ZONE_INFORMATION::default();
    let r = unsafe { GetTimeZoneInformation(&mut t) };
    // 2 = daylight saving time is active
    let extra = if r == 2 { t.DaylightBias } else { t.StandardBias };
    -(t.Bias + extra) as f64 / 60.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_families() {
        let f = package_family(r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.2546.3.0_x64__cv1g1gvanyjgm\WhatsApp.exe");
        assert_eq!(f.as_deref(), Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"));
        assert_eq!(package_family(r"C:\Program Files\Foo\foo.exe"), None);
    }
}
