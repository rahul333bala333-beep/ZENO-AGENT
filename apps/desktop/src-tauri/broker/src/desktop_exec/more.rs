//! Open beside a window, organize previews, download watchers, message
//! drafts and reviewed hand-off to the mail app.

use super::*;
use super::assist::local_offset;

/// One message draft held in memory for this session.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub to: String,
    pub body: String,
}

/// Partial-download extensions of common browsers.
const PARTIAL: &[&str] = &["crdownload", "part", "partial", "download", "opdownload"];

fn is_partial(p: &Path) -> bool {
    p.extension().map(|e| PARTIAL.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

/// "name.zip.crdownload" -> "name.zip".
fn final_name(p: &Path) -> Option<PathBuf> {
    let stem = p.file_stem()?;
    Some(p.with_file_name(stem))
}

fn valid_email(s: &str) -> bool {
    let s = s.trim();
    let mut parts = s.split('@');
    let (Some(user), Some(host), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    !user.is_empty() && host.contains('.') && s.len() <= 254 && s.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

pub(crate) fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub(crate) fn mailto(to: &str, body: &str) -> String {
    format!("mailto:{}?body={}", pct(to), pct(body))
}

impl Broker {
    pub(super) fn exec_more(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        match a {
            OpenBeside { app, left, of } => self.open_beside(ctx, ord, app, *left, of, sess),
            OrganizePreview { by } => self.organize_preview(ctx, ord, by),
            WatchDownload => self.watch_download(ctx, ord),
            DraftMessage { to, body } => {
                let body: String = body.chars().take(4000).collect();
                let n = body.chars().count();
                let to2 = to.clone();
                let drafts = &self.drafts;
                let b2 = body.clone();
                let res = self.step(ctx, ord, "message.draft", None, json!({"to": to, "chars": n.to_string()}), false, |_| {
                    *drafts.lock() = Some(Draft { to: to2.clone(), body: b2.clone() });
                    Ok((StepStatus::Verified, format!("draft held for {to2} ({n} characters)"), None))
                });
                Done::from(&res, format!("Draft for {to} is ready: \"{body}\". Say \"send this draft to {to}\" to review it."), "")
            }
            SendDraft { to } => self.send_draft(ctx, ord, to),
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn open_beside(&self, ctx: &Ctx, ord: u32, app: &str, left: Option<bool>, of: &Target, sess: &mut Session) -> Done {
        // The reference window must be unique and live before anything opens.
        let (_, ref_id) = match self.resolve_target(of, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let ref_before = match self.window.bounds(&ref_id) {
            Ok(b) => b,
            Err(e) => return Done::refuse(format!("I can't read where {} is: {e}.", app_name(&ref_id.app))),
        };
        // Free side: opposite the half the reference occupies.
        let left = left.unwrap_or_else(|| {
            let ds = self.window.displays();
            let d = self.window.display_of(&ref_id).and_then(|i| ds.iter().find(|x| x.index == i).cloned());
            let mid = d.map(|d| (d.work.left + d.work.right) / 2).unwrap_or(960);
            (ref_before.left + ref_before.right) / 2 > mid
        });
        let keep = sess.last.clone();
        let opened = self.exec_action(ctx, ord, &Action::OpenApp { app: app.to_string() }, sess);
        if opened.status != StepStatus::Verified {
            return opened;
        }
        if sess.last.as_ref().map(|(_, id)| id.top_hwnd) == Some(ref_id.top_hwnd) {
            sess.last = keep;
            return Done::refuse("The new window didn't open, so I didn't arrange anything.");
        }
        let placed = self.exec_action(ctx, ord + 1000, &Action::Snap { target: Target::It, left }, sess);
        if placed.status != StepStatus::Verified {
            return placed;
        }
        // The reference stays where it was.
        let after = self.window.bounds(&ref_id).ok();
        let same = after.as_ref().map(|b| (b.left - ref_before.left).abs() <= 8 && (b.top - ref_before.top).abs() <= 8 && (b.right - ref_before.right).abs() <= 8).unwrap_or(false);
        let side = if left { "left" } else { "right" };
        if same {
            Done::ok(format!("{} is open on the {side}, next to {}.", app_name(app), app_name(&ref_id.app)))
        } else {
            Done { status: StepStatus::Unverified, say: format!("{} is on the {side}, but {} moved too.", app_name(app), app_name(&ref_id.app)), kind: ReplyKind::Result }
        }
    }

    fn organize_preview(&self, ctx: &Ctx, ord: u32, by: &str) -> Done {
        let hits = self.file_results.lock().clone();
        if hits.is_empty() {
            return Done::clarify("Which files? Find them first, for example \"find this week's PDFs\".");
        }
        let off = local_offset();
        let mut plan: Vec<String> = Vec::new();
        let mut groups: std::collections::BTreeMap<String, usize> = Default::default();
        for h in hits.iter().filter(|h| !h.is_dir) {
            let group = match by {
                "type" => h.path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_else(|| "Other".into()),
                "year" => h.modified.map(|m| time::OffsetDateTime::from(m).to_offset(off).year().to_string()).unwrap_or_else(|| "Unknown".into()),
                _ => h.modified.map(|m| {
                    let t = time::OffsetDateTime::from(m).to_offset(off);
                    format!("{}-{:02}", t.year(), u8::from(t.month()))
                }).unwrap_or_else(|| "Unknown".into()),
            };
            *groups.entry(group.clone()).or_default() += 1;
            plan.push(format!("{} -> {group}\\", h.name));
        }
        let n = plan.len();
        let res = self.step(ctx, ord, "files.find", None, json!({"folder": hits[0].folder.clone(), "query": format!("preview by {by}")}), false, |_| {
            Ok((StepStatus::Verified, format!("preview of {n} moves into {} folders; nothing moved", groups.len()), None))
        });
        let summary: Vec<String> = groups.iter().map(|(g, c)| format!("{g} ({c})")).collect();
        Done::from(
            &res,
            format!("Proposed, not done: {}. Moves: {}. Say \"move them to …\" when you want it; I'll ask you to review first.", summary.join(", "), plan.join("; ")),
            "",
        )
    }

    fn watch_download(&self, ctx: &Ctx, ord: u32) -> Done {
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        let now = std::time::SystemTime::now();
        let mut partial: Vec<(String, PathBuf)> = Vec::new();
        for (key, root) in &roots {
            if let Ok(rd) = std::fs::read_dir(root) {
                for e in rd.flatten() {
                    let p = e.path();
                    let fresh = e.metadata().ok().and_then(|m| m.modified().ok()).map(|m| now.duration_since(m).map(|d| d.as_secs() < 3600).unwrap_or(true)).unwrap_or(false);
                    if p.is_file() && is_partial(&p) && fresh {
                        partial.push((key.clone(), p));
                    }
                }
            }
        }
        let (key, file) = match partial.as_slice() {
            [] => return Done::clarify("I don't see a download in progress in your granted folders (Downloads must be granted)."),
            [one] => one.clone(),
            many => return Done::clarify(format!("Several downloads are in progress: {}. Which one?", many.iter().filter_map(|(_, p)| final_name(p)).filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect::<Vec<_>>().join(", "))),
        };
        let target = final_name(&file).unwrap_or_else(|| file.clone());
        let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let job_id = ids::new_id("job");
        let res = self.step(ctx, ord, "watch.download", None, json!({"folder": key, "file": name}), false, |_| {
            Ok((StepStatus::Verified, format!("watching {name} (expires in 2 hours)"), None))
        });
        if res.status != StepStatus::Verified {
            return Done::from(&res, "", "");
        }
        let job = Arc::new(Job::new(job_id.clone(), "watcher", format!("Download: {name}"), crate::cancel::CancelToken::new(self.stop.clone())));
        let deadline = ids::rfc3339(ids::now() + time::Duration::hours(2));
        let _ = self.store.lock().insert_job(&job_id, Some(ctx.task_id), "watcher", &job.title, Some(&deadline));
        self.jobs.lock().insert(job_id.clone(), job.clone());
        self.set_job(&job, "running", Some("waiting for the download to finish".into()));
        let me = self.self_ref.lock().upgrade();
        std::thread::spawn(move || {
            let Some(b) = me else { return };
            let start = Instant::now();
            let mut last_size: Option<u64> = None;
            let mut stable = 0;
            while start.elapsed() < Duration::from_secs(2 * 3600) {
                if job.cancel.is_cancelled() {
                    return;
                }
                if !file.exists() {
                    match std::fs::metadata(&target) {
                        Ok(m) => {
                            if last_size == Some(m.len()) {
                                stable += 1;
                            } else {
                                stable = 0;
                            }
                            last_size = Some(m.len());
                            if stable >= 1 {
                                b.set_job(&job, "succeeded", Some(format!("finished: {} KB", m.len() / 1024)));
                                b.notify("Download finished", format!("{} finished downloading ({} KB).", target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), m.len() / 1024), Some(&job), "watch: download finished");
                                return;
                            }
                        }
                        Err(_) => {
                            b.set_job(&job, "failed", Some("the download disappeared".into()));
                            b.notify("Download stopped", "The download's file is gone and no finished file appeared. It may have been cancelled.".to_string(), Some(&job), "watch: download finished");
                            return;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 50 } else { 2000 }));
            }
            b.set_job(&job, "expired", Some("stopped watching after 2 hours".into()));
        });
        Done::ok(format!("I'll tell you once {name} has finished downloading (I stop watching after 2 hours)."))
    }

    fn send_draft(&self, ctx: &Ctx, ord: u32, to: &str) -> Done {
        let Some(draft) = self.drafts.lock().clone() else {
            return Done::clarify("There's no draft yet. Say \"draft a message to … saying …\" first.");
        };
        let contacts: std::collections::BTreeMap<String, String> = self
            .store
            .lock()
            .get_pref("contacts")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let names: Vec<String> = contacts.keys().cloned().collect();
        let Some(name) = crate::fuzzy::best_match(to, &names).cloned() else {
            return Done::clarify(format!("I don't have an address for {to}. Add it in Settings > Memory > Contacts."));
        };
        let addr = contacts[&name].clone();
        if !valid_email(&addr) {
            return Done::refuse(format!("The saved address for {name} isn't a valid email address."));
        }
        let dd = self.desktop.clone();
        let uri = mailto(&addr, &draft.body);
        let details = vec![
            format!("To: {name} <{addr}>"),
            format!("Message: \"{}\"{}", draft.body, if draft.to.to_lowercase() != name.to_lowercase() { format!(" (drafted for {})", draft.to) } else { String::new() }),
            "ZENO opens your mail app with this message. You press Send there; ZENO never sends and never retries.".into(),
        ];
        let res = self.reviewed_step(ctx, ord, "message.send", json!({"to": name, "address": addr, "chars": draft.body.chars().count().to_string()}), format!("Hand this message for {name} to your mail app?"), details, |_| {
            dd.open_mailto(&uri).map_err(Self::adapter_err)?;
            Ok((StepStatus::Verified, "draft handed to the default mail app; not sent".into(), None))
        });
        Done::from(&res, format!("Your mail app has the message to {name}. It isn't sent until you press Send there."), "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_downloads_and_mailto() {
        assert!(is_partial(Path::new("a/setup.exe.crdownload")));
        assert!(is_partial(Path::new("a/video.mp4.part")));
        assert!(!is_partial(Path::new("a/report.pdf")));
        assert_eq!(final_name(Path::new("C:/d/setup.exe.crdownload")).unwrap(), PathBuf::from("C:/d/setup.exe"));
        assert!(valid_email("arun@example.test"));
        assert!(!valid_email("arun@@x"));
        assert!(!valid_email("a b@x.y"));
        assert_eq!(mailto("a@b.c", "hi there & bye"), "mailto:a%40b.c?body=hi%20there%20%26%20bye");
    }
}
