//! Versioned tool registry. Each entry declares its allowed arguments, target
//! resolver, risk, required scope, timeout, possible effects, evidence reader
//! and optional rollback. Unknown tools and unknown fields fail closed.

use crate::contracts::{ErrorCode, Proposal, SCHEMA_VERSION};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub const REGISTRY_VERSION: &str = "1.2.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Run automatically on a clear request inside a grant.
    ActWithinGrant,
    /// Overwrite, delete, move, settings, install, run code, submit, send,
    /// restart: requires a trusted local review. Voice alone cannot approve.
    ReviewLocally,
    /// Passwords, codes, payments, elevation, protected apps.
    HandBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArgKind {
    String { max_len: usize },
    Bool,
    Enum { values: Vec<&'static str> },
}

#[derive(Debug, Clone, Serialize)]
pub struct ArgSpec {
    pub name: &'static str,
    pub kind: ArgKind,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetResolver {
    /// The tool creates its own target and mints a new reference.
    CreatesTarget,
    /// Requires a live editor reference from the target registry.
    EditorRef,
    /// Requires a live top-level window reference.
    WindowRef,
    /// Requires an approved project alias resolved in a granted folder.
    ProjectAlias,
    /// System-wide state (audio, media, brightness, diagnostics, files in
    /// granted folders): no window is targeted.
    NoTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Scope {
    App(String),
    Folder(String),
    Site(String),
    Connector(String),
    /// ZENO's own data (routines, jobs, undo records). Always in scope; the
    /// risk level still applies.
    Local,
}

/// Placeholder scopes resolved per proposal by the broker: the target
/// window's app, or the `app` / `folder` / `site` argument.
pub const SCOPE_TARGET: &str = "*target";
pub const SCOPE_ARG: &str = "*arg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    LaunchesProcess,
    CreatesWindow,
    ModifiesUnsavedDocument,
    MovesWindow,
    ReadsDocument,
    RunsProjectCode,
    SendsInput,
    ReadsScreen,
    ChangesSystemSetting,
    ReadsFiles,
    CreatesFile,
    MovesFiles,
    RecyclesFiles,
    OpensWebPage,
    SavesRoutine,
    ReadsClipboard,
    /// Locks, sleeps, restarts or shuts down the Windows session.
    EndsSession,
    /// Creates a local reminder / changes a notification rule.
    SchedulesNotice,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub version: &'static str,
    pub args: Vec<ArgSpec>,
    pub target: TargetResolver,
    pub risk: Risk,
    pub scope: Scope,
    pub timeout_ms: u64,
    pub effects: Vec<Effect>,
    pub evidence: &'static str,
    pub rollback: Option<&'static str>,
    /// False when the registry knows the tool but this build has no
    /// qualified adapter: the broker refuses it with a manual route.
    pub adapter_available: bool,
}

#[derive(Debug, Clone)]
pub struct Registry {
    tools: BTreeMap<&'static str, ToolSpec>,
}

fn s(max_len: usize) -> ArgKind {
    ArgKind::String { max_len }
}

impl Registry {
    pub fn v1() -> Self {
        let notepad = || Scope::App("notepad".into());
        let specs = vec![
            ToolSpec {
                name: "notepad.open_new_document",
                version: "1.0.0",
                args: vec![],
                target: TargetResolver::CreatesTarget,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 10_000,
                effects: vec![Effect::LaunchesProcess, Effect::CreatesWindow],
                evidence: "uia: new top-level window not present before launch; editor empty; editor focused",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.insert_literal_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 5_000,
                effects: vec![Effect::ModifiesUnsavedDocument],
                evidence: "uia: TextPattern/ValuePattern read-back compared exactly",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.verify_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::ReadsDocument],
                evidence: "uia: read-back compared exactly",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.append_literal_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 5_000,
                effects: vec![Effect::ModifiesUnsavedDocument],
                evidence: "uia: document equals the last verified text before the write; read-back equals it plus the new text",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.check_unsaved",
                version: "1.0.0",
                args: vec![],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::ReadsDocument],
                evidence: "uia/win32: document is untitled (no backing file) and window still open",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "window.snap",
                version: "1.0.0",
                args: vec![ArgSpec {
                    name: "direction",
                    kind: ArgKind::Enum { values: vec!["left", "right"] },
                    required: true,
                }],
                target: TargetResolver::WindowRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::MovesWindow],
                evidence: "win32: DWM extended frame bounds match the requested half of the monitor work area",
                rollback: Some("restore previous window bounds if the window has not moved since"),
                adapter_available: true,
            },
            ToolSpec {
                name: "project.run_script",
                version: "1.1.0",
                args: vec![
                    ArgSpec { name: "script", kind: s(64), required: true },
                    ArgSpec { name: "folder", kind: s(260), required: true },
                    ArgSpec { name: "project", kind: s(64), required: true },
                    ArgSpec { name: "program", kind: s(260), required: true },
                ],
                target: TargetResolver::NoTarget,
                risk: Risk::ReviewLocally,
                scope: Scope::Folder(SCOPE_ARG.into()),
                timeout_ms: 600_000,
                effects: vec![Effect::RunsProjectCode, Effect::LaunchesProcess],
                evidence: "tracked child process; a printed local address must accept a connection before it is called ready",
                rollback: Some("stop only the process tree ZENO started"),
                adapter_available: true,
            },
        ];
        let mut specs = specs;
        specs.extend(desktop_tools());
        let mut tools = BTreeMap::new();
        for t in specs {
            tools.insert(t.name, t);
        }
        Registry { tools }
    }

    pub fn get(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.get(name)
    }

    pub fn list(&self) -> impl Iterator<Item = &ToolSpec> {
        self.tools.values()
    }

    /// Validate a proposal's shape against the registry. Does not authorise.
    pub fn validate(&self, p: &Proposal) -> Result<&ToolSpec, (ErrorCode, String)> {
        if p.schema_version != SCHEMA_VERSION {
            return Err((ErrorCode::InvalidArgument, format!("unsupported schema_version {}", p.schema_version)));
        }
        let spec = self
            .tools
            .get(p.tool.as_str())
            .ok_or((ErrorCode::UnknownTool, format!("unknown tool '{}'", p.tool)))?;
        for key in p.args.keys() {
            if !spec.args.iter().any(|a| a.name == key) {
                return Err((ErrorCode::UnknownField, format!("unknown argument '{key}' for {}", spec.name)));
            }
        }
        for a in &spec.args {
            match (p.args.get(a.name), a.required) {
                (None, true) => {
                    return Err((ErrorCode::InvalidArgument, format!("missing argument '{}'", a.name)))
                }
                (None, false) => {}
                (Some(v), _) => check_arg(a, v)?,
            }
        }
        match spec.target {
            TargetResolver::CreatesTarget => {
                if p.target_ref.is_some() {
                    return Err((ErrorCode::InvalidArgument, "this tool creates its own target".into()));
                }
            }
            TargetResolver::NoTarget => {
                if p.target_ref.is_some() {
                    return Err((ErrorCode::InvalidArgument, "this tool takes no target".into()));
                }
            }
            _ => {
                if p.target_ref.is_none() {
                    return Err((ErrorCode::TargetStale, "a live target reference is required".into()));
                }
            }
        }
        Ok(spec)
    }
}

/// Phase 3 desktop tools. Every one needs a grant (app, folder, site or
/// connector) except `Local`; consequential ones need a trusted local review.
fn desktop_tools() -> Vec<ToolSpec> {
    use Effect::*;
    let t = |name: &'static str,
             args: Vec<ArgSpec>,
             target: TargetResolver,
             risk: Risk,
             scope: Scope,
             effects: Vec<Effect>,
             evidence: &'static str,
             rollback: Option<&'static str>| ToolSpec {
        name,
        version: "1.0.0",
        args,
        target,
        risk,
        scope,
        timeout_ms: 15_000,
        effects,
        evidence,
        rollback,
        adapter_available: true,
    };
    let a = |name: &'static str, max: usize, required: bool| ArgSpec { name, kind: s(max), required };
    let e = |name: &'static str, values: Vec<&'static str>| ArgSpec { name, kind: ArgKind::Enum { values }, required: true };
    let app = || Scope::App(SCOPE_ARG.into());
    let tgt = || Scope::App(SCOPE_TARGET.into());
    vec![
        // Any catalog app (built-in or discovered on this PC); the broker
        // checks the id against the catalog and the app grant.
        t("app.open", vec![a("app", 64, true), a("arg", 1024, false)], TargetResolver::CreatesTarget, Risk::ActWithinGrant, app(), vec![LaunchesProcess, CreatesWindow],
          "win32: a new top-level window of the approved app appears (or a browser window comes forward with a changed title) and is the foreground window", None),
        t("app.focus", vec![], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![],
          "win32: GetForegroundWindow equals the target window after the switch", None),
        t("window.show", vec![e("cmd", vec!["minimize", "maximize", "restore"])], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![MovesWindow],
          "win32: IsIconic / IsZoomed report the requested state", Some("restore the previous show state")),
        t("window.place", vec![e("direction", vec!["left", "right"])], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![MovesWindow],
          "win32: DWM frame bounds match the requested half of the work area", Some("restore previous window bounds if the window has not moved since")),
        t("input.keys", vec![a("chord", 32, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![SendsInput],
          "win32: target is the foreground window immediately before and after SendInput; the app's response is not observed", None),
        t("input.type", vec![a("text", 2000, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![SendsInput],
          "uia: focused element is an empty, non-password text field of the target; ValuePattern read-back equals the text", None),
        t("ui.invoke", vec![a("name", 120, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![SendsInput],
          "uia: exactly one on-screen control has the name; its Invoke/Select/Toggle pattern call succeeded", None),
        t("ui.scroll", vec![e("dir", vec!["up", "down", "left", "right"]), a("pages", 4, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![SendsInput],
          "uia: ScrollPattern position changed in the requested direction", None),
        t("screen.describe", vec![], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![ReadsScreen],
          "uia: window title, focused control and named on-screen controls of the approved window", None),
        t("screen.ocr", vec![], TargetResolver::WindowRef, Risk::ActWithinGrant, Scope::Connector("screen_reading".into()), vec![ReadsScreen],
          "Windows.Media.Ocr over the approved window's own pixels, in memory only", None),
        t("media.control", vec![e("op", vec!["play", "pause", "toggle", "next", "previous", "stop"])], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("media".into()), vec![],
          "GlobalSystemMediaTransportControls: the session's playback status or title changes as requested", None),
        t("media.status", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("media".into()), vec![],
          "GlobalSystemMediaTransportControls: current session, title and status", None),
        t("audio.status", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("audio".into()), vec![],
          "Core Audio: default output endpoint master level and mute", None),
        t("audio.set", vec![a("volume", 3, false), a("mute", 5, false)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("audio".into()), vec![ChangesSystemSetting],
          "Core Audio: master level / mute read back after the change", Some("restore the previous level or mute state if unchanged since")),
        t("display.status", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("display".into()), vec![],
          "WMI WmiMonitorBrightness: current panel brightness", None),
        t("display.set", vec![a("brightness", 3, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("display".into()), vec![ChangesSystemSetting],
          "WMI: panel brightness read back after WmiSetBrightness", Some("restore the previous brightness if unchanged since")),
        t("system.status", vec![a("sample_ms", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "GetSystemTimes, process times, GlobalMemoryStatusEx, GetDiskFreeSpaceEx, GetSystemPowerStatus; GPU only from nvidia-smi", None),
        t("files.find", vec![a("folder", 260, true), a("query", 120, false), a("ext", 120, false), a("period", 16, false)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "filesystem: entries inside the granted folder (links leaving it are skipped)", None),
        t("files.open", vec![a("folder", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![LaunchesProcess],
          "shell: ShellExecute open of a document or folder inside the grant; the window that came forward is reported", None),
        t("files.create_folder", vec![a("folder", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "filesystem: the new folder exists and did not exist before", Some("remove the folder if it is still empty")),
        t("files.recycle", vec![a("folder", 260, true), a("paths", 8000, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![RecyclesFiles],
          "shell: SHFileOperation to the Recycle Bin; every source path is gone afterwards", Some("restore from the Recycle Bin (by the user)")),
        t("files.move", vec![a("folder", 260, true), a("paths", 8000, true), a("dest", 1024, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![MovesFiles],
          "filesystem: each destination exists with the source size and the source is gone; collisions are refused", Some("move back if both locations are unchanged since")),
        t("files.rename", vec![a("folder", 260, true), a("path", 1024, true), a("new_name", 255, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![MovesFiles],
          "filesystem: new name exists with the same size, old name is gone; collisions are refused", Some("rename back if unchanged since")),
        t("web.open", vec![a("site", 253, true), a("url", 2048, true), e("app", vec!["edge", "chrome"])], TargetResolver::CreatesTarget, Risk::ActWithinGrant, Scope::Site(SCOPE_ARG.into()), vec![OpensWebPage, LaunchesProcess],
          "win32: an approved browser window comes forward with a changed title; the address itself is not read", None),
        t("project.open", vec![a("project", 64, true), a("folder", 260, true), a("app", 64, true)], TargetResolver::CreatesTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![LaunchesProcess, CreatesWindow],
          "win32: a new editor window appears whose title names the project folder", None),
        t("ui.number", vec![], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![ReadsScreen],
          "uia: enabled, on-screen interactive controls of the approved window with their runtime ids and bounds; numbers expire when the layout changes", None),
        t("ui.grid", vec![a("cell", 2, false)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![ReadsScreen],
          "dwm: grid limited to the approved window's frame; a cell is only previewed (ElementFromPoint, same window) until it is chosen again", None),
        t("clipboard.read", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("clipboard".into()), vec![ReadsClipboard],
          "win32: CF_UNICODETEXT read once; content the copying app marked private is not read; secrets are not spoken; nothing is kept", None),
        t("display.list", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "win32: EnumDisplayMonitors / GetMonitorInfo / GetDpiForMonitor", None),
        t("window.to_display", vec![a("display", 2, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![MovesWindow],
          "win32: MonitorFromWindow is the requested display and the DWM frame lies inside its work area", Some("restore previous window bounds if the window has not moved since")),
        t("job.stop", vec![a("job", 64, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "win32: the process tree ZENO started has exited", None),
        t("routine.save", vec![a("name", 64, true), a("steps", 4000, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Local, vec![SavesRoutine],
          "sqlite: the routine row exists with the reviewed steps and a new version", Some("delete the routine in Automations")),
        t("undo.apply", vec![a("what", 64, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "the recorded after-state still holds before undoing; the before-state is read back afterwards", None),
        t("device.status", vec![e("what", vec!["all", "wifi", "bluetooth", "network", "battery", "power"])], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("devices".into()), vec![],
          "Native Wifi WlanQueryInterface, Windows.Devices.Radios / Enumeration, Network List Manager GetConnectivity, PowerGetActiveScheme, GetSystemPowerStatus", None),
        t("power.plan", vec![a("plan", 40, true), a("name", 64, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Connector("devices".into()), vec![ChangesSystemSetting],
          "powrprof: PowerGetActiveScheme reads back the requested plan after PowerSetActiveScheme (only plans Windows lists)", Some("reactivate the previous plan if it is still unchanged")),
        t("session.power", vec![e("op", vec!["lock", "sleep", "restart", "shutdown"]), a("delay_s", 6, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Connector("power".into()), vec![EndsSession],
          "lock: WTS session state reads locked; sleep: SetSuspendState returned after resume; restart/shutdown: shutdown.exe accepted a delayed request (never /f)", Some("\"cancel the shutdown\" before the delay ends")),
        t("session.cancel", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "shutdown.exe /a exit code 0 (a pending shutdown/restart was cancelled) or 1116 (none pending)", None),
        t("settings.open", vec![a("page", 40, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![LaunchesProcess],
          "shell: an allow-listed ms-settings: page was opened; opening Settings never counts as making the change", None),
        t("reminder.create", vec![a("due", 40, true), a("chars", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![SchedulesNotice],
          "sqlite: the pending reminder row reads back with the confirmed local time; duplicates within 60 s are refused", Some("\"cancel the reminder\"")),
        t("reminder.cancel", vec![a("count", 4, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![SchedulesNotice],
          "sqlite: the reminders are no longer pending", None),
        t("alerts.config", vec![a("rule", 32, true), a("on", 5, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![SchedulesNotice],
          "sqlite: the alerts preference reads back with the rule switched; alerts only notify, they never act", None),
        t("notify.explain", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "sqlite: the last notification's rule, source and measurement time", None),
        t("watch.download", vec![a("folder", 260, true), a("file", 260, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles, SchedulesNotice],
          "filesystem: the partial download (.crdownload/.part) is gone and the final file exists with a size stable over two checks; expires after 2 hours", None),
        t("window.arrange", vec![a("layout", 40, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![MovesWindow],
          "win32: DWM frame bounds read back within 8 px of the requested rectangle (corner, third, center, resize, side by side, grid)", Some("restore previous window bounds if the window has not moved since")),
        t("window.close", vec![], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![],
          "win32: WM_CLOSE posted (the app's own close, never a forced end); the window is gone, or the app's own save dialog is reported", None),
        t("window.close_unsaved", vec![a("app", 64, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::App(SCOPE_ARG.into()), vec![],
          "review first (title shows unsaved changes); then WM_CLOSE: the app asks whether to save, ZENO never answers that dialog", None),
        t("apps.running", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "win32: visible top-level windows mapped to catalog apps (names and counts only; titles are not read out)", None),
        t("doc.read", vec![a("folder", 260, true), a("path", 1024, true), a("purpose", 32, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles, ReadsDocument],
          "parser: text of a document inside the grant (PDF text per page, .docx, .xlsx per sheet, .pptx per slide, text), in memory only; nothing in it runs", None),
        t("doc.write_summary", vec![a("folder", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "filesystem: a new text file (never an existing one) reads back with the summary", Some("move the new file to the Recycle Bin")),
        t("files.copy", vec![a("folder", 260, true), a("count", 4, true), a("dest", 1024, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "filesystem: each copy exists at the destination with the source size; collisions are refused; up to 50 files / 2 GB", Some("move the copies to the Recycle Bin")),
        t("files.create", vec![a("folder", 260, true), a("path", 1024, true), a("chars", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "filesystem: a new plain-text file (create-new, never overwrite) reads back with exactly the user's text", Some("move the new file to the Recycle Bin")),
        t("files.organize", vec![a("folder", 260, true), a("paths", 8000, true), a("by", 8, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![MovesFiles, CreatesFile],
          "review of the full move manifest; then each file is found in its category/date folder with its size and gone from the source; collisions refused", Some("move back if both locations are unchanged since")),
        t("files.duplicates", vec![a("folder", 260, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "filesystem: equal sizes, then equal SHA-256 of the content; nothing is changed", None),
        t("files.sizes", vec![a("folder", 260, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "filesystem: sizes of the folder's entries (links skipped; bounded walk)", None),
        t("files.compress", vec![a("folder", 260, true), a("path", 1024, true), a("count", 4, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "zip: a new archive (never overwriting) reopens with one entry per selected file", Some("move the archive to the Recycle Bin")),
        t("files.extract", vec![a("folder", 260, true), a("path", 1024, true), a("dest", 1024, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "review (entry count, size, programs inside); every path checked for traversal; encrypted archives refused; written bytes capped; into a new folder; nothing is run", None),
        t("files.backup", vec![a("folder", 260, true), a("dest", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "review; copy into a new dated folder inside another grant; copied bytes measured against the source; the original is not changed", None),
        t("calendar.read", vec![a("range", 8, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("calendar".into()), vec![],
          "iCalendar feed (private https address from Credential Manager, or an .ics in a granted folder), parsed in memory; read only", None),
        t("calendar.prepare", vec![a("folder", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("calendar".into()), vec![CreatesFile, LaunchesProcess],
          "a new .ics file in a granted folder, opened in the calendar app; nothing is added to the account by ZENO", Some("move the file to the Recycle Bin")),
        t("email.read", vec![a("mailbox", 32, true), a("unread_only", 5, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("email".into()), vec![],
          "IMAP over TLS: EXAMINE (read-only) and BODY.PEEK (nothing marked read); headers and a short preview, in memory only", None),
        t("net.test", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "DNS lookup and TCP connect timing to well-known addresses (no data sent)", None),
        t("net.activity", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "WMI Win32_PerfFormattedData_Tcpip_NetworkInterface bytes per second (language independent)", None),
        t("disk.activity", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "WMI Win32_PerfFormattedData_PerfDisk_PhysicalDisk _Total read/write rates and busy time", None),
        t("startup.list", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "WMI Win32_StartupCommand (read only; ZENO never changes startup entries)", None),
        t("temp.preview", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![ReadsFiles],
          "filesystem: files in %TEMP% older than 7 days, counted (bounded walk)", None),
        t("temp.clean", vec![a("count", 6, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Connector("system".into()), vec![RecyclesFiles],
          "review; to the Recycle Bin; files in use are skipped; each file is checked gone", Some("restore from the Recycle Bin (by the user)")),
        t("apps.background", vec![a("sample_ms", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("system".into()), vec![],
          "process memory from the system sample, minus processes that own a visible window; suggestions only, nothing is ended", None),
        t("git.status", vec![a("folder", 260, true), a("project", 64, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "git status --porcelain=v1 -b (read-only) from Git for Windows' fixed location", None),
        t("project.info", vec![a("folder", 260, true), a("project", 64, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "filesystem: languages, manifests, npm scripts, README title (dependency folders skipped)", None),
        t("ui.point", vec![a("name", 120, true), a("how", 6, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![SendsInput],
          "uia: the named element is unchanged and is what lies under the pointer; the window's content or the foreground changed afterwards", None),
        t("mode.apply", vec![a("mode", 16, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Connector("devices".into()), vec![ChangesSystemSetting],
          "review of every setting it changes; power plan and brightness read back", Some("\"end mode\" restores what is still as the mode set it")),
        t("mode.end", vec![a("mode", 16, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("devices".into()), vec![ChangesSystemSetting],
          "the previous power plan and brightness read back; settings the user changed meanwhile are left alone", None),
        t("project.preview", vec![a("app", 64, true), a("url", 200, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, app(), vec![OpensWebPage],
          "the address belongs to a server ZENO started and answers; the browser's title shows the page's own title", None),
        t("files.restore", vec![a("folder", 260, true), a("source", 260, true), a("path", 1024, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "review; copied into a new folder, sizes compared; the current folder is not changed", None),
        t("text.select", vec![a("what", 200, true)], TargetResolver::WindowRef, Risk::ActWithinGrant, tgt(), vec![],
          "uia: the field's text is unchanged since it was read, and its selection reads back as exactly the asked text", None),
        t("text.replace", vec![a("what", 200, true), a("old_sha", 64, true), a("new_sha", 64, true), a("doc_sha", 64, true)], TargetResolver::WindowRef, Risk::ReviewLocally, tgt(), vec![ModifiesUnsavedDocument, SendsInput],
          "review of the old and new text; uia: selection read back before the change, whole text read back after it", Some("put the old text back if the field still holds exactly the new text")),
        t("ui.drag", vec![a("item", 120, true), a("dest", 120, true), a("item_key", 120, true), a("dest_key", 120, true)], TargetResolver::WindowRef, Risk::ReviewLocally, tgt(), vec![SendsInput],
          "review; uia: both elements still the same, in place and not covered; button released only over the target; the item left its place or is seen at the destination", None),
        t("audio.outputs", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Connector("audio".into()), vec![],
          "core audio: active playback endpoints and the default one", None),
        t("audio.output", vec![a("device", 200, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Connector("audio".into()), vec![ChangesSystemSetting],
          "review; core audio: GetDefaultAudioEndpoint returns the chosen device", Some("switch back if the output wasn't changed since")),
        t("project.suggest_fix", vec![a("folder", 260, true), a("project", 64, true), a("file", 200, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles],
          "filesystem: one source file inside the project read; the model's answer is a bounded diff of the lines around the error; nothing is written", None),
        t("project.apply_fix", vec![a("folder", 260, true), a("project", 64, true), a("file", 200, true), a("content", 64, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![CreatesFile],
          "review of the diff; the file still equals the previewed one before the write and the new text after it", Some("restore the previous text if the file wasn't changed since")),
        t("project.install_deps", vec![a("folder", 260, true), a("project", 64, true), a("command", 500, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Folder(SCOPE_ARG.into()), vec![RunsProjectCode, CreatesFile],
          "review of the exact command; tracked process exit code 0 and the installer's own record exists", None),
        t("notepad.replace_text", vec![a("find", 200, true), a("count", 6, true)], TargetResolver::EditorRef, Risk::ActWithinGrant, Scope::App("notepad".into()), vec![ModifiesUnsavedDocument],
          "uia: the note still equals what was read; ValuePattern replaces it; read-back equals the expected text", Some("Ctrl+Z in Notepad")),
        t("browser.open", vec![a("site", 253, true), a("url", 2048, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Site(SCOPE_ARG.into()), vec![OpensWebPage],
          "playwright: ZENO's own Edge profile shows the page; its final address is on the allowed site (navigations to other sites are aborted)", None),
        t("browser.read", vec![a("site", 253, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Site(SCOPE_ARG.into()), vec![ReadsScreen],
          "playwright: the page's visible text, in memory only", None),
        t("browser.tabs", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "playwright: titles and addresses of ZENO's browser tabs", None),
        t("browser.switch_tab", vec![a("tab", 3, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "playwright: the tab is brought to the front", None),
        t("browser.close_tab", vec![a("tab", 3, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "playwright: the tab is gone from ZENO's browser", None),
        t("browser.fill", vec![a("site", 253, true), a("field", 64, true), a("chars", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Site(SCOPE_ARG.into()), vec![SendsInput],
          "playwright: exactly one matching field, not a password/code/payment field; its value reads back equal; nothing is submitted", None),
        t("browser.download", vec![a("site", 253, true), a("folder", 260, true), a("link", 120, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Site(SCOPE_ARG.into()), vec![CreatesFile],
          "review; playwright saves the download into the granted Downloads folder (never overwriting, 2 GB cap); size read back; nothing is opened or run", None),
        t("watch.folder", vec![a("folder", 260, true), a("kind", 16, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Folder(SCOPE_ARG.into()), vec![ReadsFiles, SchedulesNotice],
          "filesystem: a file that wasn't there when the watch began, of the asked kind, with a size stable over two checks; partial downloads ignored; expires after 4 hours", None),
        t("watch.app", vec![a("app", 64, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::App(SCOPE_ARG.into()), vec![SchedulesNotice],
          "win32: IsHungAppWindow on two checks in a row, or no window of the app left (ZENO's own close is excluded); only notifies; expires after 8 hours", None),
        t("schedule.create", vec![a("routine", 64, true), a("rule", 120, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Local, vec![SchedulesNotice],
          "review of the routine's steps and the recurrence; sqlite: the schedule row reads back active with its next run", Some("\"stop the … schedule\"")),
        t("schedule.list", vec![], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "sqlite: schedules with their next run and last result", None),
        t("schedule.cancel", vec![a("count", 4, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![SchedulesNotice],
          "sqlite: the schedule rows are gone", None),
        t("message.draft", vec![a("to", 64, true), a("chars", 6, true)], TargetResolver::NoTarget, Risk::ActWithinGrant, Scope::Local, vec![],
          "memory: the draft is held for this session only; nothing is sent", None),
        t("message.send", vec![a("to", 64, true), a("address", 254, true), a("chars", 6, true)], TargetResolver::NoTarget, Risk::ReviewLocally, Scope::Local, vec![OpensWebPage],
          "shell: the default mail app received the message as a draft (mailto); ZENO never presses Send and never retries", None),
    ]
}

fn check_arg(a: &ArgSpec, v: &Value) -> Result<(), (ErrorCode, String)> {
    let bad = |m: &str| Err((ErrorCode::InvalidArgument, format!("argument '{}' {m}", a.name)));
    match &a.kind {
        ArgKind::String { max_len } => match v.as_str() {
            Some(s) if s.chars().count() <= *max_len => Ok(()),
            Some(_) => bad("is too long"),
            None => bad("must be a string"),
        },
        ArgKind::Bool => {
            if v.is_boolean() {
                Ok(())
            } else {
                bad("must be a boolean")
            }
        }
        ArgKind::Enum { values } => match v.as_str() {
            Some(s) if values.contains(&s) => Ok(()),
            _ => bad("is not an allowed value"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::Expected;
    use crate::ids;
    use serde_json::json;

    fn prop(tool: &str, args: Value, target: Option<String>) -> Proposal {
        Proposal {
            schema_version: SCHEMA_VERSION.into(),
            task_id: ids::task_id(),
            turn_id: ids::turn_id(),
            revision: 1,
            step_id: ids::step_id(),
            depends_on: vec![],
            tool: tool.into(),
            target_ref: target,
            args: args.as_object().cloned().unwrap_or_default(),
            expected: Expected::default(),
            deadline: ids::now_rfc3339(),
        }
    }

    #[test]
    fn unknown_tool_fails_closed() {
        let r = Registry::v1();
        let e = r.validate(&prop("shell.exec", json!({}), None)).unwrap_err();
        assert_eq!(e.0, ErrorCode::UnknownTool);
    }

    #[test]
    fn unknown_field_fails_closed() {
        let r = Registry::v1();
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text":"a","cmd":"x"}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::UnknownField);
    }

    #[test]
    fn arg_types_checked() {
        let r = Registry::v1();
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text": 5}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
        let e = r
            .validate(&prop("window.snap", json!({"direction":"up"}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
        let long = "x".repeat(10_001);
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text": long}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
    }

    #[test]
    fn target_requirements() {
        let r = Registry::v1();
        assert_eq!(
            r.validate(&prop("notepad.verify_text", json!({"text":"a"}), None)).unwrap_err().0,
            ErrorCode::TargetStale
        );
        assert!(r.validate(&prop("notepad.open_new_document", json!({}), None)).is_ok());
        assert!(r
            .validate(&prop("notepad.open_new_document", json!({}), Some(ids::target_ref())))
            .is_err());
    }

    #[test]
    fn project_run_requires_local_review() {
        let r = Registry::v1();
        assert_eq!(r.get("project.run_script").unwrap().risk, Risk::ReviewLocally);
    }

    #[test]
    fn unknown_proposal_fields_rejected_by_serde() {
        let v = json!({
            "schema_version":"1.0.0","task_id":ids::task_id(),"turn_id":ids::turn_id(),"revision":1,
            "step_id":ids::step_id(),"depends_on":[],"tool":"notepad.open_new_document","target_ref":null,
            "args":{},"expected":{},"deadline":ids::now_rfc3339(),"approved":true
        });
        assert!(serde_json::from_value::<Proposal>(v).is_err());
    }
}
