//! Brightness of every screen: laptop panels through WMI, monitors on HDMI, DisplayPort or
//! DVI through DDC/CI, the control channel in the video cable. Both are slow (up to seconds
//! when a monitor doesn't answer), so they live on a thread of their own.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::wmi;

/// DDC/CI code for brightness.
const VCP_BRIGHTNESS: u8 = 0x10;

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub name: String,
    /// 0..1
    pub level: f32,
}

enum Cmd {
    Set(usize, f32),
    Refresh,
}

pub struct Bright {
    list: Arc<Mutex<Vec<Display>>>,
    tx: Sender<Cmd>,
}

impl Bright {
    pub fn spawn() -> Bright {
        let list = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel();
        let l = list.clone();
        std::thread::spawn(move || worker(l, rx));
        Bright { list, tx }
    }

    /// The screens that can be dimmed.
    pub fn get(&self) -> Vec<Display> {
        self.list.lock().unwrap().clone()
    }

    pub fn set(&self, i: usize, v: f32) {
        let _ = self.tx.send(Cmd::Set(i, v.clamp(0.0, 1.0)));
    }

    /// Look again: a monitor was plugged in or changed with its own buttons.
    pub fn refresh(&self) {
        let _ = self.tx.send(Cmd::Refresh);
    }
}

enum Port {
    Laptop,
    /// Monitor handle and the value it calls full brightness.
    Ddc(HANDLE, u32),
}

struct Dev {
    name: String,
    level: f32,
    port: Port,
}

impl Dev {
    fn set(&self, v: f32) {
        match self.port {
            Port::Laptop => {
                let _ = wmi::set_brightness(v);
            }
            Port::Ddc(h, max) => {
                // Monitors miss a command now and then.
                for _ in 0..3 {
                    if unsafe { SetVCPFeature(h, VCP_BRIGHTNESS, (v * max as f32).round() as u32) } != 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        if let Port::Ddc(h, _) = self.port {
            unsafe {
                let _ = DestroyPhysicalMonitor(h);
            }
        }
    }
}

fn worker(list: Arc<Mutex<Vec<Display>>>, rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let publish = |d: &[Dev]| *list.lock().unwrap() = d.iter().map(|d| Display { name: d.name.clone(), level: d.level }).collect();
    let mut devs = scan();
    publish(&devs);
    loop {
        match rx.recv_timeout(Duration::from_secs(8)) {
            Ok(first) => {
                // While a slider moves only its last value matters.
                let (sets, refresh) = latest(std::iter::once(first).chain(rx.try_iter()));
                for (i, v) in &sets {
                    if let Some(d) = devs.get_mut(*i) {
                        d.level = *v;
                    }
                }
                publish(&devs);
                for (i, v) in sets {
                    if let Some(d) = devs.get(i) {
                        d.set(v);
                    }
                }
                if refresh {
                    devs.clear(); // close the old handles first
                    devs = scan();
                    publish(&devs);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // Laptops have brightness keys. Asking monitors all the time makes some flicker.
                if let Some(d) = devs.iter_mut().find(|d| matches!(d.port, Port::Laptop)) {
                    if let Some(v) = wmi::brightness() {
                        d.level = v;
                        publish(&devs);
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The last value for each screen, and whether to look for screens again.
fn latest(cmds: impl Iterator<Item = Cmd>) -> (Vec<(usize, f32)>, bool) {
    let (mut sets, mut refresh) = (Vec::<(usize, f32)>::new(), false);
    for c in cmds {
        match c {
            Cmd::Refresh => refresh = true,
            Cmd::Set(i, v) => match sets.iter_mut().find(|s| s.0 == i) {
                Some(s) => s.1 = v,
                None => sets.push((i, v)),
            },
        }
    }
    (sets, refresh)
}

/// (current, maximum), None if the monitor doesn't speak DDC/CI or has it switched off.
fn read(h: HANDLE) -> Option<(u32, u32)> {
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
        let (mut cur, mut max) = (0, 0);
        if unsafe { GetVCPFeatureAndVCPFeatureReply(h, VCP_BRIGHTNESS, None, &mut cur, Some(&mut max)) } != 0 && max > 0 {
            return Some((cur.min(max), max));
        }
    }
    None
}

fn scan() -> Vec<Dev> {
    let targets = targets();
    let mut out: Vec<Dev> = Vec::new();
    // A panel Windows can dim but didn't describe as built in.
    let mut unknown = false;
    let mut built_in = false;
    for (mon, gdi) in monitors() {
        let here: Vec<&Target> = targets.iter().filter(|t| t.gdi == gdi).collect();
        for (i, h) in handles(mon).into_iter().enumerate() {
            let t = here.get(i);
            let name = t.map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Display".into());
            let ddc = if t.is_some_and(|t| t.internal) { None } else { read(h) };
            match ddc {
                Some((cur, max)) => out.push(Dev { name, level: cur as f32 / max as f32, port: Port::Ddc(h, max) }),
                None => {
                    unknown |= t.is_none();
                    built_in |= t.is_some_and(|t| t.internal);
                    unsafe {
                        let _ = DestroyPhysicalMonitor(h);
                    }
                }
            }
        }
        built_in |= here.iter().any(|t| t.internal);
    }
    if built_in || unknown || out.is_empty() {
        if let Some(level) = wmi::brightness() {
            out.insert(0, Dev { name: "Built-in Display".into(), level, port: Port::Laptop });
        }
    }
    let names = unique(out.iter().map(|d| d.name.clone()).collect());
    out.iter_mut().zip(names).for_each(|(d, n)| d.name = n);
    out
}

/// Two monitors of the same model get numbers.
fn unique(names: Vec<String>) -> Vec<String> {
    (0..names.len())
        .map(|i| {
            let n = names[..i].iter().filter(|x| **x == names[i]).count();
            if n > 0 { format!("{} ({})", names[i], n + 1) } else { names[i].clone() }
        })
        .collect()
}

fn text(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n]).trim().to_string()
}

/// Every monitor with its GDI name (\\.\DISPLAY1), the primary one first.
fn monitors() -> Vec<(HMONITOR, String)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        (*(out.0 as *mut Vec<HMONITOR>)).push(m);
        TRUE
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    let mut out: Vec<(bool, HMONITOR, String)> = v
        .into_iter()
        .filter_map(|m| {
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            unsafe { GetMonitorInfoW(m, &mut i.monitorInfo) }.as_bool().then(|| (i.monitorInfo.rcMonitor.left == 0 && i.monitorInfo.rcMonitor.top == 0, m, text(&i.szDevice)))
        })
        .collect();
    out.sort_by_key(|x| !x.0);
    out.into_iter().map(|x| (x.1, x.2)).collect()
}

fn handles(m: HMONITOR) -> Vec<HANDLE> {
    unsafe {
        let mut n = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
            return vec![];
        }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, &mut v).is_err() {
            return vec![];
        }
        v.iter().map(|p| p.hPhysicalMonitor).collect()
    }
}

struct Target {
    gdi: String,
    name: String,
    internal: bool,
}

/// Names of the connected screens as their makers gave them.
fn targets() -> Vec<Target> {
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return vec![];
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return vec![];
        }
        paths.truncate(np as usize);
        paths
            .iter()
            .filter_map(|p| {
                let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                s.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                s.header.size = std::mem::size_of_val(&s) as u32;
                s.header.adapterId = p.sourceInfo.adapterId;
                s.header.id = p.sourceInfo.id;
                if DisplayConfigGetDeviceInfo(&mut s as *mut _ as *mut _) != 0 {
                    return None;
                }
                let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                t.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                t.header.size = std::mem::size_of_val(&t) as u32;
                t.header.adapterId = p.targetInfo.adapterId;
                t.header.id = p.targetInfo.id;
                let named = DisplayConfigGetDeviceInfo(&mut t as *mut _ as *mut _) == 0;
                let internal = matches!(
                    p.targetInfo.outputTechnology,
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                        | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                        | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
                        | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                );
                Some(Target { gdi: text(&s.viewGdiDeviceName), name: if named { text(&t.monitorFriendlyDeviceName) } else { String::new() }, internal })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_value_per_screen_counts() {
        let c = [Cmd::Set(0, 0.1), Cmd::Set(1, 0.5), Cmd::Refresh, Cmd::Set(0, 0.3)];
        assert_eq!(latest(c.into_iter()), (vec![(0, 0.3), (1, 0.5)], true));
    }

    #[test]
    fn twins_get_numbers() {
        let v = ["LG", "Dell", "LG", "LG"].map(String::from).to_vec();
        assert_eq!(unique(v), ["LG", "Dell", "LG (2)", "LG (3)"]);
    }

    /// Whatever screens the machine has: must not crash, and only sensible levels.
    #[test]
    fn scan_is_safe() {
        for d in scan() {
            assert!((0.0..=1.0).contains(&d.level) && !d.name.is_empty());
        }
    }
}
