//! Local reminders and timers ("Remind me in ten minutes to stretch",
//! "Remind me at 5 pm to call the client", "Set a timer for 3 minutes").
//!
//! Times are resolved in the user's local time zone and confirmed back with
//! the exact clock time. A reminder with the same text within a minute of an
//! existing one is a duplicate and is not created twice. Reminders missed
//! while ZENO was closed are reported as missed, never fired late as if on
//! time (SOP p. 8: skip missed runs and report them on return).

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use time::{Duration, OffsetDateTime, Time, UtcOffset};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Due {
    /// Relative: minutes from now.
    In { minutes: u32 },
    /// Clock time today (or the next occurrence), optionally tomorrow.
    /// `pm` None = unspecified (12-hour times pick the next occurrence).
    At { hour: u32, minute: u32, pm: Option<bool>, tomorrow: bool },
}

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

const AMOUNT: &str = r"(?P<n>\d{1,4}|[a-z]+(?:[ -][a-z]+)?|an?|half\s+an?)";
const UNIT: &str = r"(?P<u>minutes?|mins?|hours?|hrs?|seconds?|secs?)";
const CLOCK: &str = r"(?P<h>\d{1,2}|[a-z]+)(?:[:.](?P<m>\d{2})|\s+(?P<mw>thirty|fifteen|forty[ -]five|o'?clock))?\s*(?P<ap>a\.?m\.?|p\.?m\.?|in the morning|in the evening|at night|in the afternoon)?";

static IN_FIRST: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?:in|after)\s+{AMOUNT}\s+{UNIT}\s+(?:to|that|about|of)\s+(?P<text>.+)$")));
static IN_LAST: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?:to|that|about|of)\s+(?P<text>.+?)\s+(?:in|after)\s+{AMOUNT}\s+{UNIT}$")));
static AT_FIRST: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?P<tm>tomorrow\s+)?(?:at|by)\s+{CLOCK}\s*(?P<tm2>tomorrow)?\s+(?:to|that|about|of)\s+(?P<text>.+)$")));
static AT_LAST: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?:to|that|about|of)\s+(?P<text>.+?)\s+(?P<tm>tomorrow\s+)?(?:at|by)\s+{CLOCK}\s*(?P<tm2>tomorrow)?$")));
static IN_ONLY: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?:in|after)\s+{AMOUNT}\s+{UNIT}$")));
static AT_ONLY: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^remind\s+me\s+(?P<tm>tomorrow\s+)?(?:at|by)\s+{CLOCK}\s*(?P<tm2>tomorrow)?$")));
static PAST: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?P<q>quarter|half)\s+past\s+(?P<h>\d{1,2}|[a-z]+)\b"));
static QUARTER_TO: LazyLock<Regex> = LazyLock::new(|| re(r"\bquarter\s+to\s+(?P<h>\d{1,2}|[a-z]+)\b"));
static TIMER: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^(?:set|start)\s+(?:a\s+)?timer\s+(?:for\s+)?{AMOUNT}\s+{UNIT}(?:\s+(?:for|to)\s+(?P<text>.+))?$")));

fn amount(s: &str) -> Option<f64> {
    let s = s.trim();
    match s {
        "a" | "an" => return Some(1.0),
        "half an" | "half a" => return Some(0.5),
        _ => {}
    }
    crate::actions::number(s).map(|n| n as f64)
}

fn minutes_of(n: &str, unit: &str) -> Option<u32> {
    let a = amount(n)?;
    let m = if unit.starts_with('h') {
        a * 60.0
    } else if unit.starts_with('s') {
        (a / 60.0).max(1.0)
    } else {
        a
    };
    let m = m.round() as u32;
    (1..=7 * 24 * 60).contains(&m).then_some(m)
}

fn clock(c: &regex::Captures) -> Option<(u32, u32, Option<bool>)> {
    let h = crate::actions::number(&c["h"]).filter(|h| *h <= 23)?;
    let m = match (c.name("m"), c.name("mw").map(|x| x.as_str())) {
        (Some(m), _) => m.as_str().parse::<u32>().ok().filter(|m| *m < 60)?,
        (None, Some("thirty")) => 30,
        (None, Some("fifteen")) => 15,
        (None, Some(x)) if x.starts_with("forty") => 45,
        _ => 0,
    };
    let pm = c.name("ap").map(|a| {
        let a = a.as_str();
        a.starts_with('p') || a.contains("evening") || a.contains("night") || a.contains("afternoon")
    });
    if pm.is_some() && !(1..=12).contains(&h) {
        return None;
    }
    Some((h, m, pm))
}

/// Recover the user's own casing for the reminder text.
fn raw_text(raw: &str, lower: &str) -> String {
    let l = raw.to_lowercase();
    match l.rfind(lower) {
        Some(i) if raw.is_char_boundary(i) && raw.is_char_boundary(i + lower.len()) => raw[i..i + lower.len()].trim().to_string(),
        _ => lower.trim().to_string(),
    }
}

/// Parse a reminder or timer request. `n` is the normalised utterance.
pub fn parse(n: &str, raw: &str) -> Option<(Due, String)> {
    // "quarter past three" -> "3:15", "half past six" -> "6:30", "quarter to nine" -> "8:45".
    let n = &PAST
        .replace_all(n, |c: &regex::Captures| match crate::actions::number(&c["h"]).filter(|h| (1..=23).contains(h)) {
            Some(h) => format!("{h}:{}", if &c["q"] == "half" { "30" } else { "15" }),
            None => c[0].to_string(),
        })
        .to_string();
    let n = &QUARTER_TO
        .replace_all(n, |c: &regex::Captures| match crate::actions::number(&c["h"]).filter(|h| (1..=24).contains(h)) {
            Some(h) => format!("{}:45", if h == 1 { 12 } else { h - 1 }),
            None => c[0].to_string(),
        })
        .to_string();
    if let Some(c) = IN_ONLY.captures(n) {
        return Some((Due::In { minutes: minutes_of(&c["n"], &c["u"])? }, "Reminder".into()));
    }
    if let Some(c) = AT_ONLY.captures(n) {
        let (hour, minute, pm) = clock(&c)?;
        return Some((Due::At { hour, minute, pm, tomorrow: c.name("tm").is_some() || c.name("tm2").is_some() }, "Reminder".into()));
    }
    let clean = |t: &str| raw_text(raw, t.trim().trim_end_matches(['.', '!', '?'])).trim_start_matches("to ").to_string();
    if let Some(c) = IN_FIRST.captures(n).or_else(|| IN_LAST.captures(n)) {
        let minutes = minutes_of(&c["n"], &c["u"])?;
        return Some((Due::In { minutes }, clean(&c["text"])));
    }
    if let Some(c) = TIMER.captures(n) {
        let minutes = minutes_of(&c["n"], &c["u"])?;
        let text = c.name("text").map(|t| clean(t.as_str())).unwrap_or_else(|| "Timer".into());
        return Some((Due::In { minutes }, text));
    }
    if let Some(c) = AT_FIRST.captures(n).or_else(|| AT_LAST.captures(n)) {
        let (hour, minute, pm) = clock(&c)?;
        let tomorrow = c.name("tm").is_some() || c.name("tm2").is_some();
        return Some((Due::At { hour, minute, pm, tomorrow }, clean(&c["text"])));
    }
    None
}

/// A time phrase on its own ("tomorrow at 10 am", "at 5 pm", "in 2 hours").
pub fn parse_due(when: &str) -> Option<Due> {
    let w = when.trim().trim_start_matches("today ").trim();
    parse(&format!("remind me {w}"), &format!("remind me {w}")).map(|(d, _)| d)
}

/// The UTC due time for `due`, given now and the local offset.
pub fn resolve(due: &Due, now_utc: OffsetDateTime, offset: UtcOffset) -> Option<OffsetDateTime> {
    match due {
        Due::In { minutes } => Some(now_utc + Duration::minutes(*minutes as i64)),
        Due::At { hour, minute, pm, tomorrow } => {
            let local_now = now_utc.to_offset(offset);
            let mk = |h: u32, day_add: i64| -> Option<OffsetDateTime> {
                let t = Time::from_hms(h as u8, *minute as u8, 0).ok()?;
                Some((local_now.date() + Duration::days(day_add)).with_time(t).assume_offset(offset))
            };
            let hours: Vec<u32> = match pm {
                Some(true) => vec![if *hour == 12 { 12 } else { hour + 12 }],
                Some(false) => vec![if *hour == 12 { 0 } else { *hour }],
                // "at 5": the next 5:00 (morning or evening); "at 17": 17:00.
                None if *hour >= 1 && *hour <= 12 => vec![*hour % 12, *hour % 12 + 12],
                None => vec![*hour],
            };
            if *tomorrow {
                // With no am/pm, "tomorrow at 9" means 9 in the morning.
                return mk(hours[0], 1).map(|t| t.to_offset(UtcOffset::UTC));
            }
            let mut best: Option<OffsetDateTime> = None;
            for day in 0..=1 {
                for h in &hours {
                    if let Some(t) = mk(*h, day) {
                        if t > local_now && best.map(|b| t < b).unwrap_or(true) {
                            best = Some(t);
                        }
                    }
                }
            }
            best.map(|t| t.to_offset(UtcOffset::UTC))
        }
    }
}

/// "5:30 PM" / "tomorrow at 9:00 AM" in local time.
pub fn describe(due_utc: OffsetDateTime, now_utc: OffsetDateTime, offset: UtcOffset) -> String {
    let l = due_utc.to_offset(offset);
    let n = now_utc.to_offset(offset);
    let (h12, ap) = match l.hour() {
        0 => (12, "AM"),
        h @ 1..=11 => (h, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    let t = format!("{}:{:02} {}", h12, l.minute(), ap);
    if l.date() == n.date() {
        format!("at {t}")
    } else if l.date() == n.date() + Duration::days(1) {
        format!("tomorrow at {t}")
    } else {
        format!("on {} {} at {t}", l.month(), l.day())
    }
}

pub fn normalized_text(t: &str) -> String {
    t.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True when an existing pending reminder has the same text and is due
/// within 60 s of the new one.
pub fn is_duplicate(text: &str, due: OffsetDateTime, existing: &[(String, OffsetDateTime)]) -> bool {
    let t = normalized_text(text);
    existing.iter().any(|(et, ed)| normalized_text(et) == t && (*ed - due).whole_seconds().abs() <= 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn p(s: &str) -> Option<(Due, String)> {
        let n = s.to_lowercase().trim_end_matches(['.', '!', '?']).to_string();
        parse(&n, s)
    }

    #[test]
    fn relative_reminders_and_timers() {
        assert_eq!(p("Remind me in ten minutes to stretch"), Some((Due::In { minutes: 10 }, "stretch".into())));
        assert_eq!(p("remind me to Call Priya in 2 hours"), Some((Due::In { minutes: 120 }, "Call Priya".into())));
        assert_eq!(p("Remind me in half an hour to check the build and the logs"), Some((Due::In { minutes: 30 }, "check the build and the logs".into())));
        assert_eq!(p("remind me in an hour about the standup"), Some((Due::In { minutes: 60 }, "the standup".into())));
        assert_eq!(p("Set a timer for 3 minutes"), Some((Due::In { minutes: 3 }, "Timer".into())));
        assert_eq!(p("set timer for forty five minutes for the tea"), Some((Due::In { minutes: 45 }, "the tea".into())));
        assert_eq!(p("remind me in 0 minutes to x"), None);
    }

    #[test]
    fn clock_reminders() {
        assert_eq!(p("Remind me at 5 pm to call the client"), Some((Due::At { hour: 5, minute: 0, pm: Some(true), tomorrow: false }, "call the client".into())));
        assert_eq!(p("remind me at 17:30 to leave"), Some((Due::At { hour: 17, minute: 30, pm: None, tomorrow: false }, "leave".into())));
        assert_eq!(p("remind me tomorrow at nine to submit the report"), Some((Due::At { hour: 9, minute: 0, pm: None, tomorrow: true }, "submit the report".into())));
        assert_eq!(p("remind me to water the plants at six thirty in the evening"), Some((Due::At { hour: 6, minute: 30, pm: Some(true), tomorrow: false }, "water the plants".into())));
        assert_eq!(p("remind me at 25 to x"), None);
        assert_eq!(p("Remind me at quarter past three."), Some((Due::At { hour: 3, minute: 15, pm: None, tomorrow: false }, "Reminder".into())));
        assert_eq!(p("remind me at half past six to eat"), Some((Due::At { hour: 6, minute: 30, pm: None, tomorrow: false }, "eat".into())));
        assert_eq!(p("remind me at quarter to nine pm to call"), Some((Due::At { hour: 8, minute: 45, pm: Some(true), tomorrow: false }, "call".into())));
        assert_eq!(p("remind me in 20 minutes"), Some((Due::In { minutes: 20 }, "Reminder".into())));
        assert_eq!(p("remind me at 14 pm to x"), None);
    }

    #[test]
    fn resolution_in_local_time() {
        let ist = UtcOffset::from_hms(5, 30, 0).unwrap();
        // 14:00 IST.
        let now = datetime!(2026-12-21 08:30 UTC);
        let at = |h, m, pm, tm| resolve(&Due::At { hour: h, minute: m, pm, tomorrow: tm }, now, ist).unwrap().to_offset(ist);
        assert_eq!((at(5, 0, Some(true), false).hour(), at(5, 0, Some(true), false).day()), (17, 21));
        // "at 5" at 14:00 means 17:00 today, "at 1" means 13:00? already past -> 01:00 tomorrow.
        assert_eq!(at(5, 0, None, false).hour(), 17);
        let one = at(1, 0, None, false);
        assert_eq!((one.hour(), one.day()), (1, 22));
        // 9 am already passed today -> tomorrow.
        let nine = at(9, 0, Some(false), false);
        assert_eq!((nine.hour(), nine.day()), (9, 22));
        let t = at(9, 0, None, true);
        assert_eq!((t.hour(), t.day()), (9, 22));
        assert_eq!(at(12, 0, Some(false), false).hour(), 0);
        let d = resolve(&Due::At { hour: 17, minute: 30, pm: None, tomorrow: false }, now, ist).unwrap();
        assert_eq!(describe(d, now, ist), "at 5:30 PM");
        let d = resolve(&Due::At { hour: 9, minute: 0, pm: None, tomorrow: true }, now, ist).unwrap();
        assert_eq!(describe(d, now, ist), "tomorrow at 9:00 AM");
    }

    #[test]
    fn duplicates_are_detected() {
        let due = datetime!(2026-12-21 12:00 UTC);
        let ex = vec![("Call  Priya".to_string(), datetime!(2026-12-21 12:00:30 UTC))];
        assert!(is_duplicate("call priya", due, &ex));
        assert!(!is_duplicate("call priya", due + Duration::minutes(5), &ex));
        assert!(!is_duplicate("call ravi", due, &ex));
    }
}
