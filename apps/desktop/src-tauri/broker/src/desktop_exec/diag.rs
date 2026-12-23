//! More diagnostics (network test and activity, disk activity, startup
//! apps, temporary files, background apps), developer helpers (git status,
//! project overview, build errors) and text replacement in ZENO's note.

use super::*;
use super::filesx::human_size;

fn rate(bps: u64) -> String {
    format!("{}/s", human_size(bps))
}

impl Broker {
    pub(super) fn exec_diag(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        let d = self.desktop.clone();
        match a {
            NetworkTest => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "net.test", None, json!({}), false, |_| {
                    let t = d.network_test().map_err(Self::adapter_err)?;
                    let conn: Vec<String> = t.connect.iter().map(|(h, ms)| match ms {
                        Some(m) => format!("{h} {m} ms"),
                        None => format!("{h} unreachable"),
                    }).collect();
                    let ok_count = t.connect.iter().filter(|(_, m)| m.is_some()).count();
                    let verdict = match (t.dns_ms, ok_count) {
                        (None, 0) => "You seem to be offline: names don't resolve and no server answers.".to_string(),
                        (None, _) => "Servers answer but names don't resolve: a DNS problem (try restarting the router or changing DNS).".into(),
                        (Some(_), 0) => "Names resolve but connections fail: something is blocking traffic (firewall, VPN or captive portal).".into(),
                        (Some(dns), _) => {
                            let worst = t.connect.iter().filter_map(|(_, m)| *m).max().unwrap_or(0);
                            if dns > 300 || worst > 250 { "The connection works but is slow.".into() } else { "The connection looks healthy.".into() }
                        }
                    };
                    say = format!("{verdict} DNS {}; {}{}.", t.dns_ms.map(|m| format!("{m} ms")).unwrap_or_else(|| "failed".into()), conn.join(", "), t.web_ms.map(|m| format!("; Windows test site {m} ms")).unwrap_or_default());
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            NetworkActivity => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "net.activity", None, json!({}), false, |_| {
                    let n = d.network_activity().map_err(Self::adapter_err)?;
                    let top = n.busiest.first().map(|(a, _)| format!(" Busiest adapter: {a}.")).unwrap_or_default();
                    say = format!("Network right now: downloading {}, uploading {}.{top}", rate(n.rx_bps), rate(n.tx_bps));
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            DiskActivity => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "disk.activity", None, json!({}), false, |_| {
                    let k = d.disk_activity().map_err(Self::adapter_err)?;
                    say = format!("Disks are {}% busy: reading {}, writing {}.", k.busy_percent, rate(k.read_bps), rate(k.write_bps));
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            StartupApps => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "startup.list", None, json!({}), false, |_| {
                    let items = d.startup_items().map_err(Self::adapter_err)?;
                    say = if items.is_empty() {
                        "Nothing is registered to start with Windows for you.".into()
                    } else {
                        format!(
                            "{} item(s) start with Windows: {}. To turn some off, say \"open startup apps settings\" (ZENO doesn't change startup entries itself).",
                            items.len(),
                            items.iter().take(12).map(|i| i.name.clone()).collect::<Vec<_>>().join(", ")
                        )
                    };
                    Ok((StepStatus::Verified, format!("{} startup item(s)", items.len()), None))
                });
                Done::from(&res, say, "")
            }
            TempFiles { clean } => {
                let t = match d.temp_files(7) {
                    Ok(t) => t,
                    Err(e) => return Done::refuse(format!("I can't read the temp folder: {e}.")),
                };
                if !clean {
                    let res = self.step(ctx, ord, "temp.preview", None, json!({}), false, |_| Ok((StepStatus::Verified, format!("{} file(s), {}", t.count, human_size(t.bytes)), None)));
                    return Done::from(
                        &res,
                        format!(
                            "{} temporary file(s) older than a week use {} in {}{}. Say \"clean up temp files\" to review moving them to the Recycle Bin.",
                            t.count,
                            human_size(t.bytes),
                            t.folder,
                            if t.partial { " (partial count)" } else { "" }
                        ),
                        "",
                    );
                }
                if t.count == 0 {
                    return Done::ok("There are no temporary files older than a week.");
                }
                let paths = t.paths.clone();
                let details = vec![
                    format!("{} file(s) older than 7 days in {}, {}", paths.len(), t.folder, human_size(t.bytes)),
                    "They go to the Recycle Bin (restorable). Files in use are skipped.".into(),
                ];
                let mut moved = 0usize;
                let res = self.reviewed_step(ctx, ord, "temp.clean", json!({"count": paths.len().to_string()}), format!("Move {} old temp file(s) to the Recycle Bin?", paths.len()), details, |_| {
                    for chunk in paths.chunks(200) {
                        // A chunk with a file in use fails as a whole: retry one by one.
                        if d.recycle(chunk).is_err() {
                            for p in chunk {
                                let _ = d.recycle(std::slice::from_ref(p));
                            }
                        }
                        moved += chunk.iter().filter(|p| !p.exists()).count();
                    }
                    Ok((if moved > 0 { StepStatus::Verified } else { StepStatus::Unverified }, format!("{moved} of {} gone (the rest are in use)", paths.len()), None))
                });
                Done::from(&res, format!("Moved {moved} temp file(s) to the Recycle Bin; {} were in use and stayed.", paths.len() - moved), "")
            }
            BackgroundApps => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "apps.background", None, json!({"sample_ms": "1500"}), false, |_| {
                    let s = d.system_snapshot(1500, ctx.cancel).map_err(Self::adapter_err)?;
                    let windowed: std::collections::HashSet<u32> = d.windowed_pids().into_iter().collect();
                    let system = ["system", "registry", "memory compression", "memcompression", "svchost.exe", "lsass.exe", "csrss.exe", "wininit.exe", "services.exe", "dwm.exe", "msmpeng.exe", "searchindexer.exe", "zeno-desktop.exe", "msedgewebview2.exe"];
                    let mut bg: Vec<&crate::adapters::desktop::ProcUse> = s.top_memory.iter().filter(|p| !windowed.contains(&p.pid) && !system.contains(&p.name.to_lowercase().as_str()) && p.memory_mb >= 150).collect();
                    bg.truncate(5);
                    say = if bg.is_empty() {
                        "No background app is using much memory right now.".into()
                    } else {
                        format!(
                            "Background apps (no window) using the most memory: {}. If you don't need one, quit it from its tray icon or Task Manager; ZENO doesn't end processes.",
                            bg.iter().map(|p| format!("{} {:.1} GB", p.name.trim_end_matches(".exe"), p.memory_mb as f64 / 1024.0)).collect::<Vec<_>>().join(", ")
                        )
                    };
                    Ok((StepStatus::Verified, format!("{} background candidate(s)", bg.len()), None))
                });
                Done::from(&res, say, "")
            }
            GitStatus { project } => {
                let (pname, folder, key) = match self.project_folder(project) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let Some(git) = crate::devtools::git_exe() else { return Done::refuse("I can't find Git on this PC.") };
                let mut say = String::new();
                let res = self.step(ctx, ord, "git.status", None, json!({"folder": key, "project": pname}), false, |_| {
                    let mut cmd = std::process::Command::new(&git);
                    cmd.args(["-C"]).arg(&folder).args(["status", "--porcelain=v1", "-b"]).stdin(std::process::Stdio::null());
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0800_0000);
                    }
                    let out = cmd.output().map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
                    if !out.status.success() {
                        return Err((StepStatus::Refused, ErrorCode::AdapterError, "that folder isn't a git repository".into()));
                    }
                    let g = crate::devtools::parse_git_status(&String::from_utf8_lossy(&out.stdout));
                    say = format!("{pname}: {}", crate::devtools::describe_git(&g));
                    Ok((StepStatus::Verified, format!("git status read (read-only) with {}", git.display()), None))
                });
                Done::from(&res, say, "")
            }
            ProjectInfo { project } => {
                let (pname, folder, key) = match self.project_folder(project) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let mut say = String::new();
                let res = self.step(ctx, ord, "project.info", None, json!({"folder": key, "project": pname}), false, |_| {
                    let p = crate::devtools::project_info(&folder);
                    say = crate::devtools::describe_project(&pname, &p);
                    Ok((StepStatus::Verified, format!("{} file(s) scanned", p.files), None))
                });
                Done::from(&res, say, "")
            }
            CheckErrors { project } => {
                // The build runs through the reviewed script path; its errors are
                // explained when it ends (see the script watcher).
                let (pname, folder, _) = match self.project_folder(project) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let info = crate::devtools::project_info(&folder);
                let script = ["build", "typecheck", "lint", "test"].into_iter().find(|s| info.scripts.iter().any(|x| x == s));
                let Some(script) = script else { return Done::clarify(format!("{pname} has no build, typecheck, lint or test script.")) };
                self.exec_action(ctx, ord, &Action::RunScript { project: pname, script: script.into() }, sess)
            }
            ExplainBuild => {
                let jobs: Vec<Arc<Job>> = self.jobs.lock().values().filter(|j| j.kind == "script").cloned().collect();
                let Some(j) = jobs.into_iter().max_by_key(|j| j.started) else { return Done::ok("I haven't run a build in this session.") };
                let lines: Vec<String> = j.output.lock().iter().cloned().collect();
                let errs = crate::devtools::build_errors(&lines);
                let state = j.state.lock().clone();
                let hint = if errs.iter().any(|e| e.file.is_some()) { " Say \"suggest a fix\" to see a correction first." } else { "" };
                Done::ok(format!("{} ({state}): {}{hint}", j.title, crate::devtools::describe_errors(&errs)))
            }
            ReplaceText { find, with } => {
                let Some((r, id)) = self.targets.lock().latest_editor() else {
                    return Done::clarify("I can replace text in a note I opened in this session. Say \"open Notepad and type …\" first.");
                };
                let np = self.notepad.clone();
                if !np.is_alive(&id) {
                    return Done::refuse("That note is closed.");
                }
                let before = match np.read_text(&id) {
                    Ok(t) => t,
                    Err(e) => return Done::refuse(format!("I can't read the note: {e}.")),
                };
                let n = before.matches(find.as_str()).count();
                if n == 0 {
                    return Done::ok(format!("\"{find}\" isn't in the note; nothing changed."));
                }
                let after = before.replace(find.as_str(), with);
                let cancel = ctx.cancel;
                let (a2, b2) = (after.clone(), before.clone());
                let res = self.step(ctx, ord, "notepad.replace_text", Some(r), json!({"find": find, "count": n.to_string()}), true, |_| {
                    np.replace_document(&id, &b2, &a2, cancel).map_err(Self::adapter_err)?;
                    let now = np.read_text(&id).map_err(Self::adapter_err)?;
                    let ok = now.replace("\r\n", "\n") == a2.replace("\r\n", "\n");
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("{n} replacement(s); the note reads back as expected: {ok}"), None))
                });
                Done::from(&res, format!("Replaced {n} \"{find}\" with \"{with}\" in the note. Say \"undo\" in Notepad (Ctrl+Z) if you change your mind."), "")
            }
            ContextMenu => self.exec_action(ctx, ord, &Action::Keys { chord: "Shift+F10".into() }, sess),
            ExplainScreen { error } => {
                let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                if !self.granted(Scope::App(id.app.clone())) {
                    return Done::refuse(format!("{} is not in your grants, so I won't read its window.", if id.app == "unapproved" { "That app".to_string() } else { app_name(&id.app) }));
                }
                let mut text = String::new();
                let mut title = String::new();
                let res = self.step(ctx, ord, "screen.describe", Some(r), json!({}), false, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    // UI Automation text first (exact); OCR when the app draws its own text.
                    let s = d.describe(&id).map_err(Self::adapter_err)?;
                    title = s.title.clone();
                    let mut parts: Vec<String> = s.text.clone();
                    parts.extend(s.controls.iter().map(|c| c.name.clone()));
                    text = parts.join("\n");
                    if text.split_whitespace().count() < 5 {
                        if let Ok(o) = d.ocr(&id) {
                            text = o;
                        }
                    }
                    Ok((StepStatus::Verified, format!("{} words read from the window, in memory only", text.split_whitespace().count()), None))
                });
                if res.status != StepStatus::Verified {
                    return Done::from(&res, "", "");
                }
                let ask = if *error {
                    "This is the text of a window showing an error. Explain in plain words what the error means and the most likely fix, in two to four sentences. Don't invent details that aren't shown."
                } else {
                    "This is the text of the window the user is looking at. Explain briefly what it is and what the user can do here."
                };
                if let Some(a) = self.doc_model(ask, &format!("Window title: {title}\n{text}")) {
                    self.remember_result(&a);
                    return Done::ok(a);
                }
                // Offline: the lines that look like errors, said back plainly.
                let errs: Vec<String> = text
                    .lines()
                    .map(str::trim)
                    .filter(|l| {
                        let x = l.to_lowercase();
                        ["error", "failed", "exception", "denied", "not found", "cannot", "can't", "couldn't", "unable", "invalid", "missing", "0x8"].iter().any(|w| x.contains(w))
                    })
                    .take(4)
                    .map(|l| l.chars().take(200).collect())
                    .collect();
                if *error && !errs.is_empty() {
                    let b = crate::devtools::build_errors(&errs.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                    let hint = if b.is_empty() { String::new() } else { format!(" {}", crate::devtools::describe_errors(&b)) };
                    return Done::ok(format!("\"{title}\" shows: {}.{hint} (With a conversation model set up I can explain it in my own words.)", errs.join("; ")));
                }
                let first: String = text.split_whitespace().take(60).collect::<Vec<_>>().join(" ");
                Done::ok(if *error { format!("I don't see an error message in \"{title}\". It shows: {first}") } else { format!("\"{title}\": {first}") })
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }
}
