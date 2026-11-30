# Security Policy

## Supported versions

Only the latest release receives security fixes. Upgrade to the current release before reporting an issue; older versions are not supported.

## Reporting a vulnerability

Use GitHub private vulnerability reporting for this repository: open the Security tab and choose "Report a vulnerability", or use https://github.com/scorpikhemraj/lightguard/security/advisories/new. If that is unavailable, contact the maintainers privately through GitHub. Do not open a public issue or discussion for a security report.

Include:

- affected version (`lightguard --version`) and OS/distro
- command, MCP tool, daemon mode, or config involved
- impact and the conditions needed to trigger it
- a minimal reproduction with logs redacted

## Response expectations

- We aim to acknowledge a report within 7 days and provide an initial assessment within 14 days.
- We keep reports confidential, work with you on a fix, and coordinate disclosure timing.
- Credit is given if you want it. If you receive no response, contact the maintainers once more through GitHub rather than opening a public issue.

## Safe disclosure

- Do not publish exploit details or proof of concept code before a fix is available or the maintainers agree.
- Test only on systems you own or are authorized to test. Do not use action commands, enforce mode, or Docker operations against shared systems while investigating.
- Redact tokens, passwords, usernames, hostnames, private paths, and other personal data from logs and reports.
- Prefer read-only commands and minimal data collection when reproducing a problem.

## Running Lightguard safely

Run Lightguard unprivileged, as a normal user. It does not need root for monitoring. Give it Docker socket access only when you trust that Docker installation and have reviewed protected container names; Docker socket access can grant broad control of the host. Keep the default observe mode unless you deliberately want cleanup actions, and use confirmation prompts for state-changing MCP tools.
