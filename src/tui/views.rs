use crate::docker::ContainerView;
use crate::history::Sample;
use crate::mem::Snapshot;
use crate::oom::OomEvent;
use crate::policy::Config;
use crate::predict::Forecast;
use crate::procs::ProcInfo;
use crate::tui::actions;
use crate::tui::state::{AppState, Focus, Overlay};
use crate::tui::theme;
use crate::tui::usage::UsageRow;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, Paragraph, Sparkline, Wrap};
use ratatui::Frame;

pub struct RenderContext<'a> {
    pub cfg: &'a Config,
    pub snap: &'a Snapshot,
    pub forecast: &'a Forecast,
    pub processes: &'a [ProcInfo],
    pub containers: &'a [ContainerView],
    pub usage: &'a [UsageRow],
    pub events: &'a [OomEvent],
    pub series: &'a [Sample],
    pub duplicates: &'a [String],
}

fn inner(area: Rect) -> Rect {
    Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    }
}

fn clip(value: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut text: String = value.chars().take(max.saturating_sub(1)).collect();
    text.push('~');
    text
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn modal(
    frame: &mut Frame,
    title: &str,
    lines: Vec<Line<'_>>,
    percent_x: u16,
    percent_y: u16,
) -> Rect {
    let area = centered_rect(percent_x, percent_y, frame.area());
    frame.render_widget(Clear, area);
    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(title))
        .wrap(Wrap { trim: false });
    frame.render_widget(paragraph, area);
    area
}

fn line(text: impl Into<String>) -> Line<'static> {
    Line::from(Span::raw(text.into()))
}

fn styled(text: impl Into<String>, style: ratatui::style::Style) -> Line<'static> {
    Line::from(Span::styled(text.into(), style))
}

fn bar(value: u64, max: u64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let filled = value
        .saturating_mul(width as u64)
        .checked_div(max)
        .unwrap_or(0)
        .min(width as u64) as usize;
    format!("{}{}", "#".repeat(filled), ".".repeat(width - filled))
}

fn render_tabbar(frame: &mut Frame, state: &mut AppState, area: Rect) {
    let tabs = [
        Focus::Processes,
        Focus::Containers,
        Focus::Usage,
        Focus::Events,
    ];
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(1); 4])
        .split(area);
    state.rects.tabs.clear();
    for (index, focus) in tabs.iter().enumerate() {
        let active = state.focus == *focus;
        let label = format!("{} {}", index + 1, focus.label());
        let text = if active {
            format!(" ▶ {} ", label)
        } else {
            format!("   {} ", label)
        };
        let style = if active {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        frame.render_widget(Paragraph::new(text).style(style), chunks[index]);
        state.rects.tabs.push(chunks[index]);
    }
}

fn render_header(frame: &mut Frame, state: &AppState, area: Rect, ctx: &RenderContext<'_>) {
    let refresh = state.last_refresh.elapsed().as_secs();
    let detail = format!(
        " | memory helper | mode {} | updated {}s ago | ? help | : commands",
        ctx.cfg.mode, refresh
    );
    let row = Line::from(vec![
        Span::styled(" LIGHTGUARD ", theme::title()),
        Span::styled(detail, theme::muted()),
    ]);
    frame.render_widget(
        Paragraph::new(vec![row]).block(Block::default().borders(Borders::BOTTOM)),
        area,
    );
}

fn render_gauges(frame: &mut Frame, area: Rect, ctx: &RenderContext<'_>) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(30),
            Constraint::Percentage(25),
            Constraint::Percentage(20),
            Constraint::Percentage(25),
        ])
        .split(area);
    let used = ctx
        .snap
        .mem
        .total_mb
        .saturating_sub(ctx.snap.mem.available_mb);
    let ram_color = if ctx.snap.mem.available_mb < ctx.cfg.critical_available_mb {
        Color::Red
    } else if ctx.snap.mem.available_mb < ctx.cfg.warn_available_mb {
        Color::Yellow
    } else {
        Color::Cyan
    };
    let swap_color = if ctx.snap.mem.swap_pct > ctx.cfg.critical_swap_pct {
        Color::Red
    } else if ctx.snap.mem.swap_pct > ctx.cfg.warn_swap_pct {
        Color::Yellow
    } else {
        Color::Cyan
    };
    let psi_color = if ctx.snap.psi_mem_full > ctx.cfg.psi_critical_avg10 {
        Color::Red
    } else if ctx.snap.psi_mem_full > 5.0 {
        Color::Yellow
    } else {
        Color::Magenta
    };
    let forecast_color = if ctx.forecast.eta_secs.is_some_and(|secs| secs < 60) {
        Color::Red
    } else {
        Color::Green
    };
    let ram = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title(" RAM "))
        .gauge_style(theme::gauge(ram_color))
        .ratio(if ctx.snap.mem.total_mb == 0 {
            0.0
        } else {
            (used as f64 / ctx.snap.mem.total_mb as f64).min(1.0)
        })
        .label(format!("{}/{} MB used", used, ctx.snap.mem.total_mb));
    let swap = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title(" SWAP "))
        .gauge_style(theme::gauge(swap_color))
        .ratio((ctx.snap.mem.swap_pct / 100.0).min(1.0))
        .label(format!("{:.0}% used", ctx.snap.mem.swap_pct));
    let psi = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title(" PRESSURE "))
        .gauge_style(theme::gauge(psi_color))
        .ratio((ctx.snap.psi_mem_full / ctx.cfg.psi_critical_avg10.max(1.0)).min(1.0))
        .label(format!(
            "{:.2} / limit {:.0}",
            ctx.snap.psi_mem_full, ctx.cfg.psi_critical_avg10
        ));
    let eta = ctx
        .forecast
        .eta_secs
        .map(|secs| format!("ETA {}s", secs))
        .unwrap_or_else(|| "no ETA".to_string());
    let forecast = Gauge::default()
        .block(Block::default().borders(Borders::ALL).title(" FORECAST "))
        .gauge_style(theme::gauge(forecast_color))
        .ratio(if ctx.forecast.eta_secs.is_some() {
            1.0
        } else {
            0.0
        })
        .label(format!("{} | {}", ctx.forecast.message, eta));
    frame.render_widget(ram, chunks[0]);
    frame.render_widget(swap, chunks[1]);
    frame.render_widget(psi, chunks[2]);
    frame.render_widget(forecast, chunks[3]);
}

fn render_trend(frame: &mut Frame, state: &mut AppState, area: Rect, ctx: &RenderContext<'_>) {
    state.rects.trend = Some(area);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title(" MEMORY HISTORY (last 4 minutes) "),
        area,
    );
    let body = inner(area);
    if body.height < 2 {
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Length(2)])
        .split(body);
    let total = ctx.snap.mem.total_mb.max(1);
    let available: Vec<u64> = ctx
        .series
        .iter()
        .map(|sample| (sample.available_mb.min(total) * 100) / total)
        .collect();
    let swap: Vec<u64> = ctx
        .series
        .iter()
        .map(|sample| sample.swap_pct.min(100.0) as u64)
        .collect();
    let first = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(20), Constraint::Min(1)])
        .split(rows[0]);
    let second = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(20), Constraint::Min(1)])
        .split(rows[1]);
    let latest = ctx.series.last();
    let available_label = latest
        .map(|sample| format!("AVAIL {} MB", sample.available_mb))
        .unwrap_or_else(|| "AVAIL no data".to_string());
    let swap_label = latest
        .map(|sample| format!("SWAP {:.0}%", sample.swap_pct))
        .unwrap_or_else(|| "SWAP no data".to_string());
    frame.render_widget(
        Paragraph::new(available_label).style(theme::header()),
        first[0],
    );
    frame.render_widget(Paragraph::new(swap_label).style(theme::header()), second[0]);
    frame.render_widget(
        Sparkline::default()
            .data(&available)
            .max(100)
            .style(theme::gauge(Color::Cyan)),
        first[1],
    );
    frame.render_widget(
        Sparkline::default()
            .data(&swap)
            .max(100)
            .style(theme::gauge(Color::Yellow)),
        second[1],
    );
}

fn render_processes(frame: &mut Frame, state: &mut AppState, area: Rect, ctx: &RenderContext<'_>) {
    state.rects.processes = Some(area);
    let title = format!(
        " APPS [1] sort={} filter={} ",
        state.proc_sort.label(),
        if state.proc_filter.is_empty() {
            "-"
        } else {
            &state.proc_filter
        }
    );
    frame.render_widget(Block::default().borders(Borders::ALL).title(title), area);
    let width = area.width.saturating_sub(2) as usize;
    let command_width = width.saturating_sub(38);
    let mut rows = vec![styled(
        format!(
            "{:<7} {:<4} {:>7} {:<2} {}",
            "PID", "USER", "RSS", "DU", "COMMAND"
        ),
        theme::header(),
    )];
    let selected = state.proc_index(ctx.processes);
    for (index, proc) in ctx
        .processes
        .iter()
        .take(area.height.saturating_sub(2) as usize)
        .enumerate()
    {
        let marker = if state.focus == Focus::Processes && index == selected {
            "▶"
        } else {
            " "
        };
        let duplicate = if ctx.duplicates.iter().any(|name| name == &proc.name) {
            "!"
        } else {
            " "
        };
        let text = format!(
            "{}{:<7} {:<4} {:>7} {:<2} {}",
            marker,
            proc.pid,
            if proc.is_root { "root" } else { "user" },
            proc.rss_mb,
            duplicate,
            clip(&proc.cmd, command_width)
        );
        let style = if state.focus == Focus::Processes && index == selected {
            theme::selected()
        } else if duplicate == "!" {
            theme::gauge(Color::Yellow)
        } else if proc.is_root {
            theme::muted()
        } else {
            ratatui::style::Style::default()
        };
        rows.push(styled(text, style));
    }
    frame.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), inner(area));
}

fn render_containers(frame: &mut Frame, state: &mut AppState, area: Rect, ctx: &RenderContext<'_>) {
    state.rects.containers = Some(area);
    let title = format!(
        " CONTAINERS [2] sort={} filter={} ",
        state.container_sort.label(),
        if state.container_filter.is_empty() {
            "-"
        } else {
            &state.container_filter
        }
    );
    frame.render_widget(Block::default().borders(Borders::ALL).title(title), area);
    let width = area.width.saturating_sub(2) as usize;
    let name_width = width.saturating_sub(30).min(28);
    let mut rows = vec![styled(
        format!(
            "{:<width$} {:>7} {:>6}  {}",
            "NAME",
            "MEM",
            "CPU%",
            "STATUS",
            width = name_width
        ),
        theme::header(),
    )];
    let selected = state.container_index(ctx.containers);
    for (index, view) in ctx
        .containers
        .iter()
        .take(area.height.saturating_sub(2) as usize)
        .enumerate()
    {
        let marker = if state.focus == Focus::Containers && index == selected {
            "▶"
        } else {
            " "
        };
        let text = format!(
            "{}{:<width$} {:>7} {:>6.1}  {}",
            marker,
            clip(&view.name, name_width),
            view.mem_mb,
            view.cpu_pct,
            view.status,
            width = name_width
        );
        let style = if state.focus == Focus::Containers && index == selected {
            theme::selected()
        } else {
            ratatui::style::Style::default()
        };
        rows.push(styled(text, style));
    }
    frame.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), inner(area));
}

fn render_usage(frame: &mut Frame, state: &mut AppState, area: Rect, ctx: &RenderContext<'_>) {
    state.rects.usage = Some(area);
    let title = format!(
        " USAGE [3] - who is using memory? sort={} filter={} ",
        state.usage_sort.label(),
        if state.usage_filter.is_empty() {
            "-"
        } else {
            &state.usage_filter
        }
    );
    frame.render_widget(Block::default().borders(Borders::ALL).title(title), area);
    let width = area.width.saturating_sub(2) as usize;
    let bar_w = 10usize.min(width.saturating_sub(64).max(6));
    let label_w = 24usize.min(width.saturating_sub(52 + bar_w).max(10));
    let note_w = width.saturating_sub(44 + label_w + bar_w).max(8);
    let mut rows = vec![styled(
        format!(
            "{:<12} {:<label_w$} {:>7} {:>7} {:>7}  {:<bar_w$}  {}",
            "BADGE",
            "NAME",
            "RAM",
            "SWAP",
            "TOTAL",
            "SHARE",
            "WHY / SAFE?",
            label_w = label_w,
            bar_w = bar_w
        ),
        theme::header(),
    )];
    let max = ctx
        .usage
        .iter()
        .map(|row| row.total_mb())
        .max()
        .unwrap_or(1)
        .max(1);
    let selected = state.usage_index(ctx.usage);
    let visible = area.height.saturating_sub(4) as usize;
    for (index, row) in ctx.usage.iter().take(visible).enumerate() {
        let marker = if state.focus == Focus::Usage && index == selected {
            "▶"
        } else {
            " "
        };
        let text = format!(
            "{}{:<12} {:<label_w$} {:>7} {:>7} {:>7}  {:<bar_w$}  {}",
            marker,
            row.badge,
            clip(&row.label, label_w),
            row.ram_mb,
            row.swap_mb,
            row.total_mb(),
            bar(row.total_mb(), max, bar_w),
            clip(&row.note, note_w),
            label_w = label_w,
            bar_w = bar_w
        );
        let style = if state.focus == Focus::Usage && index == selected {
            theme::selected()
        } else if row.badge == "[WATCH]" {
            theme::gauge(Color::Yellow)
        } else {
            Style::default()
        };
        rows.push(styled(text, style));
    }
    if ctx.usage.is_empty() {
        rows.push(line("No app or container data yet."));
    }
    rows.push(line(""));
    rows.push(styled(
        "This tab explains only. Use APPS or CONTAINERS to change anything.",
        theme::muted(),
    ));
    frame.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), inner(area));
}

fn render_events(frame: &mut Frame, state: &mut AppState, area: Rect, ctx: &RenderContext<'_>) {
    state.rects.events = Some(area);
    frame.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title(" EVENTS [4] - OOM kills and session restarts "),
        area,
    );
    let mut rows = Vec::new();
    if ctx.events.is_empty() {
        rows.push(line("No OOM kills or session restarts recorded."));
        rows.push(line("The daemon will record events here automatically."));
    }
    for event in ctx
        .events
        .iter()
        .take(area.height.saturating_sub(3) as usize)
    {
        let color = if event.kind == "oom-kill" {
            Color::Red
        } else {
            Color::Gray
        };
        rows.push(styled(
            format!(
                "{} [{}] {}",
                event.timestamp,
                event.kind,
                clip(&event.detail, 100)
            ),
            theme::gauge(color),
        ));
    }
    frame.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), inner(area));
}

fn render_footer(frame: &mut Frame, state: &AppState, area: Rect, ctx: &RenderContext<'_>) {
    let status = format!(
        "mode={} | updated {}s ago | RAM {} MB available | SWAP {:.0}% | pressure {:.2} | {} | ? help | : commands | Tab=change pane",
        ctx.cfg.mode,
        state.last_refresh.elapsed().as_secs(),
        ctx.snap.mem.available_mb,
        ctx.snap.mem.swap_pct,
        ctx.snap.psi_mem_full,
        if state.mouse_enabled { "mouse on" } else { "mouse off" },
    );
    let mut rows = vec![styled(status, theme::muted())];
    if let Some(error) = &state.last_error {
        rows.push(styled(
            format!("data warning: {}", error),
            theme::gauge(Color::Yellow),
        ));
    }
    for toast in &state.toasts {
        rows.push(styled(
            format!("* {}", toast.text),
            theme::severity(toast.severity),
        ));
    }
    frame.render_widget(
        Paragraph::new(rows)
            .block(Block::default().borders(Borders::ALL).title(" STATUS "))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn help_lines() -> Vec<Line<'static>> {
    vec![
        styled("KEYS", theme::title()),
        line("  ? / F1          help screen"),
        line("  :               command palette"),
        line("  /               filter current pane"),
        line("  r               refresh now"),
        line("  Tab / 1-4       change pane (APPS, CONTAINERS, USAGE, EVENTS)"),
        line("  Up Down j k     move selection"),
        line("  PgUp PgDn       page through list"),
        line("  Enter           details for selection"),
        line("  o               cycle sort (USAGE sorts by total)"),
        line("  3               USAGE explains who is using memory"),
        line("  K               terminate process (confirmed)"),
        line("  N               lower process priority (confirmed)"),
        line("  s               stop/start container (confirmed)"),
        line("  Esc             cancel or close"),
        line("  q               quit"),
        styled("MOUSE", theme::title()),
        line("  click tab       change pane"),
        line("  click pane      focus pane"),
        line("  click row       select row"),
        line("  click header    cycle sort"),
        line("  wheel           scroll selection"),
    ]
}

fn first_run_lines(page: u8) -> Vec<Line<'static>> {
    match page {
        0 => vec![
            styled("WELCOME TO LIGHTGUARD", theme::title()),
            line(""),
            line("This is a memory helper for your computer."),
            line("It checks RAM, swap, apps and containers every 2 seconds."),
            line(""),
            line("It starts in observe mode: it only warns you."),
            line("Nothing is closed or killed unless you say so."),
        ],
        1 => vec![
            styled("WHO IS USING MEMORY?", theme::title()),
            line(""),
            line("Press 3 for the USAGE tab."),
            line("It groups Brave processes into one Brave browser row."),
            line("It shows RAM, swap (overflow memory), total and a plain SAFE? note."),
            line(""),
            line("USAGE only explains. APPS and CONTAINERS are where changes happen."),
            line("Rows marked KEEP are important parts of your desktop."),
        ],
        _ => vec![
            styled("SIMPLE KEYS", theme::title()),
            line(""),
            line("  1 2 3 4     change tab        Tab   next tab"),
            line("  Up Down    move row           Enter details"),
            line("  ?          help               :     commands"),
            line("  q          quit"),
            line(""),
            line("Destructive keys always show what will happen before acting."),
            line("You can open this guide again with ?."),
        ],
    }
}

fn render_overlay(frame: &mut Frame, state: &mut AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help => {
            let _ = modal(frame, " HELP ", help_lines(), 80, 80);
        }
        Overlay::FirstRun(page) => {
            let mut rows = first_run_lines(*page);
            rows.push(line(""));
            rows.push(styled(
                format!(
                    "[<-] previous   [Enter] {}   [Esc] skip setup",
                    if *page >= 2 { "finish" } else { "next" }
                ),
                theme::header(),
            ));
            let _ = modal(frame, " FIRST RUN ", rows, 70, 55);
        }
        Overlay::Confirm(confirm) => {
            let mut rows: Vec<Line<'static>> =
                vec![styled(confirm.title.clone(), theme::gauge(Color::Red))];
            rows.push(line(""));
            for text in &confirm.lines {
                rows.push(line(clip(text, 100)));
            }
            rows.push(line(""));
            rows.push(styled("[y] YES   [Esc / Enter / n] NO", theme::header()));
            let area = modal(frame, " CONFIRM ACTION ", rows, 65, 45);
            let button_y = area.y.saturating_add(area.height.saturating_sub(2));
            state.rects.confirm_yes = Some(Rect::new(area.x.saturating_add(2), button_y, 8, 1));
            state.rects.confirm_no = Some(Rect::new(area.x.saturating_add(14), button_y, 20, 1));
        }
        Overlay::Palette => {
            let entries = actions::palette_matches(&state.palette_input);
            let mut rows = vec![line(format!("command> {}_", state.palette_input))];
            for (index, entry) in entries.iter().enumerate() {
                let style = if index == state.palette_index {
                    theme::selected()
                } else {
                    ratatui::style::Style::default()
                };
                rows.push(styled(format!("  {}", entry), style));
            }
            let area = centered_rect(70, 60, frame.area());
            frame.render_widget(Clear, area);
            let body = inner(area);
            frame.render_widget(
                Paragraph::new(vec![rows[0].clone()])
                    .block(Block::default().borders(Borders::ALL).title(" COMMANDS ")),
                area,
            );
            let list_area = Rect {
                x: body.x,
                y: body.y.saturating_add(1),
                width: body.width,
                height: body.height.saturating_sub(1),
            };
            state.rects.palette_list = Some(list_area);
            frame.render_widget(
                Paragraph::new(rows.split_off(1)).wrap(Wrap { trim: false }),
                list_area,
            );
        }
        Overlay::Filter => {
            let rows = vec![
                line(format!("filter> {}_", state.filter_input)),
                line(""),
                line("Enter applies. Esc cancels. Matches name, command, PID, image or status."),
            ];
            let _ = modal(frame, " FILTER ", rows, 65, 25);
        }
        Overlay::Details(details) => {
            let rows = details
                .lines
                .iter()
                .map(|text| line(clip(text, 120)))
                .collect();
            let _ = modal(frame, &details.title, rows, 75, 60);
        }
    }
}

pub fn render(frame: &mut Frame, state: &mut AppState, ctx: &RenderContext<'_>) {
    let compact = frame.area().height < 32;
    let trend_height = if compact { 0 } else { 7 };
    let footer_height = if compact { 4 } else { 6 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Length(trend_height),
            Constraint::Min(8),
            Constraint::Length(footer_height),
        ])
        .split(frame.area());
    render_header(frame, state, chunks[0], ctx);
    render_tabbar(frame, state, chunks[1]);
    render_gauges(frame, chunks[2], ctx);
    if !compact {
        render_trend(frame, state, chunks[3], ctx);
    }
    match state.focus {
        Focus::Processes => render_processes(frame, state, chunks[4], ctx),
        Focus::Containers => render_containers(frame, state, chunks[4], ctx),
        Focus::Usage => render_usage(frame, state, chunks[4], ctx),
        Focus::Events => render_events(frame, state, chunks[4], ctx),
    }
    render_footer(frame, state, chunks[5], ctx);
    render_overlay(frame, state);
}
