//! The broker: Listen -> Resolve -> Authorize -> Act -> Verify.

use crate::adapters::desktop::{DesktopAdapter, NoDesktop};
use crate::adapters::{AdapterError, Identity, NotepadAdapter, WindowAdapter};
use crate::cancel::{CancelToken, ForegroundLease, StopSwitch};
use crate::contracts::{
    ControlWord, Direction, ErrorCode, Expected, Intent, IntentKind, Proposal, Source, StepResult, StepStatus,
    TextDiff, SCHEMA_VERSION,
};
use crate::ids;
use crate::parser;
use crate::policy::{action_hash, ApprovalBook, Decision, Grant, Policy};
use crate::registry::{Registry, Scope, ToolSpec};
use crate::store::{RecoveryReport, StepRow, Store, TaskRow};
use crate::targets::{TargetKind, TargetRegistry};
use crate::task::{status_label, TaskState};
use crate::text::compare_exact;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type EventSink = Arc<dyn Fn(BrokerEvent) + Send + Sync>;

pub const TASK_DEADLINE_SECS: i64 = 30;
pub const LEASE_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyKind {
    Result,
    Clarify,
    Refusal,
    Info,
    Handback,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanStep {
    pub ordinal: u32,
    pub step_id: String,
    pub tool: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BrokerEvent {
    TaskState { task_id: String, state: TaskState, label: &'static str, revision: u32 },
    Plan { task_id: String, revision: u32, steps: Vec<PlanStep> },
    Step { task_id: String, ordinal: u32, result: StepResult, tool: String },
    Reply { task_id: Option<String>, kind: ReplyKind, text: String },
    Stopped { cancelled_tasks: usize, approvals_invalidated: usize, broker_cancel_us: u128, committed: Vec<String> },
    Paused { paused: bool },
    Quiet,
    Target { task_id: String, app: String, document: String, kind: TargetKind },
    AutomationEnabled { enabled: bool, reason: Option<String> },
    /// Dictation mode on/off. While on, speech is typed literally.
    Dictation { active: bool, document: Option<String> },
    /// A consequential step waits for the user's decision in ZENO's own
    /// window. Voice, model output and screen content cannot answer it.
    Review { review_id: String, task_id: String, title: String, details: Vec<String>, expires_in_s: u32 },
    ReviewClosed { review_id: String, approved: bool },
    /// Background job state (diagnostics, project scripts).
    Job { job_id: String, kind: String, title: String, state: String, last_signal: Option<String> },
    /// A piece of a streamed conversation reply (speak complete clauses).
    ReplyChunk { turn_id: String, text: String },
    /// Proactive notice: what changed, from which job/rule, and when.
    Notify { title: String, body: String, job_id: Option<String>, rule: String, measured_at: String },
    /// File search results (paths and modified dates) for the UI.
    Files { items: Vec<crate::files::FileHitView> },
    /// Numbers or grid to draw over one window (physical pixels). `window`
    /// None = hide. The overlay is click-through and never takes focus.
    /// `hwnd` is the target window: the layer sits directly above it in Z
    /// order (not topmost), so windows in front of the target cover it too.
    Marks { app: Option<String>, hwnd: Option<isize>, window: Option<crate::adapters::Rect>, marks: Vec<crate::marks::MarkView>, grid: Option<crate::adapters::Rect> },
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub task_id: Option<String>,
    pub state: Option<TaskState>,
    pub label: Option<&'static str>,
    pub kind: ReplyKind,
    pub reply: String,
    pub intent: Intent,
    /// Command received -> plan shown (acknowledgement), ms.
    pub ack_ms: Option<u128>,
    pub duration_ms: u128,
    /// A conversation reply (no tool ran).
    #[serde(default)]
    pub conversation: bool,
    /// Streaming turn id when the reply was streamed as `ReplyChunk`s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StopReport {
    pub cancelled_tasks: usize,
    pub approvals_invalidated: usize,
    pub broker_cancel_us: u128,
    pub committed: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct BrokerConfig {
    /// SQLite path; None = in-memory (tests).
    pub db_path: Option<PathBuf>,
}

pub(crate) struct DictationSession {
    identity: Identity,
    editor_ref: String,
    /// Exactly what ZENO last verified in the note.
    text: String,
}

pub(crate) struct LiveTask {
    pub(crate) cancel: CancelToken,
    revision: u32,
    pub(crate) summary: String,
}

pub struct Broker {
    pub(crate) registry: Registry,
    pub(crate) policy: Mutex<Policy>,
    pub(crate) approvals: Mutex<ApprovalBook>,
    pub(crate) targets: Mutex<TargetRegistry>,
    pub(crate) store: Mutex<Store>,
    pub(crate) notepad: Arc<dyn NotepadAdapter>,
    pub(crate) window: Arc<dyn WindowAdapter>,
    pub(crate) lease: ForegroundLease,
    pub(crate) stop: Arc<StopSwitch>,
    pub(crate) paused: AtomicBool,
    pub(crate) live: Mutex<HashMap<String, LiveTask>>,
    pub(crate) committed: Mutex<HashMap<String, Vec<String>>>,
    /// The document read last and the page shown (for "it" / "next page").
    pub(crate) last_doc: Mutex<Option<(PathBuf, usize)>>,
    /// Loaded plugins and where they live (`<data>/plugins`).
    pub(crate) plugins: Mutex<Vec<crate::plugins::Plugin>>,
    pub(crate) plugin_dir: Option<PathBuf>,
    /// Language to reply in for the request being handled (how the user spoke,
    /// a session choice or the preference).
    pub(crate) reply_lang: Mutex<crate::concepts::SpokenLang>,
    /// The last reply built from facts, with its text: "explain that in
    /// Tamil" re-renders the same facts instead of translating words.
    pub(crate) last_render: Mutex<Option<(crate::desktop_exec::Render, String)>>,
    /// ZENO's automation browser worker, if available on this PC.
    pub(crate) browser_fn: Mutex<Option<crate::browser::BrowserFn>>,
    /// The last page was opened in ZENO's own browser ("find … on this page").
    pub(crate) auto_browser_last: std::sync::atomic::AtomicBool,
    /// Secret lookup (Windows Credential Manager) for connector passwords and feeds.
    pub(crate) secrets: Mutex<Option<crate::llm::KeyFn>>,
    pub(crate) calendar_cache: Mutex<Option<(Instant, String)>>,
    pub(crate) mail_cache: Mutex<Vec<crate::email::Mail>>,
    pub(crate) meeting_fired: Mutex<std::collections::HashSet<String>>,
    pub(crate) sink: EventSink,
    pub(crate) session_id: u32,
    pub(crate) automation_enabled: AtomicBool,
    pub(crate) recovery: RecoveryReport,
    pub(crate) dictation: Mutex<Option<DictationSession>>,
    pub(crate) desktop: Arc<dyn DesktopAdapter>,
    /// Trusted reviews waiting for the user's decision in ZENO's own window.
    pub(crate) reviews: Mutex<HashMap<String, crate::desktop_exec::PendingReview>>,
    /// step_id -> approval id issued by the trusted review, consumed once.
    pub(crate) granted_reviews: Mutex<HashMap<String, String>>,
    pub(crate) jobs: Mutex<HashMap<String, Arc<crate::jobs::Job>>>,
    pub(crate) undo: Mutex<Vec<crate::desktop_exec::UndoEntry>>,
    pub(crate) file_results: Mutex<Vec<crate::files::FileHit>>,
    /// Numbers shown on screen ("Show numbers"), bound to one window layout.
    pub(crate) marks: Mutex<Option<crate::marks::MarkSet>>,
    /// The restricted grid ("Show grid"), bound to one window.
    pub(crate) grid: Mutex<Option<crate::marks::Grid>>,
    pub(crate) self_ref: Mutex<std::sync::Weak<Broker>>,
    /// Opt-in alert rules' state (consecutive readings, cooldowns).
    pub(crate) alerts: Mutex<crate::proactive::AlertEngine>,
    /// Optional model fallback (set by the desktop shell); None = local only.
    pub(crate) planner: Mutex<Option<crate::reasoning::PlannerFn>>,
    /// Optional conversation model (streaming); None = offline notices.
    pub(crate) chat: Mutex<Option<crate::dialogue::ChatFn>>,
    /// Short-term conversation memory and session language.
    pub(crate) dialogue: Mutex<crate::dialogue::DialogueState>,
    /// Message draft of this session (never sent by ZENO).
    pub(crate) drafts: Mutex<Option<crate::desktop_exec::more::Draft>>,
    /// The last layout step and its window ("use the other window").
    pub(crate) last_layout: Mutex<Option<(crate::actions::Action, Identity)>>,
    /// Number of the newest conversation turn: an older one stops writing.
    pub(crate) talk_turn: Arc<std::sync::atomic::AtomicU64>,
}

pub(crate) type StepErr = (StepStatus, ErrorCode, String);

pub(crate) struct Ctx<'a> {
    pub(crate) task_id: &'a str,
    pub(crate) turn_id: &'a str,
    pub(crate) revision: u32,
    pub(crate) cancel: &'a CancelToken,
    pub(crate) deadline: time::OffsetDateTime,
    pub(crate) confidence: f32,
}

impl Broker {
    pub fn new(
        cfg: BrokerConfig,
        notepad: Arc<dyn NotepadAdapter>,
        window: Arc<dyn WindowAdapter>,
        session_id: u32,
        sink: EventSink,
    ) -> Result<Arc<Self>, String> {
        Self::new_with_desktop(cfg, notepad, window, Arc::new(NoDesktop), session_id, sink)
    }

    pub fn new_with_desktop(
        cfg: BrokerConfig,
        notepad: Arc<dyn NotepadAdapter>,
        window: Arc<dyn WindowAdapter>,
        desktop: Arc<dyn DesktopAdapter>,
        session_id: u32,
        sink: EventSink,
    ) -> Result<Arc<Self>, String> {
        let mut store = match &cfg.db_path {
            Some(p) => Store::open(p),
            None => Store::open_in_memory(),
        }
        .map_err(|e| e.to_string())?;
        let recovery = store.recover_on_start().map_err(|e| e.to_string())?;
        // A verified copy at most a day old, next to the database.
        let _ = store.auto_backup_if_due(24 * 3600);
        let open_report = store.open_report().clone();
        let grants = store.load_grants().map_err(|e| e.to_string())?;
        Ok(Arc::new(Broker {
            registry: Registry::v1(),
            policy: Mutex::new(Policy::new(grants)),
            approvals: Mutex::new(ApprovalBook::default()),
            targets: Mutex::new(TargetRegistry::new(session_id)),
            store: Mutex::new(store),
            notepad,
            window,
            lease: ForegroundLease::default(),
            stop: StopSwitch::new(),
            paused: AtomicBool::new(false),
            live: Mutex::new(HashMap::new()),
            committed: Mutex::new(HashMap::new()),
            last_doc: Mutex::new(None),
            plugins: Mutex::new(Vec::new()),
            plugin_dir: cfg.db_path.as_ref().and_then(|p| p.parent()).map(|d| d.join("plugins")),
            reply_lang: Mutex::new(crate::concepts::SpokenLang::English),
            last_render: Mutex::new(None),
            browser_fn: Mutex::new(None),
            auto_browser_last: Default::default(),
            secrets: Mutex::new(None),
            calendar_cache: Mutex::new(None),
            mail_cache: Mutex::new(Vec::new()),
            meeting_fired: Mutex::new(std::collections::HashSet::new()),
            sink,
            session_id,
            automation_enabled: AtomicBool::new(true),
            recovery,
            dictation: Mutex::new(None),
            desktop,
            reviews: Mutex::new(HashMap::new()),
            granted_reviews: Mutex::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()),
            undo: Mutex::new(Vec::new()),
            file_results: Mutex::new(Vec::new()),
            marks: Mutex::new(None),
            grid: Mutex::new(None),
            self_ref: Mutex::new(std::sync::Weak::new()),
            alerts: Mutex::new(crate::proactive::AlertEngine::new()),
            planner: Mutex::new(None),
            chat: Mutex::new(None),
            dialogue: Mutex::new(crate::dialogue::DialogueState::default()),
            drafts: Mutex::new(None),
            last_layout: Mutex::new(None),
            talk_turn: Arc::default(),
        }))
        .map(|b: Arc<Broker>| {
            *b.self_ref.lock() = Arc::downgrade(&b);
            // Apps found on this PC's Start menu last time (instant, cached).
            b.load_discovered_apps();
            b.reload_plugins();
            if open_report.damaged.is_some() {
                let kept = open_report.moved_aside.first().cloned().unwrap_or_default();
                let body = match &open_report.restored_from {
                    Some(from) => format!("ZENO's database was damaged, so the newest verified backup was restored ({from}). Look through Permissions: changes made after that backup are not in it. The damaged file is kept: {kept}."),
                    None => format!("ZENO's database was damaged and there was no backup, so ZENO started new and nothing is allowed until you choose it. The damaged file is kept: {kept}."),
                };
                b.record_notice("database", None, "Saved data was damaged", &body, "database check at start", false, None);
            } else if let Some(from) = &open_report.restored_from {
                b.record_notice(
                    "database",
                    None,
                    "Saved settings restored",
                    &format!("ZENO's database was missing or empty, so the newest verified backup was restored ({from}). Nothing was deleted; replaced files were kept beside it."),
                    "database check at start",
                    false,
                    None,
                );
            } else if !open_report.moved_aside.is_empty() {
                b.record_notice("database", None, "Database files kept aside", "An empty or unmatched database file was found and kept aside; ZENO started with a new database.", "database check at start", false, None);
            }
            if cfg.db_path.is_some() {
                Self::start_proactive(Arc::downgrade(&b));
            }
            b
        })
    }

    /// Background ticker for reminders and opt-in alerts (2 s). Holds only a
    /// weak reference: it ends when the broker is dropped. Notices never act.
    fn start_proactive(me: std::sync::Weak<Broker>) {
        let _ = std::thread::Builder::new().name("zeno-proactive".into()).spawn(move || {
            let mut last_sample: Option<Instant> = None;
            let mut last_ckpt = Instant::now();
            let mut last_backup = Instant::now();
            let mut last_meeting = Instant::now() - Duration::from_secs(55);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Some(b) = me.upgrade() else { return };
                b.proactive_tick(&mut last_sample);
                b.schedule_tick();
                if last_meeting.elapsed() >= Duration::from_secs(60) {
                    last_meeting = Instant::now();
                    b.meeting_tick();
                }
                // Keep the main file current and a daily verified copy.
                if last_ckpt.elapsed() >= Duration::from_secs(60) {
                    last_ckpt = Instant::now();
                    b.store.lock().checkpoint();
                }
                if last_backup.elapsed() >= Duration::from_secs(3600) {
                    last_backup = Instant::now();
                    let _ = b.store.lock().auto_backup_if_due(24 * 3600);
                }
            }
        });
    }

    /// Run one proactive tick now (tests and the CLI).
    pub fn tick_proactive(&self) {
        let mut none = None;
        self.proactive_tick(&mut none);
    }

    pub fn alerts(&self) -> crate::proactive::AlertConfig {
        self.alert_config()
    }

    pub fn notifications(&self, limit: usize) -> Vec<crate::store::NotificationRow> {
        self.store.lock().list_notifications(limit).unwrap_or_default()
    }

    pub fn mark_notifications_read(&self) -> usize {
        self.store.lock().mark_notifications_read().unwrap_or(0)
    }

    pub fn clear_notifications(&self) -> usize {
        self.store.lock().clear_notifications().unwrap_or(0)
    }

    pub fn reminders(&self, pending_only: bool) -> Vec<crate::store::ReminderRow> {
        self.store.lock().list_reminders(pending_only, 200).unwrap_or_default()
    }

    /// Create a reminder from the trusted UI at an exact time (RFC 3339).
    pub fn create_reminder_at(&self, text: &str, due_rfc3339: &str) -> Result<crate::store::ReminderRow, String> {
        let text: String = text.trim().chars().take(200).collect();
        if text.is_empty() {
            return Err("the reminder needs some text".into());
        }
        let due = crate::ids::parse_rfc3339(due_rfc3339).ok_or("invalid time")?;
        let pending: Vec<(String, time::OffsetDateTime)> = self.reminders(true).into_iter().filter_map(|r| crate::ids::parse_rfc3339(&r.due_at).map(|d| (r.text, d))).collect();
        if crate::reminders::is_duplicate(&text, due, &pending) {
            return Err("you already have that reminder at that time".into());
        }
        let id = crate::ids::new_id("rem");
        let due_s = crate::ids::rfc3339(due);
        self.store.lock().insert_reminder(&id, &text, &due_s).map_err(|e| e.to_string())?;
        self.reminders(true).into_iter().find(|r| r.id == id).ok_or_else(|| "the reminder didn't read back".to_string())
    }

    /// Cancel one reminder from the trusted UI.
    pub fn cancel_reminder(&self, id: &str) -> bool {
        self.store.lock().settle_reminder(id, "cancelled").unwrap_or(false)
    }

    pub fn device_status(&self) -> Result<crate::adapters::desktop::DeviceStatus, String> {
        self.desktop.devices().map_err(|e| e.to_string())
    }

    pub fn system_snapshot(&self, sample_ms: u64) -> Result<crate::adapters::desktop::SystemSnapshot, String> {
        self.desktop.system_snapshot(sample_ms.clamp(200, 5000), &CancelToken::detached()).map_err(|e| e.to_string())
    }

    // ------------------------------------------------------------------
    // Public API
    // ------------------------------------------------------------------

    pub fn recovery_report(&self) -> RecoveryReport {
        self.recovery.clone()
    }

    /// Database integrity, sizes, backups and what opening it involved.
    pub fn db_health(&self) -> serde_json::Value {
        self.store.lock().health()
    }

    /// Write a verified manual backup now.
    pub fn db_backup_now(&self) -> Result<crate::store::BackupInfo, String> {
        let s = self.store.lock();
        s.checkpoint();
        s.backup_now("manual").map_err(|e| e.to_string())
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn grants(&self) -> Vec<Grant> {
        self.policy.lock().grants().to_vec()
    }

    /// Change a grant. Only called from the trusted Permissions UI.
    /// Known connector scopes (system-wide capabilities without a window).
    pub const CONNECTORS: &'static [&'static str] = &["audio", "media", "display", "system", "screen_reading", "clipboard", "devices", "power", "calendar", "email"];

    /// Normalise a grant value: canonical folder path, bare host for sites,
    /// known connector or catalog app id. Unknown values fail closed.
    pub fn normalize_scope(scope_kind: &str, scope_value: &str) -> Result<String, String> {
        let v = scope_value.trim();
        if v.is_empty() || v.len() > 260 {
            return Err("invalid grant scope".into());
        }
        match scope_kind {
            "app" => {
                let id = v.to_ascii_lowercase();
                crate::adapters::desktop::app_by_id(&id).map(|_| id).ok_or_else(|| format!("\"{v}\" is not an approved app"))
            }
            "connector" => {
                let id = v.to_ascii_lowercase();
                if Self::CONNECTORS.contains(&id.as_str()) {
                    Ok(id)
                } else {
                    Err(format!("unknown connector \"{v}\""))
                }
            }
            "folder" => crate::files::folder_key(std::path::Path::new(v)).ok_or_else(|| format!("the folder \"{v}\" doesn't exist")),
            "site" => {
                let h = v.trim_start_matches("https://").trim_start_matches("http://").split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
                let h = h.trim_start_matches("www.").to_string();
                if h.contains('.') && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
                    Ok(h)
                } else {
                    Err(format!("\"{v}\" is not a site address"))
                }
            }
            _ => Err("invalid grant scope".into()),
        }
    }

    /// Change a grant. Only called from the trusted Permissions UI: what the
    /// owner removes by hand stays removed, whatever a preset would add.
    pub fn set_grant(&self, scope_kind: &str, scope_value: &str, allow: bool) -> Result<(), String> {
        let value = Self::normalize_scope(scope_kind, scope_value).unwrap_or_else(|_| scope_value.trim().to_ascii_lowercase());
        let had = self.grants().iter().any(|g| g.scope_kind == scope_kind && g.scope_value == value);
        self.change_grant(scope_kind, scope_value, allow)?;
        if allow || had {
            self.note_manual_grant(scope_kind, &value, allow);
        }
        Ok(())
    }

    pub(crate) fn change_grant(&self, scope_kind: &str, scope_value: &str, allow: bool) -> Result<(), String> {
        let value = match Self::normalize_scope(scope_kind, scope_value) {
            Ok(v) => v,
            // Revoking a folder that no longer exists must still work.
            Err(_) if !allow => scope_value.trim().to_ascii_lowercase(),
            Err(e) => return Err(e),
        };
        if allow {
            let g = Grant { id: ids::new_id("grant"), scope_kind: scope_kind.into(), scope_value: value, expires_at: None };
            self.store.lock().upsert_grant(&g).map_err(|e| e.to_string())?;
            self.policy.lock().add(g);
        } else {
            self.store.lock().delete_grant(scope_kind, &value).map_err(|e| e.to_string())?;
            self.policy.lock().revoke(scope_kind, &value);
            // Revoking a grant invalidates pending approvals and reviews.
            self.approvals.lock().invalidate_all();
            self.deny_all_reviews();
        }
        Ok(())
    }

    pub fn list_tasks(&self, limit: usize) -> Vec<TaskRow> {
        self.store.lock().list_tasks(limit).unwrap_or_default()
    }

    pub fn task_steps(&self, task_id: &str) -> Vec<StepRow> {
        self.store.lock().list_steps(task_id).unwrap_or_default()
    }

    pub fn clear_history(&self) -> Result<usize, String> {
        self.store.lock().clear_history().map_err(|e| e.to_string())
    }

    pub fn preferences(&self) -> Vec<(String, String)> {
        self.store.lock().list_prefs().unwrap_or_default()
    }

    pub fn set_preference(&self, key: &str, value: &str) -> Result<(), String> {
        const ALLOWED: &[&str] = &[
            "reply_style",
            "preferred_name",
            "language",
            "language_lock",
            "followups_enabled",
            "stop_shortcut",
            "talk_shortcut",
            "reduced_motion",
            "theme",
            "quiet_hours",
            "microphone",
            "vocabulary",
            "hands_free",
            "end_of_speech_ms",
            "voice_name",
            "overlay",
            "project_aliases",
            "browser",
            "search_site",
            "notifications",
            "memory_enabled",
            "ai_provider",
            "ai_model",
            "ai_endpoint",
            "ai_cloud_consent",
            "response_speed",
            "voice_volume",
            "launch_on_startup",
            "setup_done",
            "contacts",
            "reply_language",
            // Not "everyday_controls": only the owner's confirmation turns it on.
            "everyday_exclusions",
            "overlay_position",
            "email_host",
            "email_port",
            "email_user",
            "calendar_file",
            "meeting_alerts",
        ];
        // Structured values (aliases, vocabulary) may be longer than a word.
        let max = if matches!(key, "project_aliases" | "vocabulary" | "contacts" | "everyday_exclusions") { 8000 } else if key == "overlay_position" { 2000 } else { 200 };
        if !ALLOWED.contains(&key) || value.len() > max {
            return Err("unknown or invalid preference".into());
        }
        if Self::PERSONAL.contains(&key) && !value.is_empty() && self.memory_disabled() {
            return Err("memory is turned off; turn it on in Settings > Memory to save this".into());
        }
        if key == "memory_enabled" && value == "off" {
            self.forget_personal();
        }
        let merged = if key == "everyday_exclusions" { Some(self.merge_exclusions(value)?) } else { None };
        let value = merged.as_deref().unwrap_or(value);
        self.store.lock().set_pref(key, value).map_err(|e| e.to_string())
    }

    /// Long-term personal memory (inspectable, exportable, removable).
    pub const PERSONAL: &'static [&'static str] = &["preferred_name", "project_aliases", "vocabulary", "voice_name", "folder_use", "about_me"];

    pub fn memory_disabled(&self) -> bool {
        self.store.lock().get_pref("memory_enabled").ok().flatten().as_deref() == Some("off")
    }

    /// Remove one remembered preference (Settings > Memory).
    pub fn forget_preference(&self, key: &str) -> Result<bool, String> {
        let known = Self::PERSONAL.contains(&key) || key == "alerts";
        if !known {
            return Err("only personal memory entries can be removed here".into());
        }
        self.store.lock().delete_pref(key).map_err(|e| e.to_string())
    }

    fn forget_personal(&self) {
        let st = self.store.lock();
        for k in Self::PERSONAL {
            let _ = st.delete_pref(k);
        }
    }

    /// "Clear memory": personal preferences, task history and notifications.
    /// Grants, routines and reminders stay (they are explicit settings).
    pub fn clear_memory(&self) -> Result<usize, String> {
        self.forget_personal();
        let n = self.store.lock().clear_history().map_err(|e| e.to_string())?;
        let _ = self.store.lock().clear_notifications();
        self.targets.lock().clear();
        Ok(n)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn automation_enabled(&self) -> bool {
        self.automation_enabled.load(Ordering::SeqCst)
    }

    /// If the global stop shortcut cannot be registered, automation is
    /// disabled until it is fixed (SOP section 11, emergency stop).
    pub fn set_automation_enabled(&self, enabled: bool, reason: Option<String>) {
        self.automation_enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.stop_all();
        }
        (self.sink)(BrokerEvent::AutomationEnabled { enabled, reason });
    }

    pub fn running_tasks(&self) -> Vec<(String, String)> {
        self.live.lock().iter().map(|(k, v)| (k.clone(), v.summary.clone())).collect()
    }

    /// Emergency stop: cancel the queue, invalidate approvals, report any
    /// committed changes. Never promises that stopping reverses them.
    pub fn stop_all(&self) -> StopReport {
        let t0 = Instant::now();
        self.stop.stop_all();
        self.clear_marks();
        let cancelled_tasks = {
            let live = self.live.lock();
            for t in live.values() {
                t.cancel.cancel();
            }
            live.len()
        };
        let broker_cancel_us = t0.elapsed().as_micros();
        let approvals_invalidated = self.approvals.lock().invalidate_all();
        self.paused.store(false, Ordering::SeqCst);
        let committed: Vec<String> = {
            let live_ids: Vec<String> = self.live.lock().keys().cloned().collect();
            let c = self.committed.lock();
            live_ids.iter().flat_map(|id| c.get(id).cloned().unwrap_or_default()).collect()
        };
        self.end_dictation_quiet();
        let denied_reviews = self.deny_all_reviews();
        self.granted_reviews.lock().clear();
        let stopped_jobs = self.stop_all_jobs();
        let mut committed = committed;
        committed.extend(stopped_jobs);
        let approvals_invalidated = approvals_invalidated + denied_reviews;
        let report = StopReport { cancelled_tasks, approvals_invalidated, broker_cancel_us, committed: committed.clone() };
        (self.sink)(BrokerEvent::Stopped { cancelled_tasks, approvals_invalidated, broker_cancel_us, committed });
        report
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        (self.sink)(BrokerEvent::Paused { paused: true });
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        (self.sink)(BrokerEvent::Paused { paused: false });
    }

    pub fn forget_session(&self) {
        self.targets.lock().clear();
        self.end_dictation_quiet();
    }

    pub fn dictation_active(&self) -> bool {
        self.dictation.lock().is_some()
    }

    fn end_dictation_quiet(&self) -> bool {
        let was = self.dictation.lock().take().is_some();
        if was {
            (self.sink)(BrokerEvent::Dictation { active: false, document: None });
        }
        was
    }

    /// End dictation from the trusted UI button or "Zeno, end dictation".
    pub fn end_dictation(&self) -> Outcome {
        let t0 = Instant::now();
        let intent = parser::parse("end dictation", Source::Typed);
        let reply = if self.end_dictation_quiet() {
            "Dictation ended. The note is still unsaved."
        } else {
            "Dictation wasn't on."
        };
        self.simple(intent, ReplyKind::Info, reply.into(), t0)
    }

    /// Dictation input: `text` is literal data. Only the reserved phrases
    /// "Zeno, end dictation" and "Zeno, stop" (with the wake word) leave the
    /// text mode; everything else, including "delete the file.", is typed.
    pub fn dictate(&self, text: &str, source: Source) -> Outcome {
        let t0 = Instant::now();
        if let Some(rest) = parser::split_wake(text) {
            let n = rest.to_ascii_lowercase();
            let n = n.trim_end_matches(['.', '!', ',']).trim();
            if matches!(n, "end dictation" | "stop dictation" | "finish dictation") {
                return self.end_dictation();
            }
            if parser::is_reserved_stop(text).is_some() {
                let intent = parser::parse(text, source);
                return self.control(intent, t0);
            }
        }
        let mut intent = parser::parse("start dictation", source);
        intent.kind = IntentKind::NotepadType;
        intent.text = Some(text.to_string());
        let (identity, editor_ref, before) = match &*self.dictation.lock() {
            Some(d) => (d.identity.clone(), d.editor_ref.clone(), d.text.clone()),
            None => return self.simple(intent, ReplyKind::Info, "Dictation isn't on. Say \"start dictation\" first.".into(), t0),
        };
        let piece = text.trim();
        if piece.is_empty() {
            return self.simple(intent, ReplyKind::Info, String::new(), t0);
        }
        let sep = if before.is_empty() || before.ends_with(char::is_whitespace) { "" } else { " " };
        let add = format!("{sep}{piece}");
        let expected = format!("{before}{add}");
        let (task_id, cancel) = self.begin_task(&format!("Dictation: {} characters", piece.chars().count()), source);
        let turn_id = ids::turn_id();
        let ctx = Ctx {
            task_id: &task_id,
            turn_id: &turn_id,
            revision: 1,
            cancel: &cancel,
            deadline: ids::now() + time::Duration::seconds(TASK_DEADLINE_SECS),
            confidence: 1.0,
        };
        let mut args = Map::new();
        args.insert("text".into(), json!(add));
        let p = self.proposal(&ctx, "notepad.append_literal_text", Some(editor_ref), args, Expected { text_equals: Some(expected.clone()), ..Default::default() }, vec![]);
        (self.sink)(BrokerEvent::Plan {
            task_id: task_id.clone(),
            revision: 1,
            steps: vec![PlanStep { ordinal: 1, step_id: p.step_id.clone(), tool: p.tool.clone(), summary: format!("Type {} characters literally and read the note back", piece.chars().count()) }],
        });
        let ack = Some(t0.elapsed().as_millis());
        let Some(_lease) = self.acquire_lease(&task_id, &cancel) else {
            return self.finish(&task_id, TaskState::Failed, ReplyKind::Refusal, "Another task is using the keyboard. Nothing was typed.".into(), intent, ack, t0);
        };
        self.set_state(&task_id, TaskState::Executing, 1);
        let notepad = self.notepad.clone();
        let r = self.exec_step(&ctx, 1, &p, true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let method = notepad.append_literal_text(&id, &before, &add, &cancel).map_err(|e| match e {
                AdapterError::Stale => (StepStatus::Refused, ErrorCode::TargetStale, "the note changed since my last check, so I typed nothing".to_string()),
                other => Self::adapter_err(other),
            })?;
            let actual = match notepad.read_text(&id) {
                Ok(a) => a.replace("\r\n", "\n").replace('\r', "\n"),
                Err(e) => return Ok((StepStatus::Unverified, format!("appended once via {method:?}; could not read back ({e})"), None)),
            };
            match compare_exact(&expected.replace("\r\n", "\n"), &actual) {
                Ok(()) => Ok((StepStatus::Verified, format!("appended {} characters once; read-back matches", add.chars().count()), None)),
                Err(d) => Ok((StepStatus::Unverified, "read-back differs".into(), Some(d))),
            }
        });
        let _ = identity;
        match r.status {
            StepStatus::Verified => {
                if let Some(d) = self.dictation.lock().as_mut() {
                    d.text = expected;
                }
                self.finish(&task_id, TaskState::Succeeded, ReplyKind::Result, String::new(), intent, ack, t0)
            }
            StepStatus::Unverified => {
                // Unknown state: leave dictation so nothing is appended blindly.
                self.end_dictation_quiet();
                self.finish(&task_id, TaskState::Unverified, ReplyKind::Result, "I'm not sure the last words were typed correctly, so I ended dictation. Please check the note.".into(), intent, ack, t0)
            }
            StepStatus::Cancelled => self.finish(&task_id, TaskState::Cancelled, ReplyKind::Result, "Cancelled. Nothing more was typed.".into(), intent, ack, t0),
            _ => {
                self.end_dictation_quiet();
                self.finish(&task_id, TaskState::Failed, ReplyKind::Result, format!("Dictation stopped: {}.", r.observation), intent, ack, t0)
            }
        }
    }

    /// "Start dictation": a fresh, verified empty note becomes the target.
    fn start_dictation(&self, intent: Intent, t0: Instant) -> Outcome {
        if self.dictation_active() {
            return self.simple(intent, ReplyKind::Info, "Dictation is already on. Say \"Zeno, end dictation\" to finish.".into(), t0);
        }
        let out = self.run_notepad(intent.clone(), None, t0);
        if out.state != Some(TaskState::Succeeded) {
            return out;
        }
        let Some(task_id) = out.task_id.clone() else { return out };
        let binding = {
            let tr = self.targets.lock();
            tr.find_for_task(&task_id, TargetKind::Editor).map(|(r, b)| (r, b.identity.clone()))
        };
        let Some((editor_ref, identity)) = binding else { return out };
        let doc = identity.document.clone();
        *self.dictation.lock() = Some(DictationSession { identity, editor_ref, text: String::new() });
        (self.sink)(BrokerEvent::Dictation { active: true, document: Some(doc) });
        let reply = "Dictation is on. I'll type what you say, word for word, into the new note. Say \"Zeno, end dictation\" to finish.".to_string();
        (self.sink)(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text: reply.clone() });
        Outcome { reply, ..out }
    }

    /// Entry point for a typed or transcribed command. Blocking: run it on a
    /// worker thread. Controls (stop/pause) may be sent concurrently.
    pub fn handle(&self, input: &str, source: Source) -> Outcome {
        let t0 = Instant::now();
        crate::cancel::request_arrived(&self.stop);
        // "Meanwhile open my project": the work already running continues;
        // the rest is the request.
        let cleaned = crate::parser::strip_discourse(input);
        let input = cleaned.as_str();
        *self.reply_lang.lock() = self.answer_lang(input);
        // Reserved stop phrase is detected locally before any planning.
        if let Some(c) = parser::is_reserved_stop(input) {
            let mut intent = parser::parse(input, source);
            intent.kind = IntentKind::Control;
            intent.control = Some(c);
            return self.control(intent, t0);
        }
        // An enabled plugin's own phrase (never one ZENO already understands).
        if let Some(o) = self.try_plugin(input, source, t0) {
            return o;
        }
        // A routine the owner saved under this exact name wins over anything
        // the words could mean otherwise ("start gaming mode").
        if let Some(name) = crate::actions::routine_asked_for(input) {
            if self.store.lock().list_routines().unwrap_or_default().iter().any(|r| r.name.eq_ignore_ascii_case(&name)) {
                let run = vec![crate::actions::Action::RunRoutine { name }];
                let o = self.run_actions(crate::parser::desktop_intent(source, run.clone()), run, t0, None);
                self.remember_exchange(input, &o.reply, o.task_id.is_some());
                return o;
            }
        }
        if let Some(o) = self.route_first(input, source, t0) {
            return o;
        }
        let intent = parser::parse(input, source);
        if intent.kind == IntentKind::Unknown {
            return self.route_last(input, intent, t0);
        }
        let o = self.handle_intent(intent, t0);
        self.remember_exchange(input, &o.reply, o.task_id.is_some());
        o
    }

    /// Install (or remove) the optional conversation model.
    pub fn set_chat(&self, f: Option<crate::dialogue::ChatFn>) {
        *self.chat.lock() = f;
    }

    /// Conversation memory for the UI ("What do you remember?").
    pub fn conversation(&self) -> Vec<crate::dialogue::Turn> {
        self.dialogue.lock().turns.iter().cloned().collect()
    }

    /// Install (or remove) the optional model planner.
    pub fn set_planner(&self, f: Option<crate::reasoning::PlannerFn>) {
        *self.planner.lock() = f;
    }

    pub fn handle_intent(&self, intent: Intent, t0: Instant) -> Outcome {
        match intent.kind {
            IntentKind::Control => self.control(intent, t0),
            IntentKind::NotepadType => {
                let text = intent.text.clone().unwrap_or_default();
                self.run_notepad(intent, Some(text), t0)
            }
            IntentKind::AppLaunch => match intent.app.as_deref() {
                Some("notepad") => self.run_notepad(intent, None, t0),
                Some(other) => {
                    let actions = vec![crate::actions::Action::OpenApp { app: other.to_string() }];
                    self.run_actions(intent, actions, t0, None)
                }
                None => self.simple(intent, ReplyKind::Clarify, "Which app should I open?".into(), t0),
            },
            IntentKind::WindowMove if intent.app.as_deref() == Some("this") => {
                let left = intent.direction == Some(Direction::Left);
                let actions = vec![crate::actions::Action::Snap { target: crate::actions::Target::This, left }];
                self.run_actions(intent, actions, t0, None)
            }
            IntentKind::WindowMove => self.run_window_move(intent, t0),
            IntentKind::QueryStatus => {
                let mut running = self.running_tasks();
                // Background jobs and watchers are ZENO's work too; open
                // documents are not.
                running.extend(self.jobs.lock().values().filter(|j| j.running()).map(|j| (j.id.clone(), j.title.clone())));
                let off = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
                let pending = self.reminders(true);
                let act = crate::nlg::Activity {
                    running: running.iter().map(|(_, s)| s.clone()).collect(),
                    last_task: self.list_tasks(1).first().map(|t| (t.summary.clone(), status_label(TaskState::parse(&t.state).unwrap_or(TaskState::Unverified)).to_string())),
                    pending_reminders: pending.len(),
                    next_reminder: pending.first().and_then(|r| ids::parse_rfc3339(&r.due_at).map(|d| {
                        let l = d.to_offset(off);
                        (format!("{:02}:{:02}", l.hour(), l.minute()), r.text.clone())
                    })),
                };
                let lang = *self.reply_lang.lock();
                let reply = crate::nlg::activity(&act, lang, crate::nlg::seed());
                *self.last_render.lock() = Some((crate::desktop_exec::Render::Activity(act), reply.clone()));
                let mut o = self.simple(intent, ReplyKind::Info, reply, t0);
                o.conversation = true;
                o
            }
            IntentKind::Desktop => {
                let actions = intent.actions.clone().unwrap_or_default();
                self.run_actions(intent, actions, t0, None)
            }
            IntentKind::DictationStart => self.start_dictation(intent, t0),
            IntentKind::DictationEnd => self.end_dictation(),
            IntentKind::Unknown => {
                let q = intent.clarification.clone().unwrap_or_else(|| "Can you rephrase that?".into());
                self.simple(intent, ReplyKind::Clarify, q, t0)
            }
        }
    }

    // ------------------------------------------------------------------
    // Internals
    // ------------------------------------------------------------------

    pub(crate) fn simple(&self, intent: Intent, kind: ReplyKind, reply: String, t0: Instant) -> Outcome {
        if !reply.is_empty() {
            (self.sink)(BrokerEvent::Reply { task_id: None, kind, text: reply.clone() });
        }
        Outcome {
            task_id: None,
            state: None,
            label: None,
            kind,
            reply,
            intent,
            ack_ms: Some(t0.elapsed().as_millis()),
            duration_ms: t0.elapsed().as_millis(),
            conversation: false,
            turn_id: None,
        }
    }

    fn control(&self, intent: Intent, t0: Instant) -> Outcome {
        let reply = match intent.control {
            Some(ControlWord::Stop) | Some(ControlWord::StopEverything) | Some(ControlWord::Cancel) => {
                let r = self.stop_all();
                let mut s = if r.cancelled_tasks == 0 {
                    "Stopped. Nothing was running.".to_string()
                } else {
                    format!("Stopped {} task{}.", r.cancelled_tasks, if r.cancelled_tasks == 1 { "" } else { "s" })
                };
                if !r.committed.is_empty() {
                    s.push_str(&format!(" Already done and not reversed: {}.", r.committed.join("; ")));
                }
                s
            }
            Some(ControlWord::Quiet) => {
                (self.sink)(BrokerEvent::Quiet);
                String::new()
            }
            Some(ControlWord::Pause) => {
                self.pause();
                "Paused. No new steps will start. Say \"resume\" to continue.".into()
            }
            Some(ControlWord::Resume) => {
                self.resume();
                "Resuming. I'll recheck targets and permissions first.".into()
            }
            Some(ControlWord::ForgetSession) => {
                self.forget_session();
                "Done. I've forgotten the windows and documents from this session.".into()
            }
            None => "Okay.".into(),
        };
        if !reply.is_empty() {
            (self.sink)(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text: reply.clone() });
        }
        Outcome {
            task_id: None,
            state: None,
            label: None,
            kind: ReplyKind::Info,
            reply,
            intent,
            ack_ms: Some(t0.elapsed().as_millis()),
            duration_ms: t0.elapsed().as_millis(),
            conversation: false,
            turn_id: None,
        }
    }

    pub(crate) fn set_state(&self, task_id: &str, state: TaskState, revision: u32) {
        let res = self.store.lock().transition(task_id, state);
        if let Err(e) = res {
            eprintln!("[zeno-broker] state transition rejected: {e}");
            return;
        }
        (self.sink)(BrokerEvent::TaskState { task_id: task_id.into(), state, label: status_label(state), revision });
    }

    pub(crate) fn commit_note(&self, task_id: &str, what: String) {
        self.committed.lock().entry(task_id.to_string()).or_default().push(what);
    }

    pub(crate) fn proposal(&self, ctx: &Ctx, tool: &str, target: Option<String>, args: Map<String, Value>, expected: Expected, depends_on: Vec<String>) -> Proposal {
        Proposal {
            schema_version: SCHEMA_VERSION.into(),
            task_id: ctx.task_id.into(),
            turn_id: ctx.turn_id.into(),
            revision: ctx.revision,
            step_id: ids::step_id(),
            depends_on,
            tool: tool.into(),
            target_ref: target,
            args,
            expected,
            deadline: ids::rfc3339(ctx.deadline),
        }
    }

    pub(crate) fn scope_for(&self, spec: &ToolSpec, target: Option<&Identity>, args: &Map<String, Value>) -> Scope {
        use crate::registry::{SCOPE_ARG, SCOPE_TARGET};
        let arg = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
        match (&spec.scope, target) {
            // Window tools are scoped to the app that owns the window.
            (_, Some(id)) if spec.name.starts_with("window.") => Scope::App(id.app.clone()),
            (Scope::App(s), Some(id)) if s == SCOPE_TARGET => Scope::App(id.app.clone()),
            (Scope::App(s), _) if s == SCOPE_ARG => Scope::App(arg("app")),
            (Scope::Folder(s), _) if s == SCOPE_ARG => Scope::Folder(arg("folder")),
            (Scope::Site(s), _) if s == SCOPE_ARG => Scope::Site(arg("site")),
            (s, _) => s.clone(),
        }
    }

    /// Authorise a proposal: registry shape + policy decision.
    pub(crate) fn authorize(&self, p: &Proposal, confidence: f32, target: Option<&Identity>) -> Result<(), (ReplyKind, ErrorCode, String)> {
        let spec = self
            .registry
            .validate(p)
            .map_err(|(c, m)| (ReplyKind::Refusal, c, m))?;
        if !spec.adapter_available {
            return Err((ReplyKind::Refusal, ErrorCode::RejectedByPolicy, format!("{} has no qualified adapter in this build", spec.name)));
        }
        let mut spec_scoped = spec.clone();
        spec_scoped.scope = self.scope_for(spec, target, &p.args);
        match self.policy.lock().decide(&spec_scoped, confidence, ids::now()) {
            Decision::ActWithinGrant => Ok(()),
            Decision::Ask(q) => Err((ReplyKind::Clarify, ErrorCode::InvalidArgument, q)),
            Decision::ReviewLocally(r) => {
                // Only an approval issued by the trusted review for exactly
                // this action, session and revision, unexpired, used once.
                let Some(aid) = self.granted_reviews.lock().remove(&p.step_id) else {
                    return Err((ReplyKind::Refusal, ErrorCode::ApprovalRequired, r));
                };
                let hash = action_hash(&p.tool, p.target_ref.as_deref(), &p.args);
                self.approvals
                    .lock()
                    .consume(&aid, &hash, self.session_id, p.revision, ids::now())
                    .map_err(|e| (ReplyKind::Refusal, ErrorCode::ApprovalRequired, format!("approval not valid: {e}")))
            }
            Decision::HandBack(r) => Err((ReplyKind::Handback, ErrorCode::HandbackRequired, r)),
            Decision::Reject(r) => Err((ReplyKind::Refusal, ErrorCode::NotGranted, r)),
        }
    }

    /// Last-moment checks before dispatch: cancellation, automation enabled,
    /// plan revision, deadline, grant, target identity; waits while paused
    /// and revalidates after resume.
    pub(crate) fn precheck(&self, ctx: &Ctx, p: &Proposal) -> Result<Option<Identity>, StepErr> {
        loop {
            if ctx.cancel.is_cancelled() {
                return Err((StepStatus::Cancelled, ErrorCode::Cancelled, "cancelled before dispatch".into()));
            }
            if !self.paused.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !self.automation_enabled() {
            return Err((StepStatus::Refused, ErrorCode::RejectedByPolicy, "automation is disabled until the stop shortcut works".into()));
        }
        let current_rev = self.live.lock().get(ctx.task_id).map(|t| t.revision).unwrap_or(0);
        if p.revision != current_rev {
            return Err((StepStatus::Skipped, ErrorCode::RevisionSuperseded, "plan revision superseded".into()));
        }
        if ids::now() > ctx.deadline {
            return Err((StepStatus::Failed, ErrorCode::DeadlineExceeded, "task deadline passed".into()));
        }
        let identity = match &p.target_ref {
            None => None,
            Some(r) => {
                let b = self
                    .targets
                    .lock()
                    .get(r)
                    .map(|b| b.clone())
                    .map_err(|e| (StepStatus::Refused, ErrorCode::TargetStale, format!("target reference invalid: {e:?}")))?;
                let alive = match b.kind {
                    TargetKind::Editor => self.notepad.is_alive(&b.identity),
                    TargetKind::Window => self.window.is_alive(&b.identity),
                };
                if !alive {
                    return Err((StepStatus::Refused, ErrorCode::TargetStale, "the target window or document is gone or changed".into()));
                }
                // Agent tools never operate ZENO's own (review/confirmation) UI.
                if b.identity.pid == std::process::id() {
                    return Err((StepStatus::Refused, ErrorCode::RejectedByPolicy, "ZENO never operates its own window".into()));
                }
                if b.identity.session_id != self.session_id {
                    return Err((StepStatus::Refused, ErrorCode::TargetStale, "target belongs to another user session".into()));
                }
                Some(b.identity)
            }
        };
        self.authorize(p, ctx.confidence, identity.as_ref())
            .map_err(|(_, c, m)| (StepStatus::Refused, c, m))?;
        Ok(identity)
    }

    /// Execute one step with persistence, events and an operation intent
    /// record for writes. `f` returns (status, observation, diff).
    pub(crate) fn exec_step<F>(&self, ctx: &Ctx, ordinal: u32, p: &Proposal, is_write: bool, f: F) -> StepResult
    where
        F: FnOnce(Option<Identity>) -> Result<(StepStatus, String, Option<TextDiff>), StepErr>,
    {
        let operation_id = ids::op_id();
        {
            let st = self.store.lock();
            // One spoken step can take several (read, then write): the later
            // ones get their own row, or the write's audit record would have
            // nothing to belong to and be refused.
            for k in 0..50 {
                if st.insert_step(&p.step_id, ctx.task_id, ctx.revision, ordinal + k * 1000, &p.tool).is_ok() {
                    break;
                }
            }
        }
        let outcome = match self.precheck(ctx, p) {
            Err(e) => Err(e),
            Ok(identity) => {
                let mut ok_to_run = true;
                if is_write {
                    let digest = action_hash(&p.tool, p.target_ref.as_deref(), &p.args);
                    if let Err(e) = self.store.lock().record_intent(&operation_id, &p.step_id, &p.tool, &digest) {
                        ok_to_run = false;
                        eprintln!("[zeno-broker] could not persist intent: {e}");
                    }
                }
                if ok_to_run {
                    f(identity)
                } else {
                    Err((StepStatus::Refused, ErrorCode::AdapterError, "could not persist the operation intent; nothing was done".into()))
                }
            }
        };
        let (status, observation, error_code, diff) = match outcome {
            Ok((s, o, d)) => (s, o, None, d),
            Err((s, c, o)) => (s, o, Some(c), None),
        };
        if is_write {
            let resolved = match status {
                StepStatus::Verified => "committed",
                StepStatus::Refused | StepStatus::Cancelled | StepStatus::Skipped => "not_committed",
                _ => "unknown",
            };
            let _ = self.store.lock().resolve_intent(&operation_id, resolved);
        }
        let result = StepResult {
            schema_version: SCHEMA_VERSION.into(),
            task_id: ctx.task_id.into(),
            step_id: p.step_id.clone(),
            operation_id: operation_id.clone(),
            status,
            observation: observation.chars().take(2000).collect(),
            error_code,
            timestamp: ids::now_rfc3339(),
            undo_ref: None,
            diff,
        };
        {
            let st = self.store.lock();
            let status_s = serde_json::to_value(status).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let code_s = error_code.and_then(|c| serde_json::to_value(c).ok()).and_then(|v| v.as_str().map(String::from));
            let _ = st.update_step(&p.step_id, &status_s, code_s.as_deref(), &result.observation, Some(&operation_id));
        }
        (self.sink)(BrokerEvent::Step { task_id: ctx.task_id.into(), ordinal, result: result.clone(), tool: p.tool.clone() });
        result
    }

    pub(crate) fn begin_task(&self, summary: &str, source: Source) -> (String, CancelToken) {
        let task_id = ids::task_id();
        let src = if source == Source::Voice { "voice" } else { "typed" };
        let _ = self.store.lock().insert_task(&task_id, summary, src);
        let cancel = CancelToken::new(self.stop.clone());
        self.live.lock().insert(
            task_id.clone(),
            LiveTask { cancel: cancel.clone(), revision: 1, summary: summary.to_string() },
        );
        (self.sink)(BrokerEvent::TaskState {
            task_id: task_id.clone(),
            state: TaskState::Queued,
            label: status_label(TaskState::Queued),
            revision: 1,
        });
        self.set_state(&task_id, TaskState::Planning, 1);
        (task_id, cancel)
    }

    pub(crate) fn finish(&self, task_id: &str, state: TaskState, kind: ReplyKind, reply: String, intent: Intent, ack: Option<u128>, t0: Instant) -> Outcome {
        self.set_state(task_id, state, 1);
        let _ = self.store.lock().set_result_text(task_id, &reply);
        self.live.lock().remove(task_id);
        self.committed.lock().remove(task_id);
        if !reply.is_empty() {
            (self.sink)(BrokerEvent::Reply { task_id: Some(task_id.into()), kind, text: reply.clone() });
        }
        Outcome {
            task_id: Some(task_id.into()),
            state: Some(state),
            label: Some(status_label(state)),
            kind,
            reply,
            intent,
            ack_ms: ack,
            duration_ms: t0.elapsed().as_millis(),
            conversation: false,
            turn_id: None,
        }
    }

    pub(crate) fn acquire_lease(&self, task_id: &str, cancel: &CancelToken) -> Option<crate::cancel::LeaseGuard<'_>> {
        // What the user asks for goes before scheduled work, and scheduled
        // work can wait longer for its turn.
        let background = crate::cancel::in_background();
        let _waiting = self.lease.wait_in_line(background);
        let until = Instant::now() + if background { Duration::from_secs(120) } else { LEASE_WAIT };
        let mut announced = background;
        loop {
            if let Some(g) = self.lease.try_acquire_as(task_id, background) {
                if announced {
                    self.set_state(task_id, TaskState::Executing, 1);
                }
                return Some(g);
            }
            if cancel.is_cancelled() || Instant::now() > until {
                return None;
            }
            if !announced {
                announced = true;
                (self.sink)(BrokerEvent::Reply {
                    task_id: Some(task_id.into()),
                    kind: ReplyKind::Info,
                    text: "Waiting: another task owns keyboard and mouse input.".into(),
                });
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub(crate) fn adapter_err(e: AdapterError) -> StepErr {
        match e {
            AdapterError::Cancelled => (StepStatus::Cancelled, ErrorCode::Cancelled, e.to_string()),
            AdapterError::NotEmpty => (
                StepStatus::Refused,
                ErrorCode::EditorNotEmpty,
                "the editor already contains text, so I did not type anything".into(),
            ),
            AdapterError::NotFocused => (
                StepStatus::HandedBack,
                ErrorCode::HandbackRequired,
                "that window lost the keyboard before I could type; click into it and ask again".into(),
            ),
            AdapterError::Inaccessible(m) => (StepStatus::HandedBack, ErrorCode::EditorInaccessible, format!("editor not accessible: {m}")),
            AdapterError::Stale => (StepStatus::Refused, ErrorCode::TargetStale, e.to_string()),
            AdapterError::Partial { .. } => (StepStatus::Unverified, ErrorCode::AdapterError, e.to_string()),
            AdapterError::Unsupported => (StepStatus::Refused, ErrorCode::UnsupportedPlatform, e.to_string()),
            AdapterError::NoNewWindow(m) => (StepStatus::Failed, ErrorCode::AdapterError, m),
            AdapterError::Timeout(m) | AdapterError::Other(m) => (StepStatus::Failed, ErrorCode::AdapterError, m),
        }
    }

    /// "Open Notepad [and type <text>]"
    fn run_notepad(&self, intent: Intent, text: Option<String>, t0: Instant) -> Outcome {
        let summary = match &text {
            Some(t) => format!("Notepad: type {} characters", t.chars().count()),
            None => "Notepad: open a new note".to_string(),
        };
        let (task_id, cancel) = self.begin_task(&summary, intent.source);
        let turn_id = ids::turn_id();
        let ctx = Ctx {
            task_id: &task_id,
            turn_id: &turn_id,
            revision: 1,
            cancel: &cancel,
            deadline: ids::now() + time::Duration::seconds(TASK_DEADLINE_SECS),
            confidence: intent.confidence,
        };

        // ---- Plan
        let p_open = self.proposal(&ctx, "notepad.open_new_document", None, Map::new(), Expected { editor_empty: Some(true), ..Default::default() }, vec![]);
        let mut plan = vec![PlanStep { ordinal: 1, step_id: p_open.step_id.clone(), tool: p_open.tool.clone(), summary: "Open a new, empty Notepad note".into() }];
        if let Some(t) = &text {
            plan.push(PlanStep { ordinal: 2, step_id: String::new(), tool: "notepad.insert_literal_text".into(), summary: format!("Type {} characters once", t.chars().count()) });
            plan.push(PlanStep { ordinal: 3, step_id: String::new(), tool: "notepad.verify_text".into(), summary: "Read the note back and compare exactly".into() });
        }
        plan.push(PlanStep { ordinal: plan.len() as u32 + 1, step_id: String::new(), tool: "notepad.check_unsaved".into(), summary: "Confirm the note is unsaved and still open".into() });
        (self.sink)(BrokerEvent::Plan { task_id: task_id.clone(), revision: 1, steps: plan });
        let ack = Some(t0.elapsed().as_millis());

        // ---- Authorize the whole plan up front (and again per step).
        if let Err((kind, _code, msg)) = self.authorize(&p_open, intent.confidence, None) {
            // Uncertainty is never consent: ask, and close this attempt with nothing done.
            let state = if kind == ReplyKind::Clarify {
                self.set_state(&task_id, TaskState::Clarifying, 1);
                TaskState::Cancelled
            } else {
                TaskState::Failed
            };
            return self.finish(&task_id, state, kind, msg, intent, ack, t0);
        }

        // ---- Act (single foreground lease)
        let Some(_lease) = self.acquire_lease(&task_id, &cancel) else {
            let st = if cancel.is_cancelled() { TaskState::Cancelled } else { TaskState::Failed };
            return self.finish(&task_id, st, ReplyKind::Refusal, "Another task is using the keyboard and mouse. Try again when it finishes.".into(), intent, ack, t0);
        };
        self.set_state(&task_id, TaskState::Executing, 1);

        // Step 1: open new document
        let notepad = self.notepad.clone();
        let timeout = self.registry.get("notepad.open_new_document").map(|s| s.timeout_ms).unwrap_or(10_000);
        let mut new_identity: Option<Identity> = None;
        let r1 = self.exec_step(&ctx, 1, &p_open, true, |_| {
            let id = notepad.open_new_document(&cancel, timeout).map_err(Self::adapter_err)?;
            new_identity = Some(id.clone());
            Ok((StepStatus::Verified, format!("new Notepad window; document \"{}\" is empty and focused", id.document), None))
        });
        if r1.status != StepStatus::Verified {
            let (state, msg) = match r1.status {
                // Say what actually happened: a stop before dispatch opened nothing.
                StepStatus::Cancelled if r1.observation.contains("before the action was dispatched") => {
                    (TaskState::Cancelled, "Cancelled. Nothing was opened or typed.".to_string())
                }
                StepStatus::Cancelled => (TaskState::Cancelled, "Cancelled. A Notepad window may have opened; nothing was typed.".to_string()),
                StepStatus::HandedBack => (TaskState::Unverified, format!("I opened Notepad but {}. Nothing was typed.", r1.observation)),
                _ => (TaskState::Failed, format!("I couldn't get a fresh, empty note: {}. Nothing was typed.", r1.observation)),
            };
            let kind = if r1.status == StepStatus::HandedBack { ReplyKind::Handback } else { ReplyKind::Result };
            return self.finish(&task_id, state, kind, msg, intent, ack, t0);
        }
        let identity = new_identity.expect("identity on verified open");
        self.commit_note(&task_id, "opened a new Notepad window".into());
        let (editor_ref, window_ref) = {
            let mut tr = self.targets.lock();
            (tr.mint(TargetKind::Editor, identity.clone(), &task_id), tr.mint(TargetKind::Window, identity.clone(), &task_id))
        };
        (self.sink)(BrokerEvent::Target { task_id: task_id.clone(), app: "Notepad".into(), document: identity.document.clone(), kind: TargetKind::Editor });

        let mut last_dep = p_open.step_id.clone();
        let mut ordinal = 2;

        if let Some(t) = &text {
            // Step 2: insert literal text exactly once.
            let mut args = Map::new();
            args.insert("text".into(), json!(t));
            let p_ins = self.proposal(&ctx, "notepad.insert_literal_text", Some(editor_ref.clone()), args.clone(), Expected { text_equals: Some(t.clone()), ..Default::default() }, vec![last_dep.clone()]);
            let r2 = self.exec_step(&ctx, ordinal, &p_ins, true, |id| {
                let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                let method = notepad.insert_literal_text(&id, t, &cancel).map_err(Self::adapter_err)?;
                // From here the write may have happened. Resolve it from observed
                // state; a failed read is "unverified", never "refused".
                let actual = match notepad.read_text(&id) {
                    Ok(a) => a,
                    Err(e) => {
                        return Ok((StepStatus::Unverified, format!("wrote once via {:?}; could not read the note back ({e})", method), None))
                    }
                };
                match compare_exact(t, &actual) {
                    Ok(()) => Ok((StepStatus::Verified, format!("wrote {} characters once via {:?}; read-back matches", t.chars().count(), method), None)),
                    Err(d) => Ok((StepStatus::Unverified, format!("wrote once via {:?}; read-back differs", method), Some(d))),
                }
            });
            ordinal += 1;
            last_dep = p_ins.step_id.clone();
            match r2.status {
                StepStatus::Verified => self.commit_note(&task_id, format!("typed {} characters in the new note", t.chars().count())),
                StepStatus::Unverified => {
                    // Show the difference; never retype.
                    let d = r2.diff.clone();
                    let msg = match d {
                        Some(d) => format!(
                            "The note doesn't match what you asked for (expected {} characters, found {}, first difference at character {}). I didn't retype it. Please check the note.",
                            d.expected_len, d.actual_len, d.first_difference_at + 1
                        ),
                        None => format!("I'm not sure the text was entered correctly: {}. I didn't retype it.", r2.observation),
                    };
                    return self.finish(&task_id, TaskState::Unverified, ReplyKind::Result, msg, intent, ack, t0);
                }
                StepStatus::Cancelled => {
                    return self.finish(&task_id, TaskState::Cancelled, ReplyKind::Result, "Cancelled before typing. The new note is open and empty.".into(), intent, ack, t0);
                }
                StepStatus::HandedBack => {
                    return self.finish(&task_id, TaskState::Unverified, ReplyKind::Handback, format!("I opened a new note but {}. Nothing was typed.", r2.observation), intent, ack, t0);
                }
                _ => {
                    return self.finish(&task_id, TaskState::Failed, ReplyKind::Result, format!("I opened a new note but couldn't type: {}.", r2.observation), intent, ack, t0);
                }
            }

            // Step 3: independent verification read.
            self.set_state(&task_id, TaskState::Verifying, 1);
            let mut vargs = Map::new();
            vargs.insert("text".into(), json!(t));
            let p_ver = self.proposal(&ctx, "notepad.verify_text", Some(editor_ref.clone()), vargs, Expected { text_equals: Some(t.clone()), ..Default::default() }, vec![last_dep.clone()]);
            let r3 = self.exec_step(&ctx, ordinal, &p_ver, false, |id| {
                let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                let actual = notepad.read_text(&id).map_err(Self::adapter_err)?;
                match compare_exact(t, &actual) {
                    Ok(()) => Ok((StepStatus::Verified, "note text matches exactly".into(), None)),
                    Err(d) => Ok((StepStatus::Unverified, "note text differs".into(), Some(d))),
                }
            });
            ordinal += 1;
            last_dep = p_ver.step_id.clone();
            if r3.status != StepStatus::Verified {
                let msg = match r3.diff {
                    Some(d) => format!("The note changed after typing (expected {} characters, found {}). I didn't retype it.", d.expected_len, d.actual_len),
                    None => format!("I typed once but couldn't verify the note: {}.", r3.observation),
                };
                let state = if r3.status == StepStatus::Cancelled { TaskState::Cancelled } else { TaskState::Unverified };
                return self.finish(&task_id, state, ReplyKind::Result, msg, intent, ack, t0);
            }
        } else {
            self.set_state(&task_id, TaskState::Verifying, 1);
        }

        // Final step: unsaved and still open.
        let p_uns = self.proposal(&ctx, "notepad.check_unsaved", Some(editor_ref.clone()), Map::new(), Expected { document_unsaved: Some(true), ..Default::default() }, vec![last_dep]);
        let typed = text.is_some();
        let r4 = self.exec_step(&ctx, ordinal, &p_uns, false, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let st = notepad.document_state(&id).map_err(Self::adapter_err)?;
            let ok = if typed {
                // Opened untitled, and the app now shows unsaved changes.
                st.untitled_at_open && st.unsaved_changes
            } else {
                st.untitled_at_open && st.modified_marker != Some(true)
            };
            if ok {
                Ok((
                    StepStatus::Verified,
                    format!("document opened untitled, still open, unsaved changes: {} (\"{}\")", st.unsaved_changes, st.display_name),
                    None,
                ))
            } else {
                Ok((StepStatus::Unverified, format!("could not confirm the note is unsaved (title \"{}\")", st.title), None))
            }
        });
        if r4.status == StepStatus::Verified {
            self.targets.lock().note_verified_window(&window_ref);
            let msg = if typed {
                "The note contains your text. It is still unsaved.".to_string()
            } else {
                "Notepad is open with a new, empty note.".to_string()
            };
            self.finish(&task_id, TaskState::Succeeded, ReplyKind::Result, msg, intent, ack, t0)
        } else if r4.status == StepStatus::Cancelled {
            self.finish(&task_id, TaskState::Cancelled, ReplyKind::Result, "Cancelled. The note is open; I didn't save anything.".into(), intent, ack, t0)
        } else {
            let msg = if typed {
                format!("The note contains your text, but I couldn't confirm it's unsaved: {}.", r4.observation)
            } else {
                format!("Notepad is open, but I couldn't confirm the note: {}.", r4.observation)
            };
            self.finish(&task_id, TaskState::Partial, ReplyKind::Result, msg, intent, ack, t0)
        }
    }

    /// "Move it left" — follow-up on the last uniquely verified window.
    fn run_window_move(&self, intent: Intent, t0: Instant) -> Outcome {
        let left = intent.direction == Some(Direction::Left);
        let target = self.targets.lock().resolve_followup(Instant::now());
        let window_ref = match target {
            Ok(r) => r,
            Err(_) => {
                return self.simple(
                    intent,
                    ReplyKind::Clarify,
                    "Which window? I only move a window I verified in the last two minutes. Open it with me first or name it.".into(),
                    t0,
                )
            }
        };
        let (task_id, cancel) = self.begin_task(&format!("Window: snap {}", if left { "left" } else { "right" }), intent.source);
        let turn_id = ids::turn_id();
        let ctx = Ctx {
            task_id: &task_id,
            turn_id: &turn_id,
            revision: 1,
            cancel: &cancel,
            deadline: ids::now() + time::Duration::seconds(TASK_DEADLINE_SECS),
            confidence: intent.confidence,
        };
        let mut args = Map::new();
        args.insert("direction".into(), json!(if left { "left" } else { "right" }));
        let p = self.proposal(&ctx, "window.snap", Some(window_ref), args, Expected::default(), vec![]);
        (self.sink)(BrokerEvent::Plan {
            task_id: task_id.clone(),
            revision: 1,
            steps: vec![PlanStep { ordinal: 1, step_id: p.step_id.clone(), tool: p.tool.clone(), summary: format!("Snap the last verified window to the {}", if left { "left" } else { "right" }) }],
        });
        let ack = Some(t0.elapsed().as_millis());
        let Some(_lease) = self.acquire_lease(&task_id, &cancel) else {
            return self.finish(&task_id, TaskState::Failed, ReplyKind::Refusal, "Another task is using the keyboard and mouse.".into(), intent, ack, t0);
        };
        self.set_state(&task_id, TaskState::Executing, 1);
        let window = self.window.clone();
        let mut app = String::new();
        let r = self.exec_step(&ctx, 1, &p, true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            app = id.app.clone();
            let (before, after) = window.snap(&id, left, &cancel).map_err(Self::adapter_err)?;
            Ok((StepStatus::Verified, format!("bounds {:?} -> {:?}", before, after), None))
        });
        let side = if left { "left" } else { "right" };
        match r.status {
            StepStatus::Verified => {
                self.set_state(&task_id, TaskState::Verifying, 1);
                let name = if app == "notepad" { "Notepad" } else { app.as_str() };
                self.finish(&task_id, TaskState::Succeeded, ReplyKind::Result, format!("Moved {name} to the {side} half of its display."), intent, ack, t0)
            }
            StepStatus::Cancelled => self.finish(&task_id, TaskState::Cancelled, ReplyKind::Result, "Cancelled. The window was not moved.".into(), intent, ack, t0),
            _ => self.finish(&task_id, TaskState::Failed, ReplyKind::Result, format!("I couldn't move it: {}.", r.observation), intent, ack, t0),
        }
    }
}
