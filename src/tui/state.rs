use crate::docker::ContainerView;
use crate::procs::ProcInfo;
use crate::tui::usage::UsageRow;
use ratatui::layout::Rect;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Processes,
    Containers,
    Usage,
    Events,
}

impl Focus {
    pub fn next(self) -> Self {
        match self {
            Focus::Processes => Focus::Containers,
            Focus::Containers => Focus::Usage,
            Focus::Usage => Focus::Events,
            Focus::Events => Focus::Processes,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Focus::Processes => "APPS",
            Focus::Containers => "CONTAINERS",
            Focus::Usage => "USAGE",
            Focus::Events => "EVENTS",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcSort {
    Memory,
    Pid,
    Name,
    User,
}

impl ProcSort {
    pub fn label(self) -> &'static str {
        match self {
            ProcSort::Memory => "memory",
            ProcSort::Pid => "pid",
            ProcSort::Name => "name",
            ProcSort::User => "user",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ProcSort::Memory => ProcSort::Pid,
            ProcSort::Pid => ProcSort::Name,
            ProcSort::Name => ProcSort::User,
            ProcSort::User => ProcSort::Memory,
        }
    }

    pub fn apply(self, items: &mut [ProcInfo]) {
        match self {
            ProcSort::Memory => items.sort_by_key(|item| std::cmp::Reverse(item.rss_mb)),
            ProcSort::Pid => items.sort_by_key(|item| item.pid),
            ProcSort::Name => items.sort_by_key(|item| item.name.to_lowercase()),
            ProcSort::User => items.sort_by(|a, b| {
                a.is_root
                    .cmp(&b.is_root)
                    .then_with(|| b.rss_mb.cmp(&a.rss_mb))
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerSort {
    Memory,
    Cpu,
    Name,
    Status,
}

impl ContainerSort {
    pub fn label(self) -> &'static str {
        match self {
            ContainerSort::Memory => "memory",
            ContainerSort::Cpu => "cpu",
            ContainerSort::Name => "name",
            ContainerSort::Status => "status",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ContainerSort::Memory => ContainerSort::Cpu,
            ContainerSort::Cpu => ContainerSort::Name,
            ContainerSort::Name => ContainerSort::Status,
            ContainerSort::Status => ContainerSort::Memory,
        }
    }

    pub fn apply(self, items: &mut [ContainerView]) {
        match self {
            ContainerSort::Memory => items.sort_by_key(|item| std::cmp::Reverse(item.mem_mb)),
            ContainerSort::Cpu => items.sort_by(|a, b| {
                b.cpu_pct
                    .partial_cmp(&a.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            ContainerSort::Name => items.sort_by_key(|item| item.name.to_lowercase()),
            ContainerSort::Status => items.sort_by_key(|item| item.status.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageSort {
    Total,
    Ram,
    Swap,
    Name,
}

impl UsageSort {
    pub fn label(self) -> &'static str {
        match self {
            UsageSort::Total => "total",
            UsageSort::Ram => "ram",
            UsageSort::Swap => "swap",
            UsageSort::Name => "name",
        }
    }

    pub fn next(self) -> Self {
        match self {
            UsageSort::Total => UsageSort::Ram,
            UsageSort::Ram => UsageSort::Swap,
            UsageSort::Swap => UsageSort::Name,
            UsageSort::Name => UsageSort::Total,
        }
    }

    pub fn apply(self, items: &mut [UsageRow]) {
        match self {
            UsageSort::Total => items.sort_by_key(|item| std::cmp::Reverse(item.total_mb())),
            UsageSort::Ram => items.sort_by_key(|item| std::cmp::Reverse(item.ram_mb)),
            UsageSort::Swap => items.sort_by_key(|item| std::cmp::Reverse(item.swap_mb)),
            UsageSort::Name => items.sort_by_key(|item| item.label.to_lowercase()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub severity: Severity,
    pub expires: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Rects {
    pub processes: Option<Rect>,
    pub containers: Option<Rect>,
    pub usage: Option<Rect>,
    pub events: Option<Rect>,
    pub trend: Option<Rect>,
    pub tabs: Vec<Rect>,
    pub confirm_yes: Option<Rect>,
    pub confirm_no: Option<Rect>,
    pub palette_list: Option<Rect>,
}

#[derive(Clone, Debug)]
pub enum PendingAction {
    Terminate(i32),
    Renice(i32),
    ToggleContainer(String),
    Free,
    EnforceFree,
    Restore,
    SetMode(String),
}

#[derive(Clone, Debug)]
pub struct Confirm {
    pub title: String,
    pub lines: Vec<String>,
    pub action: PendingAction,
}

#[derive(Clone, Debug)]
pub struct Details {
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Debug)]
pub enum Overlay {
    None,
    Help,
    FirstRun(u8),
    Confirm(Confirm),
    Palette,
    Filter,
    Details(Details),
}

pub struct AppState {
    pub focus: Focus,
    pub overlay: Overlay,
    pub palette_input: String,
    pub palette_index: usize,
    pub filter_input: String,
    pub filter_target: Focus,
    pub proc_filter: String,
    pub container_filter: String,
    pub usage_filter: String,
    pub proc_sort: ProcSort,
    pub container_sort: ContainerSort,
    pub usage_sort: UsageSort,
    pub selected_pid: Option<i32>,
    pub selected_container_id: Option<String>,
    pub selected_usage_id: Option<String>,
    pub mouse_enabled: bool,
    pub toasts: Vec<Toast>,
    pub rects: Rects,
    pub last_refresh: Instant,
    pub last_error: Option<String>,
}

fn marker_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".local/share/lightguard")
        .join("tui_onboarded")
}

impl AppState {
    pub fn new() -> Self {
        let overlay = if marker_path().exists() {
            Overlay::None
        } else {
            Overlay::FirstRun(0)
        };
        AppState {
            focus: Focus::Processes,
            overlay,
            palette_input: String::new(),
            palette_index: 0,
            filter_input: String::new(),
            filter_target: Focus::Processes,
            proc_filter: String::new(),
            container_filter: String::new(),
            usage_filter: String::new(),
            proc_sort: ProcSort::Memory,
            container_sort: ContainerSort::Memory,
            usage_sort: UsageSort::Total,
            selected_pid: None,
            selected_container_id: None,
            selected_usage_id: None,
            mouse_enabled: true,
            toasts: Vec::new(),
            rects: Rects::default(),
            last_refresh: Instant::now() - Duration::from_secs(10),
            last_error: None,
        }
    }

    pub fn finish_first_run(&mut self) {
        let path = marker_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, "1");
        self.overlay = Overlay::None;
        self.toast("Setup complete. Press ? for help.", Severity::Success);
    }

    pub fn toast(&mut self, text: impl Into<String>, severity: Severity) {
        self.toasts.push(Toast {
            text: text.into(),
            severity,
            expires: Instant::now() + Duration::from_secs(5),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn expire_toasts(&mut self) {
        let now = Instant::now();
        self.toasts.retain(|toast| toast.expires > now);
    }

    pub fn visible_processes(&self, processes: &[ProcInfo]) -> Vec<ProcInfo> {
        let needle = self.proc_filter.to_lowercase();
        let mut result: Vec<ProcInfo> = processes
            .iter()
            .filter(|proc| {
                needle.is_empty()
                    || proc.name.to_lowercase().contains(&needle)
                    || proc.cmd.to_lowercase().contains(&needle)
                    || proc.pid.to_string().contains(&needle)
            })
            .cloned()
            .collect();
        self.proc_sort.apply(&mut result);
        result
    }

    pub fn visible_containers(&self, containers: &[ContainerView]) -> Vec<ContainerView> {
        let needle = self.container_filter.to_lowercase();
        let mut result: Vec<ContainerView> = containers
            .iter()
            .filter(|view| {
                needle.is_empty()
                    || view.name.to_lowercase().contains(&needle)
                    || view.image.to_lowercase().contains(&needle)
                    || view.status.to_lowercase().contains(&needle)
                    || view.id.contains(&needle)
            })
            .cloned()
            .collect();
        self.container_sort.apply(&mut result);
        result
    }

    pub fn visible_usage(&self, rows: &[UsageRow]) -> Vec<UsageRow> {
        let needle = self.usage_filter.to_lowercase();
        let mut result: Vec<UsageRow> = rows
            .iter()
            .filter(|row| {
                needle.is_empty()
                    || row.label.to_lowercase().contains(&needle)
                    || row.detail.to_lowercase().contains(&needle)
                    || row.note.to_lowercase().contains(&needle)
                    || row.badge.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        self.usage_sort.apply(&mut result);
        result
    }

    pub fn proc_index(&self, list: &[ProcInfo]) -> usize {
        self.selected_pid
            .and_then(|pid| list.iter().position(|proc| proc.pid == pid))
            .unwrap_or(0)
    }

    pub fn container_index(&self, list: &[ContainerView]) -> usize {
        self.selected_container_id
            .as_ref()
            .and_then(|id| list.iter().position(|view| &view.id == id))
            .unwrap_or(0)
    }

    pub fn usage_index(&self, list: &[UsageRow]) -> usize {
        self.selected_usage_id
            .as_ref()
            .and_then(|id| list.iter().position(|row| &row.id == id))
            .unwrap_or(0)
    }

    pub fn sync_selection(
        &mut self,
        processes: &[ProcInfo],
        containers: &[ContainerView],
        usage: &[UsageRow],
    ) {
        if self
            .selected_pid
            .is_none_or(|pid| !processes.iter().any(|proc| proc.pid == pid))
        {
            self.selected_pid = processes.first().map(|proc| proc.pid);
        }
        if self
            .selected_container_id
            .as_ref()
            .is_none_or(|id| !containers.iter().any(|view| &view.id == id))
        {
            self.selected_container_id = containers.first().map(|view| view.id.clone());
        }
        if self
            .selected_usage_id
            .as_ref()
            .is_none_or(|id| !usage.iter().any(|row| &row.id == id))
        {
            self.selected_usage_id = usage.first().map(|row| row.id.clone());
        }
    }

    pub fn move_proc(&mut self, list: &[ProcInfo], delta: i32) {
        if list.is_empty() {
            return;
        }
        let current = self.proc_index(list) as i32;
        let next = (current + delta).clamp(0, list.len() as i32 - 1) as usize;
        self.selected_pid = Some(list[next].pid);
    }

    pub fn move_container(&mut self, list: &[ContainerView], delta: i32) {
        if list.is_empty() {
            return;
        }
        let current = self.container_index(list) as i32;
        let next = (current + delta).clamp(0, list.len() as i32 - 1) as usize;
        self.selected_container_id = Some(list[next].id.clone());
    }

    pub fn select_proc_row(&mut self, list: &[ProcInfo], row: usize) {
        if let Some(proc) = list.get(row) {
            self.selected_pid = Some(proc.pid);
        }
    }

    pub fn select_container_row(&mut self, list: &[ContainerView], row: usize) {
        if let Some(view) = list.get(row) {
            self.selected_container_id = Some(view.id.clone());
        }
    }

    pub fn move_usage(&mut self, list: &[UsageRow], delta: i32) {
        if list.is_empty() {
            return;
        }
        let current = self.usage_index(list) as i32;
        let next = (current + delta).clamp(0, list.len() as i32 - 1) as usize;
        self.selected_usage_id = Some(list[next].id.clone());
    }

    pub fn select_usage_row(&mut self, list: &[UsageRow], row: usize) {
        if let Some(item) = list.get(row) {
            self.selected_usage_id = Some(item.id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proc(pid: i32, name: &str, rss: u64) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            uid: 1000,
            name: name.to_string(),
            cmd: format!("{name} --flag"),
            rss_mb: rss,
            swap_mb: 0,
            state: 'S',
            is_root: false,
            cgroup: "0::/user.slice/test.scope".to_string(),
        }
    }

    #[test]
    fn focus_cycles_through_four_tabs() {
        assert_eq!(Focus::Processes.next(), Focus::Containers);
        assert_eq!(Focus::Containers.next(), Focus::Usage);
        assert_eq!(Focus::Usage.next(), Focus::Events);
        assert_eq!(Focus::Events.next(), Focus::Processes);
    }

    #[test]
    fn proc_sort_orders_by_memory_desc() {
        let mut items = vec![
            sample_proc(1, "small", 10),
            sample_proc(2, "large", 900),
            sample_proc(3, "medium", 100),
        ];
        ProcSort::Memory.apply(&mut items);
        assert_eq!(items[0].pid, 2);
        assert_eq!(items[2].pid, 1);
    }

    #[test]
    fn filter_matches_command() {
        let state = AppState {
            proc_filter: "flag".to_string(),
            ..AppState::new()
        };
        let items = vec![sample_proc(7, "chrome", 42), sample_proc(8, "brave", 33)];
        assert_eq!(state.visible_processes(&items).len(), 2);
    }

    #[test]
    fn selection_follows_pid_across_resort() {
        let mut state = AppState::new();
        let mut first = vec![sample_proc(1, "a", 500), sample_proc(2, "b", 100)];
        state.select_proc_row(&first, 0);
        first[1].rss_mb = 900;
        ProcSort::Memory.apply(&mut first);
        state.sync_selection(&first, &[], &[]);
        assert_eq!(state.selected_pid, Some(1));
    }
}
