//! Executes desktop actions through the broker's normal path:
//! proposal -> registry shape -> policy (grant / review) -> last-moment
//! precheck (cancel, pause, revision, deadline, live target, session) ->
//! adapter -> evidence. Multi-step commands stop at the first step that is
//! not verified and report what was completed.
//!
//! Sensitive steps (moving, renaming or recycling files, running project
//! code, saving a routine) wait for a trusted review in ZENO's own window.
//! The approval is bound to the exact action, session and revision, expires
//! after 60 s and is consumed once; voice can't approve it.

use crate::actions::{app_name, Action, Target};
use crate::adapters::desktop::{self, AppSpec, MediaOp, ScrollDir, ShowCmd, WinInfo};
use crate::adapters::{Identity, Rect};
use crate::broker::{Broker, BrokerEvent, Ctx, Outcome, PlanStep, ReplyKind, StepErr};
use crate::contracts::{ErrorCode, Expected, Intent, StepResult, StepStatus, TextDiff};
use crate::files::{self, FileHit};
use crate::ids;
use crate::jobs::{self, Job};
use crate::policy::{action_hash, ApprovalChannel};
use crate::registry::Scope;
use crate::targets::TargetKind;
use crate::task::TaskState;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod assist;
mod connect;
mod devfix;
mod diag;
mod edit;
mod filesx;
mod layout;
mod model;
mod plugin_host;
mod plus;
mod sched;
mod watch;
mod web;
pub(crate) mod more;
mod talk;

pub const DESKTOP_DEADLINE_SECS: i64 = 120;
pub const REVIEW_TTL: Duration = Duration::from_secs(60);
pub const DEEP_SAMPLE_MS: u64 = 30_000;

pub struct PendingReview {
    tx: mpsc::Sender<bool>,
}

/// Facts behind a reply, so it can be said again in another language.
#[derive(Debug, Clone)]
pub enum Render {
    Snapshot(crate::adapters::desktop::SystemSnapshot, bool),
    Activity(crate::nlg::Activity),
}

impl Render {
    pub fn text(&self, lang: crate::concepts::SpokenLang) -> String {
        let seed = crate::nlg::seed();
        match self {
            Render::Snapshot(s, deep) => {
                let mut t = crate::nlg::snapshot(s, *deep, lang, seed);
                let sg = crate::nlg::suggestions(s, lang);
                if !sg.is_empty() {
                    t.push(' ');
                    t.push_str(&sg.join(" "));
                }
                t
            }
            Render::Activity(a) => crate::nlg::activity(a, lang, seed),
        }
    }
}

/// Before/after of the last verified reversible changes (memory only).
#[derive(Debug, Clone)]
pub enum UndoEntry {
    PowerPlan { before_guid: String, before_name: String, after_guid: String },
    AudioOutput { before: desktop::AudioOutput, after: desktop::AudioOutput },
    /// One replaced part of a text field: undone only while the whole text is
    /// still what ZENO left.
    Text { identity: Identity, key: String, before: String, after: String, start: usize, old: String, new: String },
    FileEdit { folder: String, path: PathBuf, before: String, after: String },
    Bounds { identity: Identity, before: Rect, after: Rect },
    Show { identity: Identity, before: ShowCmd, after: ShowCmd },
    Volume { before: u32, after: u32 },
    Mute { before: bool, after: bool },
    Brightness { before: u32, after: u32 },
    CreatedFolder { folder: String, path: PathBuf },
    Moved { folder: String, pairs: Vec<(PathBuf, PathBuf, u64)> },
    /// New files ZENO wrote (copies, text files, zips, summaries): undo
    /// moves them to the Recycle Bin if they still exist.
    CreatedFiles { folder: String, paths: Vec<PathBuf> },
    /// "Organize by type": moves plus the category folders it created
    /// (removed on undo only if they are empty again).
    Organized { folder: String, pairs: Vec<(PathBuf, PathBuf, u64)>, created_dirs: Vec<PathBuf> },
}

impl UndoEntry {
    fn label(&self) -> String {
        match self {
            UndoEntry::Bounds { identity, .. } => format!("the move of {}", app_name(&identity.app)),
            UndoEntry::Show { identity, .. } => format!("the {} window change", app_name(&identity.app)),
            UndoEntry::Volume { before, .. } => format!("the volume change (back to {before}%)"),
            UndoEntry::Mute { before, .. } => format!("the {} change", if *before { "unmute" } else { "mute" }),
            UndoEntry::Brightness { before, .. } => format!("the brightness change (back to {before}%)"),
            UndoEntry::CreatedFolder { path, .. } => format!("creating the folder {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
            UndoEntry::Moved { pairs, .. } => format!("moving {} file(s)", pairs.len()),
            UndoEntry::CreatedFiles { paths, .. } => format!("creating {} file(s)", paths.len()),
            UndoEntry::Organized { pairs, .. } => format!("organizing {} file(s)", pairs.len()),
            UndoEntry::AudioOutput { before, .. } => format!("the sound output change (back to {})", before.name),
            UndoEntry::Text { identity, .. } => format!("the text change in {}", app_name(&identity.app)),
            UndoEntry::FileEdit { path, .. } => format!("the change to {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
            UndoEntry::PowerPlan { before_name, .. } => format!("the power plan change (back to {before_name})"),
        }
    }
}

/// Result of one action within a multi-step command.
struct Done {
    status: StepStatus,
    say: String,
    kind: ReplyKind,
}

impl Done {
    fn ok(say: impl Into<String>) -> Self {
        Done { status: StepStatus::Verified, say: say.into(), kind: ReplyKind::Result }
    }
    fn clarify(say: impl Into<String>) -> Self {
        Done { status: StepStatus::Refused, say: say.into(), kind: ReplyKind::Clarify }
    }
    fn refuse(say: impl Into<String>) -> Self {
        Done { status: StepStatus::Refused, say: say.into(), kind: ReplyKind::Refusal }
    }
    fn from(r: &StepResult, ok: impl Into<String>, unverified: impl Into<String>) -> Self {
        match r.status {
            StepStatus::Verified => Done::ok(ok),
            StepStatus::Unverified => Done { status: StepStatus::Unverified, say: unverified.into(), kind: ReplyKind::Result },
            StepStatus::HandedBack => Done { status: StepStatus::HandedBack, say: cap(&r.observation), kind: ReplyKind::Handback },
            StepStatus::Cancelled => Done { status: StepStatus::Cancelled, say: "Cancelled.".into(), kind: ReplyKind::Result },
            StepStatus::Refused if r.error_code == Some(ErrorCode::NotGranted) => Done::refuse(cap(&r.observation)),
            StepStatus::Refused if r.error_code == Some(ErrorCode::ApprovalRequired) => {
                Done::refuse("Not done: it wasn't approved in ZENO's review panel (denied, stopped, or 60 seconds passed). Nothing changed.")
            }
            s => Done { status: s, say: cap(&r.observation), kind: ReplyKind::Result },
        }
    }
}

fn cap(s: &str) -> String {
    let t = s.trim();
    let mut c = t.chars();
    let first = c.next().map(|f| f.to_uppercase().collect::<String>()).unwrap_or_default();
    let mut out = first + c.as_str();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

fn needs_lease(a: &Action) -> bool {
    use Action::*;
    matches!(
        a,
        OpenApp { .. } | SwitchApp { .. } | Window { .. } | Snap { .. } | MoveToDisplay { .. } | Choose { .. } | Keys { .. } | TypeText { .. } | Click { .. } | Scroll { .. }
            | OpenResult { .. } | OpenFolder { .. } | OpenSite { .. } | WebSearch { .. } | OpenProject { .. } | Undo | OpenSettings { .. } | OpenBeside { .. }
            | Place { .. } | Resize { .. } | Arrange { .. } | FullScreen { .. } | CloseApp { .. } | SelectText { .. } | EditText { .. } | DragDrop { .. }
            | SwitchWindow { .. } | OtherWindow | FindOnPage { .. } | PointAt { .. } | FocusField { .. } | Paste | OpenPreview { .. } | FrequentFolders { open: true } | FillField { .. }
    )
}

/// Controls whose effect can't be undone or reviewed from a voice command.
fn risky_control(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "delete", "remove", "send", "submit", "pay", "buy", "purchase", "order", "checkout", "install", "uninstall", "format", "erase",
        "sign out", "log out", "logout", "confirm", "accept", "agree", "allow", "transfer", "publish", "post", "share", "save", "discard",
        "reset", "empty", "permanently", "close", "exit", "quit", "shut down", "restart", "update now",
    ]
    .iter()
    .any(|w| n.contains(w))
}

fn host_of(site: &str) -> Option<(String, String)> {
    let s = site.trim().trim_start_matches("https://").trim_start_matches("http://");
    let host = s.split(['/', '?', '#']).next()?.to_lowercase();
    let host = host.trim_start_matches("www.").to_string();
    if host.is_empty() || !host.contains('.') || host.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        return None;
    }
    let path = &s[s.find(['/', '?', '#']).unwrap_or(s.len())..];
    Some((host.clone(), format!("https://{host}{path}")))
}

fn url_encode(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

struct Session {
    /// The window this command last verified (for "it" within the command).
    last: Option<(String, Identity)>,
}

impl Broker {
    // ------------------------------------------------------------------ public API

    /// Called only by ZENO's own review dialog (trusted local UI).
    pub fn resolve_review(&self, review_id: &str, approve: bool) -> Result<(), String> {
        let r = self.reviews.lock().remove(review_id).ok_or("this review has expired or was already answered")?;
        r.tx.send(approve).map_err(|_| "the task is no longer waiting".to_string())
    }

    pub(crate) fn deny_all_reviews(&self) -> usize {
        let pending: Vec<PendingReview> = self.reviews.lock().drain().map(|(_, v)| v).collect();
        let n = pending.len();
        for p in pending {
            let _ = p.tx.send(false);
        }
        n
    }

    pub fn list_routines(&self) -> Vec<crate::store::RoutineRow> {
        self.store.lock().list_routines().unwrap_or_default()
    }

    /// Routine editor preview: parse each line exactly as a spoken step and
    /// report what it would do and whether its permission is granted now.
    /// Nothing runs. Each step is checked again when the routine runs.
    pub fn preview_routine(&self, lines: &[String]) -> Value {
        let mut steps = Vec::new();
        let mut ok = !lines.is_empty() && lines.len() <= 10;
        for l in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            match crate::actions::parse_steps(l) {
                Some(acts) if !acts.iter().any(|a| matches!(a, Action::SaveRoutine { .. } | Action::RunRoutine { .. })) => {
                    for a in acts {
                        let tool = tool_of(&a);
                        let granted = self.step_granted(&a);
                        let review = self.registry.get(tool).map(|t| t.risk == crate::registry::Risk::ReviewLocally).unwrap_or(false);
                        steps.push(json!({"line": l, "summary": a.summary(), "tool": tool, "granted": granted, "review": review, "action": a}));
                    }
                }
                Some(_) => {
                    ok = false;
                    steps.push(json!({"line": l, "error": "a routine can't save or start another routine"}));
                }
                None => {
                    ok = false;
                    steps.push(json!({"line": l, "error": "ZENO doesn't understand this step"}));
                }
            }
        }
        if steps.len() > 10 {
            ok = false;
        }
        json!({"ok": ok, "steps": steps})
    }

    /// Whether the grant a step needs is present now (preview only).
    fn step_granted(&self, a: &Action) -> Option<bool> {
        use Action::*;
        let scope = match a {
            OpenApp { app } | SwitchApp { app } => Scope::App(app.clone()),
            OpenSite { site } => Scope::Site(site.clone()),
            Volume { .. } | VolumeStatus => Scope::Connector("audio".into()),
            Media { .. } | MediaStatus => Scope::Connector("media".into()),
            Brightness { .. } | BrightnessStatus => Scope::Connector("display".into()),
            SystemStatus { .. } => Scope::Connector("system".into()),
            DeviceStatus { .. } | PowerPlans | SetPowerPlan { .. } => Scope::Connector("devices".into()),
            Session { .. } => Scope::Connector("power".into()),
            _ => return None,
        };
        Some(self.granted(scope))
    }

    /// Save from the routine editor (a click in ZENO's own window is the
    /// trusted confirmation). Returns the new version.
    pub fn save_routine_from_editor(&self, name: &str, lines: &[String]) -> Result<i64, String> {
        let name = name.trim();
        if name.len() < 2 || name.len() > 40 || !name.chars().all(|c| c.is_alphanumeric() || " .'-".contains(c)) {
            return Err("use a short name (letters, numbers, spaces)".into());
        }
        let p = self.preview_routine(lines);
        if p["ok"] != json!(true) {
            return Err("fix the steps marked in red first".into());
        }
        let acts: Vec<Action> = p["steps"].as_array().unwrap().iter().filter_map(|s| serde_json::from_value(s["action"].clone()).ok()).collect();
        let j = serde_json::to_string(&acts).map_err(|e| e.to_string())?;
        self.store.lock().save_routine(&name.to_lowercase(), &j).map_err(|e| e.to_string())
    }

    pub fn routine_versions(&self, name: &str) -> Vec<crate::store::RoutineVersionRow> {
        self.store.lock().routine_versions(name).unwrap_or_default()
    }

    /// Roll back to an earlier version (saved as a new version, so the
    /// rollback itself can be rolled back).
    pub fn rollback_routine(&self, name: &str, version: i64) -> Result<i64, String> {
        let v = self.routine_versions(name).into_iter().find(|r| r.version == version).ok_or("that version doesn't exist")?;
        self.store.lock().save_routine(name, &v.steps_json).map_err(|e| e.to_string())
    }

    /// Trusted UI only (Automations view).
    pub fn delete_routine(&self, name: &str) -> Result<bool, String> {
        self.store.lock().delete_routine(name).map_err(|e| e.to_string())
    }

    pub fn set_routine_active(&self, name: &str, active: bool) -> Result<bool, String> {
        self.store.lock().set_routine_active(name, active).map_err(|e| e.to_string())
    }

    pub fn list_jobs(&self) -> Vec<crate::store::JobRow> {
        self.store.lock().list_jobs(30).unwrap_or_default()
    }

    pub fn file_results(&self) -> Vec<files::FileHitView> {
        files::view(&self.file_results.lock())
    }

    pub(crate) fn stop_all_jobs(&self) -> Vec<String> {
        let jobs: Vec<Arc<Job>> = self.jobs.lock().values().filter(|j| j.running()).cloned().collect();
        let mut out = Vec::new();
        for j in jobs {
            j.cancel.cancel();
            if j.pid.lock().is_some() {
                let stopped = kill_tree(&j);
                out.push(format!("{} {}", j.title, if stopped { "stopped" } else { "may still be running" }));
            }
            self.set_job(&j, "cancelled", Some("stopped by Stop everything".into()));
        }
        out
    }

    // ------------------------------------------------------------------ run

    /// Run desktop actions as one task. Routines are expanded first and never nest.
    pub(crate) fn run_actions(&self, intent: Intent, actions: Vec<Action>, t0: Instant, routine: Option<String>) -> Outcome {
        let mut routine = routine;
        let mut actions = actions;
        if let [Action::RunRoutine { name }] = actions.as_slice() {
            match self.load_routine(name) {
                Ok((rname, steps)) => {
                    routine = Some(rname);
                    actions = steps;
                }
                Err(msg) => return self.simple(intent, ReplyKind::Clarify, msg, t0),
            }
        }
        if actions.iter().any(|a| matches!(a, Action::RunRoutine { .. })) {
            return self.simple(intent, ReplyKind::Clarify, "Run a routine on its own, not inside another command.".into(), t0);
        }
        if actions.is_empty() {
            return self.simple(intent, ReplyKind::Clarify, "What should I do?".into(), t0);
        }
        let summary = match &routine {
            Some(r) => format!("Routine \"{r}\": {} steps", actions.len()),
            None => actions.iter().map(|a| a.summary()).collect::<Vec<_>>().join("; ").chars().take(180).collect(),
        };
        let (task_id, cancel) = self.begin_task(&summary, intent.source);
        let turn_id = ids::turn_id();
        let ctx = Ctx {
            task_id: &task_id,
            turn_id: &turn_id,
            revision: 1,
            cancel: &cancel,
            deadline: ids::now() + time::Duration::seconds(DESKTOP_DEADLINE_SECS),
            confidence: intent.confidence,
        };
        let plan: Vec<PlanStep> = actions
            .iter()
            .enumerate()
            .map(|(i, a)| PlanStep { ordinal: i as u32 + 1, step_id: String::new(), tool: tool_of(a).into(), summary: a.summary() })
            .collect();
        (self.sink)(BrokerEvent::Plan { task_id: task_id.clone(), revision: 1, steps: plan });
        let ack = Some(t0.elapsed().as_millis());

        let mut lease = None;
        let mut sess = Session { last: None };
        let mut said: Vec<String> = Vec::new();
        let total = actions.len();
        for (i, a) in actions.iter().enumerate() {
            if cancel.is_cancelled() {
                let msg = progress("Cancelled.", &said, i, total);
                return self.finish(&task_id, TaskState::Cancelled, ReplyKind::Result, msg, intent, ack, t0);
            }
            if needs_lease(a) && lease.is_none() {
                match self.acquire_lease(&task_id, &cancel) {
                    Some(g) => lease = Some(g),
                    None => {
                        let st = if cancel.is_cancelled() { TaskState::Cancelled } else { TaskState::Failed };
                        let msg = progress("Another task is using the keyboard and mouse, so I stopped here.", &said, i, total);
                        return self.finish(&task_id, st, ReplyKind::Refusal, msg, intent, ack, t0);
                    }
                }
            }
            self.set_state(&task_id, TaskState::Executing, 1);
            let d = self.exec_action(&ctx, i as u32 + 1, a, &mut sess);
            match d.status {
                StepStatus::Verified => {
                    if !d.say.is_empty() {
                        said.push(d.say);
                    }
                    if matches!(a, Action::Snap { .. } | Action::Place { .. } | Action::Resize { .. } | Action::Window { .. } | Action::MoveToDisplay { .. }) {
                        *self.last_layout.lock() = sess.last.as_ref().map(|(_, id)| (a.clone(), id.clone()));
                    }
                }
                other => {
                    let (state, kind) = match (other, d.kind) {
                        (_, ReplyKind::Clarify) => {
                            self.set_state(&task_id, TaskState::Planning, 1);
                            self.set_state(&task_id, TaskState::Clarifying, 1);
                            (TaskState::Cancelled, ReplyKind::Clarify)
                        }
                        (StepStatus::Cancelled, k) => (TaskState::Cancelled, k),
                        (StepStatus::Unverified, k) => (if i > 0 { TaskState::Partial } else { TaskState::Unverified }, k),
                        (StepStatus::HandedBack, k) => (TaskState::Unverified, k),
                        (_, k) => (if i > 0 { TaskState::Partial } else { TaskState::Failed }, k),
                    };
                    let mut msg = progress(&d.say, &said, i, total);
                    // A failed step ends with what to try instead, if known.
                    if kind == ReplyKind::Result && matches!(state, TaskState::Failed | TaskState::Partial | TaskState::Unverified) {
                        if let Some(a) = self.advice_for(&task_id).filter(|a| !msg.contains(a)) {
                            msg.push(' ');
                            msg.push_str(a);
                        }
                    }
                    return self.finish(&task_id, state, kind, msg, intent, ack, t0);
                }
            }
        }
        drop(lease);
        self.set_state(&task_id, TaskState::Verifying, 1);
        let mut msg = said.join(" ");
        if let Some(r) = routine {
            msg = format!("Routine \"{r}\" done. {msg}");
        }
        self.finish(&task_id, TaskState::Succeeded, ReplyKind::Result, msg, intent, ack, t0)
    }

    fn load_routine(&self, name: &str) -> Result<(String, Vec<Action>), String> {
        let rows = self.list_routines();
        let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        let m = crate::fuzzy::best_match(name, &names).ok_or_else(|| format!("I don't have a routine called \"{name}\". Say \"When I say {name}, …\" to create one."))?;
        let row = rows.iter().find(|r| &r.name == m).expect("listed");
        if !row.active {
            return Err(format!("The routine \"{}\" is turned off in Automations.", row.name));
        }
        let steps: Vec<Action> = serde_json::from_str(&row.steps_json).map_err(|_| "That routine's saved steps can't be read; save it again.".to_string())?;
        Ok((row.name.clone(), steps))
    }

    // ------------------------------------------------------------------ helpers

    fn step<F>(&self, ctx: &Ctx, ord: u32, tool: &str, target: Option<String>, args: Value, write: bool, f: F) -> StepResult
    where
        F: FnOnce(Option<Identity>) -> Result<(StepStatus, String, Option<TextDiff>), StepErr>,
    {
        let p = self.proposal(ctx, tool, target, args.as_object().cloned().unwrap_or_default(), Expected::default(), vec![]);
        self.exec_step(ctx, ord, &p, write, f)
    }

    /// A consequential step: check the grant first (never ask for a review
    /// that would be refused anyway), then wait for the trusted decision,
    /// then dispatch with the approval bound to this exact proposal.
    #[allow(clippy::too_many_arguments)]
    fn reviewed_step<F>(&self, ctx: &Ctx, ord: u32, tool: &str, args: Value, title: String, details: Vec<String>, f: F) -> StepResult
    where
        F: FnOnce(Option<Identity>) -> Result<(StepStatus, String, Option<TextDiff>), StepErr>,
    {
        self.reviewed_on(ctx, ord, tool, None, args, title, details, f)
    }

    /// The same for a step on one window: the approval is bound to it, and
    /// the grant is the one of the app that owns it.
    #[allow(clippy::too_many_arguments)]
    fn reviewed_on<F>(&self, ctx: &Ctx, ord: u32, tool: &str, target: Option<(String, Identity)>, args: Value, title: String, details: Vec<String>, f: F) -> StepResult
    where
        F: FnOnce(Option<Identity>) -> Result<(StepStatus, String, Option<TextDiff>), StepErr>,
    {
        let (target, identity) = target.map(|(r, i)| (Some(r), Some(i))).unwrap_or_default();
        let p = self.proposal(ctx, tool, target, args.as_object().cloned().unwrap_or_default(), Expected::default(), vec![]);
        match self.authorize(&p, ctx.confidence, identity.as_ref()) {
            Err((_, ErrorCode::ApprovalRequired, _)) => {}
            Err(_) | Ok(()) => return self.exec_step(ctx, ord, &p, true, f), // refusal (or no review needed) is reported by precheck
        }
        let approved = self.request_review(ctx, &p.step_id, &action_hash(&p.tool, p.target_ref.as_deref(), &p.args), title, details);
        if approved {
            self.set_state(ctx.task_id, TaskState::Executing, 1);
        }
        // Without a granted review the precheck refuses with "approval required".
        self.exec_step(ctx, ord, &p, true, f)
    }

    fn request_review(&self, ctx: &Ctx, step_id: &str, hash: &str, title: String, details: Vec<String>) -> bool {
        let review_id = ids::new_id("rev");
        let (tx, rx) = mpsc::channel();
        self.reviews.lock().insert(review_id.clone(), PendingReview { tx });
        self.set_state(ctx.task_id, TaskState::Planning, 1);
        self.set_state(ctx.task_id, TaskState::AwaitingApproval, 1);
        (self.sink)(BrokerEvent::Review {
            review_id: review_id.clone(),
            task_id: ctx.task_id.into(),
            title,
            details,
            expires_in_s: REVIEW_TTL.as_secs() as u32,
        });
        let start = Instant::now();
        let approved = loop {
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(v) => break v,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if ctx.cancel.is_cancelled() || start.elapsed() >= REVIEW_TTL {
                        break false;
                    }
                }
                Err(_) => break false,
            }
        };
        self.reviews.lock().remove(&review_id);
        (self.sink)(BrokerEvent::ReviewClosed { review_id, approved });
        if approved {
            match self.approvals.lock().issue(ApprovalChannel::TrustedLocalUi, hash.to_string(), self.session_id, 1, ids::now()) {
                Ok(aid) => {
                    self.granted_reviews.lock().insert(step_id.to_string(), aid);
                }
                Err(_) => return false,
            }
        }
        approved
    }

    fn mint(&self, w: &WinInfo, task_id: &str) -> String {
        self.targets.lock().mint(TargetKind::Window, w.identity.clone(), task_id)
    }

    /// A reference to exactly this (still live) window, e.g. the one the
    /// numbers or grid were drawn on.
    fn mint_ref(&self, id: &Identity, task_id: &str) -> Option<String> {
        self.window.is_alive(id).then(|| self.targets.lock().mint(TargetKind::Window, id.clone(), task_id))
    }

    fn granted(&self, scope: Scope) -> bool {
        self.policy.lock().is_granted(&scope, ids::now())
    }

    fn resolve_target(&self, t: &Target, sess: &Session, task_id: &str) -> Result<(String, Identity), Done> {
        let own = std::process::id();
        let info = match t {
            Target::It => {
                if let Some((r, id)) = &sess.last {
                    return Ok((r.clone(), id.clone()));
                }
                let fu = self.targets.lock().resolve_followup(Instant::now()).ok();
                if let Some(r) = fu {
                    let id = self.targets.lock().get(&r).map(|b| b.identity.clone()).ok();
                    if let Some(id) = id {
                        return Ok((r, id));
                    }
                }
                return self.resolve_target(&Target::This, sess, task_id);
            }
            Target::This => {
                let w = match self.desktop.this_window(own) {
                    desktop::ThisWindow::One(w) => Some(w),
                    desktop::ThisWindow::Ambiguous(ws) => {
                        let names: Vec<String> = ws.iter().map(window_label).collect();
                        return Err(Done::clarify(format!("Which window do you mean: {}? Say its name, for example \"snap {} left\".", or_list(&names), names[0])));
                    }
                    desktop::ThisWindow::None => None,
                };
                if w.is_none() {
                    // The foreground can't be observed: fall back to the last
                    // window ZENO verified (the SOP's "Idha left side-la vai").
                    // One lock at a time: `if let` would keep the guard alive.
                    let fu = self.targets.lock().resolve_followup(Instant::now()).ok();
                    if let Some(r) = fu {
                        let id = self.targets.lock().get(&r).map(|b| b.identity.clone()).ok();
                        if let Some(id) = id {
                            return Ok((r, id));
                        }
                    }
                }
                w
            }
            Target::App(a) if a == "browser" => {
                let fg = self.desktop.foreground().filter(|w| w.identity.app == "edge" || w.identity.app == "chrome");
                fg.or_else(|| ["edge", "chrome"].iter().filter_map(|id| desktop::app_by_id(id)).flat_map(|s| self.desktop.windows_of(&s)).next())
            }
            Target::App(a) => {
                let spec = desktop::app_by_id(a).ok_or_else(|| Done::clarify("Which app?"))?;
                let wins = self.desktop.windows_of(&spec);
                if wins.is_empty() {
                    return Err(Done::clarify(format!("No {} window is open. Say \"open {}\" first.", spec.name, spec.name)));
                }
                // EnumWindows order is Z order: the first is the one most recently used.
                wins.into_iter().next()
            }
        };
        let w = info.ok_or_else(|| Done::clarify("Which window? I can't see one to act on."))?;
        let r = self.mint(&w, task_id);
        Ok((r, w.identity))
    }

    fn note_window(&self, sess: &mut Session, r: &str, id: &Identity) {
        self.targets.lock().note_verified_window(r);
        sess.last = Some((r.to_string(), id.clone()));
    }

    fn push_undo(&self, e: UndoEntry) {
        let mut u = self.undo.lock();
        u.push(e);
        if u.len() > 20 {
            u.remove(0);
        }
    }

    pub(crate) fn set_job(&self, j: &Job, state: &str, signal: Option<String>) {
        *j.state.lock() = state.into();
        if let Some(s) = &signal {
            *j.last_signal.lock() = Some(s.clone());
        }
        let _ = self.store.lock().update_job(&j.id, state, signal.as_deref());
        (self.sink)(BrokerEvent::Job { job_id: j.id.clone(), kind: j.kind.clone(), title: j.title.clone(), state: state.into(), last_signal: signal });
    }

    fn notify(&self, title: &str, body: String, job: Option<&Job>, rule: &str) {
        let source = match job {
            Some(j) => format!("{} ({rule})", j.title),
            None => rule.to_string(),
        };
        self.record_notice(rule, job.map(|j| j.id.as_str()), title, &body, &source, false, job);
    }

    // ------------------------------------------------------------------ actions

    /// Hide numbers and grid (overlay too). Called on Stop and on any action
    /// that changes the screen.
    pub(crate) fn clear_marks(&self) {
        let had = self.marks.lock().take().is_some() | self.grid.lock().take().is_some();
        if had {
            (self.sink)(BrokerEvent::Marks { app: None, hwnd: None, window: None, marks: vec![], grid: None });
        }
    }

    fn emit_marks(&self) {
        if let Some(m) = self.marks.lock().as_ref() {
            (self.sink)(BrokerEvent::Marks { app: Some(m.app.clone()), hwnd: Some(m.identity.top_hwnd), window: Some(m.window.clone()), marks: crate::marks::views(&m.marks), grid: None });
        } else if let Some(g) = self.grid.lock().as_ref() {
            (self.sink)(BrokerEvent::Marks { app: Some(g.app.clone()), hwnd: Some(g.identity.top_hwnd), window: Some(g.window.clone()), marks: vec![], grid: Some(g.region.clone()) });
        }
    }

    /// "Show numbers": number the enabled, visible controls of "this" window.
    fn show_numbers(&self, ctx: &Ctx, ord: u32, sess: &mut Session) -> Done {
        self.clear_marks();
        let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let (d, wa) = (self.desktop.clone(), self.window.clone());
        let mut set = None;
        let res = self.step(ctx, ord, "ui.number", Some(r.clone()), json!({}), false, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let window = wa.bounds(&id).map_err(Self::adapter_err)?;
            let ts = d.targets(&id).map_err(Self::adapter_err)?;
            let marks = crate::marks::number(&window, ts);
            if marks.is_empty() {
                return Err((StepStatus::Refused, ErrorCode::AdapterError, "I can't see any controls I could number in this window. Try \"show grid\"".into()));
            }
            let obs = format!("{} numbers on {} controls; window {:?}", marks.len(), marks.len(), window);
            set = Some(crate::marks::MarkSet {
                identity: id.clone(),
                app: app_name(&id.app),
                fingerprint: crate::marks::fingerprint(&window, &marks),
                window,
                marks,
                created: Instant::now(),
            });
            Ok((StepStatus::Verified, obs, None))
        });
        let Some(set) = set else { return Done::from(&res, "", "") };
        let (n, app) = (set.marks.len(), set.app.clone());
        *self.grid.lock() = None;
        *self.marks.lock() = Some(set);
        self.emit_marks();
        self.note_window(sess, &r, &id);
        Done::from(&res, format!("Showing {n} numbers on {app}. Say \"choose\" and a number."), "")
    }

    fn show_grid(&self, ctx: &Ctx, ord: u32, sess: &mut Session) -> Done {
        self.clear_marks();
        let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let wa = self.window.clone();
        let mut window = None;
        let res = self.step(ctx, ord, "ui.grid", Some(r.clone()), json!({}), false, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let w = wa.bounds(&id).map_err(Self::adapter_err)?;
            window = Some(w.clone());
            Ok((StepStatus::Verified, format!("3 x 3 grid over {w:?}"), None))
        });
        let Some(window) = window else { return Done::from(&res, "", "") };
        let app = app_name(&id.app);
        *self.grid.lock() = Some(crate::marks::Grid { identity: id.clone(), app: app.clone(), region: window.clone(), window, depth: 0, created: Instant::now(), pending: None });
        self.emit_marks();
        self.note_window(sess, &r, &id);
        Done::from(&res, format!("Grid on {app}. Say \"zoom into\" a cell, or \"choose\" a cell."), "")
    }

    /// The grid is still valid: same live window, same bounds, not expired.
    fn grid_valid(&self) -> Result<(), Done> {
        let mut g = self.grid.lock();
        let Some(grid) = g.as_ref() else { return Err(Done::clarify("Say \"show grid\" first.")) };
        let fresh = grid.created.elapsed() < crate::marks::TTL
            && self.window.is_alive(&grid.identity)
            && self.window.bounds(&grid.identity).map(|b| crate::marks::same_rect(&b, &grid.window)).unwrap_or(false);
        if !fresh {
            *g = None;
            drop(g);
            (self.sink)(BrokerEvent::Marks { app: None, hwnd: None, window: None, marks: vec![], grid: None });
            return Err(Done::refuse("The window moved or the grid expired, so I hid it. Say \"show grid\" again."));
        }
        Ok(())
    }

    fn grid_zoom(&self, cell: u32) -> Done {
        if let Err(d) = self.grid_valid() {
            return d;
        }
        let mut g = self.grid.lock();
        let grid = g.as_mut().expect("checked");
        if grid.depth >= crate::marks::GRID_MAX_DEPTH {
            return Done::clarify("That's as far as the grid zooms. Say \"choose\" and a cell.");
        }
        let Some(r) = crate::marks::cell(&grid.region, cell) else { return Done::clarify("Cells go from 1 to 9.") };
        grid.region = r;
        grid.depth += 1;
        grid.pending = None;
        drop(g);
        self.emit_marks();
        Done::ok(format!("Zoomed into cell {cell}."))
    }

    /// "Choose N": a shown number, or a grid cell (preview first).
    fn choose(&self, ctx: &Ctx, ord: u32, n: u32, sess: &mut Session) -> Done {
        if self.marks.lock().is_some() {
            return self.choose_number(ctx, ord, n, sess);
        }
        if self.grid.lock().is_some() {
            return self.choose_cell(ctx, ord, n, sess);
        }
        Done::clarify("Say \"show numbers\" or \"show grid\" first.")
    }

    fn expire_numbers(&self, why: &str) -> Done {
        *self.marks.lock() = None;
        (self.sink)(BrokerEvent::Marks { app: None, hwnd: None, window: None, marks: vec![], grid: None });
        Done::refuse(format!("{why}, so those numbers expired and I pressed nothing. Say \"show numbers\" again."))
    }

    fn choose_number(&self, ctx: &Ctx, ord: u32, n: u32, sess: &mut Session) -> Done {
        let (identity, _window, fp, created, count, chosen) = {
            let m = self.marks.lock();
            let m = m.as_ref().expect("checked");
            (m.identity.clone(), m.window.clone(), m.fingerprint, m.created, m.marks.len(), m.marks.iter().find(|(k, _)| *k == n).map(|(_, t)| t.clone()))
        };
        if created.elapsed() >= crate::marks::TTL {
            return self.expire_numbers("It's been over two minutes");
        }
        let Some(t) = chosen else { return Done::clarify(format!("There's no number {n}. The numbers go from 1 to {count}.")) };
        // Re-read the window now: the numbers must still describe it.
        if !self.window.is_alive(&identity) {
            return self.expire_numbers("That window closed");
        }
        let now = match (self.window.bounds(&identity), self.desktop.targets(&identity)) {
            (Ok(w), Ok(ts)) => {
                let marks = crate::marks::number(&w, ts);
                crate::marks::fingerprint(&w, &marks)
            }
            _ => 0,
        };
        if now != fp {
            return self.expire_numbers("The window changed since I showed the numbers");
        }
        if t.password {
            return Done { status: StepStatus::HandedBack, say: format!("Number {n} is a password field. Click it and type it yourself."), kind: ReplyKind::Handback };
        }
        if risky_control(&t.name) {
            return Done::refuse(format!("Number {n} is {}, which could send, delete, buy or change something, so I won't press it by voice. Please click it yourself.", label(&t)));
        }
        let Some(r) = self.mint_ref(&identity, ctx.task_id) else { return self.expire_numbers("That window closed") };
        let d = self.desktop.clone();
        let tt = t.clone();
        let res = self.step(ctx, ord, "ui.invoke", Some(r.clone()), json!({"name": format!("number {n}")}), true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let inv = d.activate(&id, &tt, cancel_of(ctx)).map_err(Self::adapter_err)?;
            Ok((StepStatus::Verified, format!("number {n}: {} \"{}\" via {}", inv.kind, inv.name, inv.pattern), None))
        });
        let mut changed = false;
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &identity);
            changed = self.renumber_after_press(&identity, fp);
        }
        let verb = if t.kind == "text field" || t.kind == "combo box" { "Focused" } else { "Pressed" };
        let more = if changed { " The window changed, so I renumbered it: check the numbers before choosing again." } else { "" };
        Done::from(&res, format!("{verb} {}.{more}", label(&t)), "I'm not sure that control responded.")
    }

    /// After a press the app may enable, hide or move controls. Like Voice
    /// Access, show fresh numbers at once: the old ones can no longer be
    /// chosen (the set is replaced). Returns true if the numbers changed.
    fn renumber_after_press(&self, identity: &Identity, old: u64) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let (Ok(w), Ok(ts)) = (self.window.bounds(identity), self.desktop.targets(identity)) else {
            self.clear_marks();
            return true;
        };
        let marks = crate::marks::number(&w, ts);
        let fp = crate::marks::fingerprint(&w, &marks);
        if fp == old {
            return false;
        }
        if marks.is_empty() {
            self.clear_marks();
            return true;
        }
        if let Some(m) = self.marks.lock().as_mut() {
            m.window = w;
            m.fingerprint = fp;
            m.marks = marks;
            m.created = Instant::now();
        }
        self.emit_marks();
        true
    }

    fn choose_cell(&self, ctx: &Ctx, ord: u32, n: u32, sess: &mut Session) -> Done {
        if let Err(d) = self.grid_valid() {
            return d;
        }
        let (identity, region, pending) = {
            let g = self.grid.lock();
            let g = g.as_ref().expect("checked");
            (g.identity.clone(), g.region.clone(), g.pending.as_ref().filter(|p| p.cell == n && p.at.elapsed() < crate::marks::PICK_TTL).map(|p| p.target.clone()))
        };
        let Some(cell) = crate::marks::cell(&region, n) else { return Done::clarify("Cells go from 1 to 9.") };
        let (x, y) = crate::marks::center(&cell);
        let found = match self.desktop.target_at(&identity, x, y) {
            Ok(f) => f,
            Err(e) => return Done::refuse(format!("I can't tell what is under cell {n}: {e}.")),
        };
        let Some(t) = found else {
            if let Some(g) = self.grid.lock().as_mut() {
                g.pending = None;
            }
            return Done::clarify(format!("Nothing I can press is under the middle of cell {n}. Zoom into it or choose another cell."));
        };
        if t.password {
            return Done { status: StepStatus::HandedBack, say: "That's a password field. Click it and type it yourself.".into(), kind: ReplyKind::Handback };
        }
        if risky_control(&t.name) {
            return Done::refuse(format!("Cell {n} is on {}, which could send, delete, buy or change something, so I won't press it by voice.", label(&t)));
        }
        // First choice only previews; the same cell over the same control,
        // chosen again, presses it.
        let confirmed = pending.as_ref().is_some_and(|p| p.key == t.key && crate::marks::same_rect(&p.rect, &t.rect));
        if !confirmed {
            if let Some(g) = self.grid.lock().as_mut() {
                g.pending = Some(crate::marks::PendingPick { cell: n, target: t.clone(), at: Instant::now() });
            }
            return Done { status: StepStatus::Refused, say: format!("Cell {n} is on the {} {}. Say \"choose {n}\" again to press it, or zoom in.", t.kind, label(&t)), kind: ReplyKind::Clarify };
        }
        let r = match self.mint_ref(&identity, ctx.task_id) {
            Some(r) => r,
            None => return Done::refuse("That window is gone."),
        };
        let d = self.desktop.clone();
        let tt = t.clone();
        let res = self.step(ctx, ord, "ui.invoke", Some(r.clone()), json!({"name": format!("grid cell {n}")}), true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let inv = d.activate(&id, &tt, cancel_of(ctx)).map_err(Self::adapter_err)?;
            Ok((StepStatus::Verified, format!("grid cell {n}: {} \"{}\" via {}", inv.kind, inv.name, inv.pattern), None))
        });
        if let Some(g) = self.grid.lock().as_mut() {
            g.pending = None;
        }
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &identity);
        }
        Done::from(&res, format!("Pressed {}.", label(&t)), "I'm not sure that control responded.")
    }

    fn exec_action(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        let d = &self.desktop;
        let cancel = ctx.cancel;
        // Anything that moves, scrolls, switches or types changes what is on
        // screen: shown numbers and the grid expire first (T09).
        if matches!(a, OpenApp { .. } | SwitchApp { .. } | Window { .. } | Snap { .. } | MoveToDisplay { .. } | Scroll { .. } | Keys { .. } | TypeText { .. } | FindOnPage { .. } | Click { .. } | OpenResult { .. } | OpenFolder { .. } | OpenSite { .. } | WebSearch { .. } | OpenProject { .. } | Undo | SelectText { .. } | EditText { .. } | DragDrop { .. }) {
            self.clear_marks();
        }
        match a {
            DeviceStatus { .. } | PowerPlans | SetPowerPlan { .. } | Session { .. } | OpenSettings { .. } | Remind { .. } | ListReminders | CancelReminders { .. } | AlertRule { .. } | ExplainNotice | Briefing => {
                self.exec_assist(ctx, ord, a)
            }
            SelectText { .. } | EditText { .. } | DragDrop { .. } | AudioOutputs | SetAudioOutput { .. } => self.exec_edit(ctx, ord, a, sess),
            FixErrors { .. } | InstallDeps { .. } => self.exec_devfix(ctx, ord, a),
            ListWindows { .. } | SwitchWindow { .. } | OtherWindow | PointAt { .. } | FormFields | FocusField { .. } | Paste | ModeOn { .. } | ModeOff | BatteryReport | Temperatures | AudioInputs | OpenPreview { .. } | RestoreBackup { .. } | FrequentFolders { .. } | Diagnose => {
                self.exec_plus(ctx, ord, a, sess)
            }
            FillField { field, value } if !self.browser_page_open() => self.fill_desktop_field(ctx, ord, field, value, sess),
            ShowNumbers => self.show_numbers(ctx, ord, sess),
            ShowGrid => self.show_grid(ctx, ord, sess),
            GridZoom { cell } => self.grid_zoom(*cell),
            Choose { n } => self.choose(ctx, ord, *n, sess),
            HideMarks => {
                let had = self.marks.lock().is_some() || self.grid.lock().is_some();
                self.clear_marks();
                Done::ok(if had { "Hidden." } else { "Nothing is shown." })
            }
            OpenApp { app } | SwitchApp { app } => {
                let Some(spec) = desktop::app_by_id(app) else { return Done::clarify("Which app?") };
                let existing = d.windows_of(&spec).into_iter().next();
                // "Bring up / switch to" an app that isn't running opens it.
                match existing {
                    Some(w) => self.focus_window(ctx, ord, &spec, w, sess),
                    None => self.launch(ctx, ord, &spec, None, sess),
                }
            }
            Window { target, cmd } => {
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let before = d.window(&id).map(|w| if w.minimized { ShowCmd::Minimize } else if w.maximized { ShowCmd::Maximize } else { ShowCmd::Restore });
                let cmd_s = format!("{cmd:?}").to_lowercase();
                let dd = d.clone();
                let cmd = *cmd;
                let res = self.step(ctx, ord, "window.show", Some(r.clone()), json!({"cmd": cmd_s}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let obs = dd.show(&id, cmd).map_err(Self::adapter_err)?;
                    if obs == cmd {
                        Ok((StepStatus::Verified, format!("window state is now {obs:?}"), None))
                    } else {
                        Ok((StepStatus::Unverified, format!("asked to {cmd:?}; window reports {obs:?}"), None))
                    }
                });
                if res.status == StepStatus::Verified {
                    if let Some(b) = before {
                        self.push_undo(UndoEntry::Show { identity: id.clone(), before: b, after: cmd });
                    }
                    self.note_window(sess, &r, &id);
                }
                let what = match cmd {
                    ShowCmd::Minimize => "Minimized",
                    ShowCmd::Maximize => "Maximized",
                    ShowCmd::Restore => "Restored",
                };
                Done::from(&res, format!("{what} {}.", app_name(&id.app)), format!("I asked Windows to change {} but it didn't take effect.", app_name(&id.app)))
            }
            Snap { target, left } => {
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let wa = self.window.clone();
                let left = *left;
                let mut moved: Option<(Rect, Rect)> = None;
                let res = self.step(ctx, ord, "window.place", Some(r.clone()), json!({"direction": if left { "left" } else { "right" }}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let (b, a) = wa.snap(&id, left, cancel).map_err(Self::adapter_err)?;
                    moved = Some((b.clone(), a.clone()));
                    Ok((StepStatus::Verified, format!("bounds {b:?} -> {a:?}"), None))
                });
                if let (StepStatus::Verified, Some((b, a))) = (res.status, moved) {
                    self.push_undo(UndoEntry::Bounds { identity: id.clone(), before: b, after: a });
                    self.note_window(sess, &r, &id);
                }
                let side = if left { "left" } else { "right" };
                Done::from(&res, format!("Moved {} to the {side} half.", app_name(&id.app)), "The window didn't land where I expected.")
            }
            ReadClipboard => {
                let dd = d.clone();
                let mut text = String::new();
                let res = self.step(ctx, ord, "clipboard.read", None, json!({}), false, |_| {
                    let c = dd.clipboard().map_err(Self::adapter_err)?;
                    let (r, n) = crate::clip::reply(&c);
                    text = r;
                    // Evidence and history never hold the clipboard text.
                    Ok((StepStatus::Verified, format!("read {n} characters once; the text was not kept"), None))
                });
                if res.status == StepStatus::Verified {
                    // Shown and spoken once, live; the task's stored result stays empty.
                    (self.sink)(BrokerEvent::Reply { task_id: Some(ctx.task_id.to_string()), kind: ReplyKind::Info, text });
                    return Done::ok("");
                }
                Done::from(&res, "", "")
            }
            ListDisplays => {
                let wa = self.window.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "display.list", None, json!({}), false, |_| {
                    let ds = wa.displays();
                    if ds.is_empty() {
                        return Err((StepStatus::Refused, ErrorCode::AdapterError, "I can't read the display list".into()));
                    }
                    say = describe_displays(&ds);
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            MoveToDisplay { target, display } => {
                let ds = self.window.displays();
                if ds.is_empty() {
                    return Done::refuse("I can't read the display list.");
                }
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let current = self.window.display_of(&id);
                let want = if *display == 0 {
                    match (ds.len(), current) {
                        (2, Some(c)) => if c == ds[0].index { ds[1].index } else { ds[0].index },
                        _ => return Done::clarify(format!("Which display? {}", describe_displays(&ds))),
                    }
                } else {
                    *display as usize
                };
                let Some(dest) = ds.iter().find(|x| x.index == want).cloned() else {
                    // SOP: ask if the display is missing; never pick another one.
                    return Done::clarify(format!("I don't see display {want}. {} Which one?", describe_displays(&ds)));
                };
                if current == Some(want) {
                    return Done::ok(format!("{} is already on display {want}.", app_name(&id.app)));
                }
                let wa = self.window.clone();
                let mut moved: Option<(Rect, Rect)> = None;
                let res = self.step(ctx, ord, "window.to_display", Some(r.clone()), json!({"display": want.to_string()}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let (b, a) = wa.move_to_display(&id, &dest, cancel).map_err(Self::adapter_err)?;
                    moved = Some((b.clone(), a.clone()));
                    let on = wa.display_of(&id);
                    let w = &dest.work;
                    let inside = a.left >= w.left - 8 && a.top >= w.top - 8 && a.right <= w.right + 8 && a.bottom <= w.bottom + 8;
                    if on == Some(want) && inside {
                        Ok((StepStatus::Verified, format!("on display {want}; bounds {b:?} -> {a:?}"), None))
                    } else {
                        Ok((StepStatus::Unverified, format!("asked for display {want}; window reports display {on:?} with bounds {a:?}"), None))
                    }
                });
                if let (StepStatus::Verified, Some((b, a))) = (res.status, moved) {
                    self.push_undo(UndoEntry::Bounds { identity: id.clone(), before: b, after: a });
                    self.note_window(sess, &r, &id);
                }
                Done::from(&res, format!("Moved {} to display {want}.", app_name(&id.app)), "The window didn't land on that display.")
            }
            Keys { chord } => {
                if let Some(k) = chord.strip_prefix("refused:") {
                    return Done::refuse(crate::keys::refused(k).unwrap_or("That shortcut isn't allowed."));
                }
                let Some(ch) = crate::keys::allowed().into_iter().map(|(_, c)| c).find(|c| &c.label == chord) else {
                    return Done::refuse("That shortcut isn't on my allowed list.");
                };
                let tgt = if sess.last.is_some() { Target::It } else { Target::This };
                let (r, id) = match self.resolve_target(&tgt, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let dd = d.clone();
                let res = self.step(ctx, ord, "input.keys", Some(r.clone()), json!({"chord": ch.label}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    dd.send_chord(&id, &ch, cancel).map_err(Self::adapter_err)?;
                    Ok((StepStatus::Verified, "delivered while the target was the foreground window; the app's response is not observed".into(), None))
                });
                if res.status == StepStatus::Verified {
                    self.note_window(sess, &r, &id);
                }
                Done::from(&res, format!("Pressed {} in {}.", chord, app_name(&id.app)), "")
            }
            TypeText { text } => {
                let tgt = if sess.last.is_some() { Target::It } else { Target::This };
                let (r, id) = match self.resolve_target(&tgt, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let dd = d.clone();
                let t = text.clone();
                let res = self.step(ctx, ord, "input.type", Some(r.clone()), json!({"text": t}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let back = dd.type_in_focused_field(&id, &t, cancel).map_err(|e| match e {
                        crate::adapters::AdapterError::NotEmpty => (StepStatus::Refused, ErrorCode::EditorNotEmpty, "the focused field already has text, so I didn't overwrite it".to_string()),
                        crate::adapters::AdapterError::NotFocused => (StepStatus::HandedBack, ErrorCode::HandbackRequired, "no text field in that window has the keyboard. Click into one, or say \"go to the … field\"".to_string()),
                        crate::adapters::AdapterError::Other(m) if m.starts_with("handback") => (StepStatus::HandedBack, ErrorCode::HandbackRequired, "that's a password field. Type it yourself".to_string()),
                        other => Self::adapter_err(other),
                    })?;
                    match crate::text::compare_exact(&t, &back) {
                        Ok(()) => Ok((StepStatus::Verified, format!("typed {} characters; field read-back matches", t.chars().count()), None)),
                        Err(diff) => Ok((StepStatus::Unverified, "field read-back differs".into(), Some(diff))),
                    }
                });
                Done::from(&res, format!("Typed it in {}.", app_name(&id.app)), "I typed once, but the field shows something different. Please check it.")
            }
            Click { name } => {
                if risky_control(name) {
                    return Done::refuse(format!("\"{name}\" could send, delete, buy or change something, so I won't press it by voice. Please click it yourself."));
                }
                let tgt = if sess.last.is_some() { Target::It } else { Target::This };
                let (r, id) = match self.resolve_target(&tgt, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                if let Ok(found) = d.find_named(&id, name) {
                    if found.len() > 1 {
                        let list = found.iter().take(4).map(|c| format!("{} \"{}\"", c.kind, c.name)).collect::<Vec<_>>().join(", ");
                        return Done::clarify(format!("{} controls match \"{name}\": {list}. Which one?", found.len()));
                    }
                    if found.iter().any(|c| risky_control(&c.name)) {
                        return Done::refuse(format!("\"{}\" could change or send something, so I won't press it by voice.", found[0].name));
                    }
                }
                let dd = d.clone();
                let nm = name.clone();
                let mut invoked = None;
                let res = self.step(ctx, ord, "ui.invoke", Some(r.clone()), json!({"name": nm}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let inv = dd.invoke_named(&id, &nm, cancel).map_err(Self::adapter_err)?;
                    let obs = format!("{} \"{}\" via {}", inv.kind, inv.name, inv.pattern);
                    invoked = Some(inv);
                    Ok((StepStatus::Verified, obs, None))
                });
                if res.status == StepStatus::Verified {
                    self.note_window(sess, &r, &id);
                }
                let label = invoked.map(|i| format!("the {} \"{}\"", i.kind, i.name)).unwrap_or_else(|| format!("\"{name}\""));
                Done::from(&res, format!("Activated {label} in {}. I can't see what it changed.", app_name(&id.app)), "")
            }
            Scroll { dir, pages } => {
                let tgt = if sess.last.is_some() { Target::It } else { Target::This };
                let (r, id) = match self.resolve_target(&tgt, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let dd = d.clone();
                let (dir, pages) = (*dir, *pages);
                let res = self.step(ctx, ord, "ui.scroll", Some(r.clone()), json!({"dir": format!("{dir:?}").to_lowercase(), "pages": pages.to_string()}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let (b, a) = dd.scroll(&id, dir, pages, cancel).map_err(Self::adapter_err)?;
                    let forward = matches!(dir, ScrollDir::Down | ScrollDir::Right);
                    match (b, a) {
                        (Some(b), Some(a)) if (forward && a > b + 0.01) || (!forward && a < b - 0.01) => {
                            Ok((StepStatus::Verified, format!("scroll position {b:.0}% -> {a:.0}%"), None))
                        }
                        (Some(b), Some(_)) => Ok((StepStatus::Unverified, format!("position stayed at {b:.0}% (already at the end?)"), None)),
                        _ => Ok((StepStatus::Unverified, "the app doesn't report a scroll position".into(), None)),
                    }
                });
                if res.status == StepStatus::Verified {
                    self.note_window(sess, &r, &id);
                }
                let where_ = format!("{dir:?}").to_lowercase();
                Done::from(&res, format!("Scrolled {where_}."), format!("It didn't move: {}.", res.observation))
            }
            DescribeScreen => {
                let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let dd = d.clone();
                let mut said = String::new();
                let res = self.step(ctx, ord, "screen.describe", Some(r.clone()), json!({}), false, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let s = dd.describe(&id).map_err(Self::adapter_err)?;
                    let mut t = format!("You're in {}: \"{}\".", s.app, s.title);
                    if let Some(f) = &s.focused {
                        if !f.name.is_empty() {
                            t.push_str(&format!(" Focus is on the {} \"{}\".", if f.kind.is_empty() { "control" } else { &f.kind }, f.name));
                        }
                    }
                    let texts: Vec<String> = s.text.iter().filter(|t| t.as_str() != s.title).take(4).cloned().collect();
                    if !texts.is_empty() {
                        t.push_str(&format!(" It shows: {}.", texts.join("; ")));
                    }
                    if !s.controls.is_empty() {
                        let names: Vec<String> = s.controls.iter().take(8).map(|c| c.name.clone()).collect();
                        let more = s.controls.len().saturating_sub(8);
                        t.push_str(&format!(" On screen: {}{}.", names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }));
                    }
                    said = t;
                    Ok((StepStatus::Verified, format!("{} controls, {} text items", s.controls.len(), s.text.len()), None))
                });
                if res.status == StepStatus::Verified {
                    self.note_window(sess, &r, &id);
                }
                Done::from(&res, said, "")
            }
            ReadScreen => {
                let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                if !self.granted(Scope::App(id.app.clone())) {
                    return Done::refuse(format!("{} is not in your grants, so I won't read its window.", if id.app == "unapproved" { "That app".to_string() } else { app_name(&id.app) }));
                }
                let dd = d.clone();
                let mut text = String::new();
                let res = self.step(ctx, ord, "screen.ocr", Some(r), json!({}), false, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    text = dd.ocr(&id).map_err(Self::adapter_err)?;
                    Ok((StepStatus::Verified, format!("{} characters recognised", text.chars().count()), None))
                });
                let body: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect();
                let say = if body.is_empty() { "I couldn't find any text in that window.".to_string() } else { format!("It reads: {body}") };
                Done::from(&res, say, "")
            }
            Media { op } => {
                let dd = d.clone();
                let op = *op;
                let mut state = None;
                let res = self.step(ctx, ord, "media.control", None, json!({"op": format!("{op:?}").to_lowercase()}), true, |_| {
                    let before = dd.media().ok().flatten();
                    let st = dd.media_control(op).map_err(Self::adapter_err)?;
                    let Some(st) = st else {
                        return Err((StepStatus::Failed, ErrorCode::AdapterError, "nothing is playing in a media session I can control".into()));
                    };
                    let ok = match op {
                        MediaOp::Play => st.status == "playing",
                        MediaOp::Pause => st.status == "paused",
                        MediaOp::Stop => st.status == "stopped" || st.status == "closed",
                        MediaOp::Toggle => before.as_ref().is_none_or(|b| b.status != st.status),
                        // The same track again is not "next".
                        MediaOp::Next | MediaOp::Previous => before.as_ref().is_none_or(|b| b.title != st.title || b.artist != st.artist),
                    };
                    let obs = format!("{} \"{}\" is {}", st.app, st.title, st.status);
                    state = Some(st);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, obs, None))
                });
                let desc = state.map(|s| if s.title.is_empty() { format!("{} is {}", s.app, s.status) } else { format!("\"{}\" in {} is {}", s.title, s.app, s.status) }).unwrap_or_default();
                Done::from(&res, format!("Done: {desc}."), format!("I sent it, but {}{desc}.", if matches!(op, MediaOp::Next | MediaOp::Previous) { "nothing changed: " } else { "" }))
            }
            MediaStatus => {
                let dd = d.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "media.status", None, json!({}), false, |_| {
                    say = match dd.media().map_err(Self::adapter_err)? {
                        None => "Nothing is playing in a media session I can see.".into(),
                        Some(s) if s.title.is_empty() => format!("{} is {}.", s.app, s.status),
                        Some(s) => format!("\"{}\"{} in {} is {}.", s.title, if s.artist.is_empty() { String::new() } else { format!(" by {}", s.artist) }, s.app, s.status),
                    };
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            VolumeStatus => {
                let dd = d.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "audio.status", None, json!({}), false, |_| {
                    let a = dd.audio().map_err(Self::adapter_err)?;
                    say = format!("Volume is {}% on {}{}.", a.volume, a.device, if a.muted { ", muted" } else { "" });
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            Volume { set, delta, mute } => {
                let before = match d.audio() {
                    Ok(a) => a,
                    Err(e) => return Done::refuse(format!("I can't read the volume: {e}.")),
                };
                let dd = d.clone();
                if let Some(m) = mute {
                    let m = *m;
                    let res = self.step(ctx, ord, "audio.set", None, json!({"mute": m.to_string()}), true, |_| {
                        let a = dd.set_mute(m).map_err(Self::adapter_err)?;
                        let ok = a.muted == m;
                        Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("muted: {}", a.muted), None))
                    });
                    if res.status == StepStatus::Verified {
                        self.push_undo(UndoEntry::Mute { before: before.muted, after: m });
                    }
                    return Done::from(&res, if m { "Muted.".to_string() } else { format!("Unmuted. Volume is {}%.", before.volume) }, "The mute state didn't change.");
                }
                let target = match (set, delta) {
                    (Some(v), _) => (*v).min(100),
                    (_, Some(dl)) => (before.volume as i32 + dl).clamp(0, 100) as u32,
                    _ => return Done::clarify("What volume?"),
                };
                let mut after = before.volume;
                let res = self.step(ctx, ord, "audio.set", None, json!({"volume": target.to_string()}), true, |_| {
                    let a = dd.set_volume(target).map_err(Self::adapter_err)?;
                    after = a.volume;
                    let ok = (a.volume as i32 - target as i32).abs() <= 1;
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("level {} -> {}", before.volume, a.volume), None))
                });
                if res.status == StepStatus::Verified {
                    self.push_undo(UndoEntry::Volume { before: before.volume, after });
                }
                Done::from(&res, format!("Volume is {after}% (was {}%).", before.volume), format!("I set {target}%, but it reads {after}%."))
            }
            BrightnessStatus => {
                let dd = d.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "display.status", None, json!({}), false, |_| {
                    let b = dd.brightness().map_err(Self::adapter_err)?;
                    say = format!("Brightness is {b}%.");
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            Brightness { set, delta } => {
                let before = match d.brightness() {
                    Ok(b) => b,
                    Err(e) => return Done::refuse(format!("I can't control brightness here: {e}. You can change it in Settings > System > Display.")),
                };
                let target = match (set, delta) {
                    (Some(v), _) => (*v).min(100),
                    (_, Some(dl)) => (before as i32 + dl).clamp(0, 100) as u32,
                    _ => return Done::clarify("What brightness?"),
                };
                let dd = d.clone();
                let mut after = before;
                let res = self.step(ctx, ord, "display.set", None, json!({"brightness": target.to_string()}), true, |_| {
                    after = dd.set_brightness(target).map_err(Self::adapter_err)?;
                    let ok = (after as i32 - target as i32).abs() <= 2;
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("brightness {before} -> {after}"), None))
                });
                if res.status == StepStatus::Verified {
                    self.push_undo(UndoEntry::Brightness { before, after });
                }
                Done::from(&res, format!("Brightness is {after}% (was {before}%)."), format!("I asked for {target}%, but the display reports {after}%."))
            }
            SystemStatus { deep } => self.system_status(ctx, ord, *deep),
            FindFiles { query, ext, period, folder } => self.find_files(ctx, ord, query.as_deref(), ext, period.as_deref(), folder.as_deref()),
            OpenBeside { .. } | OrganizePreview { .. } | WatchDownload | DraftMessage { .. } | SendDraft { .. } => self.exec_more(ctx, ord, a, sess),
            Place { .. } | Resize { .. } | Arrange { .. } | FullScreen { .. } | CloseApp { .. } | RunningApps => self.exec_layout(ctx, ord, a, sess),
            DocSummary { .. } | DocRead { .. } | DocSearch { .. } | DocExtract { .. } | DocCompare { .. } | DocAsk { .. } | DocSaveSummary { .. } | CopyResults { .. }
            | CreateFile { .. } | OrganizeApply { .. } | FindDuplicates { .. } | FolderSizes { .. } | Compress { .. } | ExtractArchive { .. } | BackupFolder { .. } => {
                self.exec_files_ext(ctx, ord, a)
            }
            ScheduleRoutine { .. } | ListSchedules | StopSchedule { .. } => self.exec_schedule(ctx, ord, a),
            WatchFolder { .. } | WatchApp { .. } | StopWatching { .. } => self.exec_watch(ctx, ord, a),
            NetworkTest | NetworkActivity | DiskActivity | StartupApps | TempFiles { .. } | BackgroundApps | GitStatus { .. } | ProjectInfo { .. } | CheckErrors { .. } | ExplainBuild
            | ReplaceText { .. } | ContextMenu | ExplainScreen { .. } => self.exec_diag(ctx, ord, a, sess),
            CalendarDay { .. } | CalendarWeek { .. } | CalendarNext | PrepareEvent { .. } | EmailCheck { .. } | EmailImportant | EmailFrom { .. } | EmailReply { .. } => self.exec_connect(ctx, ord, a),
            FindOnPage { text } => self.find_on_page(ctx, ord, text, sess),
            BrowseAuto { .. } | PageSummary | PageRead | BrowserTabs | SwitchTab { .. } | CloseTab { .. } | FillField { .. } | PageDownload { .. } => self.exec_web(ctx, ord, a),
            RefineFiles { keyword } => {
                let kw = keyword.to_lowercase();
                let kw = kw.trim_end_matches('s');
                let mut res = self.file_results.lock();
                if res.is_empty() {
                    return Done::clarify("There's no file list to narrow down. Ask me to find files first.");
                }
                let before = res.len();
                res.retain(|h| h.name.to_lowercase().contains(kw));
                let items = files::view(&res);
                drop(res);
                (self.sink)(BrokerEvent::Files { items: items.clone() });
                Done::ok(match items.len() {
                    0 => format!("None of the {before} match \"{keyword}\"."),
                    n => format!("{n} of {before} match: {}.", list_names(&items)),
                })
            }
            OpenResult { index } => {
                let hit = self.file_results.lock().get(index.wrapping_sub(1)).cloned();
                let Some(hit) = hit else { return Done::clarify(format!("There's no result {index}. Ask me to find files first.")) };
                self.open_path(ctx, ord, &hit.folder, &hit.path, sess)
            }
            OpenFolder { name } => {
                let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
                let found = files::resolve_folder(&roots, name);
                match found.as_slice() {
                    [] => Done::clarify(format!("I can't find a folder called \"{name}\" in your granted folders.")),
                    [p] => {
                        let Some((key, _)) = files::root_of(&roots, p).cloned() else { return Done::refuse("That folder is outside your grants.") };
                        self.open_path(ctx, ord, &key, p, sess)
                    }
                    many => Done::clarify(format!("{} folders match: {}. Which one?", many.len(), many.iter().take(3).map(|p| files::display(p)).collect::<Vec<_>>().join("; "))),
                }
            }
            CreateFolder { name, parent } => self.create_folder(ctx, ord, name, parent.as_deref()),
            RecycleResults { indexes } => self.recycle(ctx, ord, indexes),
            RenameResult { index, new_name } => self.rename(ctx, ord, *index, new_name),
            MoveResults { indexes, folder } => self.move_files(ctx, ord, indexes, folder),
            OpenSite { site } => {
                let Some((host, url)) = host_of(site) else { return Done::clarify("Which website? Say its address, like github.com.") };
                // Preference: open sites in ZENO's automation browser.
                if self.preferences().iter().any(|(k, v)| k == "browser" && v == "automation") && self.browser_fn.lock().is_some() {
                    return self.exec_web(ctx, ord, &Action::BrowseAuto { site: host });
                }
                self.auto_browser_last.store(false, std::sync::atomic::Ordering::SeqCst);
                self.open_web(ctx, ord, &host, &url, sess, None)
            }
            WebSearch { query } => {
                let engine = self.preferences().into_iter().find(|(k, _)| k == "search_site").map(|(_, v)| v).unwrap_or_else(|| "duckduckgo.com".into());
                let url = match engine.as_str() {
                    "bing.com" => format!("https://www.bing.com/search?q={}", url_encode(query)),
                    "google.com" => format!("https://www.google.com/search?q={}", url_encode(query)),
                    _ => format!("https://duckduckgo.com/?q={}", url_encode(query)),
                };
                self.auto_browser_last.store(false, std::sync::atomic::Ordering::SeqCst);
                self.open_web(ctx, ord, &engine, &url, sess, Some(query))
            }
            OpenProject { name, app } => self.open_project(ctx, ord, name, app.as_deref(), sess),
            RunScript { project, script } => self.run_script(ctx, ord, project, script),
            Jobs => {
                let running: Vec<Arc<Job>> = self.jobs.lock().values().filter(|j| j.running()).cloned().collect();
                if running.is_empty() {
                    return Done::ok("No background jobs are running.");
                }
                let parts: Vec<String> = running.iter().map(|j| format!("{} ({})", j.title, job_progress(j))).collect();
                Done::ok(format!("{} running: {}.", running.len(), parts.join("; ")))
            }
            StopJob { which } => self.stop_job(ctx, ord, which.as_deref()),
            RunRoutine { .. } => Done::clarify("Run a routine on its own, not inside another command."),
            SaveRoutine { name, steps } => self.save_routine(ctx, ord, name, steps),
            ListRoutines => {
                let rows = self.list_routines();
                if rows.is_empty() {
                    return Done::ok("You have no routines yet. Say \"When I say work mode, open Notepad and Calculator\" to make one.");
                }
                let names: Vec<String> = rows.iter().map(|r| format!("\"{}\"{}", r.name, if r.active { "" } else { " (off)" })).collect();
                Done::ok(format!("Your routines: {}.", names.join(", ")))
            }
            Undo => self.undo_last(ctx, ord),
        }
    }

    fn focus_window(&self, ctx: &Ctx, ord: u32, spec: &AppSpec, w: WinInfo, sess: &mut Session) -> Done {
        let r = self.mint(&w, ctx.task_id);
        let dd = self.desktop.clone();
        let res = self.step(ctx, ord, "app.focus", Some(r.clone()), json!({}), true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            dd.focus(&id).map_err(Self::adapter_err)?;
            let fg = dd.foreground().map(|f| f.identity.top_hwnd);
            if fg == Some(id.top_hwnd) {
                Ok((StepStatus::Verified, "target is the foreground window".into(), None))
            } else {
                Ok((StepStatus::Unverified, "Windows kept another window in front".into(), None))
            }
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &w.identity);
        }
        Done::from(&res, format!("Switched to {}.", spec.name), format!("Windows kept another window in front of {}. Click it to switch.", spec.name))
    }

    fn launch(&self, ctx: &Ctx, ord: u32, spec: &AppSpec, arg: Option<&str>, sess: &mut Session) -> Done {
        let dd = self.desktop.clone();
        let s2 = spec.clone();
        let mut opened: Option<WinInfo> = None;
        let mut args = json!({"app": spec.id});
        if let Some(a) = arg {
            args["arg"] = json!(a);
        }
        let mut tries = 1;
        let res = self.step(ctx, ord, "app.open", None, args, true, |_| {
            let had: Vec<isize> = dd.windows_of(&s2).iter().map(|w| w.identity.top_hwnd).collect();
            let w = match dd.launch(&s2, arg, ctx.cancel, 15_000) {
                // A slow or lost start of a plain app: look again, then try
                // once more. Never with a page or folder (it could open twice).
                Err(crate::adapters::AdapterError::NoNewWindow(_) | crate::adapters::AdapterError::Timeout(_)) if arg.is_none() && !ctx.cancel.is_cancelled() => {
                    self.set_state(ctx.task_id, TaskState::Recovering, 1);
                    std::thread::sleep(Duration::from_millis(1200));
                    tries = 2;
                    let late = dd.windows_of(&s2).into_iter().find(|w| !had.contains(&w.identity.top_hwnd)).or_else(|| dd.windows_of(&s2).into_iter().next());
                    let r = match late {
                        Some(w) => dd.focus(&w.identity).map(|_| w),
                        None => dd.launch(&s2, None, ctx.cancel, 15_000),
                    };
                    self.set_state(ctx.task_id, TaskState::Executing, 1);
                    r.map_err(|e| {
                        let (s, c, m) = Self::adapter_err(e);
                        (s, c, format!("{m} (tried twice)"))
                    })?
                }
                r => r.map_err(Self::adapter_err)?,
            };
            let fg = dd.foreground().map(|f| f.identity.top_hwnd);
            let status = if fg == Some(w.identity.top_hwnd) { StepStatus::Verified } else { StepStatus::Unverified };
            let obs = format!("window \"{}\"{}{}", w.title, if tries > 1 { " after a second look" } else { "" }, if status == StepStatus::Verified { " is in front" } else { " opened but is not in front" });
            opened = Some(w);
            Ok((status, obs, None))
        });
        if let Some(w) = &opened {
            let r = self.mint(w, ctx.task_id);
            if res.status == StepStatus::Verified {
                self.note_window(sess, &r, &w.identity);
            }
            self.commit_note(ctx.task_id, format!("opened {}", spec.name));
        }
        Done::from(&res, format!("Opened {}.", spec.name), format!("{} opened, but another window stayed in front.", spec.name))
    }

    fn open_path(&self, ctx: &Ctx, ord: u32, folder: &str, path: &Path, sess: &mut Session) -> Done {
        let is_dir = path.is_dir();
        let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !is_dir && !files::OPENABLE.contains(&ext.as_str()) {
            return Done::refuse("I only open documents, media and folders, not programs or scripts. Open it yourself if you trust it.");
        }
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        if !roots.iter().any(|(k, r)| k == folder && files::inside(r, path)) {
            return Done::refuse("That file is outside your granted folders.");
        }
        let dd = self.desktop.clone();
        let p = path.to_path_buf();
        let mut opened = None;
        let res = self.step(ctx, ord, "files.open", None, json!({"folder": folder, "path": files::display(path)}), true, |_| {
            let w = dd.open_path(&p).map_err(Self::adapter_err)?;
            let obs = match &w {
                Some(w) => format!("\"{}\" came forward", w.title),
                None => "no window came forward to check".to_string(),
            };
            let st = if w.is_some() { StepStatus::Verified } else { StepStatus::Unverified };
            opened = w;
            Ok((st, obs, None))
        });
        if let Some(w) = &opened {
            if w.identity.app != "unapproved" {
                let r = self.mint(w, ctx.task_id);
                self.note_window(sess, &r, &w.identity);
            }
        }
        if is_dir && res.status == StepStatus::Verified {
            self.note_folder_use(path);
        }
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Done::from(&res, format!("Opened {name}."), format!("I asked Windows to open {name}, but no window came forward that I could check."))
    }

    fn system_status(&self, ctx: &Ctx, ord: u32, deep: bool) -> Done {
        if !deep {
            let dd = self.desktop.clone();
            let mut say = String::new();
            let lang = *self.reply_lang.lock();
            let mut snap = None;
            let res = self.step(ctx, ord, "system.status", None, json!({"sample_ms": "1500"}), false, |_| {
                let s = dd.system_snapshot(1500, ctx.cancel).map_err(Self::adapter_err)?;
                let obs = format!("cpu {:.0}% mem {}/{} MB", s.cpu, s.memory_used_mb, s.memory_total_mb);
                snap = Some(s);
                Ok((StepStatus::Verified, obs, None))
            });
            if let Some(s) = snap {
                let r = Render::Snapshot(s, false);
                say = r.text(lang);
                *self.last_render.lock() = Some((r, say.clone()));
            }
            return Done::from(&res, say, "");
        }
        // Long measurement: a bounded background job with a notification.
        let job_id = ids::new_id("job");
        let res = self.step(ctx, ord, "system.status", None, json!({"sample_ms": DEEP_SAMPLE_MS.to_string()}), false, |_| {
            Ok((StepStatus::Verified, format!("background measurement {job_id} started"), None))
        });
        if res.status != StepStatus::Verified {
            return Done::from(&res, "", "");
        }
        let job = Arc::new(Job::new(job_id.clone(), "diagnostics", "PC check (30 s)".into(), crate::cancel::CancelToken::new(self.stop.clone())));
        let _ = self.store.lock().insert_job(&job_id, Some(ctx.task_id), "diagnostics", &job.title, None);
        self.jobs.lock().insert(job_id.clone(), job.clone());
        self.set_job(&job, "running", Some("measuring CPU, memory, disk and GPU".into()));
        let me = self.self_ref.lock().upgrade();
        let dd = self.desktop.clone();
        let lang = *self.reply_lang.lock();
        std::thread::spawn(move || {
            let Some(b) = me else { return };
            match dd.system_snapshot(DEEP_SAMPLE_MS, &job.cancel) {
                Ok(s) => {
                    let r = Render::Snapshot(s, true);
                    let text = r.text(lang);
                    *b.last_render.lock() = Some((r, text.clone()));
                    b.set_job(&job, "succeeded", Some("measurement finished".into()));
                    b.notify("PC check finished", text.clone(), Some(&job), "requested: why is my PC slow");
                    (b.sink)(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text });
                }
                Err(crate::adapters::AdapterError::Cancelled) => b.set_job(&job, "cancelled", Some("cancelled".into())),
                Err(e) => {
                    b.set_job(&job, "failed", Some(e.to_string()));
                    b.notify("PC check failed", e.to_string(), Some(&job), "requested");
                }
            }
        });
        Done::ok(crate::nlg::measuring(*self.reply_lang.lock(), DEEP_SAMPLE_MS / 1000))
    }

    fn find_files(&self, ctx: &Ctx, ord: u32, query: Option<&str>, ext: &[String], period: Option<&str>, folder: Option<&str>) -> Done {
        let mut roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        if roots.is_empty() {
            return Done::refuse("No folders are in your grants yet. Add one in Permissions and I'll search it.");
        }
        if let Some(f) = folder {
            let want = f.trim().to_lowercase();
            let names: Vec<String> = roots.iter().map(|(_, p)| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()).collect();
            let pick = crate::fuzzy::best_match(&want, &names).cloned().or_else(|| crate::fuzzy::best_match(want.trim_end_matches('s'), &names).cloned());
            match pick {
                Some(n) => roots.retain(|(_, p)| p.file_name().map(|x| x.to_string_lossy().to_lowercase()) == Some(n.clone())),
                None => return Done::refuse(format!("\"{f}\" isn't one of your granted folders. Add it in Permissions.")),
            }
        }
        let mut all: Vec<FileHit> = Vec::new();
        let mut ord = ord;
        for (key, root) in &roots {
            let q = query.map(String::from);
            let mut found = Vec::new();
            let res = self.step(ctx, ord, "files.find", None, json!({"folder": key, "query": q.clone().unwrap_or_default(), "ext": ext.join(","), "period": period.unwrap_or("")}), false, |_| {
                found = files::find(root, key, q.as_deref(), ext, period, std::time::SystemTime::now(), 50);
                Ok((StepStatus::Verified, format!("{} matches", found.len()), None))
            });
            ord += 1;
            if res.status == StepStatus::Verified {
                all.extend(found);
            }
        }
        all.sort_by(|a, b| b.modified.cmp(&a.modified));
        all.truncate(50);
        let items = files::view(&all);
        *self.file_results.lock() = all;
        (self.sink)(BrokerEvent::Files { items: items.clone() });
        Done::ok(match items.len() {
            0 => "I didn't find any matching files in your granted folders.".to_string(),
            n => format!("Found {n}: {}. Say \"open result one\" or \"only show …\".", list_names(&items)),
        })
    }

    fn create_folder(&self, ctx: &Ctx, ord: u32, name: &str, parent: Option<&str>) -> Done {
        let name = match files::safe_name(name) {
            Ok(n) => n,
            Err(e) => return Done::clarify(format!("I can't use that name: {e}.")),
        };
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        let dir = match parent {
            Some(p) => match files::resolve_folder(&roots, p).as_slice() {
                [d] => d.clone(),
                [] => return Done::clarify(format!("I can't find a folder called \"{p}\" in your granted folders.")),
                _ => return Done::clarify(format!("Several folders are called \"{p}\". Which one?")),
            },
            None => match roots.as_slice() {
                [(_, r)] => r.clone(),
                [] => return Done::refuse("No folders are in your grants yet. Add one in Permissions."),
                _ => return Done::clarify("In which folder? Say \"create a folder called … in …\"."),
            },
        };
        let Some((key, _)) = files::root_of(&roots, &dir).cloned() else { return Done::refuse("That folder is outside your grants.") };
        let path = dir.join(&name);
        if path.exists() {
            return Done::refuse(format!("\"{name}\" already exists there; I didn't change anything."));
        }
        let p2 = path.clone();
        let res = self.step(ctx, ord, "files.create_folder", None, json!({"folder": key, "path": files::display(&path)}), true, |_| {
            std::fs::create_dir(&p2).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, format!("could not create it: {e}")))?;
            if p2.is_dir() {
                Ok((StepStatus::Verified, "folder exists".into(), None))
            } else {
                Ok((StepStatus::Unverified, "folder not visible after creation".into(), None))
            }
        });
        if res.status == StepStatus::Verified {
            self.push_undo(UndoEntry::CreatedFolder { folder: key, path: path.clone() });
            self.commit_note(ctx.task_id, format!("created folder {name}"));
        }
        Done::from(&res, format!("Created the folder \"{name}\" in {}.", files::display(&dir)), "I tried, but can't see the new folder.")
    }

    /// Selected results (1-based); empty = all current results (max 20).
    fn selected(&self, indexes: &[usize]) -> Result<Vec<FileHit>, Done> {
        let res = self.file_results.lock();
        if res.is_empty() {
            return Err(Done::clarify("Which files? Ask me to find them first."));
        }
        let picked: Vec<FileHit> = if indexes.is_empty() {
            if res.len() > 20 {
                return Err(Done::clarify(format!("That's {} files. Narrow the list down first (\"only show …\").", res.len())));
            }
            res.clone()
        } else {
            let mut v = Vec::new();
            for i in indexes {
                v.push(res.get(i.wrapping_sub(1)).cloned().ok_or_else(|| Done::clarify(format!("There's no result {i}.")))?);
            }
            v
        };
        let folder = &picked[0].folder;
        if picked.iter().any(|h| &h.folder != folder) {
            return Err(Done::clarify("Those files are in different granted folders. Do one folder at a time."));
        }
        Ok(picked)
    }

    fn recycle(&self, ctx: &Ctx, ord: u32, indexes: &[usize]) -> Done {
        let picked = match self.selected(indexes) {
            Ok(p) => p,
            Err(d) => return d,
        };
        let folder = picked[0].folder.clone();
        let paths: Vec<PathBuf> = picked.iter().map(|h| h.path.clone()).collect();
        let mut details: Vec<String> = paths.iter().map(|p| files::display(p)).collect();
        details.push("Effect: moved to the Recycle Bin (you can restore them from there).".into());
        let list = details[..paths.len()].join("\n");
        let dd = self.desktop.clone();
        let p2 = paths.clone();
        let res = self.reviewed_step(ctx, ord, "files.recycle", json!({"folder": folder, "paths": list}), format!("Move {} item(s) to the Recycle Bin?", paths.len()), details, |_| {
            dd.recycle(&p2).map_err(Self::adapter_err)?;
            let left: Vec<String> = p2.iter().filter(|p| p.exists()).map(|p| files::display(p)).collect();
            if left.is_empty() {
                Ok((StepStatus::Verified, format!("{} item(s) gone from their folders", p2.len()), None))
            } else {
                Ok((StepStatus::Unverified, format!("still present: {}", left.join(", ")), None))
            }
        });
        if res.status == StepStatus::Verified {
            self.file_results.lock().retain(|h| !paths.contains(&h.path));
            self.commit_note(ctx.task_id, format!("moved {} item(s) to the Recycle Bin", paths.len()));
        }
        Done::from(&res, format!("Moved {} item(s) to the Recycle Bin. You can restore them from there.", paths.len()), format!("Some items are still there: {}.", res.observation))
    }

    fn move_files(&self, ctx: &Ctx, ord: u32, indexes: &[usize], folder_name: &str) -> Done {
        let picked = match self.selected(indexes) {
            Ok(p) => p,
            Err(d) => return d,
        };
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        let dest = match files::resolve_folder(&roots, folder_name).as_slice() {
            [d] => d.clone(),
            [] => return Done::clarify(format!("I can't find a folder called \"{folder_name}\" in your granted folders.")),
            _ => return Done::clarify(format!("Several folders are called \"{folder_name}\". Which one?")),
        };
        if files::root_of(&roots, &dest).is_none() {
            return Done::refuse("The destination is outside your grants.");
        }
        let mut pairs = Vec::new();
        for h in &picked {
            let to = dest.join(&h.name);
            if to.exists() {
                return Done::refuse(format!("\"{}\" already exists in {}; I won't overwrite it. Nothing was moved.", h.name, files::display(&dest)));
            }
            if h.path.parent() == Some(dest.as_path()) {
                return Done::clarify(format!("\"{}\" is already in that folder.", h.name));
            }
            pairs.push((h.path.clone(), to, h.size));
        }
        let folder = picked[0].folder.clone();
        let mut details: Vec<String> = pairs.iter().map(|(f, t, _)| format!("{}  →  {}", files::display(f), files::display(t))).collect();
        details.push("Existing files are never overwritten. Undo: \"undo that\" moves them back if unchanged.".into());
        let list = pairs.iter().map(|(f, _, _)| files::display(f)).collect::<Vec<_>>().join("\n");
        let p2 = pairs.clone();
        let res = self.reviewed_step(ctx, ord, "files.move", json!({"folder": folder, "paths": list, "dest": files::display(&dest)}), format!("Move {} item(s) to {}?", pairs.len(), files::display(&dest)), details, |_| {
            let mut done = 0;
            for (f, t, size) in &p2 {
                if t.exists() {
                    return Err((StepStatus::Refused, ErrorCode::InvalidArgument, format!("{} appeared at the destination; stopped after {done}", files::display(t))));
                }
                std::fs::rename(f, t).map_err(|e| {
                    (StepStatus::Failed, ErrorCode::AdapterError, format!("could not move {} after {done} item(s): {e} (moves across drives aren't supported)", files::display(f)))
                })?;
                let ok = t.exists() && !f.exists() && std::fs::metadata(t).map(|m| m.is_dir() || m.len() == *size).unwrap_or(false);
                if !ok {
                    return Ok((StepStatus::Unverified, format!("{} not confirmed at the destination", files::display(t)), None));
                }
                done += 1;
            }
            Ok((StepStatus::Verified, format!("{done} item(s) moved and found at the destination"), None))
        });
        if res.status == StepStatus::Verified {
            self.push_undo(UndoEntry::Moved { folder, pairs: pairs.clone() });
            let moved: Vec<PathBuf> = pairs.iter().map(|(f, _, _)| f.clone()).collect();
            let mut r = self.file_results.lock();
            for h in r.iter_mut() {
                if let Some((_, t, _)) = pairs.iter().find(|(f, _, _)| *f == h.path) {
                    h.path = t.clone();
                }
            }
            drop(r);
            self.commit_note(ctx.task_id, format!("moved {} item(s)", moved.len()));
        }
        Done::from(&res, format!("Moved {} item(s) to {}.", pairs.len(), files::display(&dest)), res.observation.clone())
    }

    fn rename(&self, ctx: &Ctx, ord: u32, index: usize, new_name: &str) -> Done {
        let picked = match self.selected(&[index]) {
            Ok(p) => p,
            Err(d) => return d,
        };
        let h = &picked[0];
        let mut name = match files::safe_name(new_name) {
            Ok(n) => n,
            Err(e) => return Done::clarify(format!("I can't use that name: {e}.")),
        };
        if !h.is_dir && Path::new(&name).extension().is_none() {
            if let Some(x) = h.path.extension() {
                name = format!("{name}.{}", x.to_string_lossy());
            }
        }
        let to = h.path.with_file_name(&name);
        if to.exists() {
            return Done::refuse(format!("\"{name}\" already exists there; I won't overwrite it."));
        }
        let (from, size, folder) = (h.path.clone(), h.size, h.folder.clone());
        let details = vec![format!("{}  →  {}", files::display(&from), name), "Undo: \"undo that\" renames it back if unchanged.".into()];
        let (f2, t2) = (from.clone(), to.clone());
        let res = self.reviewed_step(ctx, ord, "files.rename", json!({"folder": folder, "path": files::display(&from), "new_name": name}), format!("Rename to \"{name}\"?"), details, |_| {
            std::fs::rename(&f2, &t2).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, format!("could not rename: {e}")))?;
            let ok = t2.exists() && !f2.exists() && std::fs::metadata(&t2).map(|m| m.is_dir() || m.len() == size).unwrap_or(false);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, "new name present, old name gone".into(), None))
        });
        if res.status == StepStatus::Verified {
            self.push_undo(UndoEntry::Moved { folder, pairs: vec![(from.clone(), to.clone(), size)] });
            if let Some(r) = self.file_results.lock().get_mut(index - 1) {
                r.path = to.clone();
                r.name = name.clone();
            }
        }
        Done::from(&res, format!("Renamed it to \"{name}\"."), "I can't confirm the rename.")
    }

    fn browser(&self) -> Option<AppSpec> {
        let pref = self.preferences().into_iter().find(|(k, _)| k == "browser").map(|(_, v)| v);
        let order: Vec<String> = match pref {
            Some(p) => vec![p, "edge".into(), "chrome".into()],
            None => vec!["edge".into(), "chrome".into()],
        };
        order
            .iter()
            .filter_map(|id| desktop::app_by_id(id))
            .find(|s| s.browser && self.desktop.is_installed(s) && self.granted(Scope::App(s.id.into())))
    }

    fn open_web(&self, ctx: &Ctx, ord: u32, site: &str, url: &str, sess: &mut Session, query: Option<&str>) -> Done {
        let Some(spec) = self.browser() else {
            return Done::refuse("No browser is in your grants. Allow Edge or Chrome in Permissions.");
        };
        let dd = self.desktop.clone();
        let s2 = spec.clone();
        let mut opened: Option<WinInfo> = None;
        let label = site.split('.').next().unwrap_or(site).to_lowercase();
        let qwords: Vec<String> = query.map(|q| q.to_lowercase().split_whitespace().filter(|w| w.len() > 3).map(String::from).collect()).unwrap_or_default();
        let res = self.step(ctx, ord, "web.open", None, json!({"site": site, "url": url, "app": spec.id}), true, |_| {
            let w = dd.launch(&s2, Some(url), ctx.cancel, 15_000).map_err(Self::adapter_err)?;
            // Page titles load after the window: give the title a moment.
            let mut title = w.title.clone();
            // On a slow connection that can take many seconds: wait while the
            // tab is still nameless, briefly once it has some other name.
            let (t0, mut named) = (Instant::now(), None);
            while t0.elapsed() < Duration::from_secs(15) && !ctx.cancel.is_cancelled() {
                let t = dd.window(&w.identity).map(|x| x.title).unwrap_or_default();
                let tl = t.to_lowercase();
                title = t;
                if tl.contains(&label) || qwords.iter().any(|q| tl.contains(q)) {
                    break;
                }
                let loading = tl.is_empty() || ["untitled", "new tab", "about:blank", "loading"].iter().any(|x| tl.starts_with(x));
                if !loading && named.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            let tl = title.to_lowercase();
            let ok = tl.contains(&label) || qwords.iter().any(|q| tl.contains(q));
            opened = Some(WinInfo { title: title.clone(), ..w });
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("browser title \"{title}\""), None))
        });
        if let Some(w) = &opened {
            let r = self.mint(w, ctx.task_id);
            self.note_window(sess, &r, &w.identity);
        }
        let title = opened.as_ref().map(|w| w.title.clone()).unwrap_or_default();
        let what = if query.is_some() { "the search".to_string() } else { site.to_string() };
        Done::from(
            &res,
            format!("Opened {what} in {}. The window title is \"{title}\".", spec.name),
            format!("I opened {} in {}, but the window title is \"{title}\", so I can't confirm the page.", what, spec.name),
        )
    }

    fn project_folder(&self, name: &str) -> Result<(String, PathBuf, String), Done> {
        let raw = self.preferences().into_iter().find(|(k, _)| k == "project_aliases").map(|(_, v)| v).unwrap_or_else(|| "{}".into());
        let map: serde_json::Map<String, Value> = serde_json::from_str(&raw).unwrap_or_default();
        let names: Vec<String> = map.keys().cloned().collect();
        // "my project", "my development project", "the code project": the one
        // project, if there is exactly one.
        let generic = matches!(name.trim().to_lowercase().as_str(), "" | "my" | "the" | "development" | "dev" | "coding" | "code" | "work" | "current" | "main" | "software" | "app" | "web" | "programming");
        let picked = if generic {
            match names.as_slice() {
                [one] => Some(one),
                [] => return Err(Done::clarify("You haven't told me about any project yet. Add one under Settings > Projects (a name and its folder).")),
                many => return Err(Done::clarify(format!("Which project: {}?", many.join(", ")))),
            }
        } else {
            crate::fuzzy::best_match(name, &names)
        };
        let Some(m) = picked else {
            return Err(Done::clarify(format!("I don't know a project called \"{name}\". Add it under Settings > Projects.")));
        };
        let folder = PathBuf::from(map[m].as_str().unwrap_or(""));
        let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
        let Some((key, _)) = files::root_of(&roots, &folder).cloned() else {
            return Err(Done::refuse(format!("The {m} folder isn't inside your granted folders. Allow it in Permissions first.")));
        };
        Ok((m.clone(), std::fs::canonicalize(&folder).unwrap_or(folder), key))
    }

    fn open_project(&self, ctx: &Ctx, ord: u32, name: &str, app: Option<&str>, sess: &mut Session) -> Done {
        let (pname, folder, key) = match self.project_folder(name) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let installed = |id: &str| desktop::app_by_id(id).map(|s| self.desktop.is_installed(&s)).unwrap_or(false);
        let editor = match app {
            Some(a) => a.to_string(),
            None => ["vscode", "antigravity"].iter().find(|id| installed(id)).map(|s| s.to_string()).unwrap_or_else(|| "vscode".into()),
        };
        let Some(spec) = desktop::app_by_id(&editor) else { return Done::clarify("Which editor?") };
        if !installed(&editor) {
            return Done::refuse(format!("{} isn't installed on this PC.", spec.name));
        }
        if !self.granted(Scope::App(editor.clone())) {
            return Done::refuse(format!("{} is not in your grants. Allow it in Permissions to open projects in it.", spec.name));
        }
        let dd = self.desktop.clone();
        let fname = folder.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let fdisp = files::display(&folder);
        let mut opened = None;
        let res = self.step(ctx, ord, "project.open", None, json!({"project": pname, "folder": key, "app": editor}), true, |_| {
            let w = dd.launch(&spec, Some(&fdisp), ctx.cancel, 30_000).map_err(Self::adapter_err)?;
            let mut title = w.title.clone();
            for _ in 0..20 {
                title = dd.window(&w.identity).map(|x| x.title).unwrap_or_default();
                if title.to_lowercase().contains(&fname) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            let ok = title.to_lowercase().contains(&fname);
            opened = Some(w);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("editor title \"{title}\""), None))
        });
        if let Some(w) = &opened {
            let r = self.mint(w, ctx.task_id);
            self.note_window(sess, &r, &w.identity);
        }
        Done::from(&res, format!("Opened {pname} in {} ({}).", spec.name, files::display(&folder)), format!("{} opened, but its title doesn't name the {pname} folder yet.", spec.name))
    }

    fn run_script(&self, ctx: &Ctx, ord: u32, project: &str, script: &str) -> Done {
        let (pname, folder, key) = match self.project_folder(project) {
            Ok(x) => x,
            Err(d) => return d,
        };
        if !jobs::valid_script_name(script) {
            return Done::refuse("That isn't a valid script name.");
        }
        let scripts = match jobs::package_scripts(&folder) {
            Ok(s) => s,
            Err(e) => return Done::refuse(format!("I can't run scripts for {pname}: {e}.")),
        };
        if !scripts.iter().any(|s| s == script) {
            return Done::clarify(format!("{pname} has no \"{script}\" script. Available: {}.", scripts.join(", ")));
        }
        if self.jobs.lock().values().any(|j| j.running() && j.kind == "script" && j.title.contains(&pname)) {
            return Done::refuse(format!("A script for {pname} is already running. Stop it first; I never start a second one automatically."));
        }
        let Some(npm) = jobs::find_npm() else { return Done::refuse("I can't find npm on this PC (Node.js isn't on PATH).") };
        let program = files::display(&npm);
        let details = vec![
            format!("Working directory: {}", files::display(&folder)),
            format!("Command: \"{program}\" run {script}"),
            "Effect: runs project code from package.json as you.".into(),
            "ZENO tracks only this process tree and can stop it (\"stop the server\").".into(),
        ];
        let job_id = ids::new_id("job");
        let me = self.self_ref.lock().upgrade();
        let (f2, s2, jid, pn) = (folder.clone(), script.to_string(), job_id.clone(), pname.clone());
        let stop = self.stop.clone();
        let res = self.reviewed_step(ctx, ord, "project.run_script", json!({"script": script, "folder": key, "project": pname, "program": program}), format!("Run \"npm run {script}\" in {pname}?"), details, |_| {
            let b = me.ok_or((StepStatus::Failed, ErrorCode::AdapterError, "broker unavailable".into()))?;
            let job = start_script(&b, &jid, &pn, &s2, &npm, &f2, stop).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e))?;
            Ok((StepStatus::Verified, format!("tracked job {} (pid {})", job.id, job.pid.lock().unwrap_or(0)), None))
        });
        if res.status == StepStatus::Verified {
            self.commit_note(ctx.task_id, format!("started npm run {script} in {pname}"));
        }
        Done::from(&res, format!("Started \"npm run {script}\" in {pname}. I'll tell you when it's ready or if it stops."), "")
    }

    fn stop_job(&self, ctx: &Ctx, ord: u32, which: Option<&str>) -> Done {
        let w = which.unwrap_or("");
        let kind = if w.contains("diagnostic") || w.contains("measurement") { "diagnostics" } else { "script" };
        let running: Vec<Arc<Job>> = self.jobs.lock().values().filter(|j| j.running() && (j.kind == kind || w == "job")).cloned().collect();
        let job = match running.as_slice() {
            [] => return Done::ok("Nothing like that is running."),
            [j] => j.clone(),
            many => return Done::clarify(format!("{} jobs are running: {}. Which one?", many.len(), many.iter().map(|j| j.title.clone()).collect::<Vec<_>>().join("; "))),
        };
        let j2 = job.clone();
        let res = self.step(ctx, ord, "job.stop", None, json!({"job": job.id}), true, |_| {
            j2.cancel.cancel();
            let stopped = if j2.pid.lock().is_some() { kill_tree(&j2) } else { true };
            if stopped {
                Ok((StepStatus::Verified, "process tree exited".into(), None))
            } else {
                Ok((StepStatus::Unverified, "the process may still be running".into(), None))
            }
        });
        if res.status == StepStatus::Verified {
            self.set_job(&job, "cancelled", Some("stopped on request".into()));
        }
        Done::from(&res, format!("Stopped {}. Only the process I started was stopped.", job.title), format!("I tried to stop {}, but it may still be running.", job.title))
    }

    fn save_routine(&self, ctx: &Ctx, ord: u32, name: &str, steps: &[Action]) -> Done {
        if steps.is_empty() || steps.len() > 10 {
            return Done::clarify("A routine needs between 1 and 10 steps.");
        }
        let name = name.trim().to_lowercase();
        let json = serde_json::to_string(steps).unwrap_or_default();
        let mut details: Vec<String> = steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.summary())).collect();
        details.push(format!("Run it later with \"start {name}\". Each step still needs its own permission."));
        let mut version = 0;
        let st = &self.store;
        let (n2, j2) = (name.clone(), json.clone());
        let res = self.reviewed_step(ctx, ord, "routine.save", json!({"name": name, "steps": json}), format!("Save the routine \"{name}\"? (dry run below)"), details, |_| {
            version = st.lock().save_routine(&n2, &j2).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
            let ok = st.lock().list_routines().map(|r| r.iter().any(|x| x.name == n2 && x.steps_json == j2)).unwrap_or(false);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("version {version}"), None))
        });
        Done::from(&res, format!("Saved the routine \"{name}\" (version {version}). Say \"start {name}\" to run it."), "")
    }

    fn undo_last(&self, ctx: &Ctx, ord: u32) -> Done {
        let Some(e) = self.undo.lock().last().cloned() else { return Done::ok("There's nothing I can undo.") };
        let d = self.desktop.clone();
        let label = e.label();
        // Undo stays inside the same grants as the original change.
        let allowed = match &e {
            UndoEntry::Bounds { identity, .. } | UndoEntry::Show { identity, .. } | UndoEntry::Text { identity, .. } => self.granted(Scope::App(identity.app.clone())),
            UndoEntry::Volume { .. } | UndoEntry::Mute { .. } | UndoEntry::AudioOutput { .. } => self.granted(Scope::Connector("audio".into())),
            UndoEntry::Brightness { .. } => self.granted(Scope::Connector("display".into())),
            UndoEntry::CreatedFolder { folder, .. } | UndoEntry::Moved { folder, .. } | UndoEntry::CreatedFiles { folder, .. } | UndoEntry::Organized { folder, .. } | UndoEntry::FileEdit { folder, .. } => self.granted(Scope::Folder(folder.clone())),
            UndoEntry::PowerPlan { .. } => self.granted(Scope::Connector("devices".into())),
        };
        if !allowed {
            return Done::refuse(format!("I can't undo {label}: its permission was removed."));
        }
        let e2 = e.clone();
        let wa = self.window.clone();
        let res = self.step(ctx, ord, "undo.apply", None, json!({"what": label.chars().take(64).collect::<String>()}), true, |_| {
            let conflict = |m: &str| Err((StepStatus::Refused, ErrorCode::TargetStale, format!("it changed since ({m}), so I left it as it is")));
            match &e2 {
                UndoEntry::Bounds { identity, before, after } => {
                    let now = wa.bounds(identity).map_err(Self::adapter_err)?;
                    if (now.left - after.left).abs() > 8 || (now.top - after.top).abs() > 8 || (now.right - after.right).abs() > 8 {
                        return conflict("the window was moved");
                    }
                    wa.set_bounds(identity, before).map_err(Self::adapter_err)?;
                    Ok((StepStatus::Verified, format!("bounds restored to {before:?}"), None))
                }
                UndoEntry::AudioOutput { before, after } => {
                    let now = d.audio_outputs().map_err(Self::adapter_err)?;
                    if !now.iter().any(|o| o.id == after.id && o.default) {
                        return conflict("another sound output was chosen");
                    }
                    if !now.iter().any(|o| o.id == before.id) {
                        return conflict("the previous output isn't connected");
                    }
                    let back = d.set_audio_output(&before.id).map_err(Self::adapter_err)?;
                    let ok = back.iter().any(|o| o.id == before.id && o.default);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("previous output read back: {ok}"), None))
                }
                UndoEntry::Text { identity, key, before, after, start, old, new } => {
                    let end = start + new.chars().count();
                    // A deletion leaves nothing to select: take a neighbour along.
                    let (s, e) = if new.is_empty() { (start.saturating_sub(1), if *start == 0 { 1 } else { *start }) } else { (*start, end) };
                    let sel: String = after.chars().skip(s).take(e - s).collect();
                    if sel.is_empty() {
                        return conflict("there is no text left to put it back into; press Ctrl+Z in the app");
                    }
                    let with = if !new.is_empty() { old.clone() } else if *start == 0 { format!("{old}{sel}") } else { format!("{sel}{old}") };
                    let got = d.select_text(identity, key, after, s, e, ctx.cancel).map_err(|e| match e {
                        crate::adapters::AdapterError::Stale => (StepStatus::Refused, ErrorCode::TargetStale, "it changed since (the text was edited), so I left it as it is".to_string()),
                        e => Self::adapter_err(e),
                    })?;
                    if got != sel {
                        return conflict("the text can't be selected any more");
                    }
                    let now = d.replace_selection(identity, key, after, &sel, &with, ctx.cancel).map_err(Self::adapter_err)?;
                    let ok = &now == before;
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("the text reads back as before: {ok}"), None))
                }
                UndoEntry::FileEdit { path, before, after, .. } => {
                    crate::codefix::write_checked(path, after, before).map_err(|e| (StepStatus::Refused, ErrorCode::TargetStale, e))?;
                    let ok = std::fs::read_to_string(path).map(|t| &t == before).unwrap_or(false);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("the file reads back as before: {ok}"), None))
                }
                UndoEntry::Show { identity, before, after } => {
                    let w = d.window(identity).ok_or((StepStatus::Refused, ErrorCode::TargetStale, "the window is gone".to_string()))?;
                    let now = if w.minimized { ShowCmd::Minimize } else if w.maximized { ShowCmd::Maximize } else { ShowCmd::Restore };
                    if now != *after {
                        return conflict("the window state changed");
                    }
                    let obs = d.show(identity, *before).map_err(Self::adapter_err)?;
                    Ok((if obs == *before { StepStatus::Verified } else { StepStatus::Unverified }, format!("state {obs:?}"), None))
                }
                UndoEntry::Volume { before, after } => {
                    let a = d.audio().map_err(Self::adapter_err)?;
                    if (a.volume as i32 - *after as i32).abs() > 1 {
                        return conflict("the volume was changed");
                    }
                    let a = d.set_volume(*before).map_err(Self::adapter_err)?;
                    Ok((if (a.volume as i32 - *before as i32).abs() <= 1 { StepStatus::Verified } else { StepStatus::Unverified }, format!("volume {}", a.volume), None))
                }
                UndoEntry::Mute { before, after } => {
                    if d.audio().map_err(Self::adapter_err)?.muted != *after {
                        return conflict("mute was changed");
                    }
                    let a = d.set_mute(*before).map_err(Self::adapter_err)?;
                    Ok((if a.muted == *before { StepStatus::Verified } else { StepStatus::Unverified }, format!("muted {}", a.muted), None))
                }
                UndoEntry::Brightness { before, after } => {
                    let b = d.brightness().map_err(Self::adapter_err)?;
                    if (b as i32 - *after as i32).abs() > 2 {
                        return conflict("brightness was changed");
                    }
                    let b = d.set_brightness(*before).map_err(Self::adapter_err)?;
                    Ok((if (b as i32 - *before as i32).abs() <= 2 { StepStatus::Verified } else { StepStatus::Unverified }, format!("brightness {b}"), None))
                }
                UndoEntry::CreatedFiles { paths, .. } => {
                    let present: Vec<PathBuf> = paths.iter().filter(|p| p.exists()).cloned().collect();
                    if present.is_empty() {
                        return conflict("the files are already gone");
                    }
                    d.recycle(&present).map_err(Self::adapter_err)?;
                    let left = present.iter().filter(|p| p.exists()).count();
                    Ok((if left == 0 { StepStatus::Verified } else { StepStatus::Unverified }, format!("{} new file(s) moved to the Recycle Bin", present.len() - left), None))
                }
                UndoEntry::CreatedFolder { path, .. } => {
                    let empty = std::fs::read_dir(path).map(|mut r| r.next().is_none()).unwrap_or(false);
                    if !empty {
                        return conflict("the folder is no longer empty");
                    }
                    std::fs::remove_dir(path).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
                    Ok((if path.exists() { StepStatus::Unverified } else { StepStatus::Verified }, "empty folder removed".into(), None))
                }
                UndoEntry::PowerPlan { before_guid, after_guid, .. } => {
                    let now = d.power_plans().map_err(Self::adapter_err)?;
                    if !now.iter().any(|p| &p.guid == after_guid && p.active) {
                        return conflict("the power plan was changed");
                    }
                    let back = d.set_power_plan(before_guid).map_err(Self::adapter_err)?;
                    let ok = back.iter().any(|p| &p.guid == before_guid && p.active);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, "previous plan active".into(), None))
                }
                UndoEntry::Moved { pairs, .. } | UndoEntry::Organized { pairs, .. } => {
                    for (from, to, size) in pairs {
                        let same = std::fs::metadata(to).map(|m| m.is_dir() || m.len() == *size).unwrap_or(false);
                        if !same || from.exists() {
                            return conflict("a moved file was changed or its old place is taken");
                        }
                    }
                    for (from, to, _) in pairs {
                        std::fs::rename(to, from).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
                    }
                    let ok = pairs.iter().all(|(f, t, _)| f.exists() && !t.exists());
                    if let UndoEntry::Organized { created_dirs, .. } = &e2 {
                        for d in created_dirs {
                            // remove_dir only succeeds on an empty folder.
                            let _ = std::fs::remove_dir(d);
                        }
                    }
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, "moved back".into(), None))
                }
            }
        });
        if res.status == StepStatus::Verified {
            self.undo.lock().pop();
        }
        Done::from(&res, format!("Undid {label}."), format!("I can't confirm {label} was undone."))
    }
}

fn tool_of(a: &Action) -> &'static str {
    use Action::*;
    match a {
        OpenApp { .. } => "app.open",
        SwitchApp { .. } => "app.focus",
        Window { .. } => "window.show",
        Snap { .. } => "window.place",
        Keys { .. } => "input.keys",
        TypeText { .. } => "input.type",
        Click { .. } => "ui.invoke",
        Scroll { .. } => "ui.scroll",
        DescribeScreen => "screen.describe",
        ReadScreen => "screen.ocr",
        Media { .. } => "media.control",
        MediaStatus => "media.status",
        Volume { .. } => "audio.set",
        VolumeStatus => "audio.status",
        Brightness { .. } => "display.set",
        BrightnessStatus => "display.status",
        SystemStatus { .. } => "system.status",
        FindFiles { .. } | RefineFiles { .. } => "files.find",
        OpenResult { .. } | OpenFolder { .. } => "files.open",
        CreateFolder { .. } => "files.create_folder",
        RecycleResults { .. } => "files.recycle",
        RenameResult { .. } => "files.rename",
        MoveResults { .. } => "files.move",
        OpenSite { .. } | WebSearch { .. } => "web.open",
        OpenProject { .. } => "project.open",
        RunScript { .. } => "project.run_script",
        Jobs => "jobs.list",
        StopJob { .. } => "job.stop",
        RunRoutine { .. } | ListRoutines => "routine.run",
        SaveRoutine { .. } => "routine.save",
        Undo => "undo.apply",
        ReadClipboard => "clipboard.read",
        ListDisplays => "display.list",
        MoveToDisplay { .. } => "window.to_display",
        ShowNumbers => "ui.number",
        ShowGrid | GridZoom { .. } | HideMarks => "ui.grid",
        Choose { .. } => "ui.invoke",
        DeviceStatus { .. } | PowerPlans => "device.status",
        OpenBeside { .. } => "window.place",
        OrganizePreview { .. } => "files.find",
        WatchDownload => "watch.download",
        DraftMessage { .. } => "message.draft",
        SendDraft { .. } => "message.send",
        Place { .. } | Resize { .. } | Arrange { .. } => "window.arrange",
        FullScreen { .. } => "input.keys",
        CloseApp { .. } => "window.close",
        RunningApps => "apps.running",
        DocSummary { .. } | DocRead { .. } | DocSearch { .. } | DocExtract { .. } | DocCompare { .. } | DocAsk { .. } => "doc.read",
        DocSaveSummary { .. } => "doc.write_summary",
        CopyResults { .. } => "files.copy",
        CreateFile { .. } => "files.create",
        OrganizeApply { .. } => "files.organize",
        FindDuplicates { .. } => "files.duplicates",
        FolderSizes { .. } => "files.sizes",
        Compress { .. } => "files.compress",
        ExtractArchive { .. } => "files.extract",
        BackupFolder { .. } => "files.backup",
        ScheduleRoutine { .. } => "schedule.create",
        ListSchedules => "schedule.list",
        StopSchedule { .. } => "schedule.cancel",
        WatchFolder { .. } => "watch.folder",
        WatchApp { .. } => "watch.app",
        StopWatching { .. } => "job.stop",
        BrowseAuto { .. } => "browser.open",
        NetworkTest => "net.test",
        NetworkActivity => "net.activity",
        DiskActivity => "disk.activity",
        StartupApps => "startup.list",
        TempFiles { clean: false } => "temp.preview",
        TempFiles { clean: true } => "temp.clean",
        BackgroundApps => "apps.background",
        GitStatus { .. } => "git.status",
        ProjectInfo { .. } => "project.info",
        CheckErrors { .. } => "project.run_script",
        ExplainBuild => "jobs.list",
        ReplaceText { .. } => "notepad.replace_text",
        ListWindows { .. } => "apps.running",
        SwitchWindow { .. } => "app.focus",
        OtherWindow => "window.place",
        PointAt { .. } => "ui.point",
        FormFields => "screen.describe",
        FocusField { .. } => "ui.invoke",
        Paste => "text.replace",
        ModeOn { .. } => "mode.apply",
        ModeOff => "mode.end",
        BatteryReport => "device.status",
        Temperatures => "system.status",
        AudioInputs => "audio.outputs",
        OpenPreview { .. } => "project.preview",
        RestoreBackup { .. } => "files.restore",
        FrequentFolders { .. } => "files.open",
        Diagnose => "jobs.list",
        SelectText { .. } => "text.select",
        EditText { .. } => "text.replace",
        DragDrop { .. } => "ui.drag",
        AudioOutputs => "audio.outputs",
        SetAudioOutput { .. } => "audio.output",
        FixErrors { .. } => "project.apply_fix",
        InstallDeps { .. } => "project.install_deps",
        ContextMenu => "input.keys",
        ExplainScreen { .. } => "screen.describe",
        CalendarDay { .. } | CalendarWeek { .. } | CalendarNext => "calendar.read",
        PrepareEvent { .. } => "calendar.prepare",
        EmailCheck { .. } | EmailImportant | EmailFrom { .. } => "email.read",
        EmailReply { .. } => "message.send",
        PageSummary | PageRead | FindOnPage { .. } => "browser.read",
        BrowserTabs => "browser.tabs",
        SwitchTab { .. } => "browser.switch_tab",
        CloseTab { .. } => "browser.close_tab",
        FillField { .. } => "browser.fill",
        PageDownload { .. } => "browser.download",
        SetPowerPlan { .. } => "power.plan",
        Session { op: crate::adapters::desktop::SessionOp::CancelShutdown } => "session.cancel",
        Session { .. } => "session.power",
        OpenSettings { .. } => "settings.open",
        Remind { .. } => "reminder.create",
        ListReminders | Briefing => "notify.explain",
        CancelReminders { .. } => "reminder.cancel",
        AlertRule { .. } => "alerts.config",
        ExplainNotice => "notify.explain",
    }
}

fn label(t: &desktop::UiTarget) -> String {
    if t.name.trim().is_empty() { format!("the unnamed {}", t.kind) } else { format!("\"{}\"", t.name.trim()) }
}

/// "You have 2 displays: 1, the primary, 2560 x 1440 at 150 %; 2, 1920 x 1080 at 100 %, to the right."
fn describe_displays(ds: &[crate::adapters::DisplayInfo]) -> String {
    let primary_left = ds.iter().find(|d| d.primary).map(|d| d.bounds.left).unwrap_or(0);
    let parts: Vec<String> = ds
        .iter()
        .map(|d| {
            let w = d.bounds.right - d.bounds.left;
            let h = d.bounds.bottom - d.bounds.top;
            let side = if d.primary {
                ", the primary".to_string()
            } else if d.bounds.left >= primary_left {
                ", to the right".to_string()
            } else {
                ", to the left".to_string()
            };
            if d.primary {
                format!("{}{side}, {w} x {h} at {} %", d.index, d.scale_percent)
            } else {
                format!("{}, {w} x {h} at {} %{side}", d.index, d.scale_percent)
            }
        })
        .collect();
    format!("You have {} display{}: {}.", ds.len(), if ds.len() == 1 { "" } else { "s" }, parts.join("; "))
}

fn list_names(items: &[files::FileHitView]) -> String {
    let mut parts: Vec<String> = items.iter().take(3).map(|i| format!("{}. {} ({})", i.index, i.name, i.modified.split(' ').next().unwrap_or(""))).collect();
    if items.len() > 3 {
        parts.push(format!("and {} more on screen", items.len() - 3));
    }
    parts.join("; ")
}

fn progress(last: &str, said: &[String], done: usize, total: usize) -> String {
    if done == 0 {
        return last.to_string();
    }
    format!("{} {} Step {} of {total} didn't complete; I stopped there.", said.join(" "), last, done + 1)
}

fn job_progress(j: &Job) -> String {
    let secs = j.started.elapsed().as_secs();
    let mut s = format!("{secs} s");
    if j.kind == "script" {
        let url = j.url.lock().clone();
        s.push_str(match (j.is_ready(), url) {
            (true, Some(u)) => return format!("{s}, ready at {u}"),
            (false, Some(_)) => ", the server started but the page hasn't responded yet",
            _ => ", no local address printed yet",
        });
    }
    s
}


/// Start `npm run <script>` in `folder` as a tracked job (output in memory).
#[allow(clippy::too_many_arguments)]
fn start_script(b: &Arc<Broker>, id: &str, project: &str, script: &str, npm: &Path, folder: &Path, stop: Arc<crate::cancel::StopSwitch>) -> Result<Arc<Job>, String> {
    start_commands(b, id, format!("npm run {script} in {project}"), vec![(npm.to_path_buf(), vec!["run".into(), script.into()])], folder, stop, None)
}

/// Start one command of a job and collect its output lines.
fn spawn_part(job: &Arc<Job>, program: &Path, args: &[String], folder: &Path) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(program);
    cmd.args(args).current_dir(folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let name = program.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut child = cmd.spawn().map_err(|e| format!("could not start {name}: {e}"))?;
    *job.pid.lock() = Some(child.id());
    let out = child.stdout.take();
    let err = child.stderr.take();
    *job.child.lock() = Some(child);
    for stream in [out.map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), err.map(|e| Box::new(e) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let j = job.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                j.push_line(&line);
                if j.url.lock().is_none() {
                    if let Some(u) = jobs::local_url(&line) {
                        *j.url.lock() = Some(u);
                    }
                }
            }
        });
    }
    Ok(())
}

/// Run reviewed commands one after the other as one tracked job. `evidence`
/// is a file that must exist when they succeeded.
fn start_commands(b: &Arc<Broker>, id: &str, title: String, commands: Vec<(PathBuf, Vec<String>)>, folder: &Path, stop: Arc<crate::cancel::StopSwitch>, evidence: Option<PathBuf>) -> Result<Arc<Job>, String> {
    let job = Arc::new(Job::new(id.to_string(), "script", title, crate::cancel::CancelToken::new(stop)));
    let mut rest: std::collections::VecDeque<(PathBuf, Vec<String>)> = commands.into();
    let (program, args) = rest.pop_front().ok_or("nothing to run")?;
    spawn_part(&job, &program, &args, folder)?;
    let folder = folder.to_path_buf();
    let _ = b.store.lock().insert_job(id, None, "script", &job.title, None);
    b.jobs.lock().insert(id.to_string(), job.clone());
    b.set_job(&job, "running", Some("started".into()));
    // Watcher: readiness (address accepts connections) and exit.
    let (j, bw) = (job.clone(), Arc::downgrade(b));
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(700));
        let Some(b) = bw.upgrade() else { return };
        if !j.running() {
            return;
        }
        let url = j.url.lock().clone();
        if let Some(u) = url {
            if !j.is_ready() && jobs::responds(&u) && j.set_ready() {
                b.set_job(&j, "running", Some(format!("ready: {u} responds")));
                b.notify("Server ready", format!("{} is ready at {u}.", j.title), Some(&j), "tracked script: local address responds");
            }
        }
        let exited = j.child.lock().as_mut().and_then(|c| c.try_wait().ok().flatten());
        if let Some(status) = exited {
            let mut ok = status.success();
            if ok && !j.cancel.is_cancelled() {
                if let Some((program, args)) = rest.pop_front() {
                    match spawn_part(&j, &program, &args, &folder) {
                        Ok(()) => continue,
                        Err(e) => {
                            j.push_line(&e);
                            ok = false;
                        }
                    }
                }
            }
            if ok && evidence.as_ref().is_some_and(|p| !p.exists()) {
                j.push_line("it ended without an error, but the installed files aren't there");
                ok = false;
            }
            let last = j.last_line().unwrap_or_default();
            let state = if j.cancel.is_cancelled() { "cancelled" } else if ok { "succeeded" } else { "failed" };
            b.set_job(&j, state, Some(format!("exited with code {}", status.code().unwrap_or(-1))));
            if state != "cancelled" {
                // A failed build/test: say which errors, where.
                let lines: Vec<String> = j.output.lock().iter().cloned().collect();
                let errs = crate::devtools::build_errors(&lines);
                let body = if ok {
                    format!("{} finished.", j.title)
                } else if !errs.is_empty() {
                    format!("{} failed. {}", j.title, crate::devtools::describe_errors(&errs))
                } else {
                    format!("{} stopped with an error. Last output: {last}", j.title)
                };
                b.notify(if ok { "Script finished" } else { "Script failed" }, body, Some(&j), "tracked script exit");
            }
            return;
        }
    });
    Ok(job)
}

/// Stop the process tree ZENO started (never anything else).
fn kill_tree(j: &Job) -> bool {
    let Some(pid) = *j.pid.lock() else { return true };
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut cmd = std::process::Command::new(PathBuf::from(root).join("System32\\taskkill.exe"));
        cmd.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
        let _ = cmd.status();
    }
    #[cfg(not(windows))]
    {
        if let Some(c) = j.child.lock().as_mut() {
            let _ = c.kill();
        }
    }
    for _ in 0..30 {
        if let Some(c) = j.child.lock().as_mut() {
            if c.try_wait().ok().flatten().is_some() {
                return true;
            }
        } else {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn cancel_of<'a>(ctx: &'a Ctx) -> &'a crate::cancel::CancelToken {
    ctx.cancel
}

/// "Calculator", or "Bank - Firefox" for an unapproved app (its own title).
fn window_label(w: &WinInfo) -> String {
    if w.identity.app != "unapproved" {
        if let Some(a) = desktop::app_by_id(&w.identity.app) {
            return a.name.to_string();
        }
    }
    let t: String = w.title.chars().take(40).collect();
    if t.trim().is_empty() {
        w.exe.trim_end_matches(".exe").to_string()
    } else {
        t
    }
}

/// "a", "a or b", "a, b or c".
fn or_list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} or {}", items[..n - 1].join(", "), items[n - 1]),
    }
}
