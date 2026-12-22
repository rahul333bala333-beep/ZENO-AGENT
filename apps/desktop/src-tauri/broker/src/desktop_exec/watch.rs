//! Watchers (SOP p. 8): bounded, cancellable background jobs that only
//! notify, never act.
//! * new files in a granted folder ("tell me when a PDF lands in Downloads"),
//!   reported once their size is stable (still being written = not yet),
//! * an app freezing (not responding for two checks) or all its windows
//!   closing without ZENO having closed them (crash or quit).
//! Several watchers may run at once; each expires on its own.

use super::*;
use std::collections::{HashMap, HashSet};

const FOLDER_TTL: Duration = Duration::from_secs(4 * 3600);
const APP_TTL: Duration = Duration::from_secs(8 * 3600);

/// Extensions for a spoken file kind ("pdf", "photos", "videos" …); empty = any.
pub(crate) fn kind_exts(what: &str) -> Vec<&'static str> {
    match what.trim_end_matches('s') {
        "pdf" => vec!["pdf"],
        "photo" | "image" | "picture" | "screenshot" => vec!["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic"],
        "video" => vec!["mp4", "mkv", "mov", "avi", "webm"],
        "document" => vec!["pdf", "doc", "docx", "xlsx", "xls", "pptx", "txt", "md", "csv"],
        "zip" | "archive" => vec!["zip", "7z", "rar"],
        "song" | "music" | "audio" => vec!["mp3", "m4a", "wav", "flac", "ogg"],
        _ => vec![],
    }
}

fn partial(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("crdownload" | "part" | "partial" | "download" | "tmp" | "opdownload"))
}

fn snapshot(dir: &Path) -> HashMap<PathBuf, u64> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (e.path(), m.len()))).collect())
        .unwrap_or_default()
}

impl Broker {
    pub(super) fn exec_watch(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        use Action::*;
        match a {
            WatchFolder { folder, kind } => self.watch_folder(ctx, ord, folder, kind),
            WatchApp { app } => self.watch_app(ctx, ord, app),
            StopWatching { what } => {
                let w = what.as_deref().unwrap_or("").to_lowercase();
                let running: Vec<Arc<Job>> = self
                    .jobs
                    .lock()
                    .values()
                    .filter(|j| j.running() && j.kind == "watcher" && (w.is_empty() || w == "everything" || w == "all" || j.title.to_lowercase().contains(&w)))
                    .cloned()
                    .collect();
                if running.is_empty() {
                    return Done::ok("I'm not watching anything like that.");
                }
                let n = running.len();
                let r2 = running.clone();
                let res = self.step(ctx, ord, "job.stop", None, json!({"job": running[0].id}), true, |_| {
                    for j in &r2 {
                        j.cancel.cancel();
                    }
                    Ok((StepStatus::Verified, format!("{n} watcher(s) cancelled"), None))
                });
                for j in &running {
                    self.set_job(j, "cancelled", Some("stopped on request".into()));
                }
                Done::from(&res, format!("Stopped watching: {}.", running.iter().map(|j| j.title.clone()).collect::<Vec<_>>().join("; ")), "")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn start_watcher(&self, ctx: &Ctx, title: String, ttl: Duration) -> Arc<Job> {
        let job_id = ids::new_id("job");
        let job = Arc::new(Job::new(job_id.clone(), "watcher", title, crate::cancel::CancelToken::new(self.stop.clone())));
        let deadline = ids::rfc3339(ids::now() + time::Duration::seconds(ttl.as_secs() as i64));
        let _ = self.store.lock().insert_job(&job_id, Some(ctx.task_id), "watcher", &job.title, Some(&deadline));
        self.jobs.lock().insert(job_id, job.clone());
        job
    }

    fn watch_folder(&self, ctx: &Ctx, ord: u32, folder: &str, kind: &str) -> Done {
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        let dir = match files::resolve_folder(&roots, folder).as_slice() {
            [d] => d.clone(),
            [] => return Done::clarify(format!("I can't find a folder called \"{folder}\" in your granted folders.")),
            _ => return Done::clarify(format!("Several folders are called \"{folder}\". Which one?")),
        };
        let Some((key, _)) = files::root_of(&roots, &dir).cloned() else { return Done::refuse("That folder is outside your grants.") };
        let exts: Vec<String> = kind_exts(kind).into_iter().map(String::from).collect();
        let what = if exts.is_empty() { "a new file".to_string() } else { format!("a new {kind}") };
        let res = self.step(ctx, ord, "watch.folder", None, json!({"folder": key, "kind": kind}), false, |_| {
            Ok((StepStatus::Verified, format!("watching {} for {what} (expires in 4 hours)", files::display(&dir)), None))
        });
        if res.status != StepStatus::Verified {
            return Done::from(&res, "", "");
        }
        let job = self.start_watcher(ctx, format!("Watch {} for {what}", dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), FOLDER_TTL);
        self.set_job(&job, "running", Some("waiting for a new file".into()));
        let me = self.self_ref.lock().upgrade();
        let d2 = dir.clone();
        std::thread::spawn(move || {
            let Some(b) = me else { return };
            let before: HashSet<PathBuf> = snapshot(&d2).into_keys().collect();
            let mut pending: HashMap<PathBuf, (u64, u32)> = HashMap::new();
            let start = Instant::now();
            let step = Duration::from_millis(if cfg!(test) { 40 } else { 1500 });
            while start.elapsed() < FOLDER_TTL {
                if job.cancel.is_cancelled() {
                    return;
                }
                for (p, size) in snapshot(&d2) {
                    if before.contains(&p) || partial(&p) {
                        continue;
                    }
                    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if !exts.is_empty() && !exts.contains(&ext) {
                        continue;
                    }
                    let e = pending.entry(p.clone()).or_insert((size, 0));
                    if e.0 == size {
                        e.1 += 1;
                    } else {
                        *e = (size, 0);
                    }
                    // Same size on two checks in a row: finished writing.
                    if e.1 >= 2 {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        b.set_job(&job, "succeeded", Some(format!("{name} arrived")));
                        b.notify("New file", format!("{name} arrived in {} ({}).", files::display(&d2), super::filesx::human_size(size)), Some(&job), "watch: new file");
                        return;
                    }
                }
                std::thread::sleep(step);
            }
            b.set_job(&job, "expired", Some("stopped watching after 4 hours".into()));
        });
        Done::ok(format!("I'll tell you when {what} arrives in {} (for the next 4 hours).", files::display(&dir)))
    }

    fn watch_app(&self, ctx: &Ctx, ord: u32, app: &str) -> Done {
        let Some(spec) = desktop::app_by_id(app) else { return Done::clarify("Which app?") };
        let now = self.desktop.windows_of(&spec);
        if now.is_empty() {
            return Done::clarify(format!("{} isn't open, so there's nothing to watch.", spec.name));
        }
        let res = self.step(ctx, ord, "watch.app", None, json!({"app": spec.id}), false, |_| {
            Ok((StepStatus::Verified, format!("watching {} window(s) of {} for freezing or closing (expires in 8 hours)", now.len(), spec.name), None))
        });
        if res.status != StepStatus::Verified {
            return Done::from(&res, "", "");
        }
        let job = self.start_watcher(ctx, format!("Watch {} for crashes", spec.name), APP_TTL);
        self.set_job(&job, "running", Some(format!("{} window(s) watched", now.len())));
        let me = self.self_ref.lock().upgrade();
        let dd = self.desktop.clone();
        let shown = spec.name;
        std::thread::spawn(move || {
            let Some(b) = me else { return };
            let start = Instant::now();
            let step = Duration::from_millis(if cfg!(test) { 40 } else { 3000 });
            let mut hung_count = 0;
            while start.elapsed() < APP_TTL {
                if job.cancel.is_cancelled() {
                    return;
                }
                std::thread::sleep(step);
                if job.cancel.is_cancelled() {
                    return;
                }
                let wins = dd.windows_of(&spec);
                if wins.is_empty() {
                    // ZENO's own close ends the job first (see close_app), so this is not ours.
                    b.set_job(&job, "succeeded", Some("all windows closed".into()));
                    b.notify("App closed", format!("{} closed (it may have crashed or been quit). ZENO didn't close it.", spec.name), Some(&job), "watch: app closed");
                    return;
                }
                let hung = dd.hung_windows().iter().any(|(_, label)| label == spec.name);
                hung_count = if hung { hung_count + 1 } else { 0 };
                if hung_count == 2 {
                    b.notify("App not responding", format!("{} has stopped responding. Give it a moment, or close it yourself if it stays frozen; ZENO won't force it.", spec.name), Some(&job), "watch: app frozen");
                }
            }
            b.set_job(&job, "expired", Some("stopped watching after 8 hours".into()));
        });
        Done::ok(format!("I'll tell you if {shown} freezes or closes unexpectedly (for the next 8 hours)."))
    }

    /// ZENO closing an app it was watching: stop the watcher first so the
    /// close isn't reported as a crash.
    pub(super) fn end_app_watch(&self, app_name: &str) {
        for j in self.jobs.lock().values().filter(|j| j.running() && j.kind == "watcher" && j.title == format!("Watch {app_name} for crashes")) {
            j.cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kinds_and_partials() {
        assert_eq!(kind_exts("pdfs"), vec!["pdf"]);
        assert!(kind_exts("photos").contains(&"jpg"));
        assert!(kind_exts("file").is_empty());
        assert!(partial(Path::new("a.zip.crdownload")));
        assert!(!partial(Path::new("a.zip")));
    }
}
