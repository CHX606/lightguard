use crate::policy::{Action, NotificationConfig};
use std::process::Command;

const MAX_LINES: usize = 6;
const MAX_LINE_CHARS: usize = 120;

pub struct Notifier {
    id: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub title: String,
    pub body: String,
    pub severity: String,
    pub expire_ms: u64,
}

impl Notifier {
    pub fn new() -> Self {
        Self { id: None }
    }

    pub fn update(&mut self, notification: &Notification, app_name: &str, icon: &str) {
        let args = notification_args(self.id, notification, app_name, icon);
        match Command::new("notify-send").args(&args).output() {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                if let Some(id) = text
                    .lines()
                    .next()
                    .and_then(|line| line.trim().parse::<u32>().ok())
                {
                    self.id = Some(id);
                }
            }
            Ok(output) => {
                let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
                eprintln!("notify-send failed: {}", detail);
            }
            Err(error) => eprintln!("notify-send unavailable: {}", error),
        }
    }
}

impl Default for Notifier {
    fn default() -> Self {
        Self::new()
    }
}

pub fn ok_notification(expire_ms: u64) -> Notification {
    Notification {
        title: "Lightguard: OK".to_string(),
        body: "Memory pressure is normal.".to_string(),
        severity: "info".to_string(),
        expire_ms,
    }
}

pub fn expire_ms(severity: &str, cfg: &NotificationConfig) -> u64 {
    match severity {
        "critical" => cfg.critical_expire_ms,
        "warn" => cfg.warn_expire_ms,
        _ => cfg.ok_expire_ms,
    }
}

pub fn build_summary<'a>(actions: impl Iterator<Item = &'a Action>) -> Option<Notification> {
    let actions: Vec<&Action> = actions.collect();
    if actions.is_empty() {
        return None;
    }

    let mut seen: Vec<String> = Vec::new();
    for action in &actions {
        let line = if action.reason.trim().is_empty() {
            action.target.trim().to_string()
        } else {
            format!("{} - {}", action.target, action.reason)
        };
        if !seen.iter().any(|existing| existing == &line) {
            seen.push(line);
        }
    }

    let mut body_lines: Vec<String> = seen
        .iter()
        .take(MAX_LINES)
        .map(|line| truncate(line, MAX_LINE_CHARS))
        .collect();
    if seen.len() > MAX_LINES {
        body_lines.push(format!("+{} more", seen.len() - MAX_LINES));
    }

    let severity = actions
        .iter()
        .map(|action| action.severity.as_str())
        .max_by_key(|value| severity_rank(value))
        .unwrap_or("info")
        .to_string();
    let title = if actions.len() == 1 {
        format!("Lightguard: {}", actions[0].target)
    } else {
        format!("Lightguard: {} alerts", actions.len())
    };

    Some(Notification {
        title,
        body: body_lines.join("\n"),
        severity,
        expire_ms: 0,
    })
}

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 3,
        "warn" => 2,
        _ => 1,
    }
}

fn urgency(severity: &str) -> &'static str {
    match severity {
        "critical" => "critical",
        "warn" => "normal",
        _ => "low",
    }
}

fn truncate(value: &str, max: usize) -> String {
    let count = value.chars().count();
    let mut output: String = value.chars().take(max).collect();
    if count > max {
        output.push_str("...");
    }
    output
}

fn notification_args(
    id: Option<u32>,
    notification: &Notification,
    app_name: &str,
    icon: &str,
) -> Vec<String> {
    let icon_name = if notification.severity == "info" {
        "dialog-information"
    } else {
        icon
    };
    let mut args = vec![
        "-a".to_string(),
        app_name.to_string(),
        "-i".to_string(),
        icon_name.to_string(),
        "-c".to_string(),
        "sys".to_string(),
        "-u".to_string(),
        urgency(&notification.severity).to_string(),
        "-t".to_string(),
        notification.expire_ms.to_string(),
        "-p".to_string(),
    ];
    if let Some(id) = id {
        args.push("-r".to_string());
        args.push(id.to_string());
    }
    args.push(notification.title.clone());
    args.push(notification.body.clone());
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::ActionKind;

    fn action(target: &str, reason: &str, severity: &str) -> Action {
        Action {
            kind: ActionKind::Notify,
            target: target.to_string(),
            reason: reason.to_string(),
            severity: severity.to_string(),
        }
    }

    #[test]
    fn build_summary_combines_and_dedupes() {
        let actions = [
            action("memory warning", "available 900MB", "warn"),
            action(
                "runaway process: brave",
                "memory growth rate above threshold",
                "warn",
            ),
            action("memory warning", "available 900MB", "warn"),
        ];
        let summary = build_summary(actions.iter()).expect("summary");
        assert_eq!(summary.title, "Lightguard: 3 alerts");
        assert_eq!(summary.severity, "warn");
        assert_eq!(summary.body.lines().count(), 2);
        assert!(summary.body.contains("available 900MB"));
        assert!(summary.body.contains("runaway process: brave"));
    }

    #[test]
    fn build_summary_prefers_highest_severity() {
        let actions = [
            action(
                "duplicate process group: brave",
                "multiple instances",
                "info",
            ),
            action("memory critical", "available 200MB", "critical"),
        ];
        let summary = build_summary(actions.iter()).expect("summary");
        assert_eq!(summary.severity, "critical");
    }

    #[test]
    fn build_summary_caps_long_lists() {
        let actions: Vec<Action> = (0..10)
            .map(|index| action(&format!("alert {}", index), "details", "warn"))
            .collect();
        let summary = build_summary(actions.iter()).expect("summary");
        assert!(summary.body.contains("+4 more"));
        assert!(summary.body.lines().count() <= MAX_LINES + 1);
    }

    #[test]
    fn notification_args_replace_existing_notification() {
        let notification = ok_notification(5000);
        let args = notification_args(Some(42), &notification, "lightguard", "dialog-warning");
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "-r" && pair[1] == "42"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "-u" && pair[1] == "low"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "-t" && pair[1] == "5000"));
        assert_eq!(args.last().expect("body"), "Memory pressure is normal.");
    }

    #[test]
    fn notification_args_omit_replace_id_for_first_notification() {
        let notification = Notification {
            title: "Lightguard: warning".to_string(),
            body: "swap pressure".to_string(),
            severity: "warn".to_string(),
            expire_ms: 12000,
        };
        let args = notification_args(None, &notification, "lightguard", "dialog-warning");
        assert!(!args.iter().any(|arg| arg == "-r"));
        assert!(args
            .windows(2)
            .any(|pair| pair[0] == "-i" && pair[1] == "dialog-warning"));
    }

    #[test]
    fn expiries_follow_severity() {
        let cfg = NotificationConfig {
            ok_expire_ms: 5000,
            warn_expire_ms: 12000,
            critical_expire_ms: 120000,
            ..NotificationConfig::default()
        };
        assert_eq!(expire_ms("critical", &cfg), 120000);
        assert_eq!(expire_ms("warn", &cfg), 12000);
        assert_eq!(expire_ms("info", &cfg), 5000);
    }
}
