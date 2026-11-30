use crate::history::Sample;
use crate::procs::ProcInfo;

#[derive(Clone, Debug, Default)]
pub struct Forecast {
    pub slope_mb_s: f64,
    pub swap_slope_pct_s: f64,
    pub eta_secs: Option<u64>,
    pub samples: usize,
    pub message: String,
}

pub fn linear_slope(values: &[(f64, f64)]) -> f64 {
    let n = values.len();
    if n < 2 {
        return 0.0;
    }
    let mean_x = values.iter().map(|v| v.0).sum::<f64>() / n as f64;
    let mean_y = values.iter().map(|v| v.1).sum::<f64>() / n as f64;
    let numerator = values
        .iter()
        .map(|v| (v.0 - mean_x) * (v.1 - mean_y))
        .sum::<f64>();
    let denominator = values.iter().map(|v| (v.0 - mean_x).powi(2)).sum::<f64>();
    if denominator.abs() < f64::EPSILON {
        0.0
    } else {
        numerator / denominator
    }
}

pub fn forecast(
    samples: &[Sample],
    critical_available_mb: u64,
    critical_swap_pct: f64,
) -> Forecast {
    let mut result = Forecast {
        samples: samples.len(),
        ..Forecast::default()
    };
    if samples.len() < 4 {
        result.message = "collecting baseline".to_string();
        return result;
    }
    let last_ts = samples.last().map(|s| s.ts).unwrap_or(0);
    let memory_points: Vec<(f64, f64)> = samples
        .iter()
        .map(|s| ((s.ts - last_ts) as f64, s.available_mb as f64))
        .collect();
    let swap_points: Vec<(f64, f64)> = samples
        .iter()
        .map(|s| ((s.ts - last_ts) as f64, s.swap_pct))
        .collect();
    result.slope_mb_s = linear_slope(&memory_points);
    result.swap_slope_pct_s = linear_slope(&swap_points);
    let current_available = samples.last().map(|s| s.available_mb as f64).unwrap_or(0.0);
    let current_swap = samples.last().map(|s| s.swap_pct).unwrap_or(0.0);
    let mut eta = None;
    if result.slope_mb_s < -2.0 && current_available > critical_available_mb as f64 {
        eta =
            Some(((current_available - critical_available_mb as f64) / -result.slope_mb_s) as u64);
    }
    if result.swap_slope_pct_s > 0.2 && current_swap < critical_swap_pct {
        let swap_eta = ((critical_swap_pct - current_swap) / result.swap_slope_pct_s) as u64;
        eta = Some(eta.map_or(swap_eta, |v| v.min(swap_eta)));
    }
    result.eta_secs = eta;
    result.message = match eta {
        Some(secs) => format!("critical pressure in ~{}s", secs),
        None => "stable".to_string(),
    };
    result
}

pub fn detect_runaway(previous: &[ProcInfo], current: &[ProcInfo], seconds: f64) -> Vec<String> {
    if seconds <= 0.0 {
        return Vec::new();
    }
    let mut flagged = Vec::new();
    for proc in current {
        if proc.is_root || proc.rss_mb < 100 {
            continue;
        }
        let before = previous.iter().find(|p| p.pid == proc.pid);
        if let Some(before) = before {
            let growth = proc.rss_mb.saturating_sub(before.rss_mb) as f64;
            let rate = growth / seconds;
            let ratio = if before.rss_mb > 0 {
                growth / before.rss_mb as f64
            } else {
                0.0
            };
            if rate > 8.0 && ratio > 0.25 {
                flagged.push(format!(
                    "{} (+{}MB in {:.0}s)",
                    proc.name, growth as u64, seconds
                ));
            }
        }
    }
    flagged
}

pub fn launch_cost(costs: &std::collections::HashMap<String, f64>, name: &str) -> f64 {
    costs
        .get(name)
        .copied()
        .unwrap_or_else(|| match name.to_lowercase().as_str() {
            n if n.contains("vscode") => 1500.0,
            n if n.contains("brave") || n.contains("chrome") => 1200.0,
            n if n.contains("opencode") => 800.0,
            n if n.contains("ollama") => 1200.0,
            n if n.contains("firefox") => 800.0,
            _ => 400.0,
        })
}

pub fn can_launch(
    available_mb: u64,
    costs: &std::collections::HashMap<String, f64>,
    name: &str,
) -> (bool, String) {
    let cost = launch_cost(costs, name);
    let safe = available_mb as f64 > cost + 500.0;
    let message = format!(
        "estimated cost {:.0}MB, available {}MB, {}",
        cost,
        available_mb,
        if safe {
            "safe".to_string()
        } else {
            "cleanup needed".to_string()
        }
    );
    (safe, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slope_detects_decline() {
        let points = vec![(0.0, 1000.0), (1.0, 990.0), (2.0, 980.0), (3.0, 970.0)];
        assert!((linear_slope(&points) + 10.0).abs() < 0.001);
    }

    #[test]
    fn launch_guard_respects_headroom() {
        let costs = std::collections::HashMap::new();
        assert!(!can_launch(900, &costs, "opencode").0);
        assert!(can_launch(2000, &costs, "opencode").0);
    }
}
