//! CPU, memory, network speed and disk space, sampled once a second on a thread of its own.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

use crate::util;

/// Samples kept for the graphs.
pub const PAST: usize = 60;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Sample {
    /// 0..1
    pub cpu: f32,
    pub ram: f32,
    /// Bytes per second.
    pub down: f32,
    pub up: f32,
}

#[derive(Clone, Default)]
pub struct Load {
    pub now: Sample,
    pub ram_used: f32,
    pub ram_total: f32,
    /// Windows drive, in GB.
    pub disk_free: f32,
    pub disk_total: f32,
    /// Oldest first.
    pub past: VecDeque<Sample>,
}

impl Load {
    fn push(&mut self, s: Sample) {
        self.now = s;
        self.past.push_back(s);
        while self.past.len() > PAST {
            self.past.pop_front();
        }
    }
}

/// Bytes received and sent by the network cards since they came up.
fn traffic() -> Option<(u64, u64)> {
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // Real cards only (bit 0) and not the filters stacked on them (bit 1), or bytes count twice.
        let sum = rows
            .iter()
            .filter(|r| r.OperStatus == IfOperStatusUp && r.InterfaceAndOperStatusFlags._bitfield & 3 == 1)
            .fold((0u64, 0u64), |a, r| (a.0.wrapping_add(r.InOctets), a.1.wrapping_add(r.OutOctets)));
        FreeMibTable(t as *const _);
        Some(sum)
    }
}

/// Bytes per second; a counter that went back (card unplugged) counts as no traffic.
fn rate(old: u64, new: u64, secs: f32) -> f32 {
    new.saturating_sub(old) as f32 / secs.max(0.1)
}

fn disk() -> (f32, f32) {
    let (mut free, mut total) = (0u64, 0u64);
    let gb = 1024.0 * 1024.0 * 1024.0;
    unsafe {
        let _ = GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut total), None);
    }
    (free as f32 / gb, total as f32 / gb)
}

pub fn spawn() -> Arc<Mutex<Load>> {
    let load = Arc::new(Mutex::new(Load::default()));
    let out = load.clone();
    std::thread::spawn(move || {
        let mut cpu = util::CpuMeter::default();
        cpu.sample();
        let mut last = (traffic(), Instant::now());
        for i in 0u32.. {
            std::thread::sleep(Duration::from_secs(1));
            let (net, at) = (traffic(), Instant::now());
            let secs = (at - last.1).as_secs_f32();
            let (down, up) = match (last.0, net) {
                (Some(a), Some(b)) => (rate(a.0, b.0, secs), rate(a.1, b.1, secs)),
                _ => (0.0, 0.0),
            };
            last = (net, at);
            let (ram, used, total) = util::memory();
            let s = Sample { cpu: cpu.sample(), ram, down, up };
            let d = (i % 30 == 0).then(disk);
            let mut l = out.lock().unwrap();
            l.push(s);
            (l.ram_used, l.ram_total) = (used, total);
            if let Some(d) = d {
                (l.disk_free, l.disk_total) = d;
            }
        }
    });
    load
}

/// "0 KB/s", "85 KB/s", "1.2 MB/s"
pub fn speed(b: f32) -> String {
    let kb = b / 1024.0;
    if kb < 999.5 {
        format!("{kb:.0} KB/s")
    } else if kb < 10.0 * 1024.0 {
        format!("{:.1} MB/s", kb / 1024.0)
    } else if kb < 999.5 * 1024.0 {
        format!("{:.0} MB/s", kb / 1024.0)
    } else {
        format!("{:.1} GB/s", kb / 1024.0 / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds() {
        assert_eq!(speed(0.0), "0 KB/s");
        assert_eq!(speed(85.0 * 1024.0), "85 KB/s");
        assert_eq!(speed(1023.0 * 1024.0), "1.0 MB/s");
        assert_eq!(speed(1.25 * 1024.0 * 1024.0), "1.2 MB/s");
        assert_eq!(speed(120.0 * 1024.0 * 1024.0), "120 MB/s");
        assert_eq!(rate(1000, 3000, 2.0), 1000.0);
        assert_eq!(rate(3000, 10, 1.0), 0.0);
    }

    #[test]
    fn history_is_limited() {
        let mut l = Load::default();
        for i in 0..100 {
            l.push(Sample { down: i as f32, ..Default::default() });
        }
        assert_eq!((l.past.len(), l.past[0].down, l.now.down), (PAST, 40.0, 99.0));
    }
}
