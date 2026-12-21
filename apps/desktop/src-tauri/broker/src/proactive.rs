//! Proactive alerts (SOP p. 9): opt-in rules with measurable conditions.
//!
//! Every notice says what changed, names its rule and the measurement time,
//! and can be traced back with "Why did you tell me?". Rules are off until
//! the user turns them on. Repeated warnings for the same rule and target
//! are grouped by a dedupe key and held back for a cooldown (15 min
//! default). During quiet hours notices are queued (recorded, not spoken).
//! A notice never counts as permission to act.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertConfig {
    pub battery_low: bool,
    pub battery_threshold: u32,
    /// Re-arm after charging above this.
    pub battery_rearm: u32,
    pub cpu_high: bool,
    pub cpu_threshold: f64,
    pub memory_high: bool,
    pub memory_threshold: f64,
    pub disk_low: bool,
    /// Free space below this many GB on a fixed drive.
    pub disk_free_gb: f64,
    pub network_down: bool,
    pub app_not_responding: bool,
    pub cooldown_min: u32,
    /// Local hours [start, end) with no spoken notices; None = off.
    pub quiet_start: Option<u32>,
    pub quiet_end: Option<u32>,
    /// Sampling interval for the background watcher.
    pub interval_s: u32,
}

impl Default for AlertConfig {
    fn default() -> Self {
        AlertConfig {
            battery_low: false,
            battery_threshold: 20,
            battery_rearm: 25,
            cpu_high: false,
            cpu_threshold: 90.0,
            memory_high: false,
            memory_threshold: 90.0,
            disk_low: false,
            disk_free_gb: 10.0,
            network_down: false,
            app_not_responding: false,
            cooldown_min: 15,
            quiet_start: None,
            quiet_end: None,
            interval_s: 30,
        }
    }
}

impl AlertConfig {
    pub fn any_enabled(&self) -> bool {
        self.battery_low || self.cpu_high || self.memory_high || self.disk_low || self.network_down || self.app_not_responding
    }

    /// Clamp user-edited values to sane ranges (never trust a stored blob).
    pub fn sanitized(mut self) -> Self {
        self.battery_threshold = self.battery_threshold.clamp(5, 90);
        self.battery_rearm = self.battery_rearm.clamp(self.battery_threshold + 1, 100);
        self.cpu_threshold = self.cpu_threshold.clamp(50.0, 100.0);
        self.memory_threshold = self.memory_threshold.clamp(50.0, 100.0);
        self.disk_free_gb = self.disk_free_gb.clamp(0.5, 500.0);
        self.cooldown_min = self.cooldown_min.clamp(1, 24 * 60);
        self.interval_s = self.interval_s.clamp(10, 600);
        self.quiet_start = self.quiet_start.filter(|h| *h < 24);
        self.quiet_end = self.quiet_end.filter(|h| *h < 24);
        self
    }

    pub fn in_quiet_hours(&self, local_hour: u32) -> bool {
        match (self.quiet_start, self.quiet_end) {
            (Some(s), Some(e)) if s != e => {
                if s < e {
                    local_hour >= s && local_hour < e
                } else {
                    local_hour >= s || local_hour < e
                }
            }
            _ => false,
        }
    }

    /// Turn one rule on or off by its id.
    pub fn set_rule(&mut self, rule: &str, on: bool) -> bool {
        let slot = match rule {
            "battery_low" => &mut self.battery_low,
            "cpu_high" => &mut self.cpu_high,
            "memory_high" => &mut self.memory_high,
            "disk_low" => &mut self.disk_low,
            "network_down" => &mut self.network_down,
            "app_not_responding" => &mut self.app_not_responding,
            _ => return false,
        };
        *slot = on;
        true
    }
}

pub const RULES: &[(&str, &str)] = &[
    ("battery_low", "Low battery"),
    ("cpu_high", "High CPU"),
    ("memory_high", "High memory"),
    ("disk_low", "Low disk space"),
    ("network_down", "Network disconnected"),
    ("app_not_responding", "App not responding"),
];

pub fn rule_name(id: &str) -> &'static str {
    RULES.iter().find(|(r, _)| *r == id).map(|(_, n)| *n).unwrap_or("Alert")
}

/// One measurement (only what telemetry reports; None = not available).
#[derive(Debug, Clone, Default)]
pub struct Sample {
    pub battery_percent: Option<u32>,
    pub on_battery: Option<bool>,
    pub cpu: Option<f64>,
    pub memory_percent: Option<f64>,
    /// (drive, free GB, total GB)
    pub disks: Vec<(String, f64, f64)>,
    pub network_up: Option<bool>,
    /// (stable key "pid:start", app label) of windows that failed a
    /// responsiveness check in this sample.
    pub hung: Vec<(String, String)>,
    /// The heaviest process by CPU in this sample (for the CPU notice).
    pub top_cpu: Option<String>,
    pub top_memory: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Notice {
    pub rule: String,
    /// Dedupe key: rule + target.
    pub key: String,
    pub title: String,
    pub body: String,
    /// Spoken/shown now, or queued for quiet hours.
    pub queued: bool,
}

/// Evaluates samples against the config. Holds per-rule state (consecutive
/// readings, armed flags, last notice time per dedupe key).
#[derive(Debug, Default)]
pub struct AlertEngine {
    battery_armed: bool,
    battery_seen: bool,
    cpu_high_count: u32,
    mem_high_count: u32,
    net_down_count: u32,
    net_was_up: bool,
    hung_count: HashMap<String, u32>,
    disk_alerted: HashMap<String, bool>,
    last_sent: HashMap<String, u64>,
}

impl AlertEngine {
    pub fn new() -> Self {
        AlertEngine { battery_armed: true, ..Default::default() }
    }

    fn cooled(&self, key: &str, now_ms: u64, cfg: &AlertConfig) -> bool {
        match self.last_sent.get(key) {
            Some(t) => now_ms.saturating_sub(*t) >= cfg.cooldown_min as u64 * 60_000,
            None => true,
        }
    }

    fn emit(&mut self, out: &mut Vec<Notice>, cfg: &AlertConfig, now_ms: u64, hour: u32, rule: &str, target: &str, body: String) {
        let key = format!("{rule}:{target}");
        if !self.cooled(&key, now_ms, cfg) {
            return;
        }
        self.last_sent.insert(key.clone(), now_ms);
        out.push(Notice { rule: rule.into(), key, title: rule_name(rule).into(), body, queued: cfg.in_quiet_hours(hour) });
    }

    pub fn evaluate(&mut self, cfg: &AlertConfig, s: &Sample, now_ms: u64, local_hour: u32) -> Vec<Notice> {
        let mut out = Vec::new();
        // Battery: on battery and below the threshold; one notice, re-armed
        // only after charging above the re-arm level.
        if cfg.battery_low {
            if let (Some(p), Some(on_batt)) = (s.battery_percent, s.on_battery) {
                self.battery_seen = true;
                if p >= cfg.battery_rearm {
                    self.battery_armed = true;
                }
                if on_batt && p < cfg.battery_threshold && self.battery_armed {
                    self.battery_armed = false;
                    self.emit(&mut out, cfg, now_ms, local_hour, "battery_low", "battery", format!("Battery is at {p}% and the laptop is on battery. Plug in, or open power settings to save energy."));
                }
            }
        }
        // CPU and memory: two consecutive high readings (not a single spike).
        if cfg.cpu_high {
            match s.cpu {
                Some(c) if c >= cfg.cpu_threshold => {
                    self.cpu_high_count += 1;
                    if self.cpu_high_count == 2 {
                        let who = s.top_cpu.as_ref().map(|t| format!(" The busiest app is {t}.")).unwrap_or_default();
                        self.emit(&mut out, cfg, now_ms, local_hour, "cpu_high", "cpu", format!("CPU has stayed at {c:.0}% or more.{who} Say \"why is my PC slow\" for a 30-second check."));
                    }
                }
                Some(_) => self.cpu_high_count = 0,
                None => {}
            }
        }
        if cfg.memory_high {
            match s.memory_percent {
                Some(m) if m >= cfg.memory_threshold => {
                    self.mem_high_count += 1;
                    if self.mem_high_count == 2 {
                        let who = s.top_memory.as_ref().map(|t| format!(" {t} uses the most.")).unwrap_or_default();
                        self.emit(&mut out, cfg, now_ms, local_hour, "memory_high", "memory", format!("Memory use is at {m:.0}%.{who}"));
                    }
                }
                Some(_) => self.mem_high_count = 0,
                None => {}
            }
        }
        // Disk: per drive, once per crossing (re-armed when space recovers).
        if cfg.disk_low {
            for (drive, free, _total) in &s.disks {
                let low = *free < cfg.disk_free_gb;
                let was = self.disk_alerted.get(drive).copied().unwrap_or(false);
                if low && !was {
                    self.disk_alerted.insert(drive.clone(), true);
                    self.emit(&mut out, cfg, now_ms, local_hour, "disk_low", drive, format!("Drive {drive} has {free:.1} GB free, below your {:.0} GB limit. I won't delete anything; ask me to show the largest folders.", cfg.disk_free_gb));
                } else if !low && *free > cfg.disk_free_gb * 1.1 {
                    self.disk_alerted.insert(drive.clone(), false);
                }
            }
        }
        // Network: two failed checks after having been connected.
        if cfg.network_down {
            match s.network_up {
                Some(true) => {
                    self.net_was_up = true;
                    self.net_down_count = 0;
                }
                Some(false) => {
                    self.net_down_count += 1;
                    if self.net_down_count == 2 && self.net_was_up {
                        self.emit(&mut out, cfg, now_ms, local_hour, "network_down", "network", "The network connection is down (two checks failed). Local commands still work.".into());
                    }
                }
                None => {}
            }
        }
        // Not responding: two failed checks with the same process identity.
        if cfg.app_not_responding {
            let now_keys: Vec<String> = s.hung.iter().map(|(k, _)| k.clone()).collect();
            self.hung_count.retain(|k, _| now_keys.contains(k));
            for (k, label) in &s.hung {
                let n = self.hung_count.entry(k.clone()).or_insert(0);
                *n += 1;
                if *n == 2 {
                    self.emit(&mut out, cfg, now_ms, local_hour, "app_not_responding", k, format!("{label} is not responding. I won't close it; you can wait or check it. Unsaved work stays as it is."));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_on() -> AlertConfig {
        AlertConfig { battery_low: true, cpu_high: true, memory_high: true, disk_low: true, network_down: true, app_not_responding: true, ..Default::default() }
    }
    const MIN: u64 = 60_000;

    #[test]
    fn rules_are_off_by_default() {
        let cfg = AlertConfig::default();
        assert!(!cfg.any_enabled());
        let mut e = AlertEngine::new();
        let s = Sample { battery_percent: Some(5), on_battery: Some(true), cpu: Some(100.0), ..Default::default() };
        assert!(e.evaluate(&cfg, &s, 0, 12).is_empty());
        assert!(e.evaluate(&cfg, &s, MIN, 12).is_empty());
    }

    #[test]
    fn battery_notifies_once_and_rearms_after_charging_above_25() {
        let cfg = all_on();
        let mut e = AlertEngine::new();
        let at = |p, b| Sample { battery_percent: Some(p), on_battery: Some(b), ..Default::default() };
        assert!(e.evaluate(&cfg, &at(30, true), 0, 12).is_empty());
        let n = e.evaluate(&cfg, &at(19, true), MIN, 12);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].rule, "battery_low");
        assert!(n[0].body.contains("19%"));
        // Still low much later: no repeat (not re-armed).
        assert!(e.evaluate(&cfg, &at(15, true), 60 * MIN, 12).is_empty());
        // Charged to 22% (below re-arm), unplugged, drops: still nothing.
        assert!(e.evaluate(&cfg, &at(22, false), 61 * MIN, 12).is_empty());
        assert!(e.evaluate(&cfg, &at(18, true), 62 * MIN, 12).is_empty());
        // Charged above 25%: re-armed.
        assert!(e.evaluate(&cfg, &at(30, false), 63 * MIN, 12).is_empty());
        assert_eq!(e.evaluate(&cfg, &at(19, true), 90 * MIN, 12).len(), 1);
    }

    #[test]
    fn plugged_in_low_battery_does_not_alert() {
        let mut e = AlertEngine::new();
        let s = Sample { battery_percent: Some(10), on_battery: Some(false), ..Default::default() };
        assert!(e.evaluate(&all_on(), &s, 0, 12).is_empty());
    }

    #[test]
    fn cpu_needs_two_readings_and_respects_cooldown() {
        let cfg = all_on();
        let mut e = AlertEngine::new();
        let hi = Sample { cpu: Some(97.0), top_cpu: Some("chrome.exe".into()), ..Default::default() };
        let lo = Sample { cpu: Some(20.0), ..Default::default() };
        assert!(e.evaluate(&cfg, &hi, 0, 12).is_empty(), "a single spike is not reported");
        let n = e.evaluate(&cfg, &hi, 30_000, 12);
        assert_eq!(n.len(), 1);
        assert!(n[0].body.contains("chrome.exe"));
        // Drops then rises again within the cooldown: grouped, not repeated.
        e.evaluate(&cfg, &lo, 60_000, 12);
        e.evaluate(&cfg, &hi, 90_000, 12);
        assert!(e.evaluate(&cfg, &hi, 120_000, 12).is_empty());
        // After 15 minutes it can notify again.
        e.evaluate(&cfg, &lo, 16 * MIN, 12);
        e.evaluate(&cfg, &hi, 17 * MIN, 12);
        assert_eq!(e.evaluate(&cfg, &hi, 18 * MIN, 12).len(), 1);
    }

    #[test]
    fn missing_telemetry_never_produces_a_notice() {
        let mut e = AlertEngine::new();
        let s = Sample::default();
        for i in 0..5 {
            assert!(e.evaluate(&all_on(), &s, i * MIN, 12).is_empty());
        }
    }

    #[test]
    fn disk_alerts_once_per_crossing_per_drive() {
        let cfg = all_on();
        let mut e = AlertEngine::new();
        let s = |c: f64, d: f64| Sample { disks: vec![("C:".into(), c, 500.0), ("D:".into(), d, 1000.0)], ..Default::default() };
        let n = e.evaluate(&cfg, &s(5.0, 200.0), 0, 12);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].key, "disk_low:C:");
        assert!(e.evaluate(&cfg, &s(4.0, 200.0), 20 * MIN, 12).is_empty());
        assert_eq!(e.evaluate(&cfg, &s(4.0, 3.0), 21 * MIN, 12).len(), 1, "D: is its own target");
        // C: recovers, then drops again after the cooldown.
        e.evaluate(&cfg, &s(50.0, 3.0), 40 * MIN, 12);
        assert_eq!(e.evaluate(&cfg, &s(5.0, 3.0), 41 * MIN, 12).len(), 1);
    }

    #[test]
    fn network_down_needs_two_checks_after_being_up() {
        let cfg = all_on();
        let mut e = AlertEngine::new();
        let s = |u| Sample { network_up: Some(u), ..Default::default() };
        // Never been up (offline PC): no alert.
        assert!(e.evaluate(&cfg, &s(false), 0, 12).is_empty());
        assert!(e.evaluate(&cfg, &s(false), MIN, 12).is_empty());
        e.evaluate(&cfg, &s(true), 2 * MIN, 12);
        assert!(e.evaluate(&cfg, &s(false), 3 * MIN, 12).is_empty());
        assert_eq!(e.evaluate(&cfg, &s(false), 4 * MIN, 12).len(), 1);
        assert!(e.evaluate(&cfg, &s(false), 5 * MIN, 12).is_empty());
    }

    #[test]
    fn hung_app_needs_two_checks_with_the_same_identity() {
        let cfg = all_on();
        let mut e = AlertEngine::new();
        let h = |k: &str| Sample { hung: vec![(k.into(), "Notepad".into())], ..Default::default() };
        assert!(e.evaluate(&cfg, &h("100:7"), 0, 12).is_empty());
        // A different process (restarted) resets the count.
        assert!(e.evaluate(&cfg, &h("100:8"), MIN, 12).is_empty());
        let n = e.evaluate(&cfg, &h("100:8"), 2 * MIN, 12);
        assert_eq!(n.len(), 1);
        assert!(n[0].body.contains("won't close"));
    }

    #[test]
    fn quiet_hours_queue_notices_and_wrap_midnight() {
        let cfg = AlertConfig { quiet_start: Some(22), quiet_end: Some(7), ..all_on() };
        assert!(cfg.in_quiet_hours(23) && cfg.in_quiet_hours(3) && !cfg.in_quiet_hours(7) && !cfg.in_quiet_hours(12));
        let mut e = AlertEngine::new();
        let s = Sample { battery_percent: Some(10), on_battery: Some(true), ..Default::default() };
        let n = e.evaluate(&cfg, &s, 0, 23);
        assert!(n[0].queued);
        let day = AlertConfig { quiet_start: Some(9), quiet_end: Some(17), ..all_on() };
        assert!(day.in_quiet_hours(9) && !day.in_quiet_hours(17));
    }

    #[test]
    fn sanitize_clamps_stored_values() {
        let c = AlertConfig { battery_threshold: 0, battery_rearm: 0, cpu_threshold: 5.0, cooldown_min: 0, interval_s: 1, quiet_start: Some(99), ..Default::default() }.sanitized();
        assert_eq!(c.battery_threshold, 5);
        assert!(c.battery_rearm > c.battery_threshold);
        assert_eq!(c.cpu_threshold, 50.0);
        assert_eq!(c.cooldown_min, 1);
        assert_eq!(c.interval_s, 10);
        assert_eq!(c.quiet_start, None);
        let mut c = AlertConfig::default();
        assert!(c.set_rule("cpu_high", true) && c.cpu_high);
        assert!(!c.set_rule("format_disk", true));
    }
}
