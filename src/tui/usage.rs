use crate::docker::ContainerView;
use crate::procs::{basename_of, ProcInfo};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageKind {
    App,
    Container,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRow {
    pub id: String,
    pub label: String,
    pub kind: UsageKind,
    pub ram_mb: u64,
    pub swap_mb: u64,
    pub detail: String,
    pub note: String,
    pub badge: String,
}

impl UsageRow {
    pub fn total_mb(&self) -> u64 {
        self.ram_mb.saturating_add(self.swap_mb)
    }
}

fn badge_for(keep: bool, note: &str, total_mb: u64, swap_mb: u64) -> String {
    if keep || note.starts_with("Do not close") {
        "[KEEP]".to_string()
    } else if note.starts_with("Your app") {
        "[YOUR APP]".to_string()
    } else if total_mb >= 1500 || swap_mb >= 150 {
        "[WATCH]".to_string()
    } else {
        "[OK]".to_string()
    }
}

fn title_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn friendly(proc: &ProcInfo) -> (String, String, UsageKind, bool) {
    let base = basename_of(proc).to_lowercase();
    let haystack = format!("{} {}", proc.name, proc.cmd).to_lowercase();
    if haystack.contains("brave") || haystack.contains("chromium") {
        (
            "Brave browser".to_string(),
            "Keep while browsing".to_string(),
            UsageKind::App,
            false,
        )
    } else if haystack.contains("opencode") {
        (
            "OpenCode assistant".to_string(),
            "Keep while working".to_string(),
            UsageKind::App,
            true,
        )
    } else if haystack.contains("gnome-shell") || haystack.contains("gnome-session") {
        (
            "Desktop".to_string(),
            "Do not close".to_string(),
            UsageKind::System,
            true,
        )
    } else if haystack.contains("dockerd") || haystack.contains("containerd") {
        (
            "Docker engine".to_string(),
            "Keep for containers".to_string(),
            UsageKind::System,
            true,
        )
    } else if haystack.contains("ptyxis") || haystack.contains("gnome-terminal") {
        (
            "Terminal".to_string(),
            "Your app".to_string(),
            UsageKind::App,
            false,
        )
    } else if haystack.contains("lightguard") {
        (
            "Lightguard monitor".to_string(),
            "Do not close".to_string(),
            UsageKind::System,
            true,
        )
    } else if haystack.contains("firefox") {
        (
            "Firefox browser".to_string(),
            "Keep while browsing".to_string(),
            UsageKind::App,
            false,
        )
    } else if haystack.contains("n8n") {
        (
            "n8n service".to_string(),
            "Keep for automations".to_string(),
            UsageKind::App,
            false,
        )
    } else if proc.is_root {
        (
            "System service".to_string(),
            "Do not close".to_string(),
            UsageKind::System,
            true,
        )
    } else {
        (
            title_case(&base),
            "Your app".to_string(),
            UsageKind::App,
            false,
        )
    }
}

pub fn container_id_from_cgroup(cgroup: &str) -> Option<&str> {
    for line in cgroup.lines() {
        for part in line.split(',') {
            let Some((_, tail)) = part.rsplit_once("docker-") else {
                continue;
            };
            let id = tail.strip_suffix(".scope").unwrap_or(tail).trim();
            if id.len() >= 12 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Some(id);
            }
        }
    }
    None
}

fn container_row(view: &ContainerView) -> UsageRow {
    let total_mb = view.mem_mb.saturating_add(view.swap_mb);
    let note = if view.state == "running" {
        "Keep while in use"
    } else {
        "Idle container"
    };
    let badge = if total_mb >= 1500 || view.swap_mb >= 150 {
        "[WATCH]".to_string()
    } else {
        "[CONTAINER]".to_string()
    };
    UsageRow {
        id: format!("container:{}", view.id),
        label: view.name.clone(),
        kind: UsageKind::Container,
        ram_mb: view.mem_mb,
        swap_mb: view.swap_mb,
        detail: format!("{} | {}", view.image, view.status),
        note: note.to_string(),
        badge,
    }
}

pub fn rows(processes: &[ProcInfo], containers: &[ContainerView]) -> Vec<UsageRow> {
    let mut grouped: HashMap<String, UsageRow> = HashMap::new();
    let mut result: Vec<UsageRow> = containers.iter().map(container_row).collect();

    for proc in processes {
        if container_id_from_cgroup(&proc.cgroup).is_some() {
            continue;
        }
        let (label, note, kind, keep) = friendly(proc);
        let key = format!("{}:{}", kind as u8, label.to_lowercase());
        let entry = grouped.entry(key.clone()).or_insert_with(|| {
            let total_mb = proc.rss_mb.saturating_add(proc.swap_mb);
            UsageRow {
                id: key.clone(),
                label: label.clone(),
                kind,
                ram_mb: 0,
                swap_mb: 0,
                detail: String::new(),
                note: note.clone(),
                badge: badge_for(keep, &note, total_mb, proc.swap_mb),
            }
        });
        entry.ram_mb = entry.ram_mb.saturating_add(proc.rss_mb);
        entry.swap_mb = entry.swap_mb.saturating_add(proc.swap_mb);
        let total_mb = entry.total_mb();
        entry.badge = badge_for(keep, &entry.note, total_mb, entry.swap_mb);
        if entry.detail.is_empty() {
            entry.detail = format!("{} process group", proc.name);
        }
    }

    result.extend(grouped.into_values());
    result.sort_by_key(|row| std::cmp::Reverse(row.total_mb()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proc(pid: i32, name: &str, cmd: &str, rss: u64, swap: u64, cgroup: &str) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            uid: 1000,
            name: name.to_string(),
            cmd: cmd.to_string(),
            rss_mb: rss,
            swap_mb: swap,
            state: 'S',
            is_root: false,
            cgroup: cgroup.to_string(),
        }
    }

    fn sample_container(id: &str, name: &str, mem: u64, swap: u64) -> ContainerView {
        ContainerView {
            id: id.to_string(),
            name: name.to_string(),
            image: "image:latest".to_string(),
            state: "running".to_string(),
            status: "Up 1 hour".to_string(),
            mem_mb: mem,
            swap_mb: swap,
            limit_mb: 4096,
            cpu_pct: 0.0,
        }
    }

    #[test]
    fn groups_brave_processes_into_one_row() {
        let procs = vec![
            sample_proc(
                1,
                "brave",
                "/opt/brave/brave --type=gpu",
                700,
                40,
                "0::/user.slice/a.scope",
            ),
            sample_proc(
                2,
                "brave",
                "/opt/brave/brave --type=renderer",
                500,
                30,
                "0::/user.slice/a.scope",
            ),
        ];
        let result = rows(&procs, &[]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].label, "Brave browser");
        assert_eq!(result[0].ram_mb, 1200);
        assert_eq!(result[0].swap_mb, 70);
    }

    #[test]
    fn does_not_double_count_container_processes() {
        let containers = vec![sample_container(
            "4d8000196319111111111111111111111111111111111111111111111111111",
            "n8n",
            180,
            50,
        )];
        let procs = vec![sample_proc(
            9,
            "node",
            "node /usr/local/bin/n8n",
            160,
            45,
            "0::/system.slice/docker-4d8000196319111111111111111111111111111111111111111111111111111.scope",
        )];
        let result = rows(&procs, &containers);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].kind, UsageKind::Container);
        assert_eq!(result[0].ram_mb, 180);
        assert_eq!(result[0].swap_mb, 50);
    }

    #[test]
    fn sorts_by_total_memory_then_swap() {
        let procs = vec![
            sample_proc(1, "small", "small --app", 100, 10, "0::/user.slice/a.scope"),
            sample_proc(
                2,
                "large",
                "large --app",
                500,
                200,
                "0::/user.slice/b.scope",
            ),
        ];
        let result = rows(&procs, &[]);
        assert_eq!(result[0].label, "Large");
        assert_eq!(result[0].total_mb(), 700);
    }

    #[test]
    fn parses_docker_cgroup_id() {
        let cgroup = "0::/system.slice/docker-4d8000196319abc.scope\n";
        assert_eq!(container_id_from_cgroup(cgroup), Some("4d8000196319abc"));
    }
}
