//! Calendar and email connectors: read-only, behind the "calendar" and
//! "email" connector grants, with their secrets (private ICS address, IMAP
//! app password) held by Windows Credential Manager, not ZENO's database.

use super::*;
use crate::calendar;
use crate::email;

const FEED_TTL: Duration = Duration::from_secs(600);
const MAX_ICS: u64 = 5 * 1024 * 1024;

fn when(e: &calendar::Event, off: time::UtcOffset) -> String {
    if e.all_day {
        return "all day".into();
    }
    let s = e.start.to_offset(off);
    let en = e.end.to_offset(off);
    format!("{:02}:{:02}–{:02}:{:02}", s.hour(), s.minute(), en.hour(), en.minute())
}

impl Broker {
    pub fn set_secrets(&self, f: Option<crate::llm::KeyFn>) {
        *self.secrets.lock() = f;
    }

    fn secret(&self, name: &str) -> Option<String> {
        self.secrets.lock().clone().and_then(|f| f(name))
    }

    pub(crate) fn secret_present(&self, name: &str) -> bool {
        self.secret(name).map(|s| !s.is_empty()).unwrap_or(false)
    }

    /// The calendar text: a private ICS address (Credential Manager) or an
    /// .ics file inside a granted folder (preference `calendar_file`). Cached.
    fn calendar_text(&self) -> Result<String, Done> {
        if let Some((at, text)) = self.calendar_cache.lock().clone() {
            if at.elapsed() < FEED_TTL {
                return Ok(text);
            }
        }
        let text = if let Some(url) = self.secret("calendar_ics") {
            let url = url.trim().replace("webcal://", "https://");
            if !url.starts_with("https://") {
                return Err(Done::refuse("The calendar address must start with https:// (or webcal://)."));
            }
            let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build().get(&url).call().map_err(|e| Done::refuse(format!("I couldn't read the calendar feed ({}).", e.to_string().chars().take(80).collect::<String>())))?;
            let mut s = String::new();
            std::io::Read::read_to_string(&mut std::io::Read::take(r.into_reader(), MAX_ICS), &mut s).map_err(|e| Done::refuse(e.to_string()))?;
            s
        } else if let Some(file) = self.store.lock().get_pref("calendar_file").ok().flatten() {
            let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
            let p = PathBuf::from(&file);
            if files::root_of(&roots, &p).is_none() {
                return Err(Done::refuse("The calendar file isn't inside your granted folders."));
            }
            std::fs::read_to_string(&p).map_err(|e| Done::refuse(format!("I can't read the calendar file: {e}.")))?
        } else {
            return Err(Done::clarify("No calendar is connected. In Settings › Connectors, paste your calendar's private iCal address (or choose an .ics file)."));
        };
        if !text.contains("BEGIN:VCALENDAR") {
            return Err(Done::refuse("That address didn't return a calendar (iCal) file."));
        }
        *self.calendar_cache.lock() = Some((Instant::now(), text.clone()));
        Ok(text)
    }

    fn mail_account(&self) -> Result<email::Account, Done> {
        let host = self.store.lock().get_pref("email_host").ok().flatten();
        let user = self.store.lock().get_pref("email_user").ok().flatten();
        let port = self.store.lock().get_pref("email_port").ok().flatten().and_then(|p| p.parse().ok()).unwrap_or(993);
        let pass = self.secret("email_imap");
        match (host, user, pass) {
            (Some(h), Some(u), Some(p)) => Ok(email::Account { host: h, port, user: u, password: p }),
            _ => Err(Done::clarify("No mailbox is connected. In Settings › Connectors, add your IMAP server, address and an app password.")),
        }
    }

    pub(super) fn exec_connect(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        use Action::*;
        let off = super::assist::local_offset();
        match a {
            CalendarDay { offset_days } | CalendarWeek { offset_days } => {
                let week = matches!(a, CalendarWeek { .. });
                let mut say = String::new();
                let res = self.step(ctx, ord, "calendar.read", None, json!({"range": if week { "week" } else { "day" }}), false, |_| {
                    let text = self.calendar_text().map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let day = ids::now().to_offset(off).date() + time::Duration::days(*offset_days as i64);
                    let from = day.midnight().assume_offset(off);
                    let to = from + time::Duration::days(if week { 7 } else { 1 });
                    let ev = calendar::events_between(&text, from, to, off);
                    let label = match (*offset_days, week) {
                        (0, false) => "Today".to_string(),
                        (1, false) => "Tomorrow".into(),
                        (_, true) => "This week".into(),
                        (_, false) => format!("{day}"),
                    };
                    say = if ev.is_empty() {
                        format!("{label}: nothing on your calendar.")
                    } else {
                        let items: Vec<String> = ev
                            .iter()
                            .take(12)
                            .map(|e| {
                                let d = if week { format!("{} ", e.start.to_offset(off).weekday()) } else { String::new() };
                                format!("{d}{} {}{}", when(e, off), e.summary, e.location.as_ref().map(|l| format!(" ({l})")).unwrap_or_default())
                            })
                            .collect();
                        format!("{label}: {} event(s): {}.", ev.len(), items.join("; "))
                    };
                    Ok((StepStatus::Verified, format!("{} event(s) read", ev.len()), None))
                });
                Done::from(&res, say, "")
            }
            CalendarNext => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "calendar.read", None, json!({"range": "next"}), false, |_| {
                    let text = self.calendar_text().map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let now = ids::now();
                    let ev = calendar::events_between(&text, now, now + time::Duration::days(30), off);
                    let next = ev.into_iter().find(|e| e.start >= now || (e.start < now && e.end > now && !e.all_day));
                    say = match next {
                        Some(e) => {
                            let mins = (e.start - now).whole_minutes();
                            let rel = if mins <= 0 { "now".to_string() } else if mins < 90 { format!("in {mins} minutes") } else { let s = e.start.to_offset(off); format!("on {} {} at {:02}:{:02}", s.weekday(), s.day(), s.hour(), s.minute()) };
                            format!("Next: {} {rel}{}.", e.summary, e.location.map(|l| format!(" at {l}")).unwrap_or_default())
                        }
                        None => "Nothing on your calendar in the next 30 days.".into(),
                    };
                    Ok((StepStatus::Verified, "next event read".into(), None))
                });
                Done::from(&res, say, "")
            }
            PrepareEvent { title, due, minutes } => {
                let now = ids::now();
                let start = match crate::reminders::resolve(due, now, off) {
                    Some(t) => t,
                    None => return Done::clarify("When is it? For example \"tomorrow at 10 am\"."),
                };
                let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
                let dir = roots.iter().find(|(_, p)| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("downloads") || n.to_string_lossy().eq_ignore_ascii_case("documents")).unwrap_or(false)).cloned();
                let Some((key, dir)) = dir else { return Done::refuse("Allow Downloads or Documents in Permissions so I can save the calendar entry there.") };
                let safe: String = title.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(40).collect();
                let path = dir.join(format!("{} {}.ics", safe.trim(), start.to_offset(off).date()));
                if path.exists() {
                    return Done::refuse("A calendar entry with that name already exists there.");
                }
                let ics = calendar::ics_for(title, start, *minutes as i64, &format!("{}@zeno", ids::new_id("evt")));
                let dd = self.desktop.clone();
                let p2 = path.clone();
                let res = self.step(ctx, ord, "calendar.prepare", None, json!({"folder": key, "path": files::display(&path)}), true, |_| {
                    std::fs::write(&p2, ics.as_bytes()).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
                    // Opening the .ics shows it in the calendar app; the user saves it there.
                    let _ = dd.open_path(&p2);
                    Ok((StepStatus::Verified, "new .ics file written and opened; nothing was added to the account".into(), None))
                });
                if res.status == StepStatus::Verified {
                    self.push_undo(UndoEntry::CreatedFiles { folder: key, paths: vec![path.clone()] });
                }
                let s = start.to_offset(off);
                Done::from(&res, format!("Prepared \"{title}\" on {} at {:02}:{:02} ({minutes} min) and opened it in your calendar app. Save it there to add it.", s.date(), s.hour(), s.minute()), "")
            }
            EmailCheck { unread_only } => self.mail_read(ctx, ord, *unread_only, None, false),
            EmailImportant => self.mail_read(ctx, ord, true, None, true),
            EmailFrom { name } => self.mail_read(ctx, ord, false, Some(name.clone()), false),
            EmailReply { index, body } => {
                let mails = self.mail_cache.lock().clone();
                let Some(m) = mails.get(index.saturating_sub(1)).cloned() else { return Done::clarify("Which email? Check your email first, then say \"reply to email 2 saying …\".") };
                let addr = m.from.split_once('<').and_then(|(_, r)| r.split_once('>')).map(|(a, _)| a.to_string()).unwrap_or_else(|| m.from.clone());
                *self.drafts.lock() = Some(super::more::Draft { to: email::sender_name(&m.from), body: body.clone() });
                let subject = if m.subject.to_lowercase().starts_with("re:") { m.subject.clone() } else { format!("Re: {}", m.subject) };
                let uri = format!("{}&subject={}", super::more::mailto(&addr, body), super::more::pct(&subject));
                let dd = self.desktop.clone();
                let details = vec![format!("To: {} <{addr}>", email::sender_name(&m.from)), format!("Subject: {subject}"), format!("Message: \"{body}\""), "Your mail app gets this as a draft. You press Send there; ZENO never sends.".into()];
                let res = self.reviewed_step(ctx, ord, "message.send", json!({"to": email::sender_name(&m.from), "address": addr, "chars": body.chars().count().to_string()}), format!("Hand a reply to {} to your mail app?", email::sender_name(&m.from)), details, |_| {
                    dd.open_mailto(&uri).map_err(Self::adapter_err)?;
                    Ok((StepStatus::Verified, "reply handed to the mail app as a draft; not sent".into(), None))
                });
                Done::from(&res, "Your mail app has the reply. It isn't sent until you press Send there.", "")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn mail_read(&self, ctx: &Ctx, ord: u32, unread: bool, from: Option<String>, only_important: bool) -> Done {
        let acct = match self.mail_account() {
            Ok(a) => a,
            Err(d) => return d,
        };
        let mut say = String::new();
        let res = self.step(ctx, ord, "email.read", None, json!({"mailbox": "INBOX", "unread_only": unread.to_string()}), false, |_| {
            let mut ms = email::fetch(&acct, unread, if from.is_some() { 50 } else { 15 }).map_err(|e| (StepStatus::Refused, ErrorCode::AdapterError, e))?;
            if let Some(n) = &from {
                let n = n.to_lowercase();
                ms.retain(|m| m.from.to_lowercase().contains(&n));
            }
            if only_important {
                let contacts: Vec<String> = self.store.lock().get_pref("contacts").ok().flatten().and_then(|s| serde_json::from_str::<std::collections::BTreeMap<String, String>>(&s).ok()).map(|m| m.into_iter().flat_map(|(k, v)| [k, v]).collect()).unwrap_or_default();
                ms = email::important(&ms, &contacts);
            }
            say = if ms.is_empty() {
                match (&from, only_important, unread) {
                    (Some(n), _, _) => format!("No recent email from {n}."),
                    (_, true, _) => "Nothing looks important among your unread email.".into(),
                    (_, _, true) => "No unread email.".into(),
                    _ => "Your inbox is empty.".into(),
                }
            } else {
                let items: Vec<String> = ms.iter().take(8).enumerate().map(|(i, m)| format!("{}. {}: \"{}\"", i + 1, email::sender_name(&m.from), m.subject.chars().take(80).collect::<String>())).collect();
                format!("{} {}email(s): {}. Say \"read email 1\"? (I only read; replies go to your mail app as drafts.)", ms.len(), if unread { "unread " } else { "" }, items.join("; "))
            };
            let n = ms.len();
            *self.mail_cache.lock() = ms;
            Ok((StepStatus::Verified, format!("{n} message(s) read with EXAMINE/BODY.PEEK (nothing marked read)"), None))
        });
        Done::from(&res, say, "")
    }

    /// Ticker: a heads-up 10 minutes before each calendar event (opt-in).
    pub fn meeting_tick(&self) {
        if self.store.lock().get_pref("meeting_alerts").ok().flatten().as_deref() != Some("on") || !self.granted(Scope::Connector("calendar".into())) {
            return;
        }
        let Ok(text) = self.calendar_text() else { return };
        let off = super::assist::local_offset();
        let now = ids::now();
        for e in calendar::events_between(&text, now, now + time::Duration::minutes(11), off) {
            if e.all_day || e.start < now {
                continue;
            }
            let key = format!("meeting:{}:{}", e.uid, ids::rfc3339(e.start));
            // Once per event occurrence.
            if !self.meeting_fired.lock().insert(key.clone()) {
                continue;
            }
            let s = e.start.to_offset(off);
            self.record_notice("meeting", Some(&key), &format!("Soon: {}", e.summary), &format!("Starts at {:02}:{:02}{}.", s.hour(), s.minute(), e.location.map(|l| format!(" ({l})")).unwrap_or_default()), "your calendar (meeting alerts)", false, None);
        }
    }
}
