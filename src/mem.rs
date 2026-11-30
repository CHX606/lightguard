use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MemInfo {
    pub total_mb: u64,
    pub available_mb: u64,
    pub used_mb: u64,
    pub cached_mb: u64,
    pub swap_total_mb: u64,
    pub swap_free_mb: u64,
    pub swap_used_mb: u64,
    pub swap_pct: f64,
    pub committed_mb: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub mem: MemInfo,
    pub psi_mem_some: f64,
    pub psi_mem_full: f64,
    pub psi_cpu_some: f64,
    pub temp_c: f64,
    pub disk_used_pct: f64,
    pub load1: f64,
}

pub fn parse_meminfo(text: &str) -> MemInfo {
    let mut m = MemInfo::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = match parts.next() {
            Some(k) => k,
            None => continue,
        };
        let value = match parts.next().and_then(|v| v.parse::<u64>().ok()) {
            Some(v) => v / 1024,
            None => continue,
        };
        match key {
            "MemTotal:" => m.total_mb = value,
            "MemAvailable:" => m.available_mb = value,
            "Cached:" => m.cached_mb = value,
            "SwapTotal:" => m.swap_total_mb = value,
            "SwapFree:" => m.swap_free_mb = value,
            "Committed_AS:" => m.committed_mb = value,
            _ => {}
        }
    }
    m.used_mb = m.total_mb.saturating_sub(m.available_mb);
    m.swap_used_mb = m.swap_total_mb.saturating_sub(m.swap_free_mb);
    m.swap_pct = if m.swap_total_mb > 0 {
        m.swap_used_mb as f64 * 100.0 / m.swap_total_mb as f64
    } else {
        0.0
    };
    m
}

fn pressure_avg10(line: &str) -> f64 {
    for token in line.split_whitespace() {
        if let Some(value) = token.strip_prefix("avg10=") {
            return value.parse::<f64>().unwrap_or(0.0);
        }
    }
    0.0
}

pub fn parse_pressure(text: &str) -> (f64, f64) {
    let mut some = 0.0;
    let mut full = 0.0;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("some ") {
            some = pressure_avg10(rest);
        } else if let Some(rest) = line.strip_prefix("full ") {
            full = pressure_avg10(rest);
        }
    }
    (some, full)
}

fn read_pressure(path: &str) -> (f64, f64) {
    parse_pressure(&fs::read_to_string(path).unwrap_or_default())
}

fn disk_used_pct() -> f64 {
    unsafe {
        let root = match CString::new("/") {
            Ok(v) => v,
            Err(_) => return 0.0,
        };
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(root.as_ptr(), &mut stat) != 0 {
            return 0.0;
        }
        let total = stat.f_blocks as f64 * stat.f_frsize as f64;
        let free = stat.f_bfree as f64 * stat.f_frsize as f64;
        if total > 0.0 {
            (total - free) * 100.0 / total
        } else {
            0.0
        }
    }
}

fn max_temp_c() -> f64 {
    let mut max: f64 = 0.0;
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let path = entry.path().join("temp");
            if let Ok(text) = fs::read_to_string(path) {
                if let Ok(milli) = text.trim().parse::<f64>() {
                    max = max.max(milli / 1000.0);
                }
            }
        }
    }
    max
}

pub fn snapshot() -> Snapshot {
    let mem = parse_meminfo(&fs::read_to_string("/proc/meminfo").unwrap_or_default());
    let (psi_mem_some, psi_mem_full) = read_pressure("/proc/pressure/memory");
    let (psi_cpu_some, _) = read_pressure("/proc/pressure/cpu");
    let load1 = fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())
        })
        .unwrap_or(0.0);
    Snapshot {
        mem,
        psi_mem_some,
        psi_mem_full,
        psi_cpu_some,
        temp_c: max_temp_c(),
        disk_used_pct: disk_used_pct(),
        load1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meminfo() {
        let text = "MemTotal:        7366068 kB\nMemAvailable:    2106288 kB\nCached:          1923184 kB\nSwapTotal:       4194300 kB\nSwapFree:          39532 kB\nCommitted_AS:   58037664 kB\n";
        let m = parse_meminfo(text);
        assert_eq!(m.total_mb, 7193);
        assert_eq!(m.available_mb, 2056);
        assert_eq!(m.swap_used_mb, m.swap_total_mb - m.swap_free_mb);
        assert!(m.swap_pct > 99.0);
    }

    #[test]
    fn parses_pressure() {
        let text = "some avg10=1.47 avg60=1.18 avg300=1.55 total=433525883\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n";
        assert_eq!(parse_pressure(text), (1.47, 0.0));
    }
}
