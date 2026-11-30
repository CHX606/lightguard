use crate::docker;
use crate::docker::ContainerView;
use crate::history::History;
use crate::oom;
use crate::policy::Config;
use crate::predict;
use crate::procs;
use crate::procs::ProcInfo;
use crate::tui::state::{
    AppState, Confirm, ContainerSort, Details, Focus, Overlay, PendingAction, ProcSort, Severity,
    UsageSort,
};
use crate::tui::usage::UsageRow;
use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

pub fn palette_entries() -> Vec<String> {
    vec![
        "help".to_string(),
        "refresh".to_string(),
        "filter processes".to_string(),
        "filter containers".to_string(),
        "filter usage".to_string(),
        "usage".to_string(),
        "what is using memory".to_string(),
        "safe to close".to_string(),
        "sort memory".to_string(),
        "sort cpu".to_string(),
        "sort name".to_string(),
        "sort pid".to_string(),
        "sort total".to_string(),
        "sort swap".to_string(),
        "mode observe".to_string(),
        "mode enforce".to_string(),
        "free".to_string(),
        "enforce free".to_string(),
        "restore".to_string(),
        "forecast".to_string(),
        "oom explain".to_string(),
        "mouse on".to_string(),
        "mouse off".to_string(),
        "launch <command>".to_string(),
        "quit".to_string(),
    ]
}

pub fn palette_matches(input: &str) -> Vec<String> {
    let needle = input.trim().to_lowercase();
    palette_entries()
        .into_iter()
        .filter(|entry| needle.is_empty() || entry.to_lowercase().contains(&needle))
        .collect()
}

fn contains(area: Rect, x: u16, y: u16) -> bool {
    x >= area.x
        && y >= area.y
        && x < area.x.saturating_add(area.width)
        && y < area.y.saturating_add(area.height)
}

fn ask(state: &mut AppState, title: &str, lines: Vec<String>, action: PendingAction) {
    state.overlay = Overlay::Confirm(Confirm {
        title: title.to_string(),
        lines,
        action,
    });
}

fn selected_proc<'a>(state: &AppState, processes: &'a [ProcInfo]) -> Option<&'a ProcInfo> {
    state
        .selected_pid
        .and_then(|pid| processes.iter().find(|proc| proc.pid == pid))
}

fn selected_container<'a>(
    state: &AppState,
    containers: &'a [ContainerView],
) -> Option<&'a ContainerView> {
    state
        .selected_container_id
        .as_ref()
        .and_then(|id| containers.iter().find(|view| &view.id == id))
}

fn selected_usage<'a>(state: &AppState, usage: &'a [UsageRow]) -> Option<&'a UsageRow> {
    state
        .selected_usage_id
        .as_ref()
        .and_then(|id| usage.iter().find(|row| &row.id == id))
}

fn details_for_proc(proc: &ProcInfo) -> Details {
    Details {
        title: format!(" PROCESS {} ", proc.pid),
        lines: vec![
            format!("Name:    {}", proc.name),
            format!("PID:     {}", proc.pid),
            format!("PPID:    {}", proc.ppid),
            format!(
                "User:    {}",
                if proc.is_root {
                    "root".to_string()
                } else {
                    format!("uid {}", proc.uid)
                }
            ),
            format!("State:   {}", proc.state),
            format!("RSS:     {} MB", proc.rss_mb),
            format!("Command: {}", proc.cmd),
        ],
    }
}

fn details_for_container(view: &ContainerView) -> Details {
    Details {
        title: format!(" CONTAINER {} ", view.name),
        lines: vec![
            format!("Name:   {}", view.name),
            format!("ID:     {}", view.id),
            format!("Image:  {}", view.image),
            format!("State:  {}", view.state),
            format!("Status: {}", view.status),
            format!("Memory: {} MB / {} MB limit", view.mem_mb, view.limit_mb),
            format!("CPU:    {:.1}%", view.cpu_pct),
        ],
    }
}

fn details_for_usage(row: &UsageRow) -> Details {
    Details {
        title: format!(" USING MEMORY: {} ", row.label),
        lines: vec![
            format!("RAM:     {} MB", row.ram_mb),
            format!("SWAP:    {} MB (overflow memory)", row.swap_mb),
            format!("TOTAL:   {} MB", row.total_mb()),
            format!("Status:  {}", row.badge),
            format!("What:    {}", row.detail),
            format!("SAFE?:   {}", row.note),
            "This tab only explains. Use APPS or CONTAINERS to change anything.".to_string(),
        ],
    }
}

fn confirm_for_focus(
    state: &mut AppState,
    cfg: &Config,
    processes: &[ProcInfo],
    containers: &[ContainerView],
) {
    match state.focus {
        Focus::Processes => {
            let Some(proc) = selected_proc(state, processes) else {
                state.toast("no process selected", Severity::Warn);
                return;
            };
            if proc.is_root || procs::is_protected(proc, &cfg.protected_processes) {
                state.toast("protected process cannot be changed", Severity::Warn);
                return;
            }
            ask(
                state,
                " TERMINATE PROCESS ",
                vec![
                    format!("PID:     {}", proc.pid),
                    format!("Name:    {}", proc.name),
                    format!("RSS:     {} MB", proc.rss_mb),
                    format!("Command: {}", proc.cmd),
                ],
                PendingAction::Terminate(proc.pid),
            );
        }
        Focus::Containers => {
            let Some(view) = selected_container(state, containers) else {
                state.toast("no container selected", Severity::Warn);
                return;
            };
            if cfg.is_protected_container(&view.name) {
                state.toast("protected container cannot be stopped", Severity::Warn);
                return;
            }
            ask(
                state,
                " TOGGLE CONTAINER ",
                vec![
                    format!("Name:   {}", view.name),
                    format!("Image:  {}", view.image),
                    format!("Memory: {} MB", view.mem_mb),
                    format!("State:  {}", view.state),
                ],
                PendingAction::ToggleContainer(view.name.clone()),
            );
        }
        Focus::Usage => {
            state.toast(
                "USAGE only explains. Open APPS or CONTAINERS to change anything.",
                Severity::Info,
            );
        }
        Focus::Events => {
            state.toast("select a process or container first", Severity::Info);
        }
    }
}

fn confirm_renice(state: &mut AppState, cfg: &Config, processes: &[ProcInfo]) {
    let Some(proc) = selected_proc(state, processes) else {
        state.toast("no process selected", Severity::Warn);
        return;
    };
    if proc.is_root || procs::is_protected(proc, &cfg.protected_processes) {
        state.toast("protected process cannot be changed", Severity::Warn);
        return;
    }
    ask(
        state,
        " LOWER PROCESS PRIORITY ",
        vec![
            format!("PID:     {}", proc.pid),
            format!("Name:    {}", proc.name),
            format!("RSS:     {} MB", proc.rss_mb),
            "Nice:    +10".to_string(),
        ],
        PendingAction::Renice(proc.pid),
    );
}

fn execute_pending(state: &mut AppState, cfg: &mut Config, action: PendingAction) {
    match action {
        PendingAction::Terminate(pid) => {
            let result = procs::terminate(pid).map(|_| format!("SIGTERM sent to pid {}", pid));
            match result {
                Ok(text) => state.toast(text, Severity::Success),
                Err(error) => state.toast(error, Severity::Error),
            }
        }
        PendingAction::Renice(pid) => {
            let result = procs::renice(pid, 10).map(|_| format!("nice +10 set on pid {}", pid));
            match result {
                Ok(text) => state.toast(text, Severity::Success),
                Err(error) => state.toast(error, Severity::Error),
            }
        }
        PendingAction::ToggleContainer(name) => {
            let running = docker::views()
                .ok()
                .and_then(|views| views.into_iter().find(|view| view.name == name))
                .is_some_and(|view| view.state == "running");
            let result = if running {
                docker::stop(&name).map(|_| {
                    crate::record_stopped(&name);
                    format!("stopped container {}", name)
                })
            } else {
                docker::start(&name).map(|_| format!("started container {}", name))
            };
            match result {
                Ok(text) => state.toast(text, Severity::Success),
                Err(error) => state.toast(error, Severity::Error),
            }
        }
        PendingAction::Free => {
            let log = crate::free_memory(cfg, false);
            state.toast(log.join(" | "), Severity::Info);
        }
        PendingAction::EnforceFree => {
            let log = crate::free_memory(cfg, true);
            state.toast(log.join(" | "), Severity::Warn);
        }
        PendingAction::Restore => {
            let log = crate::restore();
            state.toast(log.join(" | "), Severity::Success);
        }
        PendingAction::SetMode(mode) => match cfg.set_mode(&mode) {
            Ok(()) => {
                cfg.mode = mode.clone();
                state.toast(format!("mode switched to {}", mode), Severity::Success);
            }
            Err(error) => state.toast(error, Severity::Error),
        },
    }
}

fn run_palette(state: &mut AppState, cfg: &mut Config, command: &str) -> bool {
    match command {
        "help" => state.overlay = Overlay::Help,
        "refresh" => {
            state.last_refresh = Instant::now() - Duration::from_secs(10);
            state.toast("refreshing", Severity::Info);
        }
        "filter processes" => {
            state.filter_target = Focus::Processes;
            state.filter_input = state.proc_filter.clone();
            state.overlay = Overlay::Filter;
        }
        "filter containers" => {
            state.filter_target = Focus::Containers;
            state.filter_input = state.container_filter.clone();
            state.overlay = Overlay::Filter;
        }
        "filter usage" => {
            state.focus = Focus::Usage;
            state.filter_target = Focus::Usage;
            state.filter_input = state.usage_filter.clone();
            state.overlay = Overlay::Filter;
        }
        "usage" | "what is using memory" => {
            state.focus = Focus::Usage;
            state.toast(
                "USAGE shows which app or container uses memory",
                Severity::Info,
            );
        }
        "safe to close" => {
            state.focus = Focus::Usage;
            state.overlay = Overlay::Details(Details {
                title: " SAFE TO CLOSE ".to_string(),
                lines: vec![
                    "Read the SAFE? column on the USAGE tab.".to_string(),
                    "KEEP means do not close it while your computer is in use.".to_string(),
                    "YOUR APP means you opened it; close it from its own app.".to_string(),
                    "CONTAINER rows can be changed on the CONTAINERS tab.".to_string(),
                    "USAGE itself never closes anything.".to_string(),
                ],
            });
        }
        "sort memory" => {
            if state.focus == Focus::Containers {
                state.container_sort = ContainerSort::Memory;
            } else if state.focus == Focus::Usage {
                state.usage_sort = UsageSort::Ram;
            } else {
                state.proc_sort = ProcSort::Memory;
            }
            state.toast("sorted by memory", Severity::Info);
        }
        "sort cpu" => {
            state.focus = Focus::Containers;
            state.container_sort = ContainerSort::Cpu;
            state.toast("containers sorted by cpu", Severity::Info);
        }
        "sort name" => {
            if state.focus == Focus::Containers {
                state.container_sort = ContainerSort::Name;
            } else if state.focus == Focus::Usage {
                state.usage_sort = UsageSort::Name;
            } else {
                state.proc_sort = ProcSort::Name;
            }
            state.toast("sorted by name", Severity::Info);
        }
        "sort pid" => {
            state.focus = Focus::Processes;
            state.proc_sort = ProcSort::Pid;
            state.toast("processes sorted by pid", Severity::Info);
        }
        "sort total" => {
            state.focus = Focus::Usage;
            state.usage_sort = UsageSort::Total;
            state.toast("usage sorted by total memory", Severity::Info);
        }
        "sort swap" => {
            state.focus = Focus::Usage;
            state.usage_sort = UsageSort::Swap;
            state.toast("usage sorted by overflow memory", Severity::Info);
        }
        "mode observe" => ask(
            state,
            " SWITCH TO OBSERVE MODE ",
            vec![
                "No process or container will be touched automatically.".to_string(),
                "Notifications only.".to_string(),
            ],
            PendingAction::SetMode("observe".to_string()),
        ),
        "mode enforce" => ask(
            state,
            " SWITCH TO ENFORCE MODE ",
            vec![
                "The daemon may stop optional containers or terminate processes.".to_string(),
                "Protected items are still skipped.".to_string(),
            ],
            PendingAction::SetMode("enforce".to_string()),
        ),
        "free" => ask(
            state,
            " FREE MEMORY (DRY RUN) ",
            vec!["Show what would be stopped or terminated.".to_string()],
            PendingAction::Free,
        ),
        "enforce free" => ask(
            state,
            " FREE MEMORY (ENFORCE) ",
            vec!["Optional containers may be stopped and a process terminated.".to_string()],
            PendingAction::EnforceFree,
        ),
        "restore" => ask(
            state,
            " RESTORE STOPPED CONTAINERS ",
            vec!["Restart every container this tool previously stopped.".to_string()],
            PendingAction::Restore,
        ),
        "forecast" => {
            let history = History::new();
            let samples = history.recent(40);
            let forecast =
                predict::forecast(&samples, cfg.critical_available_mb, cfg.critical_swap_pct);
            state.overlay = Overlay::Details(Details {
                title: " FORECAST ".to_string(),
                lines: vec![
                    format!("Status:  {}", forecast.message),
                    format!("Slope:  {:.2} MB/s", forecast.slope_mb_s),
                    format!("Samples: {}", forecast.samples),
                    format!("ETA:    {:?}", forecast.eta_secs),
                ],
            });
        }
        "oom explain" => {
            let events = oom::recent(24);
            state.overlay = Overlay::Details(Details {
                title: " OOM EXPLANATION ".to_string(),
                lines: oom::explain(&events).lines().map(str::to_string).collect(),
            });
        }
        "mouse on" => {
            state.mouse_enabled = true;
            state.toast("mouse enabled", Severity::Info);
        }
        "mouse off" => {
            state.mouse_enabled = false;
            state.toast("mouse disabled", Severity::Info);
        }
        "quit" => return true,
        _ => {
            if let Some(rest) = command.strip_prefix("launch") {
                let words: Vec<String> = rest.split_whitespace().map(String::from).collect();
                if words.is_empty() {
                    state.toast("type a command after launch", Severity::Warn);
                } else {
                    let result = crate::guarded_command(cfg, &words, true);
                    state.toast(result, Severity::Success);
                }
            }
        }
    }
    false
}

fn move_selection(
    state: &mut AppState,
    processes: &[ProcInfo],
    containers: &[ContainerView],
    usage: &[UsageRow],
    delta: i32,
) {
    match state.focus {
        Focus::Processes => state.move_proc(processes, delta),
        Focus::Containers => state.move_container(containers, delta),
        Focus::Usage => state.move_usage(usage, delta),
        Focus::Events => {}
    }
}

fn open_details(
    state: &mut AppState,
    processes: &[ProcInfo],
    containers: &[ContainerView],
    usage: &[UsageRow],
    events: &[oom::OomEvent],
) {
    let details = match state.focus {
        Focus::Processes => selected_proc(state, processes).map(details_for_proc),
        Focus::Containers => selected_container(state, containers).map(details_for_container),
        Focus::Usage => selected_usage(state, usage).map(details_for_usage),
        Focus::Events => Some(Details {
            title: " RECENT EVENTS ".to_string(),
            lines: events
                .iter()
                .take(10)
                .map(|event| format!("{} [{}] {}", event.timestamp, event.kind, event.detail))
                .collect(),
        }),
    };
    match details {
        Some(value) => state.overlay = Overlay::Details(value),
        None => state.toast("nothing selected", Severity::Warn),
    }
}

pub fn handle_key(
    state: &mut AppState,
    key: KeyCode,
    cfg: &mut Config,
    processes: &[ProcInfo],
    containers: &[ContainerView],
    usage: &[UsageRow],
    events: &[oom::OomEvent],
) -> bool {
    if matches!(&state.overlay, Overlay::Confirm(_)) {
        let action = match &state.overlay {
            Overlay::Confirm(confirm) => confirm.action.clone(),
            _ => unreachable!(),
        };
        match key {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                state.overlay = Overlay::None;
                execute_pending(state, cfg, action);
            }
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('n') | KeyCode::Char('N') => {
                state.overlay = Overlay::None;
                state.toast("cancelled", Severity::Info);
            }
            _ => {}
        }
        return false;
    }

    if let Overlay::FirstRun(current) = &state.overlay {
        if matches!(key, KeyCode::Char('q')) {
            return true;
        }
        let page = *current;
        match key {
            KeyCode::Right | KeyCode::Enter | KeyCode::Char('n') => {
                if page >= 2 {
                    state.finish_first_run();
                } else {
                    state.overlay = Overlay::FirstRun(page + 1);
                }
            }
            KeyCode::Left | KeyCode::Char('p') => {
                if page > 0 {
                    state.overlay = Overlay::FirstRun(page - 1);
                }
            }
            KeyCode::Esc => state.finish_first_run(),
            _ => {}
        }
        return false;
    }

    if matches!(&state.overlay, Overlay::Help | Overlay::Details(_)) {
        if matches!(
            key,
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Char('?')
        ) {
            state.overlay = Overlay::None;
        }
        return false;
    }

    if matches!(&state.overlay, Overlay::Palette) {
        let entries = palette_matches(&state.palette_input);
        match key {
            KeyCode::Char(value) => {
                state.palette_input.push(value);
                state.palette_index = 0;
            }
            KeyCode::Backspace => {
                state.palette_input.pop();
                state.palette_index = 0;
            }
            KeyCode::Up => state.palette_index = state.palette_index.saturating_sub(1),
            KeyCode::Down => {
                if !entries.is_empty() {
                    state.palette_index = (state.palette_index + 1).min(entries.len() - 1);
                }
            }
            KeyCode::Tab => {
                if !entries.is_empty() {
                    state.palette_index = (state.palette_index + 1) % entries.len();
                }
            }
            KeyCode::Enter => {
                let command = entries
                    .get(state.palette_index)
                    .cloned()
                    .unwrap_or_default();
                state.overlay = Overlay::None;
                state.palette_input.clear();
                state.palette_index = 0;
                if !command.is_empty() {
                    return run_palette(state, cfg, &command);
                }
            }
            KeyCode::Esc => {
                state.overlay = Overlay::None;
                state.palette_input.clear();
                state.palette_index = 0;
            }
            _ => {}
        }
        return false;
    }

    if matches!(&state.overlay, Overlay::Filter) {
        match key {
            KeyCode::Char(value) => state.filter_input.push(value),
            KeyCode::Backspace => {
                state.filter_input.pop();
            }
            KeyCode::Enter => {
                match state.filter_target {
                    Focus::Processes => state.proc_filter = state.filter_input.clone(),
                    Focus::Containers => state.container_filter = state.filter_input.clone(),
                    Focus::Usage => state.usage_filter = state.filter_input.clone(),
                    Focus::Events => {}
                }
                state.overlay = Overlay::None;
                state.toast("filter applied", Severity::Info);
            }
            KeyCode::Esc => state.overlay = Overlay::None,
            _ => {}
        }
        return false;
    }

    match key {
        KeyCode::Char('q') => return true,
        KeyCode::Char('?') | KeyCode::F(1) => state.overlay = Overlay::Help,
        KeyCode::Char(':') => {
            state.overlay = Overlay::Palette;
            state.palette_input.clear();
            state.palette_index = 0;
        }
        KeyCode::Char('g') => {
            state.overlay = Overlay::Palette;
            state.palette_input = "launch ".to_string();
            state.palette_index = 0;
        }
        KeyCode::Char('/') => {
            state.filter_target = state.focus;
            state.filter_input = match state.focus {
                Focus::Processes => state.proc_filter.clone(),
                Focus::Containers => state.container_filter.clone(),
                Focus::Usage => state.usage_filter.clone(),
                Focus::Events => String::new(),
            };
            state.overlay = Overlay::Filter;
        }
        KeyCode::Char('r') => {
            state.last_refresh = Instant::now() - Duration::from_secs(10);
            state.toast("refreshing", Severity::Info);
        }
        KeyCode::Tab => state.focus = state.focus.next(),
        KeyCode::Char('1') => state.focus = Focus::Processes,
        KeyCode::Char('2') => state.focus = Focus::Containers,
        KeyCode::Char('3') => state.focus = Focus::Usage,
        KeyCode::Char('4') => state.focus = Focus::Events,
        KeyCode::Up | KeyCode::Char('k') => move_selection(state, processes, containers, usage, -1),
        KeyCode::Down | KeyCode::Char('j') => {
            move_selection(state, processes, containers, usage, 1)
        }
        KeyCode::PageUp => move_selection(state, processes, containers, usage, -10),
        KeyCode::PageDown => move_selection(state, processes, containers, usage, 10),
        KeyCode::Home => move_selection(state, processes, containers, usage, i32::MIN / 2),
        KeyCode::End => move_selection(state, processes, containers, usage, i32::MAX / 2),
        KeyCode::Char('K') => confirm_for_focus(state, cfg, processes, containers),
        KeyCode::Char('N') => confirm_renice(state, cfg, processes),
        KeyCode::Char('s') if state.focus == Focus::Containers => {
            confirm_for_focus(state, cfg, processes, containers)
        }
        KeyCode::Char('o') => match state.focus {
            Focus::Processes => {
                state.proc_sort = state.proc_sort.next();
                state.toast(
                    format!("process sort: {}", state.proc_sort.label()),
                    Severity::Info,
                );
            }
            Focus::Containers => {
                state.container_sort = state.container_sort.next();
                state.toast(
                    format!("container sort: {}", state.container_sort.label()),
                    Severity::Info,
                );
            }
            Focus::Usage => {
                state.usage_sort = state.usage_sort.next();
                state.toast(
                    format!("usage sort: {}", state.usage_sort.label()),
                    Severity::Info,
                );
            }
            Focus::Events => {}
        },
        KeyCode::Enter => open_details(state, processes, containers, usage, events),
        KeyCode::Esc => {
            state.proc_filter.clear();
            state.container_filter.clear();
            state.usage_filter.clear();
            state.toast("filters cleared", Severity::Info);
        }
        _ => {}
    }
    false
}

pub fn handle_mouse(
    state: &mut AppState,
    mouse: MouseEvent,
    cfg: &mut Config,
    processes: &[ProcInfo],
    containers: &[ContainerView],
    usage: &[UsageRow],
) -> bool {
    let (x, y) = (mouse.column, mouse.row);
    let pressed = matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left));

    if matches!(&state.overlay, Overlay::Confirm(_)) {
        if pressed {
            let yes = state
                .rects
                .confirm_yes
                .is_some_and(|area| contains(area, x, y));
            let action = match &state.overlay {
                Overlay::Confirm(confirm) => confirm.action.clone(),
                _ => unreachable!(),
            };
            state.overlay = Overlay::None;
            if yes {
                execute_pending(state, cfg, action);
            } else {
                state.toast("cancelled", Severity::Info);
            }
        }
        return false;
    }

    if matches!(&state.overlay, Overlay::Palette) {
        if pressed {
            if let Some(area) = state.rects.palette_list {
                if contains(area, x, y) {
                    let row = y.saturating_sub(area.y) as usize;
                    let entries = palette_matches(&state.palette_input);
                    if let Some(entry) = entries.get(row) {
                        let command = entry.clone();
                        state.overlay = Overlay::None;
                        state.palette_input.clear();
                        state.palette_index = 0;
                        return run_palette(state, cfg, &command);
                    }
                }
            }
        }
        return false;
    }

    if !matches!(&state.overlay, Overlay::None) {
        if pressed {
            if let Overlay::FirstRun(current) = &state.overlay {
                let page = *current;
                if page >= 2 {
                    state.finish_first_run();
                } else {
                    state.overlay = Overlay::FirstRun(page + 1);
                }
            } else {
                state.overlay = Overlay::None;
            }
        }
        return false;
    }

    if !state.mouse_enabled {
        return false;
    }

    match mouse.kind {
        MouseEventKind::ScrollUp => move_selection(state, processes, containers, usage, -1),
        MouseEventKind::ScrollDown => move_selection(state, processes, containers, usage, 1),
        MouseEventKind::Down(MouseButton::Left) => {
            for (index, area) in state.rects.tabs.iter().copied().enumerate() {
                if contains(area, x, y) {
                    state.focus = match index {
                        0 => Focus::Processes,
                        1 => Focus::Containers,
                        2 => Focus::Usage,
                        _ => Focus::Events,
                    };
                    return false;
                }
            }
            if let Some(area) = state.rects.processes {
                if contains(area, x, y) {
                    state.focus = Focus::Processes;
                    let body = Rect {
                        x: area.x.saturating_add(1),
                        y: area.y.saturating_add(1),
                        width: area.width.saturating_sub(2),
                        height: area.height.saturating_sub(2),
                    };
                    if y == body.y {
                        state.proc_sort = state.proc_sort.next();
                    } else if y > body.y {
                        state.select_proc_row(processes, y.saturating_sub(body.y) as usize - 1);
                    }
                    return false;
                }
            }
            if let Some(area) = state.rects.containers {
                if contains(area, x, y) {
                    state.focus = Focus::Containers;
                    let body = Rect {
                        x: area.x.saturating_add(1),
                        y: area.y.saturating_add(1),
                        width: area.width.saturating_sub(2),
                        height: area.height.saturating_sub(2),
                    };
                    if y == body.y {
                        state.container_sort = state.container_sort.next();
                    } else if y > body.y {
                        state.select_container_row(
                            containers,
                            y.saturating_sub(body.y) as usize - 1,
                        );
                    }
                    return false;
                }
            }
            if let Some(area) = state.rects.usage {
                if contains(area, x, y) {
                    state.focus = Focus::Usage;
                    let body = Rect {
                        x: area.x.saturating_add(1),
                        y: area.y.saturating_add(1),
                        width: area.width.saturating_sub(2),
                        height: area.height.saturating_sub(2),
                    };
                    if y == body.y {
                        state.usage_sort = state.usage_sort.next();
                    } else if y > body.y {
                        state.select_usage_row(usage, y.saturating_sub(body.y) as usize - 1);
                    }
                    return false;
                }
            }
            if let Some(area) = state.rects.events {
                if contains(area, x, y) {
                    state.focus = Focus::Events;
                }
            }
        }
        _ => {}
    }
    false
}
