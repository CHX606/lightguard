# Contributing to Lightguard

Lightguard is a local-first Linux memory monitor with a CLI, terminal dashboard, background daemon, and local MCP server. Keep changes local-first, non-destructive by default, and readable in a terminal. Read the [README](README.md) safety section before changing behavior.

## Prerequisites

- Linux and a stable Rust toolchain (`rustup`; see https://rustup.rs/).
- Optional integrations: Docker CLI/socket, `systemd --user`, `journalctl`, and `notify-send`.
- No root access. Do not add commands or tests that require root.

## Local setup

```bash
cargo build --release
```

Run the binary from `target/release/lightguard`, or install it as described in the README. The daemon unit runs as a user service; keep it that way.

## Checks

Run all four checks before opening a pull request:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --release
cargo build --release
```

Fix warnings instead of suppressing them. Keep `Cargo.lock` updated when dependencies change.

## Safety-first expectations

- Observe mode stays the default. Read-only commands must not stop processes or containers.
- Actions must be explicit and reviewable. Never bypass protected process/container lists.
- Run unprivileged. Do not require `sudo`, root, or additional privileges for new features.
- Never log or print secrets, tokens, passwords, usernames, hostnames, private paths, or user data. Redact fixtures and example logs.
- MCP tools that change state must remain confirmation-gated; read-only tools must stay read-only.
- Forecasts and launch estimates are heuristics, not guarantees. Do not present them as certainties.
- Do not add destructive behavior to startup, defaults, or tests.

## Adding tests

- Put unit tests in a `#[cfg(test)]` module beside the code they cover; see `src/policy.rs`, `src/predict.rs`, and `src/tui/state.rs`.
- Cover parsing, config defaults, protection checks, thresholds, forecast math, formatting, and redaction.
- Use deterministic inputs. Do not depend on live Docker, journal contents, desktop notifications, root, or host memory state.
- Add or update a test for every behavior change, including CLI output and MCP tool behavior.
- Verify with `cargo test --release`.

## Docs and assets

- Update [README.md](README.md) and [config.toml.example](config.toml.example) when CLI, TUI, config, daemon, or MCP behavior changes. Keep the safety table and command list accurate.
- Keep help text and documentation consistent with the implementation.
- Screenshots and recordings must be small and fully redacted: no private paths, usernames, hostnames, tokens, or logs. Link new assets from the README.
- Do not commit generated secrets or unredacted terminal captures.

## Commits and pull requests

- Keep commits focused and write clear subjects. Reference the issue when there is one.
- In the pull request, describe what changed, why, checks run, user-visible behavior, and safety implications.
- Add screenshots for UI changes when useful. Note any config migration needed.
- Follow the pull request template and the [Code of Conduct](CODE_OF_CONDUCT.md).

## Issues and reports

- Use the bug report or feature request form. Include OS/distro, `lightguard --version`, the command or tool, expected and actual behavior, redacted logs, reproduction steps, and safety impact.
- Search existing issues first. Security vulnerabilities belong in private reporting, not public issues; see [SECURITY.md](SECURITY.md).

## Release notes

- State user-visible changes in the pull request: new commands/tools, config keys, defaults, fixes, breaking changes, and safety behavior.
- Include migration steps for config changes and call out any change to destructive or privileged behavior.
- Write "None" when no release note is needed.
