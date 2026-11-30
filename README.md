# lightguard

```text
 _     _   _   __  __  _   _ ___ ____  
| |   | | | | |  \/  | | | |_ _|  _ \ 
| |__ | |_| | | |\/| | | | || || |_) |
|____| \___/  |_|  |_|  \___/|___|____/
```

**Local-first memory pressure control for Ubuntu and Linux desktops.**

`lightguard` turns raw `/proc`, cgroup, journal, and Docker data into a calm answer:
what is using memory, what is safe to close, and whether the next app will fit.

> Observe by default. Act only when you explicitly allow it.

---

## At a glance

| Need | Command | What you get |
| --- | --- | --- |
| Quick health check | `lightguard status` | RAM, swap, PSI, load, temp, forecast |
| Find memory hogs | `lightguard top 20` | Heaviest processes with RSS and state |
| Inspect containers | `lightguard containers` | Docker memory, swap, limit, and CPU |
| Check launch safety | `lightguard whatif brave` | SAFE or NEEDS CLEANUP with estimated cost |
| Investigate crashes | `lightguard oom-log 24` | OOM kills and session restarts |
| Full dashboard | `lightguard tui` | Apps, Containers, Usage, and Events tabs |
| Ask an AI agent | `lightguard mcp` | Local MCP tools for OpenCode and friends |

---

## Why lightguard?

Most memory tools show numbers. `lightguard` shows decisions.

- It groups browser helper processes instead of flooding the TUI.
- It explains Docker cgroup memory so containers are not double-counted.
- It labels likely-safe cleanup targets without closing them for you.
- It learns launch cost from real memory drops.
- It replaces old desktop notifications instead of stacking popups.

```mermaid
flowchart LR
    PROC[/proc + cgroups/] --> LG[lightguard daemon]
    DOCKER[Docker socket] --> LG
    JOURNAL[journalctl] --> LG
    LG --> HISTORY[history.jsonl]
    LG --> NOTIFY[one replaced notification]
    LG --> CLI[CLI]
    LG --> TUI[TUI]
    LG --> MCP[MCP stdio server]
```

---

## Features

- Memory, swap, PSI, CPU pressure, load, temperature, disk, and committed-memory snapshot
- Pressure forecast and time-to-critical estimate from local history
- Process list with RSS, swap, state, user, and cgroup details
- Docker container memory, swap, limit, and CPU usage from cgroup files
- OOM kill and GNOME session restart evidence from the journal
- Incident reports, duplicate process detection, and launch-cost checks
- Four TUI tabs: `APPS`, `CONTAINERS`, `USAGE`, `EVENTS`
- Usage view with grouping, plain-language badges, and safe-to-close notes
- One desktop notification that updates in place and expires when healthy
- Mouse support, command palette, help overlay, and first-run walkthrough
- MCP tools for status, process, container, OOM, forecast, launch safety, and incident queries

---

## Safety model

`observe` mode is the default. The daemon records samples and sends one replaceable
notification, but does not stop containers or terminate processes.

Explicit commands can take action:

- `lightguard free` is always a dry run
- `lightguard enforce-free` executes cleanup
- `lightguard kill <pid>` terminates one non-protected user process
- `lightguard guard run <cmd...>` launches a command with a `systemd-run` memory cap
- `lightguard maintenance <cmd...>` frees memory, then runs a command with `nice`/`ionice`

Protected processes, protected containers, and optional containers are configured in
`~/.config/lightguard/config.toml`.

---

## Requirements

- Linux with `/proc` and cgroups available
- Ubuntu or another systemd-based distribution
- Rust stable toolchain for building from source
- `systemd --user` for the daemon and memory-capped launches
- Docker CLI/socket access for container views and container cleanup
- `notify-send` for desktop notifications
- `journalctl` access for OOM and session-restart evidence

No root access is required for read-only commands.

---

## 60-second quickstart

```bash
git clone https://github.com/scorpikhemraj/lightguard.git
cd lightguard
cargo build --release

install -Dm755 target/release/lightguard ~/.local/bin/lightguard
install -Dm644 config.toml.example ~/.config/lightguard/config.toml
install -Dm644 lightguard.service ~/.config/systemd/user/lightguard.service

systemctl --user daemon-reload
systemctl --user enable --now lightguard

lightguard status
lightguard tui
```

---

## Configuration

The example config is safe by default:

```toml
mode = "observe"
interval_secs = 2
warn_available_mb = 1200
critical_available_mb = 700
warn_swap_pct = 70.0
critical_swap_pct = 90.0
psi_critical_avg10 = 20.0
cooldown_secs = 90

protected_processes = ["gnome-shell", "opencode", "lightguard", "ptyxis"]
protected_containers = ["ollama"]
optional_containers = ["my-db", "my-cache", "my-web", "my-proxy"]
kill_first_processes = ["brave", "chrome", "firefox"]

[notifications]
enabled = true
app_name = "lightguard"
icon = "dialog-warning"
ok_expire_ms = 5000
warn_expire_ms = 12000
critical_expire_ms = 120000

[launch_cost_mb]
opencode = 800
brave = 1200
firefox = 800
ollama = 1200
my-app = 900
```

### Notification behavior

- All warning and critical alerts in one cycle are merged into one notification.
- The first notification ID is stored in memory and reused with `notify-send --replace-id`.
- The next alert replaces the existing popup instead of creating a new one.
- Multiple alerts are deduplicated, severity-ranked, and capped to a short body.
- When memory recovers, the same notification becomes `Lightguard: OK` and expires.
- Expire times are finite so a daemon restart cannot leave a stuck critical popup.

---

## Run the daemon

```bash
systemctl --user enable --now lightguard
systemctl --user status lightguard
journalctl --user -u lightguard -f
```

The included unit runs `%h/.local/bin/lightguard daemon`.

---

## CLI

```bash
lightguard status
lightguard top 20
lightguard containers
lightguard oom-log 24
lightguard forecast
lightguard whatif brave
lightguard incident-report 24
lightguard free
lightguard restore
lightguard tui
```

Run `lightguard` with no arguments to print all commands.

---

## TUI

```bash
lightguard tui
```

| Key | Action |
| --- | --- |
| `1` / `2` / `3` / `4` | Apps / Containers / Usage / Events |
| `Tab` | Next tab |
| `Up` / `Down` or `j` / `k` | Move selection |
| `Enter` | Open details or run the selected safe action |
| `/` | Filter |
| `o` | Change sort |
| `?` | Help |
| `:` | Command palette |
| `q` | Quit |
| Mouse wheel / click | Scroll / select rows and tabs |

Useful palette commands include `usage`, `what is using memory`, `safe to close`,
`filter usage`, `sort total`, and `sort swap`.

---

## OpenCode MCP setup

Add the local MCP server to your OpenCode config:

```jsonc
{
  "mcp": {
    "lightguard": {
      "type": "local",
      "command": ["lightguard", "mcp"]
    }
  },
  "permission": {
    "lightguard_status": "allow",
    "lightguard_top": "allow",
    "lightguard_containers": "allow",
    "lightguard_oom_log": "allow",
    "lightguard_explain_oom": "allow",
    "lightguard_forecast": "allow",
    "lightguard_whatif": "allow",
    "lightguard_incident_report": "allow",
    "lightguard_free": "ask",
    "lightguard_pause_stack": "ask",
    "lightguard_guard_run": "ask"
  }
}
```

Then ask:

- `what is using memory?`
- `is it safe to launch brave?`
- `show OOM evidence from the last 24 hours`

---

## Development

```bash
cargo test --release
cargo clippy --all-targets -- -D warnings
cargo build --release
```

`Cargo.lock` is committed because this crate builds an end-user binary.

---

## Roadmap

Ideas planned or welcome as contributions:

- Clickable notification actions: `Open TUI`, `Dry-run cleanup`, `Snooze 15m`
- Restore stopped containers automatically after memory recovers
- Desktop tray indicator with status text and forecast
- Optional sound alert for critical pressure
- Exportable Markdown/HTML incident reports
- Optional webhook or email alerts for headless systems
- Named config profiles for work, gaming, and low-power mode
- TUI screenshot and short demo GIF in the README
- Per-container memory budgets and trend alerts

---

## FAQ

**Does lightguard kill apps automatically?**  
No. `observe` is the default. Termination and container stops require explicit commands or `enforce` mode.

**Does it need Docker?**  
No. Docker access only enables container views and container cleanup.

**Why does one notification keep changing?**  
That is intentional. `lightguard` replaces its own notification so your desktop stays quiet while the information stays current.

**Can I disable notifications?**  
Yes. Set `enabled = false` under `[notifications]` in the config.

---

## Contributing

Issues and pull requests are welcome. Please run `cargo test --release` and
`cargo clippy --all-targets -- -D warnings` before submitting a change.

Keep changes local-first, non-destructive by default, and readable in a terminal.

---

## License

MIT. See `LICENSE`.
