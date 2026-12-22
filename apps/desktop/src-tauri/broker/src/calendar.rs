//! Calendar connector (SOP EC05–EC08, I26): read events from an iCalendar
//! feed the user connects (a private ICS address from Google Calendar /
//! Outlook, or an .ics file in a granted folder). Read-only: ZENO never
//! changes the account. "Prepare an entry" writes a new .ics file the user
//! opens in their calendar app.
//!
//! Supported: VEVENT with DTSTART/DTEND/DURATION (UTC, floating, TZID with
//! the event's own offset when given, all-day dates), SUMMARY, LOCATION,
//! DESCRIPTION, UID, STATUS:CANCELLED, RRULE FREQ=DAILY/WEEKLY/MONTHLY/YEARLY
//! with INTERVAL, COUNT, UNTIL, BYDAY (weekly), EXDATE.

use serde::Serialize;
use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset, Weekday};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    pub description: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub start: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub end: OffsetDateTime,
    pub all_day: bool,
}

#[derive(Debug, Clone, Default)]
struct Raw {
    props: Vec<(String, Vec<(String, String)>, String)>,
}

impl Raw {
    fn get(&self, name: &str) -> Option<&(String, Vec<(String, String)>, String)> {
        self.props.iter().find(|(n, _, _)| n == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a (String, Vec<(String, String)>, String)> + 'a {
        self.props.iter().filter(move |(n, _, _)| n == name)
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\N", "\n").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

/// Unfold lines and split into VEVENT property lists.
fn vevents(ics: &str) -> Vec<Raw> {
    let mut lines: Vec<String> = Vec::new();
    for l in ics.replace("\r\n", "\n").split('\n') {
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Raw> = None;
    for l in lines {
        if l == "BEGIN:VEVENT" {
            cur = Some(Raw::default());
            continue;
        }
        if l == "END:VEVENT" {
            if let Some(r) = cur.take() {
                out.push(r);
            }
            continue;
        }
        let Some(r) = cur.as_mut() else { continue };
        let Some((head, value)) = l.split_once(':') else { continue };
        let mut parts = head.split(';');
        let name = parts.next().unwrap_or("").to_uppercase();
        let params: Vec<(String, String)> = parts.filter_map(|p| p.split_once('=').map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string()))).collect();
        r.props.push((name, params, value.to_string()));
    }
    out
}

fn parse_date(s: &str) -> Option<Date> {
    if s.len() < 8 {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u8 = s[4..6].parse().ok()?;
    let d: u8 = s[6..8].parse().ok()?;
    Date::from_calendar_date(y, Month::try_from(m).ok()?, d).ok()
}

/// A DTSTART/DTEND value. Floating and TZID times use `local` (the PC's
/// offset); a trailing Z is UTC. Returns (instant, all-day).
fn parse_dt(value: &str, params: &[(String, String)], local: UtcOffset) -> Option<(OffsetDateTime, bool)> {
    let v = value.trim();
    let is_date = params.iter().any(|(k, v)| k == "VALUE" && v == "DATE") || v.len() == 8;
    let date = parse_date(v)?;
    if is_date {
        return Some((date.with_time(Time::MIDNIGHT).assume_offset(local), true));
    }
    let t = v.get(9..15)?;
    let time = Time::from_hms(t[0..2].parse().ok()?, t[2..4].parse().ok()?, t[4..6].parse().ok()?).ok()?;
    let pdt = PrimitiveDateTime::new(date, time);
    if v.ends_with('Z') {
        Some((pdt.assume_utc(), false))
    } else {
        Some((pdt.assume_offset(local), false))
    }
}

/// ISO 8601 duration "PT1H30M", "P1D", "-PT15M".
fn parse_duration(s: &str) -> Option<Duration> {
    let (neg, s) = s.strip_prefix('-').map(|r| (true, r)).unwrap_or((false, s.trim_start_matches('+')));
    let s = s.strip_prefix('P')?;
    let mut total = Duration::ZERO;
    let mut num = String::new();
    let mut in_time = false;
    for c in s.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => num.push(c),
            u => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match (u, in_time) {
                    ('W', _) => Duration::weeks(n),
                    ('D', _) => Duration::days(n),
                    ('H', true) => Duration::hours(n),
                    ('M', true) => Duration::minutes(n),
                    ('S', true) => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    Some(if neg { -total } else { total })
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code.trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit()) {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    })
}

fn add_months(d: OffsetDateTime, months: i64) -> Option<OffsetDateTime> {
    let total = d.year() as i64 * 12 + (u8::from(d.month()) as i64 - 1) + months;
    let (y, m) = ((total / 12) as i32, (total % 12) as u8 + 1);
    let date = Date::from_calendar_date(y, Month::try_from(m).ok()?, d.day()).ok()?;
    Some(date.with_time(d.time()).assume_offset(d.offset()))
}

/// Every occurrence of every event overlapping [from, to).
pub fn events_between(ics: &str, from: OffsetDateTime, to: OffsetDateTime, local: UtcOffset) -> Vec<Event> {
    let mut out = Vec::new();
    for r in vevents(ics) {
        if r.get("STATUS").map(|p| p.2.eq_ignore_ascii_case("CANCELLED")).unwrap_or(false) {
            continue;
        }
        let Some((_, sp, sv)) = r.get("DTSTART") else { continue };
        let Some((start, all_day)) = parse_dt(sv, sp, local) else { continue };
        let end = r
            .get("DTEND")
            .and_then(|(_, p, v)| parse_dt(v, p, local).map(|x| x.0))
            .or_else(|| r.get("DURATION").and_then(|(_, _, v)| parse_duration(v)).map(|d| start + d))
            .unwrap_or(if all_day { start + Duration::days(1) } else { start + Duration::hours(1) });
        let len = end - start;
        let summary = r.get("SUMMARY").map(|p| unescape(&p.2)).unwrap_or_else(|| "(no title)".into());
        let location = r.get("LOCATION").map(|p| unescape(&p.2)).filter(|s| !s.is_empty());
        let description = r.get("DESCRIPTION").map(|p| unescape(&p.2).chars().take(400).collect()).filter(|s: &String| !s.is_empty());
        let uid = r.get("UID").map(|p| p.2.clone()).unwrap_or_else(|| format!("{summary}@{start}"));
        let exdates: Vec<OffsetDateTime> = r.all("EXDATE").flat_map(|(_, p, v)| v.split(',').filter_map(|x| parse_dt(x, p, local).map(|d| d.0)).collect::<Vec<_>>()).collect();
        let mk = |s: OffsetDateTime| Event { uid: uid.clone(), summary: summary.clone(), location: location.clone(), description: description.clone(), start: s, end: s + len, all_day };
        let rrule = r.get("RRULE").map(|p| p.2.clone());
        let Some(rule) = rrule else {
            if start < to && start + len > from {
                out.push(mk(start));
            }
            continue;
        };
        let kv: Vec<(String, String)> = rule.split(';').filter_map(|p| p.split_once('=').map(|(k, v)| (k.to_uppercase(), v.to_string()))).collect();
        let get = |k: &str| kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let freq = get("FREQ").unwrap_or_default();
        let interval: i64 = get("INTERVAL").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
        let count: Option<usize> = get("COUNT").and_then(|v| v.parse().ok());
        let until = get("UNTIL").and_then(|v| parse_dt(&v, &[], local).map(|d| d.0));
        let byday: Vec<Weekday> = get("BYDAY").map(|v| v.split(',').filter_map(weekday).collect()).unwrap_or_default();
        let mut n = 0usize;
        let mut cur = start;
        let mut guard = 0;
        while guard < 5000 {
            guard += 1;
            if let Some(u) = until {
                if cur > u {
                    break;
                }
            }
            if cur >= to {
                break;
            }
            // Weekly with BYDAY: each listed day of the week containing `cur`.
            let occ: Vec<OffsetDateTime> = if freq == "WEEKLY" && !byday.is_empty() {
                let week_start = cur - Duration::days(cur.weekday().number_days_from_monday() as i64);
                let mut v: Vec<OffsetDateTime> = byday.iter().map(|d| week_start + Duration::days(d.number_days_from_monday() as i64)).filter(|d| *d >= start).collect();
                v.sort();
                v
            } else {
                vec![cur]
            };
            for o in occ {
                if count.map(|c| n >= c).unwrap_or(false) || until.map(|u| o > u).unwrap_or(false) {
                    break;
                }
                n += 1;
                if !exdates.contains(&o) && o < to && o + len > from {
                    out.push(mk(o));
                }
            }
            if count.map(|c| n >= c).unwrap_or(false) {
                break;
            }
            cur = match freq.as_str() {
                "DAILY" => cur + Duration::days(interval),
                "WEEKLY" => {
                    if byday.is_empty() {
                        cur + Duration::weeks(interval)
                    } else {
                        let ws = cur - Duration::days(cur.weekday().number_days_from_monday() as i64);
                        ws + Duration::weeks(interval)
                    }
                }
                "MONTHLY" => match add_months(cur, interval) {
                    Some(x) => x,
                    None => break,
                },
                "YEARLY" => match add_months(cur, 12 * interval) {
                    Some(x) => x,
                    None => break,
                },
                _ => break,
            };
        }
    }
    out.sort_by_key(|e| e.start);
    out
}

/// A new event as an .ics file (for the user's calendar app to import).
pub fn ics_for(summary: &str, start: OffsetDateTime, minutes: i64, uid: &str) -> String {
    let fmt = |t: OffsetDateTime| {
        let u = t.to_offset(UtcOffset::UTC);
        format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", u.year(), u8::from(u.month()), u.day(), u.hour(), u.minute(), u.second())
    };
    let esc = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n");
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//ZENO//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        fmt(OffsetDateTime::now_utc()),
        fmt(start),
        fmt(start + Duration::minutes(minutes)),
        esc(summary)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{datetime, offset};

    const IST: UtcOffset = offset!(+5:30);

    const ICS: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261223T043000Z\r\nDTEND:20261223T053000Z\r\nSUMMARY:Standup\\, team\r\nLOCATION:Room 2\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=6\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261225\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nDTSTART;TZID=Asia/Kolkata:20261223T150000\r\nDURATION:PT45M\r\nSUMMARY:Design review with a very long title that wr\r\n aps onto the next line\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261223T100000Z\r\nSUMMARY:Cancelled thing\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:e\r\nDTSTART:20261224T030000Z\r\nDTEND:20261224T033000Z\r\nRRULE:FREQ=DAILY;UNTIL=20261227T030000Z\r\nEXDATE:20261225T030000Z\r\nSUMMARY:Gym\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn a_day_with_recurrences_all_day_folding_and_cancellations() {
        let from = datetime!(2026-12-23 00:00 +5:30);
        let to = datetime!(2026-12-24 00:00 +5:30);
        let ev = events_between(ICS, from, to, IST);
        let names: Vec<&str> = ev.iter().map(|e| e.summary.as_str()).collect();
        assert_eq!(names, vec!["Standup, team", "Design review with a very long title that wraps onto the next line"]);
        assert_eq!(ev[0].start, datetime!(2026-12-23 10:00 +5:30));
        assert_eq!(ev[1].end - ev[1].start, Duration::minutes(45));
        assert_eq!(ev[0].location.as_deref(), Some("Room 2"));
    }

    #[test]
    fn weekly_byday_count_daily_until_and_exdate() {
        let from = datetime!(2026-12-21 00:00 UTC);
        let to = datetime!(2027-01-31 00:00 UTC);
        let ev = events_between(ICS, from, to, IST);
        let standups: Vec<OffsetDateTime> = ev.iter().filter(|e| e.uid == "a").map(|e| e.start).collect();
        assert_eq!(standups.len(), 6, "COUNT=6");
        assert_eq!(standups[0], datetime!(2026-12-23 04:30 UTC), "starts on DTSTART (a Wednesday)");
        assert_eq!(standups[1], datetime!(2026-12-25 04:30 UTC));
        assert_eq!(standups[2], datetime!(2026-12-28 04:30 UTC));
        let gym: Vec<u8> = ev.iter().filter(|e| e.uid == "e").map(|e| e.start.day()).collect();
        assert_eq!(gym, vec![24, 26, 27], "until 27th, 25th excluded");
        let hol = ev.iter().find(|e| e.uid == "b").unwrap();
        assert!(hol.all_day && hol.end - hol.start == Duration::days(1));
    }

    #[test]
    fn new_entries_round_trip() {
        let s = ics_for("Call, Priya", datetime!(2026-12-24 10:00 +5:30), 30, "zeno-1");
        let ev = events_between(&s, datetime!(2026-12-24 00:00 +5:30), datetime!(2026-12-25 00:00 +5:30), IST);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].summary, "Call, Priya");
        assert_eq!(ev[0].start, datetime!(2026-12-24 10:00 +5:30));
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("-P1D"), Some(Duration::days(-1)));
    }
}
