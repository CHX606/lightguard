mod actions;
mod state;
mod theme;
mod usage;
mod views;

use crate::docker;
use crate::history::History;
use crate::mem;
use crate::oom;
use crate::policy::Config;
use crate::predict;
use crate::procs;
use actions::{handle_key, handle_mouse};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use state::AppState;
use std::error::Error;
use usage::UsageRow;
use std::io;
use std::time::{Duration, Instant};
use views::RenderContext;

pub fn run(cfg: Config) -> Result<(), Box<dyn Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let result = run_app(&mut terminal, cfg);
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;
    result
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    mut cfg: Config,
) -> Result<(), Box<dyn Error>> {
    let mut app = AppState::new();
    let history = History::new();
    let mut processes = Vec::new();
    let mut containers = Vec::new();
    let mut events = Vec::new();
    let mut duplicates = Vec::new();
    let mut usage_rows: Vec<UsageRow> = Vec::new();
    let mut series = Vec::new();
    let mut last_refresh = Instant::now() - Duration::from_secs(10);
    let mut docker_error: Option<String> = None;
    app.last_error = docker_error.clone();

    loop {
        if last_refresh.elapsed() >= Duration::from_secs(2) {
            processes = procs::list();
            duplicates = procs::duplicates(&processes, 2);
            match docker::views() {
                Ok(views) => {
                    containers = views;
                    docker_error = None;
                }
                Err(error) => {
                    containers.clear();
                    docker_error = Some(error);
                }
            }
            usage_rows = usage::rows(&processes, &containers);
            events = oom::recent(24);
            series = history.series(120);
            last_refresh = Instant::now();
            app.last_refresh = last_refresh;
            app.last_error = docker_error.clone();
        }

        let visible_processes = app.visible_processes(&processes);
        let visible_containers = app.visible_containers(&containers);
        let visible_usage = app.visible_usage(&usage_rows);
        app.sync_selection(&visible_processes, &visible_containers, &visible_usage);
        app.expire_toasts();

        let snap = mem::snapshot();
        let recent = history.recent(40);
        let forecast = predict::forecast(
            &recent,
            cfg.critical_available_mb,
            cfg.critical_swap_pct,
        );

        {
            let context = RenderContext {
                cfg: &cfg,
                snap: &snap,
                forecast: &forecast,
                processes: &visible_processes,
                containers: &visible_containers,
                usage: &visible_usage,
                events: &events,
                series: &series,
                duplicates: &duplicates,
            };
            terminal.draw(|frame| views::render(frame, &mut app, &context))?;
        }

        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if handle_key(
                        &mut app,
                        key.code,
                        &mut cfg,
                        &visible_processes,
                        &visible_containers,
                        &visible_usage,
                        &events,
                    ) {
                        return Ok(());
                    }
                }
                Event::Mouse(mouse) => {
                    let quit = handle_mouse(
                        &mut app,
                        mouse,
                        &mut cfg,
                        &visible_processes,
                        &visible_containers,
                        &visible_usage,
                    );
                    if quit {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
}
