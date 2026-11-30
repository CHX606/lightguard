# Pull request

## Summary

What changed and why? Link the related issue if there is one.

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --all-targets -- -D warnings` passes
- [ ] `cargo test --release` passes
- [ ] `cargo build --release` passes
- [ ] Tests were added or updated for behavior changes
- [ ] README.md and config.toml.example were updated for CLI, TUI, config, daemon, or MCP changes
- [ ] Screenshots and recordings are small and fully redacted
- [ ] Observe mode remains the default; read-only commands stay read-only
- [ ] Protected processes and containers are respected; no protection checks were bypassed
- [ ] No root requirement was introduced; MCP tools that change state remain confirmation-gated
- [ ] No secrets, tokens, usernames, hostnames, private paths, or user data are logged or committed
- [ ] Safety implications are described above, including any privileged or destructive behavior

## Release note

Describe user-visible changes, config migration steps, and safety impact. Write "None" if no release note is needed.
