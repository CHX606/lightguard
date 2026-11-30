<div align="center">

# lightguard

**A local-first memory pressure monitor and safety assistant for Linux.**

Understand what is using memory, spot pressure before it becomes an OOM event, and review cleanup options before anything is stopped.

[Features](#what-lightguard-does) · [Install](#install-from-source) · [Safety](#safety-first) · [CLI](#command-line) · [Contributing](#contributing)

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Platform: Linux](https://img.shields.io/badge/platform-Linux%20%7C%20Ubuntu-orange.svg)
![Language: Rust](https://img.shields.io/badge/language-Rust-orange.svg)

</div>

> **Default to observe. Review before taking action.** Lightguard is designed to explain memory pressure—not silently kill your apps.

## Why Lightguard?

Linux gives you plenty of raw memory and process data, but it can be hard to turn that into a useful answer when your desktop slows down. Lightguard brings memory, swap, pressure, processes, containers, and recent OOM evidence into one local CLI and terminal dashboard.

It is useful for:

- Ubuntu and Linux desktop users investigating slowdowns or OOM kills
- Developers running Docker containers alongside memory-hungry tools
- People running local AI models, browsers, games, or large builds
- Linux workstation and homelab users who want a quick pressure check

## What Lightguard does

- Reports RAM, swap, memory/CPU pressure (PSI), load, temperature, disk use, and a pressure forecast.
- Lists processes by memory use and groups related browser processes in the dashboard.
- Shows Docker container memory, limits, swap, and CPU when Docker is available.
- Searches local journal data for OOM kills and GNOME session restarts.
- Estimates whether a configured application may fit before you launch it.
- Provides a full-screen TUI and local MCP tools for compatible assistants.
- Uses a replaceable desktop notification rather than stacking repeated alerts.

Forecasts and launch-cost estimates are heuristics based on local measurements/configuration; they are guidance, not guarantees.

## See it in action

Try these commands after installation:

```bash
lightguard status
lightguard top 10
lightguard whatif brave
lightguard tui
```

The TUI includes **Apps**, **Containers**, **Usage**, and **Events** views. A real screenshot or short terminal recording would make this section even more useful; contributions are welcome.

## Install from source

Lightguard currently builds from source with the stable Rust toolchain. Docker is optional; it is only needed for container information/actions. `journalctl` and desktop notification support are also optional integrations.

```bash
# Install Rust if you do not already have it: https://rustup.rs/
git clone https://github.com/scorpikhemraj/lightguard.git
cd lightguard
cargo build --release

mkdir -p "$HOME/.local/bin" "$HOME/.config/lightguard" "$HOME/.config/systemd/user"
install -m 755 target/release/lightguard "$HOME/.local/bin/lightguard"

# Add ~/.local/bin to PATH if needed (for Bash):
# echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
# source ~/.bashrc

# Install the example config only if you do not already have one.
if [ ! -e "$HOME/.config/lightguard/config.toml" ]; then
  install -m 644 config.toml.example "$HOME/.config/lightguard/config.toml"
fi

lightguard status
lightguard tui
```

To run the background user service and desktop notifications, install and start the included systemd user unit:

```bash
install -m 644 lightguard.service "$HOME/.config/systemd/user/lightguard.service"
systemctl --user daemon-reload
systemctl --user enable --now lightguard.service
systemctl --user status lightguard.service
```

Check daemon logs with `journalctl --user -u lightguard -f`. The unit starts the binary from `~/.local/bin/lightguard`.

### Uninstall

```bash
systemctl --user disable --now lightguard.service
rm -f "$HOME/.config/systemd/user/lightguard.service"
rm -f "$HOME/.local/bin/lightguard"
systemctl --user daemon-reload
```

This leaves your configuration and local history in place. Remove `~/.config/lightguard/` or Lightguard's user data separately only if you want to delete them.

## Safety first

The default configuration uses `mode = "observe"`. In observe mode, the daemon samples and reports; it does not automatically terminate processes or stop containers. Read-only monitoring does not require root access.

Some commands intentionally take action. Read the output and check your configuration before using them:

| Command | Behavior |
| --- | --- |
| `lightguard free` | Dry run: reports potential cleanup; does not execute it. |
| `lightguard enforce-free` | Executes configured cleanup actions. |
| `lightguard kill <pid>` | Terminates one non-root, non-protected user process. |
| `lightguard guard run <command...>` | Tries to launch under a systemd user memory cap; if `systemd-run` fails, the current implementation falls back to launching without that cap. |
| `lightguard maintenance <command...>` | Runs cleanup actions, then starts the requested command with reduced scheduling priority. |
| Daemon `mode = "enforce"` | Allows policy-triggered cleanup actions. Do not enable unless you understand and want that behavior. |

Protect important process and container names in `~/.config/lightguard/config.toml`. Review the example configuration before changing mode or using an action command. A memory cap is not a guarantee that a command will complete successfully.

## Command-line

```bash
lightguard status                 # memory, pressure, system and forecast
lightguard top 20                 # largest processes
lightguard containers             # Docker container usage (Docker optional)
lightguard oom-log 24             # recent OOM/session-restart evidence
lightguard forecast               # pressure forecast
lightguard whatif brave           # estimate whether an app may fit
lightguard incident-report 24     # local incident summary
lightguard free                   # dry-run cleanup
lightguard tui                    # interactive dashboard
```

Run `lightguard` with no arguments to see the complete command list. Some commands depend on local system capabilities and permissions; for example, journal access may vary by distribution and user configuration.

### TUI keys

| Key | Action |
| --- | --- |
| `1` / `2` / `3` / `4` | Apps / Containers / Usage / Events |
| `Tab` | Next tab |
| `↑` / `↓` or `j` / `k` | Move selection |
| `Enter` | Open details or run the selected action |
| `/` | Filter |
| `o` | Change sort |
| `?` | Help |
| `:` | Command palette |
| `q` | Quit |

The TUI can expose actions. Review what an action does before selecting it.

## Configuration

The example config is installed at `~/.config/lightguard/config.toml`. It starts in observe mode and supports protected process/container lists, optional containers, thresholds, notifications, and estimated launch costs.

See [`config.toml.example`](config.toml.example) for all available options. For example, keep monitoring in observe mode and add names you never want considered for cleanup to the protected lists:

```toml
mode = "observe"
protected_processes = ["gnome-shell", "lightguard", "my-important-app"]
protected_containers = ["my-database"]
```

## Docker and system integration

- **Docker:** optional. Container views and container cleanup require access to the Docker socket/CLI. Docker access can grant broad control over the Docker host; only configure access you trust.
- **systemd user session:** used by the included background service and for memory-capped launches. Normal read-only CLI commands do not require it.
- **journalctl:** used for local OOM/session-restart evidence; available events depend on journal permissions and distribution.
- **Desktop notifications:** require a working desktop notification service and `notify-send`.

Lightguard reads local Linux process/system data. Its core monitor does not require a cloud account or remote service. Building from source downloads Rust dependencies through Cargo.

## OpenCode MCP

Lightguard provides a local MCP stdio server. Add it to your OpenCode configuration (adapt the file location and permissions to your setup):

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

Use confirmation/ask permissions for tools that can change system state. Example questions: “What is using memory?”, “Is it safe to launch Brave?”, and “Show OOM evidence from the last 24 hours.”

## Troubleshooting

- **`lightguard: command not found`:** confirm `~/.local/bin` is on `PATH`, or run `~/.local/bin/lightguard` directly.
- **Service fails to start:** check `systemctl --user status lightguard` and `journalctl --user -u lightguard -e`; confirm the binary exists at `~/.local/bin/lightguard`.
- **No container data:** check that Docker is installed/running and your user has access to its socket. Docker is not required for other features.
- **No journal events:** check whether your user can read the relevant journal entries. Results depend on the distribution and permissions.
- **No notifications:** check that a desktop session, notification daemon, and `notify-send` are available.

If you report a bug, include your Linux distribution, Lightguard version, the command you ran, and relevant error output. Remove usernames, paths, or other private details first.

## Development

```bash
cargo test --release
cargo clippy --all-targets -- -D warnings
cargo build --release
```

`Cargo.lock` is committed to make builds of this end-user application reproducible. Contributions should remain local-first, non-destructive by default, and readable in a terminal. Please include tests for behavior changes and describe any safety implications in the pull request.

## Roadmap

Ideas and contributions welcome:

- Screenshots and short demo recording
- Prebuilt Linux releases and package installation
- Exportable Markdown/HTML incident reports
- TUI tray/status integration
- More container budgets and trend alerts
- Named profiles for work, gaming, and low-memory systems

Roadmap items are ideas, not promises or currently available features.

## Contributing and support

Bug reports, feature ideas, and pull requests are welcome. Please include steps to reproduce issues and avoid posting sensitive logs or system details. Run the development checks above before submitting changes.

- [Report a bug or request a feature](https://github.com/scorpikhemraj/lightguard/issues)
- [Browse the source](https://github.com/scorpikhemraj/lightguard)

## License

Lightguard is licensed under the [MIT License](LICENSE).
