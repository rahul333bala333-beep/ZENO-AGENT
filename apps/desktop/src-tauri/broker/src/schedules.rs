//! Recurring schedules for routines (SOP p. 8): "run work mode every
//! weekday at nine", "every Monday and Thursday at 18:30 until 31 March".
//!
//! * Times are the user's local wall-clock time; the UTC offset in effect
//!   when the schedule was made is stored, and the next run is recomputed
//!   with the current offset (so a time-zone change keeps "nine o'clock").
//! * A run more than two minutes late (PC asleep, ZENO closed) is never run
//!   late: it is reported as missed and the next one is scheduled.
//! * A schedule stops after its end date, and can be paused or removed.
//! * A scheduled routine runs with exactly the grants and reviews it would
//!   have if asked for by voice: reviewed steps still wait for the user.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use time::{Date, Duration, Month, OffsetDateTime, Time, UtcOffset, Weekday};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// 0 = Monday … 6 = Sunday; sorted, unique, non-empty.
    pub days: Vec<u8>,
    pub hour: u8,
    pub minute: u8,
    /// Last day it may run (local date, inclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Date>,
}

/// Late by more than this = missed, not run.
pub const GRACE_S: i64 = 120;

const DAYS: &[(&str, u8)] = &[
    ("monday", 0), ("mon", 0), ("tuesday", 1), ("tue", 1), ("tues", 1), ("wednesday", 2), ("wed", 2), ("thursday", 3), ("thu", 3), ("thurs", 3),
    ("friday", 4), ("fri", 4), ("saturday", 5), ("sat", 5), ("sunday", 6), ("sun", 6),
];

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

fn month_of(s: &str) -> Option<Month> {
    let m = [
        ("jan", Month::January), ("feb", Month::February), ("mar", Month::March), ("apr", Month::April), ("may", Month::May), ("jun", Month::June),
        ("jul", Month::July), ("aug", Month::August), ("sep", Month::September), ("oct", Month::October), ("nov", Month::November), ("dec", Month::December),
    ];
    let s = s.to_lowercase();
    m.iter().find(|(p, _)| s.starts_with(p)).map(|(_, m)| *m)
}

/// Parse the recurrence part of a request. `today` resolves an end date
/// without a year (the next such date).
pub fn parse_rule(text: &str, today: Date) -> Option<Rule> {
    let t = text.to_lowercase().replace(['.', ','], " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // Days.
    let mut days: Vec<u8> = if t.contains("weekday") || t.contains("working day") || t.contains("work day") {
        vec![0, 1, 2, 3, 4]
    } else if t.contains("weekend") {
        vec![5, 6]
    } else if t.contains("every day") || t.contains("everyday") || t.contains("daily") || t.contains("each day") || t.contains("dhinamum") || t.contains("daily-um") {
        (0..7).collect()
    } else {
        let mut v = Vec::new();
        for w in t.split(|c: char| !c.is_alphanumeric()) {
            if let Some((_, d)) = DAYS.iter().find(|(n, _)| *n == w || w.strip_suffix('s') == Some(n)) {
                v.push(*d);
            }
        }
        v
    };
    days.sort();
    days.dedup();
    if days.is_empty() {
        return None;
    }
    // Time: "at 9", "at 9 am", "at 9:30 pm", "at 18:30", "9 mani-ku".
    static AT: LazyLock<Regex> = LazyLock::new(|| re(r"(?:at|@|by)\s+(?P<h>\d{1,2})(?::(?P<m>\d{2}))?\s*(?P<ap>am|pm|a m|p m|in the morning|in the evening|at night|in the afternoon)?|(?P<h2>\d{1,2})(?::(?P<m2>\d{2}))?\s*(?P<ap2>am|pm)\b|(?P<h3>\d{1,2})\s+mani"));
    static WORDS: LazyLock<Regex> = LazyLock::new(|| re(r"\bat\s+(?P<w>one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|noon|midnight)\b\s*(?P<ap>am|pm|in the morning|in the evening|at night|in the afternoon)?"));
    let (mut h, mut m, mut ap): (Option<u32>, u32, Option<String>) = (None, 0, None);
    if let Some(c) = AT.captures(&t) {
        let hh = c.name("h").or(c.name("h2")).or(c.name("h3")).map(|x| x.as_str());
        h = hh.and_then(|x| x.parse().ok());
        m = c.name("m").or(c.name("m2")).and_then(|x| x.as_str().parse().ok()).unwrap_or(0);
        ap = c.name("ap").or(c.name("ap2")).map(|x| x.as_str().to_string());
    } else if let Some(c) = WORDS.captures(&t) {
        let w = &c["w"];
        h = Some(match w {
            "noon" => 12,
            "midnight" => 0,
            _ => ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"].iter().position(|x| *x == w)? as u32 + 1,
        });
        ap = c.name("ap").map(|x| x.as_str().to_string());
    }
    let mut hour = h?;
    if m > 59 || hour > 23 {
        return None;
    }
    match ap.as_deref() {
        Some("pm" | "p m" | "in the evening" | "at night" | "in the afternoon") if hour < 12 => hour += 12,
        Some("am" | "a m" | "in the morning") if hour == 12 => hour = 0,
        _ => {}
    }
    // End date: "until 31 march [2027]", "until march 31", "till 2027-03-31".
    static UNTIL: LazyLock<Regex> = LazyLock::new(|| {
        re(r"(?:until|till|through|ending)\s+(?:(?P<y1>\d{4})-(?P<mo1>\d{2})-(?P<d1>\d{2})|(?P<d2>\d{1,2})(?:st|nd|rd|th)?\s+(?:of\s+)?(?P<mo2>[a-z]{3,9})(?:\s+(?P<y2>\d{4}))?|(?P<mo3>[a-z]{3,9})\s+(?P<d3>\d{1,2})(?:st|nd|rd|th)?(?:\s+(?P<y3>\d{4}))?)")
    });
    let mut until = None;
    if let Some(c) = UNTIL.captures(&t) {
        let (y, mo, d) = if let Some(y) = c.name("y1") {
            (y.as_str().parse::<i32>().ok(), Month::try_from(c["mo1"].parse::<u8>().ok()?).ok(), c["d1"].parse::<u8>().ok())
        } else if let Some(d) = c.name("d2") {
            (c.name("y2").and_then(|y| y.as_str().parse().ok()), month_of(&c["mo2"]), d.as_str().parse().ok())
        } else {
            (c.name("y3").and_then(|y| y.as_str().parse().ok()), c.name("mo3").and_then(|m| month_of(m.as_str())), c.name("d3").and_then(|d| d.as_str().parse().ok()))
        };
        let (mo, d) = (mo?, d?);
        let year = y.unwrap_or_else(|| {
            let this = Date::from_calendar_date(today.year(), mo, d).ok();
            if this.map(|x| x >= today).unwrap_or(false) {
                today.year()
            } else {
                today.year() + 1
            }
        });
        until = Some(Date::from_calendar_date(year, mo, d).ok()?);
    }
    Some(Rule { days, hour: hour as u8, minute: m as u8, until })
}

fn weekday_index(w: Weekday) -> u8 {
    w.number_days_from_monday()
}

/// The first run strictly after `after`, in local time `offset`.
pub fn next_after(rule: &Rule, after: OffsetDateTime, offset: UtcOffset) -> Option<OffsetDateTime> {
    let local = after.to_offset(offset);
    let at = Time::from_hms(rule.hour, rule.minute, 0).ok()?;
    for i in 0..8 {
        let day = local.date() + Duration::days(i);
        if let Some(u) = rule.until {
            if day > u {
                return None;
            }
        }
        if !rule.days.contains(&weekday_index(day.weekday())) {
            continue;
        }
        let cand = day.with_time(at).assume_offset(offset);
        if cand > after {
            return Some(cand);
        }
    }
    None
}

/// "every weekday at 09:00", "every Monday and Thursday at 18:30 until 31 March 2027".
pub fn describe(rule: &Rule) -> String {
    let names = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let days = match rule.days.as_slice() {
        [0, 1, 2, 3, 4, 5, 6] => "every day".to_string(),
        [0, 1, 2, 3, 4] => "every weekday".into(),
        [5, 6] => "every weekend day".into(),
        ds => {
            let v: Vec<&str> = ds.iter().map(|d| names[*d as usize]).collect();
            match v.as_slice() {
                [one] => format!("every {one}"),
                [init @ .., last] => format!("every {} and {last}", init.join(", ")),
                [] => String::new(),
            }
        }
    };
    let until = rule.until.map(|u| format!(" until {} {} {}", u.day(), u.month(), u.year())).unwrap_or_default();
    format!("{days} at {:02}:{:02}{until}", rule.hour, rule.minute)
}

/// What to do with a schedule whose next run is `due` when it is `now`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    NotYet,
    Run,
    /// Too late: report it, don't run it.
    Missed,
}

pub fn tick(due: OffsetDateTime, now: OffsetDateTime) -> Tick {
    if now < due {
        Tick::NotYet
    } else if (now - due).whole_seconds() <= GRACE_S {
        Tick::Run
    } else {
        Tick::Missed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    const IST: UtcOffset = time::macros::offset!(+5:30);

    #[test]
    fn rules_from_speech() {
        let today = date!(2026 - 12 - 22);
        assert_eq!(parse_rule("every weekday at nine am", today), Some(Rule { days: vec![0, 1, 2, 3, 4], hour: 9, minute: 0, until: None }));
        assert_eq!(parse_rule("every day at 18:30", today), Some(Rule { days: (0..7).collect(), hour: 18, minute: 30, until: None }));
        assert_eq!(parse_rule("every monday and thursday at 7 pm until 31 march", today), Some(Rule { days: vec![0, 3], hour: 19, minute: 0, until: Some(date!(2027 - 03 - 31)) }));
        assert_eq!(parse_rule("on weekends at 10:15 am", today).unwrap().days, vec![5, 6]);
        assert_eq!(parse_rule("every friday at 12 am", today).unwrap().hour, 0);
        assert_eq!(parse_rule("daily at 6 in the evening", today).unwrap().hour, 18);
        assert_eq!(parse_rule("dhinamum 9 mani", today).unwrap().hour, 9);
        assert_eq!(parse_rule("every tuesday until 2027-01-05 at 8", today).unwrap().until, Some(date!(2027 - 01 - 05)));
        assert!(parse_rule("every day", today).is_none(), "a time is required");
        assert!(parse_rule("at 9", today).is_none(), "days are required");
        assert!(parse_rule("every day at 25:00", today).is_none());
    }

    #[test]
    fn next_runs_respect_days_time_zone_and_end_date() {
        let r = parse_rule("every weekday at 9 am", date!(2026 - 12 - 22)).unwrap();
        // Tue 22 Dec 2026 10:00 IST -> Wed 23 Dec 09:00 IST.
        let after = datetime!(2026-12-22 10:00 +5:30);
        assert_eq!(next_after(&r, after, IST), Some(datetime!(2026-12-23 09:00 +5:30)));
        // Fri 25 Dec 10:00 -> Mon 28 Dec (weekend skipped).
        assert_eq!(next_after(&r, datetime!(2026-12-25 10:00 +5:30), IST), Some(datetime!(2026-12-28 09:00 +5:30)));
        // Same wall clock in another zone after a move.
        let gmt = time::macros::offset!(UTC);
        assert_eq!(next_after(&r, datetime!(2026-12-22 10:00 UTC), gmt), Some(datetime!(2026-12-23 09:00 UTC)));
        // End date reached: no more runs.
        let e = Rule { until: Some(date!(2026 - 12 - 22)), ..r.clone() };
        assert_eq!(next_after(&e, datetime!(2026-12-22 10:00 +5:30), IST), None);
        assert_eq!(describe(&r), "every weekday at 09:00");
        assert_eq!(describe(&Rule { days: vec![0, 3], hour: 19, minute: 0, until: Some(date!(2027 - 03 - 31)) }), "every Monday and Thursday at 19:00 until 31 March 2027");
    }

    #[test]
    fn late_runs_are_missed_not_run() {
        let due = datetime!(2026-12-23 09:00 +5:30);
        assert_eq!(tick(due, due - Duration::seconds(1)), Tick::NotYet);
        assert_eq!(tick(due, due + Duration::seconds(30)), Tick::Run);
        assert_eq!(tick(due, due + Duration::minutes(45)), Tick::Missed);
    }
}
