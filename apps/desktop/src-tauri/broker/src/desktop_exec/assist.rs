//! Phase 3/4 assistant actions: device and network status, power plans,
//! session power requests, Settings routes, reminders, opt-in alert rules,
//! "why did you tell me?" and the daily briefing.

use super::*;
use crate::adapters::desktop::{DeviceStatus, SessionOp};
use crate::proactive::{self, AlertConfig};
use crate::reminders;

pub(crate) const ALERTS_PREF: &str = "alerts";

/// Spoken summary of what Windows reported (never filled in when missing).
pub(crate) fn describe_devices(s: &DeviceStatus, what: &str) -> String {
    let wifi = match &s.wifi {
        None => "No Wi-Fi adapter is reported.".to_string(),
        Some(w) if w.radio_on == Some(false) => "Wi-Fi is turned off.".to_string(),
        Some(w) if w.connected => match (&w.ssid, w.signal) {
            (Some(ssid), Some(sig)) => format!("Wi-Fi is connected to {ssid} with {sig}% signal."),
            (Some(ssid), None) => format!("Wi-Fi is connected to {ssid}."),
            _ => "Wi-Fi is connected.".to_string(),
        },
        Some(_) => "Wi-Fi is on but not connected.".to_string(),
    };
    let bt = match s.bluetooth_on {
        None => "No Bluetooth radio is reported.".to_string(),
        Some(false) => "Bluetooth is off.".to_string(),
        Some(true) if s.bluetooth_connected.is_empty() => "Bluetooth is on; no devices are connected.".to_string(),
        Some(true) => format!("Bluetooth is on; connected: {}.", s.bluetooth_connected.join(", ")),
    };
    let net = match (s.network_connected, s.internet) {
        (Some(true), Some(true)) => "You're online.".to_string(),
        (Some(true), Some(false)) => "You're on a network without internet access.".to_string(),
        (Some(false), _) => "You're not connected to any network.".to_string(),
        _ => "I can't read the network state.".to_string(),
    };
    let batt = match s.battery_percent {
        None => "This PC reports no battery.".to_string(),
        Some(p) => {
            let src = match (s.on_battery, s.charging) {
                (Some(true), _) => "on battery power",
                (Some(false), Some(true)) => "plugged in and charging",
                (Some(false), _) => "plugged in, not charging",
                _ => "power source unknown",
            };
            format!("Battery is at {p}%, {src}.")
        }
    };
    let power = s.power_plan.as_ref().map(|p| format!("The power plan is {p}.")).unwrap_or_else(|| "Windows didn't report a power plan.".into());
    match what {
        "wifi" => wifi,
        "bluetooth" => bt,
        "network" => format!("{net} {wifi}"),
        "battery" => batt,
        "power" => power,
        _ => [net, wifi, bt, batt, power].join(" "),
    }
}

impl Broker {
    pub(crate) fn alert_config(&self) -> AlertConfig {
        self.store
            .lock()
            .get_pref(ALERTS_PREF)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<AlertConfig>(&s).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn set_alert_config(&self, cfg: &AlertConfig) -> Result<AlertConfig, String> {
        let c = cfg.clone().sanitized();
        let json = serde_json::to_string(&c).map_err(|e| e.to_string())?;
        self.store.lock().set_pref(ALERTS_PREF, &json).map_err(|e| e.to_string())?;
        Ok(c)
    }

    /// Persist a notice for the notification center and emit it.
    pub(crate) fn record_notice(&self, rule: &str, key: Option<&str>, title: &str, body: &str, source: &str, queued: bool, job: Option<&crate::jobs::Job>) {
        let queued = queued || self.notices_held(rule);
        let measured = ids::now_rfc3339();
        let _ = self.store.lock().insert_notification(&ids::new_id("ntf"), rule, key, title, body, source, &measured, queued);
        self.remember_result(&format!("{title}: {body}"));
        if !queued {
            (self.sink)(BrokerEvent::Notify { title: title.into(), body: body.into(), job_id: job.map(|j| j.id.clone()), rule: rule.into(), measured_at: measured });
        }
    }

    pub(super) fn exec_assist(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        use Action::*;
        match a {
            DeviceStatus { what } => {
                let dd = self.desktop.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "device.status", None, json!({"what": what}), false, |_| {
                    let s = dd.devices().map_err(Self::adapter_err)?;
                    say = describe_devices(&s, what);
                    Ok((StepStatus::Verified, format!("read {what}"), None))
                });
                Done::from(&res, say, "")
            }
            PowerPlans => {
                let dd = self.desktop.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "device.status", None, json!({"what": "power"}), false, |_| {
                    let ps = dd.power_plans().map_err(Self::adapter_err)?;
                    let names: Vec<String> = ps.iter().map(|p| if p.active { format!("{} (active)", p.name) } else { p.name.clone() }).collect();
                    say = format!("Power plans: {}.", names.join(", "));
                    Ok((StepStatus::Verified, format!("{} plans", ps.len()), None))
                });
                Done::from(&res, say, "")
            }
            SetPowerPlan { name } => self.set_power_plan(ctx, ord, name),
            Session { op } => self.session_power(ctx, ord, *op),
            OpenSettings { page } => {
                let Some((label, uri)) = crate::actions::SETTINGS_PAGES.iter().find(|(n, _, _)| n == page).map(|(n, u, _)| (*n, *u)) else {
                    return Done::clarify("Which Settings page?");
                };
                let dd = self.desktop.clone();
                let res = self.step(ctx, ord, "settings.open", None, json!({"page": label}), true, |_| {
                    dd.open_uri(uri).map_err(Self::adapter_err)?;
                    Ok((StepStatus::Verified, format!("{uri} opened"), None))
                });
                Done::from(&res, format!("Opened {label} settings. Make the change there; I won't count it as done."), "")
            }
            Remind { due, text } => self.create_reminder(ctx, ord, due, text),
            ListReminders => {
                let rows = self.store.lock().list_reminders(true, 20).unwrap_or_default();
                if rows.is_empty() {
                    return Done::ok("You have no pending reminders.");
                }
                let off = local_offset();
                let now = ids::now();
                let items: Vec<String> = rows
                    .iter()
                    .filter_map(|r| ids::parse_rfc3339(&r.due_at).map(|d| format!("{} {}", reminders::describe(d, now, off), r.text)))
                    .collect();
                Done::ok(format!("{} pending: {}.", rows.len(), items.join("; ")))
            }
            CancelReminders { about } => {
                let rows = self.store.lock().list_reminders(true, 100).unwrap_or_default();
                let pick: Vec<_> = match about {
                    Some(t) => {
                        let t = reminders::normalized_text(t);
                        rows.into_iter().filter(|r| reminders::normalized_text(&r.text).contains(&t)).collect()
                    }
                    None => rows,
                };
                if pick.is_empty() {
                    return Done::ok("There are no matching pending reminders.");
                }
                let st = &self.store;
                let mut n = 0;
                let res = self.step(ctx, ord, "reminder.cancel", None, json!({"count": pick.len().to_string()}), true, |_| {
                    for r in &pick {
                        if st.lock().settle_reminder(&r.id, "cancelled").map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))? {
                            n += 1;
                        }
                    }
                    let still = st.lock().list_reminders(true, 100).unwrap_or_default();
                    let ok = pick.iter().all(|p| !still.iter().any(|s| s.id == p.id));
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("{n} cancelled"), None))
                });
                Done::from(&res, format!("Cancelled {n} reminder{}.", if n == 1 { "" } else { "s" }), "")
            }
            AlertRule { rule, on } => self.alert_rule(ctx, ord, rule, *on),
            ExplainNotice => {
                let last = self.store.lock().list_notifications(1).ok().and_then(|v| v.into_iter().next());
                let Some(n) = last else { return Done::ok("I haven't sent you any notifications.") };
                let when = ids::parse_rfc3339(&n.measured_at).map(|t| reminders::describe(t, ids::now(), local_offset())).unwrap_or(n.measured_at.clone());
                let off = if crate::proactive::RULES.iter().any(|(r, _)| *r == n.rule) { " Say \"disable that alert\" to turn this rule off." } else { "" };
                Done::ok(format!("\"{}\" came from {}, measured {when}.{off}", n.title, n.source))
            }
            Briefing => self.briefing(),
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn set_power_plan(&self, ctx: &Ctx, ord: u32, name: &str) -> Done {
        let plans = match self.desktop.power_plans() {
            Ok(p) => p,
            Err(e) => return Done::refuse(format!("I can't read the power plans: {e}. You can change the power mode in Settings > System > Power.")),
        };
        let want = name.to_lowercase();
        let Some(target) = plans.iter().find(|p| p.name.to_lowercase() == want).cloned() else {
            let have: Vec<String> = plans.iter().map(|p| p.name.clone()).collect();
            return Done::clarify(format!("This PC has no \"{name}\" plan. Available: {}.", have.join(", ")));
        };
        let before = plans.iter().find(|p| p.active).cloned();
        if target.active {
            return Done::ok(format!("{} is already the active power plan.", target.name));
        }
        let dd = self.desktop.clone();
        let details = vec![
            format!("Current plan: {}", before.as_ref().map(|b| b.name.clone()).unwrap_or_else(|| "unknown".into())),
            format!("New plan: {}", target.name),
            "Uses Windows' power-scheme API; no registry edits. Security services and background apps are not changed.".into(),
            "Undo: say \"undo that\" (restores the previous plan if nobody changed it since).".into(),
        ];
        let t2 = target.clone();
        let res = self.reviewed_step(ctx, ord, "power.plan", json!({"plan": target.guid, "name": target.name}), format!("Switch the power plan to {}?", target.name), details, |_| {
            let after = dd.set_power_plan(&t2.guid).map_err(Self::adapter_err)?;
            let ok = after.iter().any(|p| p.guid == t2.guid && p.active);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("active plan now {}", after.iter().find(|p| p.active).map(|p| p.name.as_str()).unwrap_or("?")), None))
        });
        if res.status == StepStatus::Verified {
            if let Some(b) = before.clone() {
                self.push_undo(UndoEntry::PowerPlan { before_guid: b.guid, before_name: b.name, after_guid: target.guid.clone() });
            }
        }
        Done::from(&res, format!("The power plan is now {}.", target.name), format!("I asked Windows to switch to {}, but it doesn't read back as active.", target.name))
    }

    fn session_power(&self, ctx: &Ctx, ord: u32, op: SessionOp) -> Done {
        let dd = self.desktop.clone();
        if op == SessionOp::CancelShutdown {
            let mut none = false;
            let res = self.step(ctx, ord, "session.cancel", None, json!({}), true, |_| match dd.session(op) {
                Ok(_) => Ok((StepStatus::Verified, "pending shutdown cancelled".into(), None)),
                Err(crate::adapters::AdapterError::Other(m)) if m.contains("no shutdown") => {
                    none = true;
                    Ok((StepStatus::Verified, "nothing was pending".into(), None))
                }
                Err(e) => Err(Self::adapter_err(e)),
            });
            return Done::from(&res, if none { "No shutdown or restart was scheduled." } else { "Cancelled the scheduled shutdown or restart." }, "");
        }
        let (op_s, delay, title) = match op {
            SessionOp::Lock => ("lock", 0, "Lock the PC now?".to_string()),
            SessionOp::Sleep => ("sleep", 0, "Put the PC to sleep now?".to_string()),
            SessionOp::Restart { delay_s } => ("restart", delay_s, format!("Restart the PC in {}?", crate::actions::human_delay(delay_s))),
            SessionOp::Shutdown { delay_s } => ("shutdown", delay_s, format!("Shut down the PC in {}?", crate::actions::human_delay(delay_s))),
            SessionOp::CancelShutdown => unreachable!(),
        };
        let unsaved = dd.unsaved_windows();
        let mut details = Vec::new();
        if matches!(op, SessionOp::Restart { .. } | SessionOp::Shutdown { .. }) {
            details.push("Windows shows its own notice and asks open apps to close normally. Nothing is force-closed.".into());
            details.push("To call it off, say \"cancel the shutdown\" before the time runs out.".into());
        } else if op == SessionOp::Lock {
            details.push("Your apps keep running; sign in again to continue.".into());
        } else {
            details.push("Apps keep their state; unsaved work stays in memory while the PC sleeps.".into());
        }
        if unsaved.is_empty() {
            details.push("No window title shows unsaved changes (not every app marks them).".into());
        } else {
            details.push(format!("May have unsaved work: {}", unsaved.join("; ")));
        }
        let mut msg = String::new();
        let res = self.reviewed_step(ctx, ord, "session.power", json!({"op": op_s, "delay_s": delay.to_string()}), title, details, |_| {
            msg = dd.session(op).map_err(Self::adapter_err)?;
            let st = match op {
                SessionOp::Lock => {
                    std::thread::sleep(Duration::from_millis(800));
                    if dd.session_locked() == Some(true) { StepStatus::Verified } else { StepStatus::Unverified }
                }
                _ => StepStatus::Verified,
            };
            Ok((st, msg.clone(), None))
        });
        let ok = match op {
            SessionOp::Lock => "Locked.".to_string(),
            SessionOp::Sleep => "The PC slept and is awake again.".to_string(),
            SessionOp::Restart { delay_s } => format!("Restart scheduled in {}. Say \"cancel the shutdown\" to stop it.", crate::actions::human_delay(delay_s)),
            SessionOp::Shutdown { delay_s } => format!("Shutdown scheduled in {}. Say \"cancel the shutdown\" to stop it.", crate::actions::human_delay(delay_s)),
            SessionOp::CancelShutdown => unreachable!(),
        };
        Done::from(&res, ok, "Windows accepted the lock request, but I couldn't confirm the session is locked.")
    }

    fn create_reminder(&self, ctx: &Ctx, ord: u32, due: &reminders::Due, text: &str) -> Done {
        let off = local_offset();
        let now = ids::now();
        let Some(at) = reminders::resolve(due, now, off) else { return Done::clarify("I couldn't work out that time. Try \"in 10 minutes\" or \"at 5:30 pm\".") };
        let text: String = text.chars().take(200).collect();
        let pending: Vec<(String, time::OffsetDateTime)> = self
            .store
            .lock()
            .list_reminders(true, 200)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| ids::parse_rfc3339(&r.due_at).map(|d| (r.text, d)))
            .collect();
        let when = reminders::describe(at, now, off);
        if reminders::is_duplicate(&text, at, &pending) {
            return Done::ok(format!("You already have that reminder {when}; I didn't add it twice."));
        }
        let id = ids::new_id("rem");
        let st = &self.store;
        let due_s = ids::rfc3339(at);
        let res = self.step(ctx, ord, "reminder.create", None, json!({"due": due_s, "chars": text.chars().count().to_string()}), true, |_| {
            st.lock().insert_reminder(&id, &text, &due_s).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
            let ok = st.lock().list_reminders(true, 500).map(|v| v.iter().any(|r| r.id == id && r.due_at == due_s)).unwrap_or(false);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("pending reminder due {due_s}"), None))
        });
        Done::from(&res, format!("I'll remind you {when}: {text}."), "")
    }

    fn alert_rule(&self, ctx: &Ctx, ord: u32, rule: &str, on: bool) -> Done {
        let rule = if rule == "*last" {
            match self.store.lock().list_notifications(1).ok().and_then(|v| v.into_iter().next()) {
                Some(n) if proactive::RULES.iter().any(|(r, _)| *r == n.rule) => n.rule,
                Some(n) => return Done::clarify(format!("The last notice (\"{}\") isn't from an alert rule. Which alert?", n.title)),
                None => return Done::clarify("Which alert? For example \"turn off low battery alerts\"."),
            }
        } else {
            rule.to_string()
        };
        let mut cfg = self.alert_config();
        if !cfg.set_rule(&rule, on) {
            return Done::clarify("Which alert?");
        }
        let mut saved = None;
        let res = self.step(ctx, ord, "alerts.config", None, json!({"rule": rule, "on": on.to_string()}), true, |_| {
            let c = self.set_alert_config(&cfg).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e))?;
            saved = Some(c);
            let back = self.alert_config();
            let mut probe = back.clone();
            let ok = probe.set_rule(&rule, on) && probe == back;
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("{rule} = {on}"), None))
        });
        let name = proactive::rule_name(&rule);
        let detail = match (rule.as_str(), saved.as_ref()) {
            ("battery_low", Some(c)) => format!(" I'll tell you once when the battery drops below {}% on battery power.", c.battery_threshold),
            ("cpu_high", Some(c)) => format!(" I'll tell you when CPU stays above {:.0}%.", c.cpu_threshold),
            ("memory_high", Some(c)) => format!(" I'll tell you when memory stays above {:.0}%.", c.memory_threshold),
            ("disk_low", Some(c)) => format!(" I'll tell you when a drive has less than {:.0} GB free.", c.disk_free_gb),
            _ => String::new(),
        };
        Done::from(&res, if on { format!("{name} alerts are on.{detail} Change thresholds and quiet hours in Automations.") } else { format!("{name} alerts are off.") }, "")
    }

    fn briefing(&self) -> Done {
        let off = local_offset();
        let now = ids::now();
        let mut parts: Vec<String> = Vec::new();
        let rem = self.store.lock().list_reminders(true, 5).unwrap_or_default();
        match rem.first().and_then(|r| ids::parse_rfc3339(&r.due_at).map(|d| (d, r.text.clone()))) {
            Some((d, t)) => parts.push(format!("Next reminder {}: {t}.", reminders::describe(d, now, off))),
            None => parts.push("No reminders pending.".into()),
        }
        parts.push("Calendar isn't connected, so I can't list meetings.".into());
        let running: Vec<String> = self.jobs.lock().values().filter(|j| *j.state.lock() == "running").map(|j| j.title.clone()).collect();
        if running.is_empty() {
            parts.push("No background jobs are running.".into());
        } else {
            parts.push(format!("Running: {}.", running.join(", ")));
        }
        let missed = self.store.lock().list_reminders(false, 20).unwrap_or_default().into_iter().filter(|r| r.state == "missed").count();
        if missed > 0 {
            parts.push(format!("{missed} reminder{} passed while ZENO was closed.", if missed == 1 { "" } else { "s" }));
        }
        if let Some(n) = self.store.lock().list_notifications(20).unwrap_or_default().into_iter().find(|n| !n.read) {
            parts.push(format!("Latest unread notice: {}.", n.title));
        }
        if self.granted(Scope::Connector("devices".into())) {
            if let Ok(s) = self.desktop.devices() {
                if let Some(p) = s.battery_percent {
                    parts.push(format!("Battery {p}%."));
                }
                if s.internet == Some(false) || s.network_connected == Some(false) {
                    parts.push("The network is down.".into());
                }
            }
        }
        Done::ok(parts.join(" "))
    }

    /// One background tick: fire due reminders, then (when an alert rule is
    /// on and its interval has passed) sample and evaluate the alert rules.
    pub(crate) fn proactive_tick(&self, last_sample: &mut Option<Instant>) {
        // Reminders more than 2 minutes overdue (ZENO was closed or asleep)
        // are missed: reported, never fired late as if on time.
        let missed = self.store.lock().miss_overdue_reminders(120).unwrap_or_default();
        for r in missed {
            self.record_notice("reminder", None, "Missed reminder", &format!("While ZENO wasn't running: {}", r.text), "reminder you created (missed)", false, None);
        }
        let due: Vec<_> = self
            .store
            .lock()
            .list_reminders(true, 50)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| ids::parse_rfc3339(&r.due_at).map(|d| d <= ids::now()).unwrap_or(false))
            .collect();
        for r in due {
            // settle first: a reminder fires once even if two ticks race.
            if self.store.lock().settle_reminder(&r.id, "fired").unwrap_or(false) {
                self.record_notice("reminder", Some(&r.id), "Reminder", &r.text, "reminder you created", false, None);
                (self.sink)(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text: format!("Reminder: {}", r.text) });
            }
        }
        let cfg = self.alert_config();
        if !cfg.any_enabled() {
            return;
        }
        if last_sample.map(|t| t.elapsed() < Duration::from_secs(cfg.interval_s as u64)).unwrap_or(false) {
            return;
        }
        *last_sample = Some(Instant::now());
        let s = self.alert_sample(&cfg);
        let now_ms = ids::now().unix_timestamp() as u64 * 1000;
        let hour = ids::now().to_offset(local_offset()).hour() as u32;
        let notices = self.alerts.lock().evaluate(&cfg, &s, now_ms, hour);
        for n in notices {
            let source = format!("the \"{}\" rule you turned on", proactive::rule_name(&n.rule));
            self.record_notice(&n.rule, Some(&n.key), &n.title, &n.body, &source, n.queued, None);
        }
    }

    fn alert_sample(&self, cfg: &AlertConfig) -> proactive::Sample {
        let mut s = proactive::Sample::default();
        let need_sys = cfg.cpu_high || cfg.memory_high || cfg.disk_low || cfg.battery_low;
        if need_sys {
            if let Ok(snap) = self.desktop.system_snapshot(500, &crate::cancel::CancelToken::detached()) {
                s.cpu = Some(snap.cpu);
                if snap.memory_total_mb > 0 {
                    s.memory_percent = Some(snap.memory_used_mb as f64 * 100.0 / snap.memory_total_mb as f64);
                }
                s.disks = snap.disks.iter().map(|d| (d.drive.clone(), d.free_gb, d.total_gb)).collect();
                s.battery_percent = snap.battery_percent;
                s.on_battery = snap.on_battery;
                s.top_cpu = snap.top_cpu.first().map(|p| p.name.clone());
                s.top_memory = snap.top_memory.first().map(|p| p.name.clone());
            }
        }
        if cfg.network_down {
            if let Ok(d) = self.desktop.devices() {
                s.network_up = match (d.network_connected, d.internet) {
                    (Some(c), Some(i)) => Some(c && i),
                    (Some(c), None) => Some(c),
                    _ => None,
                };
            }
        }
        if cfg.app_not_responding {
            s.hung = self.desktop.hung_windows();
        }
        s
    }
}

pub(crate) fn local_offset() -> time::UtcOffset {
    time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::desktop::WifiState;

    #[test]
    fn device_summary_only_states_what_was_reported() {
        let s = DeviceStatus {
            wifi: Some(WifiState { adapter: "AX201".into(), connected: true, ssid: Some("Home".into()), signal: Some(80), radio_on: Some(true) }),
            bluetooth_on: Some(true),
            bluetooth_connected: vec!["Headset".into()],
            network_connected: Some(true),
            internet: Some(true),
            power_plan: Some("Balanced".into()),
            battery_percent: Some(55),
            on_battery: Some(true),
            charging: Some(false),
        };
        assert_eq!(describe_devices(&s, "wifi"), "Wi-Fi is connected to Home with 80% signal.");
        assert_eq!(describe_devices(&s, "bluetooth"), "Bluetooth is on; connected: Headset.");
        assert_eq!(describe_devices(&s, "battery"), "Battery is at 55%, on battery power.");
        let none = DeviceStatus::default();
        assert_eq!(describe_devices(&none, "battery"), "This PC reports no battery.");
        assert_eq!(describe_devices(&none, "wifi"), "No Wi-Fi adapter is reported.");
        assert_eq!(describe_devices(&none, "network"), "I can't read the network state. No Wi-Fi adapter is reported.");
    }
}
