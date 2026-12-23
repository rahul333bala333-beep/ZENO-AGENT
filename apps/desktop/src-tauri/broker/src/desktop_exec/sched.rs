//! Schedules for routines: create (reviewed), list, stop, and the ticker
//! that runs due routines or reports missed ones.

use super::*;
use crate::schedules::{self, Rule, Tick};
use crate::store::ScheduleRow;

impl Broker {
    pub(super) fn exec_schedule(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        use Action::*;
        match a {
            ScheduleRoutine { name, when } => self.create_schedule(ctx, ord, name, when),
            ListSchedules => {
                let rows = self.schedules();
                let mut say = String::new();
                let res = self.step(ctx, ord, "schedule.list", None, json!({}), false, |_| {
                    say = if rows.is_empty() {
                        "You have no schedules. Say \"run work mode every weekday at nine\" to make one.".into()
                    } else {
                        let items: Vec<String> = rows.iter().map(schedule_line).collect();
                        format!("{} schedule(s): {}.", rows.len(), items.join("; "))
                    };
                    Ok((StepStatus::Verified, format!("{} schedule(s)", rows.len()), None))
                });
                Done::from(&res, say, "")
            }
            StopSchedule { name } => {
                let rows = self.schedules();
                let matching: Vec<ScheduleRow> = match name {
                    Some(n) => {
                        let names: Vec<String> = rows.iter().map(|r| r.routine.clone()).collect();
                        match crate::fuzzy::best_match(n, &names) {
                            Some(m) => rows.iter().filter(|r| &r.routine == m).cloned().collect(),
                            None => return Done::clarify(format!("There's no schedule for \"{n}\".")),
                        }
                    }
                    None => rows,
                };
                if matching.is_empty() {
                    return Done::ok("There are no schedules to stop.");
                }
                let n = matching.len();
                let store = &self.store;
                let res = self.step(ctx, ord, "schedule.cancel", None, json!({"count": n.to_string()}), true, |_| {
                    let mut removed = 0;
                    for r in &matching {
                        if store.lock().delete_schedule(&r.id).unwrap_or(false) {
                            removed += 1;
                        }
                    }
                    Ok((if removed == n { StepStatus::Verified } else { StepStatus::Unverified }, format!("{removed} schedule(s) removed"), None))
                });
                Done::from(&res, format!("Stopped {n} schedule(s): {}.", matching.iter().map(|r| format!("\"{}\"", r.routine)).collect::<Vec<_>>().join(", ")), "")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }

    pub fn schedules(&self) -> Vec<ScheduleRow> {
        self.store.lock().list_schedules().unwrap_or_default()
    }

    /// Test and repair hook: move a schedule's next run (RFC 3339).
    #[doc(hidden)]
    pub fn set_schedule_next_run(&self, routine: &str, next: &str) -> bool {
        let rows = self.schedules();
        let Some(r) = rows.iter().find(|r| r.routine == routine) else { return false };
        self.store.lock().set_schedule_next(&r.id, Some(next)).is_ok()
    }

    fn create_schedule(&self, ctx: &Ctx, ord: u32, name: &str, when: &str) -> Done {
        let routines = self.list_routines();
        let names: Vec<String> = routines.iter().map(|r| r.name.clone()).collect();
        let Some(rname) = crate::fuzzy::best_match(name, &names).cloned() else {
            return Done::clarify(format!("I don't have a routine called \"{name}\". Make one first: \"when I say {name}, open …\"."));
        };
        let off = super::assist::local_offset();
        let now = ids::now();
        let Some(rule) = schedules::parse_rule(when, now.to_offset(off).date()) else {
            return Done::clarify("When should it run? For example \"every weekday at 9 am\" or \"every Monday at 18:30 until 31 March\".");
        };
        let Some(next) = schedules::next_after(&rule, now, off) else { return Done::clarify("That end date has already passed.") };
        let dup = self.schedules().into_iter().any(|r| r.routine == rname && serde_json::from_str::<Rule>(&r.rule_json).ok().as_ref() == Some(&rule));
        if dup {
            return Done::ok(format!("\"{rname}\" is already scheduled {}.", schedules::describe(&rule)));
        }
        let steps = routines.iter().find(|r| r.name == rname).map(|r| r.steps_json.clone()).unwrap_or_default();
        let step_lines: Vec<String> = serde_json::from_str::<Vec<Action>>(&steps).map(|v| v.iter().map(|a| a.summary()).collect()).unwrap_or_default();
        let desc = schedules::describe(&rule);
        let first = next.to_offset(off);
        let mut details = vec![
            format!("Routine: \"{rname}\" ({} step(s))", step_lines.len()),
            format!("When: {desc} (your local time)"),
            format!("First run: {} {:02}:{:02}", first.date(), first.hour(), first.minute()),
            "Runs only while ZENO is running. A run more than 2 minutes late is reported as missed, never run late.".into(),
            "Each run uses your current permissions; steps that need a review still ask you then.".into(),
        ];
        details.extend(step_lines.iter().map(|s| format!("• {s}")));
        let rule_json = serde_json::to_string(&rule).unwrap_or_default();
        let id = ids::new_id("sched");
        let store = &self.store;
        let next_s = ids::rfc3339(next);
        let res = self.reviewed_step(ctx, ord, "schedule.create", json!({"routine": rname, "rule": desc}), format!("Schedule \"{rname}\" {desc}?"), details, |_| {
            store.lock().insert_schedule(&id, &rname, &rule_json, Some(&next_s)).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
            let ok = store.lock().list_schedules().map(|v| v.iter().any(|r| r.id == id && r.active)).unwrap_or(false);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("schedule stored; next run {next_s}"), None))
        });
        Done::from(&res, format!("Scheduled \"{rname}\" {desc}. First run: {} at {:02}:{:02}.", first.date(), first.hour(), first.minute()), "")
    }

    /// Called by the background ticker: run due schedules, report missed
    /// ones, and keep each schedule's next run current.
    pub fn schedule_tick(&self) {
        let now = ids::now();
        let off = super::assist::local_offset();
        for r in self.schedules().into_iter().filter(|r| r.active) {
            let Ok(rule) = serde_json::from_str::<Rule>(&r.rule_json) else { continue };
            let Some(due_s) = r.next_run.clone() else { continue };
            let Some(due) = ids::parse_rfc3339(&due_s) else { continue };
            let t = schedules::tick(due, now);
            if t == Tick::NotYet {
                continue;
            }
            let next = schedules::next_after(&rule, now.max(due), off).map(ids::rfc3339);
            let result = if t == Tick::Run { "started" } else { "missed" };
            // One tick wins: the row moves on before anything runs.
            if !self.store.lock().advance_schedule(&r.id, &due_s, &ids::now_rfc3339(), result, next.as_deref()).unwrap_or(false) {
                continue;
            }
            match t {
                Tick::Missed => {
                    let at = due.to_offset(off);
                    self.record_notice(
                        "schedule",
                        Some(&format!("{}:{due_s}", r.id)),
                        "Scheduled routine missed",
                        &format!("\"{}\" was due at {:02}:{:02} on {} while ZENO wasn't running or the PC was asleep. It wasn't run late.", r.routine, at.hour(), at.minute(), at.date()),
                        "your schedule (missed)",
                        false,
                        None,
                    );
                }
                Tick::Run => {
                    let me = self.self_ref.lock().upgrade();
                    let name = r.routine.clone();
                    std::thread::spawn(move || {
                        let Some(b) = me else { return };
                        let intent = crate::parser::desktop_intent(crate::contracts::Source::Typed, vec![Action::RunRoutine { name: name.clone() }]);
                        let o = crate::cancel::background(|| b.run_actions(intent, vec![Action::RunRoutine { name: name.clone() }], Instant::now(), None));
                        b.record_notice("schedule", None, &format!("Scheduled: {name}"), &format!("{} {}", o.label.unwrap_or("Done:"), o.reply), "your schedule", false, None);
                    });
                }
                Tick::NotYet => {}
            }
        }
    }
}

fn schedule_line(r: &ScheduleRow) -> String {
    let rule = serde_json::from_str::<Rule>(&r.rule_json).map(|x| schedules::describe(&x)).unwrap_or_default();
    let off = super::assist::local_offset();
    let next = r.next_run.as_deref().and_then(ids::parse_rfc3339).map(|t| {
        let l = t.to_offset(off);
        format!(", next {} {:02}:{:02}", l.date(), l.hour(), l.minute())
    });
    format!("\"{}\" {rule}{}{}", r.routine, if r.active { next.unwrap_or_default() } else { " (ended)".into() }, r.last_result.as_ref().map(|x| format!(", last {x}")).unwrap_or_default())
}
