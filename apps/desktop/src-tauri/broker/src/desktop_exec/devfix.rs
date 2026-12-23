//! "Fix the errors in stayzy" (a model's proposal, shown as a diff, applied
//! only after the review) and "install the dependencies" (from the project's
//! own manifest, reviewed, tracked, cancellable).

use super::*;
use crate::codefix;
use crate::devtools;

impl Broker {
    fn last_failed_build(&self, project: &str) -> Option<Arc<Job>> {
        self.jobs.lock().values().filter(|j| j.kind == "script" && j.title.ends_with(&format!(" in {project}"))).max_by_key(|j| j.started).cloned()
    }

    pub(super) fn exec_devfix(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        match a {
            Action::FixErrors { project } => self.fix_errors(ctx, ord, project),
            Action::InstallDeps { project, scripts } => self.install_deps(ctx, ord, project, *scripts),
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn fix_errors(&self, ctx: &Ctx, ord: u32, project: &str) -> Done {
        let (pname, folder, key) = match self.project_folder(project) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let Some(job) = self.last_failed_build(&pname) else {
            return Done::clarify(format!("I haven't built {pname} in this session, so I don't know its errors. Say \"check {pname} for errors\" first."));
        };
        if job.running() {
            return Done::clarify("The build is still running. Ask me again when it's done.");
        }
        let lines: Vec<String> = job.output.lock().iter().cloned().collect();
        let errs = devtools::build_errors(&lines);
        // The first error that names a file of this project; later ones are
        // often caused by it.
        let mut why = "none of the errors names a file".to_string();
        let mut found = None;
        for e in &errs {
            if let Some(f) = &e.file {
                match codefix::source_file(&folder, f) {
                    Ok(p) => {
                        found = Some((p, f.clone()));
                        break;
                    }
                    Err(m) => why = m,
                }
            }
        }
        let Some((path, named)) = found else {
            return Done::refuse(if errs.is_empty() { format!("The last run of {pname} shows no errors I can work on.") } else { format!("I can't suggest a fix: {why}.") });
        };
        let here: Vec<&devtools::BuildError> = errs.iter().filter(|e| e.file.as_deref() == Some(named.as_str())).take(6).collect();
        let summary = here
            .iter()
            .map(|e| format!("line {}: {}{}", e.line.unwrap_or(0), e.message.chars().take(200).collect::<String>(), e.code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("; ");
        let rel = path.strip_prefix(&folder).unwrap_or(&path).display().to_string();
        let mut fix = None;
        let read = self.step(ctx, ord, "project.suggest_fix", None, json!({"folder": key, "project": pname, "file": rel.chars().take(200).collect::<String>()}), false, |_| {
            let text = std::fs::read_to_string(&path).map_err(|e| (StepStatus::Refused, ErrorCode::AdapterError, format!("can't read {rel}: {e}")))?;
            let norm = text.replace("\r\n", "\n");
            let all: Vec<&str> = norm.split('\n').collect();
            let (a, b) = codefix::excerpt(all.len(), &here.iter().filter_map(|e| e.line).collect::<Vec<_>>());
            let numbered = here.iter().filter_map(|e| e.line).filter(|l| (*l as usize) > a).map(|l| format!("line {} of this code", l as usize - a)).collect::<Vec<_>>().join(", ");
            let prompt = codefix::prompt(&rel, &format!("{summary} ({numbered})"), &all[a..b].join("\n"));
            let fail = |m: String| (StepStatus::Failed, ErrorCode::AdapterError, m);
            let reply = self.code_model(&prompt, ctx.cancel).map_err(fail)?;
            if ctx.cancel.is_cancelled() {
                return Err((StepStatus::Cancelled, ErrorCode::Cancelled, "cancelled".into()));
            }
            let code = codefix::code_block(&reply).ok_or_else(|| fail("the model didn't answer with code".into()))?;
            let f = codefix::build_fix(&text, (a, b), &code).map_err(fail)?;
            let obs = format!("suggestion for {rel}: {} changed line(s); nothing written", f.changed);
            fix = Some(f);
            Ok((StepStatus::Verified, obs, None))
        });
        let Some(fix) = fix.filter(|_| read.status == StepStatus::Verified) else { return Done::from(&read, "", "") };
        let mut details = vec![format!("File: {}", files::display(&path)), format!("Build error: {summary}"), String::new()];
        details.extend(fix.preview.iter().take(140).cloned());
        details.push(String::new());
        details.push("Suggested by the model you set up; it can be wrong, so read it. Nothing runs. \"Undo that\" restores the file.".into());
        let h = action_hash("content", None, &serde_json::Map::from_iter([("after".to_string(), json!(fix.after)), ("before".to_string(), json!(fix.before))]));
        let res = self.reviewed_step(ctx, ord, "project.apply_fix", json!({"folder": key, "project": pname, "file": rel.chars().take(200).collect::<String>(), "content": h}), format!("Apply this correction to {rel}?"), details, |_| {
            codefix::write_checked(&path, &fix.before, &fix.after).map_err(|e| (StepStatus::Refused, ErrorCode::TargetStale, e))?;
            let ok = std::fs::read_to_string(&path).map(|t| t == fix.after).unwrap_or(false);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("{} changed line(s) written; the file reads back equal: {ok}", fix.changed), None))
        });
        if res.status == StepStatus::Verified {
            self.push_undo(UndoEntry::FileEdit { folder: key, path: path.clone(), before: fix.before.clone(), after: fix.after.clone() });
        }
        Done::from(&res, format!("Corrected {rel}. I haven't tested it: say \"check {pname} for errors\" to build again, or \"undo that\"."), format!("I wrote {rel}, but it doesn't read back as expected. Please check it."))
    }

    /// One non-streamed answer for code work. A cloud model only with the
    /// standing consent: source code is private.
    fn code_model(&self, prompt: &str, cancel: &crate::cancel::CancelToken) -> Result<String, String> {
        const SETUP: &str = "suggesting a fix needs a conversation model (Settings › Conversation model)";
        let pref = |k: &str| self.store.lock().get_pref(k).ok().flatten().filter(|v| !v.trim().is_empty());
        let chat = self.chat.lock().clone().ok_or(SETUP)?;
        let provider = pref("ai_provider").filter(|p| p != "none" && crate::reasoning::PROVIDERS.iter().any(|x| x.0 == p)).ok_or(SETUP)?;
        let cloud = crate::reasoning::is_cloud(&provider);
        if cloud && pref("ai_cloud_consent").as_deref() != Some("always") {
            return Err("your code would go to a cloud model; allow that under Settings › Conversation model, or use Ollama".into());
        }
        let req = crate::dialogue::ChatRequest {
            model: pref("ai_model").unwrap_or_else(|| crate::reasoning::default_model(&provider).to_string()),
            endpoint: if cloud { None } else { pref("ai_endpoint") },
            provider,
            messages: vec![
                crate::dialogue::Turn { role: "system".into(), text: "You correct compiler errors with the smallest possible change. You answer only with code.".into() },
                crate::dialogue::Turn { role: "user".into(), text: prompt.into() },
            ],
        };
        chat(&req, &mut |_| !cancel.is_cancelled())
    }

    fn install_deps(&self, ctx: &Ctx, ord: u32, project: &str, scripts: bool) -> Done {
        let (pname, folder, key) = match self.project_folder(project) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let plan = match codefix::install_plan(&folder, scripts) {
            Ok(p) => p,
            Err(e) => return Done::refuse(format!("I can't install dependencies for {pname}: {e}.")),
        };
        if self.jobs.lock().values().any(|j| j.running() && j.kind == "script" && j.title.ends_with(&format!(" in {pname}"))) {
            return Done::refuse(format!("Something is already running for {pname}. Stop it first."));
        }
        let tool = if plan.kind == "npm" { jobs::find_npm() } else { crate::devtools::python_exe() };
        let Some(tool) = tool else {
            return Done::refuse(if plan.kind == "npm" { "I can't find npm on this PC (Node.js isn't on PATH)." } else { "I can't find Python on this PC." });
        };
        let venv = folder.join(".venv\\Scripts\\python.exe");
        let commands: Vec<(PathBuf, Vec<String>)> = plan
            .steps
            .iter()
            .map(|s| (if plan.kind == "pip" && s.get(1).map(String::as_str) == Some("pip") { venv.clone() } else { tool.clone() }, s.clone()))
            .collect();
        let shown: Vec<String> = commands.iter().map(|(p, a)| format!("Command: \"{}\" {}", files::display(p), a.join(" "))).collect();
        let mut details = vec![format!("Working directory: {}", files::display(&folder))];
        details.extend(shown.iter().cloned());
        details.extend(plan.details.iter().cloned());
        details.push("Downloads from the internet. ZENO can stop it (\"stop the job\").".into());
        let me = self.self_ref.lock().upgrade();
        let job_id = ids::new_id("job");
        let title = format!("Installing dependencies in {pname}");
        let evidence = folder.join(&plan.evidence);
        let stop = self.stop.clone();
        let args = json!({"folder": key, "project": pname, "command": shown.join(" && ").chars().take(500).collect::<String>()});
        let res = self.reviewed_step(ctx, ord, "project.install_deps", args, format!("Install the dependencies of {pname}?"), details, |_| {
            let b = me.ok_or((StepStatus::Failed, ErrorCode::AdapterError, "broker unavailable".into()))?;
            let job = start_commands(&b, &job_id, title, commands, &folder, stop, Some(evidence)).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e))?;
            Ok((StepStatus::Verified, format!("tracked job {} (pid {})", job.id, job.pid.lock().unwrap_or(0)), None))
        });
        if res.status == StepStatus::Verified {
            self.commit_note(ctx.task_id, format!("started installing dependencies in {pname}"));
        }
        Done::from(&res, format!("Installing the dependencies of {pname}. I'll tell you when it's done."), "")
    }
}
