use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcInfo {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub name: String,
    pub cmd: String,
    pub rss_mb: u64,
    pub swap_mb: u64,
    pub state: char,
    pub is_root: bool,
    pub cgroup: String,
}

pub fn parse_statm(text: &str) -> Option<u64> {
    let fields: Vec<&str> = text.split_whitespace().collect();
    if fields.len() < 2 {
        return None;
    }
    let pages = fields[1].parse::<u64>().ok()?;
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 };
    Some(pages.saturating_mul(page_size) / (1024 * 1024))
}

pub fn parse_kb_mb(value: &str) -> u64 {
    value
        .split_whitespace()
        .next()
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

pub fn parse_status(text: &str) -> (String, char, i32, u32, u64) {
    let mut name = String::new();
    let mut state = '?';
    let mut ppid = 0;
    let mut uid = 0;
    let mut swap_mb = 0;
    for line in text.lines() {
        let (key, value) = match line.split_once(':') {
            Some(v) => v,
            None => continue,
        };
        let value = value.trim();
        match key {
            "Name" => name = value.to_string(),
            "State" => state = value.chars().next().unwrap_or('?'),
            "PPid" => ppid = value.parse::<i32>().unwrap_or(0),
            "Uid" => {
                uid = value
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            }
            "VmSwap" => swap_mb = parse_kb_mb(value),
            _ => {}
        }
    }
    (name, state, ppid, uid, swap_mb)
}

pub fn basename(cmd: &str) -> String {
    let first = cmd.split_whitespace().next().unwrap_or("");
    first.rsplit('/').next().unwrap_or(first).to_string()
}

pub fn list() -> Vec<ProcInfo> {
    let mut result = Vec::new();
    let entries = match fs::read_dir("/proc") {
        Ok(v) => v,
        Err(_) => return result,
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        let pid = match file_name.parse::<i32>() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let statm = match fs::read_to_string(format!("/proc/{}/statm", pid)) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let rss_mb = match parse_statm(&statm) {
            Some(v) => v,
            None => continue,
        };
        let status = fs::read_to_string(format!("/proc/{}/status", pid)).unwrap_or_default();
        let (mut name, state, ppid, uid, swap_mb) = parse_status(&status);
        let cgroup = fs::read_to_string(format!("/proc/{}/cgroup", pid)).unwrap_or_default();
        let cmd_raw = fs::read(format!("/proc/{}/cmdline", pid)).unwrap_or_default();
        let mut cmd = String::from_utf8_lossy(&cmd_raw)
            .split('\0')
            .filter(|s| !s.is_empty())
            .collect::<Vec<&str>>()
            .join(" ");
        if cmd.len() > 240 {
            cmd.truncate(240);
        }
        if name.is_empty() {
            name = basename(&cmd);
        }
        result.push(ProcInfo {
            pid,
            ppid,
            uid,
            name,
            cmd,
            rss_mb,
            swap_mb,
            state,
            is_root: uid == 0,
            cgroup,
        });
    }
    result.sort_by_key(|a| std::cmp::Reverse(a.rss_mb));
    result
}

pub fn basename_of(proc: &ProcInfo) -> String {
    basename(&proc.cmd)
}

pub fn is_protected(proc: &ProcInfo, protected: &[String]) -> bool {
    let base = basename_of(proc);
    let haystack = format!("{} {}", proc.name, base).to_lowercase();
    protected
        .iter()
        .any(|p| !p.is_empty() && haystack.contains(&p.to_lowercase()))
}

pub fn duplicates(procs: &[ProcInfo], min_count: usize) -> Vec<String> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for proc in procs {
        if proc.uid != unsafe { libc::getuid() } {
            continue;
        }
        *counts.entry(basename_of(proc)).or_insert(0) += 1;
    }
    let mut names: Vec<String> = counts
        .into_iter()
        .filter(|(key, count)| {
            *count >= min_count && !key.is_empty() && !name_is_system(key.as_str())
        })
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names
}

fn name_is_system(name: &str) -> bool {
    matches!(
        name,
        "systemd"
            | "gjs"
            | "python3"
            | "node"
            | "dbus-daemon"
            | "sh"
            | "bash"
            | "cat"
            | "sleep"
            | "bwrap"
            | "docker-init"
            | "chrome_crashpad_handler"
    )
}

pub fn terminate(pid: i32) -> Result<(), String> {
    if pid <= 1 || pid == std::process::id() as i32 {
        return Err("refusing to signal a critical pid".to_string());
    }
    let result = unsafe { libc::kill(pid, libc::SIGTERM) };
    if result == 0 {
        Ok(())
    } else {
        Err(format!(
            "kill failed with errno {}",
            std::io::Error::last_os_error()
        ))
    }
}

pub fn renice(pid: i32, nice: i32) -> Result<(), String> {
    let result = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as u32, nice) };
    if result == 0 {
        Ok(())
    } else {
        Err(format!(
            "renice failed with errno {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_statm() {
        assert_eq!(parse_statm("100 300 120 10 20 30 0"), Some(1));
    }

    #[test]
    fn parses_status() {
        let text = "Name:\topencode\nState:\tS (sleeping)\nPPid:\t1000\nUid:\t1000\t1000\t1000\t1000\nVmSwap:\t74880 kB\n";
        let (name, state, ppid, uid, swap_mb) = parse_status(text);
        assert_eq!(name, "opencode");
        assert_eq!(state, 'S');
        assert_eq!(ppid, 1000);
        assert_eq!(uid, 1000);
        assert_eq!(swap_mb, 73);
    }
}
