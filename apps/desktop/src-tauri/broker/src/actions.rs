//! Desktop actions and their deterministic parser (English, Tanglish and
//! Tamil script). An utterance may hold several steps ("open Calculator and
//! switch back to Notepad"); every step must parse or the whole command is
//! "unknown" with a clarification (never a partial guess).
//!
//! Spoken numbers are converted only for command slots (volume, brightness,
//! scroll pages, result numbers). Literal text ("type ...") is never changed.

use crate::adapters::desktop::{MediaOp, ScrollDir, SessionOp, ShowCmd};
use crate::textedit::{EditOp, Pos, Span};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "app")]
pub enum Target {
    /// The window the user is looking at (the foreground approved window, or
    /// the one behind ZENO when ZENO itself is in front).
    This,
    /// The last window ZENO verified (follow-up reference, 2 minutes).
    It,
    /// A named approved app's window.
    App(String),
}

/// Which document a document command is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum DocRef {
    /// A shown file result (1-based).
    Result(usize),
    /// A file name ("invoice.pdf") or a described file ("the budget spreadsheet").
    Name(String),
    /// The document open in the window in front (found by its title).
    This,
    /// The document ZENO read last.
    Last,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    OpenApp { app: String },
    SwitchApp { app: String },
    Window { target: Target, cmd: ShowCmd },
    Snap { target: Target, left: bool },
    Keys { chord: String },
    TypeText { text: String },
    Click { name: String },
    Scroll { dir: ScrollDir, pages: u32 },
    DescribeScreen,
    ReadScreen,
    Media { op: MediaOp },
    MediaStatus,
    Volume { set: Option<u32>, delta: Option<i32>, mute: Option<bool> },
    VolumeStatus,
    Brightness { set: Option<u32>, delta: Option<i32> },
    BrightnessStatus,
    SystemStatus { deep: bool },
    FindFiles {
        query: Option<String>,
        ext: Vec<String>,
        period: Option<String>,
        /// Limit to the granted folder with this name ("in Downloads").
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
    },
    RefineFiles { keyword: String },
    OpenResult { index: usize },
    OpenFolder { name: String },
    CreateFolder { name: String, parent: Option<String> },
    RecycleResults { indexes: Vec<usize> },
    RenameResult { index: usize, new_name: String },
    MoveResults { indexes: Vec<usize>, folder: String },
    OpenSite { site: String },
    WebSearch { query: String },
    OpenProject { name: String, app: Option<String> },
    RunScript { project: String, script: String },
    Jobs,
    StopJob { which: Option<String> },
    RunRoutine { name: String },
    SaveRoutine { name: String, steps: Vec<Action> },
    ListRoutines,
    Undo,
    /// "Read the text I just copied": once, after a sensitivity check.
    ReadClipboard,
    ListDisplays,
    /// Move a window to display `display` (1 = primary; 0 = "the other
    /// display", valid only with exactly two).
    MoveToDisplay { target: Target, display: u32 },
    /// "Show numbers": number the visible controls of the window in front.
    ShowNumbers,
    /// "Choose twelve": a shown number, or a grid cell (preview, then press).
    Choose { n: u32 },
    ShowGrid,
    GridZoom { cell: u32 },
    HideMarks,
    /// Wi-Fi / Bluetooth / network / battery / power plan, or "all".
    DeviceStatus { what: String },
    PowerPlans,
    SetPowerPlan { name: String },
    /// Lock, sleep, (scheduled) restart or shutdown, cancel a pending one.
    Session { op: SessionOp },
    /// Open an allow-listed Settings page (manual route).
    OpenSettings { page: String },
    /// "Remind me in ten minutes to stretch" (text is literal).
    Remind { due: crate::reminders::Due, text: String },
    ListReminders,
    CancelReminders { about: Option<String> },
    /// Turn one opt-in alert rule on/off ("*last" = the last notice's rule).
    AlertRule { rule: String, on: bool },
    /// "Why did you tell me?"
    ExplainNotice,
    /// Daily briefing: next reminder, running jobs, latest notice, system.
    Briefing,
    /// "Open Notepad beside it on the right": launch, place next to the
    /// referenced window (None = the free side), leave the reference in place.
    OpenBeside { app: String, left: Option<bool>, of: Target },
    /// "Show me how you would group these by month": a move manifest, zero writes.
    OrganizePreview { by: String },
    /// "Tell me when this download finishes": one expiring watcher.
    WatchDownload,
    /// "Draft a message to Arun saying …" (body is literal).
    DraftMessage { to: String, body: String },
    /// "Send this draft to Arun": shown for review; ZENO never sends by itself.
    SendDraft { to: String },
    /// "Put this in the top-left corner", "center Notepad", "left third".
    /// `pos`: top_left, top_right, bottom_left, bottom_right, center,
    /// left_third, middle_third, right_third, top_half, bottom_half.
    Place { target: Target, pos: String },
    /// "Make this window bigger / smaller": percent change around its center.
    Resize { target: Target, pct: i32 },
    /// "Put Notepad and Calculator side by side", "tile my windows".
    /// Empty `targets` = the visible windows of allowed apps (up to 4).
    /// `layout`: side_by_side, stacked, grid.
    Arrange { targets: Vec<Target>, layout: String },
    /// "Make this full screen" (F11 where the app has it, else maximize).
    FullScreen { target: Target },
    /// "Close Calculator": the app's own close, which asks about unsaved work.
    CloseApp { target: Target },
    /// "What apps are open?"
    RunningApps,
    /// "Summarize result 2" / "summarize this document".
    DocSummary { doc: DocRef },
    /// "Read page 3 of result 1" (None = from the start, a page at a time).
    DocRead { doc: DocRef, page: Option<u32> },
    /// "Search result 1 for refund": lines with page / sheet / slide.
    DocSearch { doc: DocRef, query: String },
    /// "Find the emails / dates / amounts / phone numbers / links in it".
    DocExtract { doc: DocRef, what: String },
    /// "Compare result 1 and result 2".
    DocCompare { a: DocRef, b: DocRef },
    /// "What's the due date in this document?"
    DocAsk { doc: DocRef, question: String },
    /// "Save a summary of result 1": a new text file next to it.
    DocSaveSummary { doc: DocRef },
    /// "Copy results 1 and 2 to Documents" (never overwrites).
    CopyResults { indexes: Vec<usize>, folder: String },
    /// "Create a text file called notes in Documents [saying …]".
    CreateFile { name: String, parent: Option<String>, body: Option<String> },
    /// "Organize my Downloads by type" (reviewed move manifest).
    OrganizeApply { by: String, folder: Option<String> },
    /// "Find duplicate files in Downloads" (same size and content hash).
    FindDuplicates { folder: Option<String> },
    /// "What's taking space in Downloads?"
    FolderSizes { folder: Option<String> },
    /// "Zip results 1 to 3 [as photos]".
    Compress { indexes: Vec<usize>, name: Option<String> },
    /// "Extract result 2" (reviewed; into a new folder).
    ExtractArchive { index: usize },
    /// "Back up my Documents to Backups" (reviewed copy into a dated folder).
    BackupFolder { folder: String, dest: String },
    /// "Run work mode every weekday at nine" (reviewed: a standing rule).
    ScheduleRoutine { name: String, when: String },
    /// "What's scheduled?"
    ListSchedules,
    /// "Stop the work mode schedule" (None = all).
    StopSchedule { name: Option<String> },
    /// "Tell me when a PDF lands in Downloads" (`kind` "file" = any).
    WatchFolder { folder: String, kind: String },
    /// "Tell me if Chrome freezes or crashes".
    WatchApp { app: String },
    /// "Stop watching Downloads" (None = every watcher).
    StopWatching { what: Option<String> },
    /// "Open github.com in ZENO's browser" (automation browser).
    BrowseAuto { site: String },
    /// "Summarize this page" (automation browser).
    PageSummary,
    /// "Read the web page" (automation browser).
    PageRead,
    /// "Find refund on this page": the browser in use, automation or your own.
    FindOnPage { text: String },
    /// "List my tabs".
    BrowserTabs,
    /// "Switch to tab 2".
    SwitchTab { n: u32 },
    /// "Close tab 2".
    CloseTab { n: u32 },
    /// "Fill the search box with rust tutorials" (literal; never submits).
    FillField { field: String, value: String },
    /// "Download the annual report" (reviewed; into Downloads).
    PageDownload { name: String },
    /// "Test my internet": DNS and connection timing.
    NetworkTest,
    /// "What's using my network?"
    NetworkActivity,
    /// "Is my disk busy?"
    DiskActivity,
    /// "What starts with Windows?"
    StartupApps,
    /// "How much temp junk do I have?" / "clean up temp files" (reviewed).
    TempFiles { clean: bool },
    /// "Which background apps use the most memory?"
    BackgroundApps,
    /// "Git status of stayzy" (read-only).
    GitStatus { project: String },
    /// "What's in the stayzy project?"
    ProjectInfo { project: String },
    /// "Check stayzy for errors": reviewed build, then the errors explained.
    CheckErrors { project: String },
    /// "Why did the build fail?": the last script's output, explained.
    ExplainBuild,
    /// "Replace 'cat' with 'dog'" in the note ZENO opened (literal).
    ReplaceText { find: String, with: String },
    /// "Open the context menu" (Shift+F10 in the window in front).
    ContextMenu,
    /// "What's on my calendar today / tomorrow?"
    CalendarDay { offset_days: i32 },
    /// "What's on my calendar this week?"
    CalendarWeek { offset_days: i32 },
    /// "What's my next meeting?"
    CalendarNext,
    /// "Prepare a calendar entry for the dentist tomorrow at 10 am".
    PrepareEvent { title: String, due: crate::reminders::Due, minutes: u32 },
    /// "Check my email" / "any new emails?"
    EmailCheck { unread_only: bool },
    /// "Any important emails?"
    EmailImportant,
    /// "Emails from Arun".
    EmailFrom { name: String },
    /// "Reply to email 2 saying …" (reviewed draft to the mail app).
    EmailReply { index: usize, body: String },
    /// "What does this error mean?" / "explain my screen": the window in
    /// front, read (UIA text, then OCR) and explained.
    ExplainScreen { error: bool },
    /// "Select the last sentence" in the window in front.
    SelectText { span: Span },
    /// "Replace it with …", "delete the last sentence" (reviewed preview).
    EditText { span: Span, op: EditOp },
    /// "Drag report.pdf onto Archive" (reviewed; both ends are checked).
    DragDrop { item: String, dest: String },
    /// "What sound outputs do I have?"
    AudioOutputs,
    /// "Switch the sound to my headset" (reviewed).
    SetAudioOutput { name: String },
    /// "Suggest a fix for the build error": a reviewed diff.
    FixErrors { project: String },
    /// "Install the dependencies of stayzy" (reviewed; `scripts` = packages
    /// may run their install code).
    InstallDeps { project: String, scripts: bool },
    /// "Which Notepad windows are open?"
    ListWindows { app: String },
    /// "Switch to the other Notepad window" / "… window 2" / "the Notepad
    /// with budget in the title". `which`: "other", a number or title words.
    SwitchWindow { app: Option<String>, which: String },
    /// "Actually, use the other window": the last layout step, again.
    OtherWindow,
    /// Double or right click a named element.
    PointAt { name: String, how: crate::adapters::desktop::Mouse },
    /// "What fields are on this form?"
    FormFields,
    /// "Go to the email field".
    FocusField { name: String },
    /// "Paste it here" (reviewed: the text is shown first).
    Paste,
    /// "Turn on gaming mode" (reviewed) / "end gaming mode".
    ModeOn { mode: String },
    ModeOff,
    /// "How healthy is my battery?"
    BatteryReport,
    Temperatures,
    AudioInputs,
    /// "Open the preview": the dev server ZENO started.
    OpenPreview { project: String },
    /// "Restore the backup of my Documents" (reviewed; into a new folder).
    RestoreBackup { folder: String },
    /// "What folders do I use most?" / "open my usual folder".
    FrequentFolders { open: bool },
    /// "What went wrong?"
    Diagnose,
}

impl Action {
    /// Short human description for plans and history (no literal text).
    pub fn summary(&self) -> String {
        use Action::*;
        let tgt = |t: &Target| match t {
            Target::This => "this window".to_string(),
            Target::It => "the last window".to_string(),
            Target::App(a) if a == "browser" => "the browser".to_string(),
            Target::App(a) => app_name(a),
        };
        match self {
            OpenApp { app } => format!("Open {}", app_name(app)),
            SwitchApp { app } => format!("Switch to {}", app_name(app)),
            Window { target, cmd } => format!("{} {}", match cmd { ShowCmd::Minimize => "Minimize", ShowCmd::Maximize => "Maximize", ShowCmd::Restore => "Restore" }, tgt(target)),
            Snap { target, left } => format!("Snap {} to the {}", tgt(target), if *left { "left" } else { "right" }),
            Keys { chord } => format!("Press {chord}"),
            TypeText { text } => format!("Type {} characters in the focused field", text.chars().count()),
            Click { name } => format!("Activate \"{name}\""),
            Scroll { dir, pages } => format!("Scroll {} {} page{}", format!("{dir:?}").to_lowercase(), pages, if *pages == 1 { "" } else { "s" }),
            DescribeScreen => "Describe the window in front".into(),
            ReadScreen => "Read the window's text (OCR)".into(),
            Media { op } => format!("Media: {}", format!("{op:?}").to_lowercase()),
            MediaStatus => "Read what's playing".into(),
            Volume { set, delta, mute } => match (set, delta, mute) {
                (Some(v), _, _) => format!("Set volume to {v}%"),
                (_, Some(d), _) => format!("{} volume by {}", if *d > 0 { "Raise" } else { "Lower" }, d.abs()),
                (_, _, Some(true)) => "Mute".into(),
                (_, _, Some(false)) => "Unmute".into(),
                _ => "Volume".into(),
            },
            VolumeStatus => "Read the volume".into(),
            Brightness { set, delta } => match (set, delta) {
                (Some(v), _) => format!("Set brightness to {v}%"),
                (_, Some(d)) => format!("{} brightness by {}", if *d > 0 { "Raise" } else { "Lower" }, d.abs()),
                _ => "Brightness".into(),
            },
            BrightnessStatus => "Read the brightness".into(),
            SystemStatus { deep } => if *deep { "Measure CPU, memory, disk and GPU for 30 s".into() } else { "Read CPU, memory, disk and GPU".into() },
            FindFiles { .. } => "Search granted folders".into(),
            RefineFiles { keyword } => format!("Keep results matching \"{keyword}\""),
            OpenResult { index } => format!("Open result {index}"),
            OpenFolder { name } => format!("Open folder {name}"),
            CreateFolder { name, .. } => format!("Create folder \"{name}\""),
            RecycleResults { indexes } => format!("Move {} file(s) to the Recycle Bin", indexes.len()),
            RenameResult { index, new_name } => format!("Rename result {index} to \"{new_name}\""),
            MoveResults { indexes, folder } => format!("Move {} file(s) to {folder}", indexes.len()),
            OpenSite { site } => format!("Open {site}"),
            WebSearch { .. } => "Search the web".into(),
            OpenProject { name, .. } => format!("Open project {name}"),
            RunScript { project, script } => format!("Run \"{script}\" in {project}"),
            Jobs => "List background jobs".into(),
            StopJob { .. } => "Stop a background job".into(),
            RunRoutine { name } => format!("Run routine \"{name}\""),
            SaveRoutine { name, steps } => format!("Save routine \"{name}\" ({} steps)", steps.len()),
            ListRoutines => "List routines".into(),
            Undo => "Undo the last change".into(),
            ReadClipboard => "Read the clipboard text once".into(),
            ListDisplays => "List the displays".into(),
            ShowNumbers => "Number the controls in this window".into(),
            Choose { n } => format!("Choose {n}"),
            ShowGrid => "Show a grid over this window".into(),
            GridZoom { cell } => format!("Zoom into cell {cell}"),
            HideMarks => "Hide numbers and grid".into(),
            MoveToDisplay { target, display } => {
                if *display == 0 { format!("Move {} to the other display", tgt(target)) } else { format!("Move {} to display {display}", tgt(target)) }
            }
            DeviceStatus { what } => if what == "all" { "Read device and network status".into() } else { format!("Read {what} status") },
            PowerPlans => "List power plans".into(),
            SetPowerPlan { name } => format!("Switch the power plan to {name}"),
            Session { op } => match op {
                SessionOp::Lock => "Lock the PC".into(),
                SessionOp::Sleep => "Put the PC to sleep".into(),
                SessionOp::Restart { delay_s } => format!("Restart the PC in {}", human_delay(*delay_s)),
                SessionOp::Shutdown { delay_s } => format!("Shut down the PC in {}", human_delay(*delay_s)),
                SessionOp::CancelShutdown => "Cancel a scheduled shutdown or restart".into(),
            },
            OpenSettings { page } => format!("Open {page} settings"),
            OpenBeside { app, left, of } => format!("Open {} beside {}{}", app_name(app), tgt(of), match left { Some(true) => " on the left", Some(false) => " on the right", None => "" }),
            OrganizePreview { by } => format!("Preview grouping the results by {by} (no changes)"),
            WatchDownload => "Watch a download until it finishes".into(),
            DraftMessage { to, .. } => format!("Draft a message to {to}"),
            SendDraft { to } => format!("Send the draft to {to} (review)"),
            Place { target, pos } => format!("Place {} at the {}", tgt(target), pos.replace('_', " ")),
            Resize { target, pct } => format!("Make {} {} by {}%", tgt(target), if *pct > 0 { "bigger" } else { "smaller" }, pct.abs()),
            Arrange { targets, layout } => {
                let names: Vec<String> = targets.iter().map(tgt).collect();
                format!("Arrange {} {}", if names.is_empty() { "the open windows".to_string() } else { names.join(" and ") }, layout.replace('_', " "))
            }
            FullScreen { target } => format!("Make {} full screen", tgt(target)),
            CloseApp { target } => format!("Close {}", tgt(target)),
            RunningApps => "List the open apps".into(),
            DocSummary { doc } => format!("Summarize {}", doc_label(doc)),
            DocRead { doc, page } => match page {
                Some(p) => format!("Read page {p} of {}", doc_label(doc)),
                None => format!("Read {}", doc_label(doc)),
            },
            DocSearch { doc, .. } => format!("Search {}", doc_label(doc)),
            DocExtract { doc, what } => format!("Find {what} in {}", doc_label(doc)),
            DocCompare { a, b } => format!("Compare {} with {}", doc_label(a), doc_label(b)),
            DocAsk { doc, .. } => format!("Answer a question about {}", doc_label(doc)),
            DocSaveSummary { doc } => format!("Save a summary of {}", doc_label(doc)),
            CopyResults { indexes, folder } => format!("Copy {} to {folder}", if indexes.is_empty() { "the results".to_string() } else { format!("{} result(s)", indexes.len()) }),
            CreateFile { name, .. } => format!("Create the file \"{name}\""),
            OrganizeApply { by, folder } => format!("Organize {} by {by} (review)", folder.as_deref().unwrap_or("the results")),
            FindDuplicates { folder } => format!("Find duplicate files{}", folder.as_ref().map(|f| format!(" in {f}")).unwrap_or_default()),
            FolderSizes { folder } => format!("Show what takes space{}", folder.as_ref().map(|f| format!(" in {f}")).unwrap_or_default()),
            Compress { indexes, .. } => format!("Zip {}", if indexes.is_empty() { "the results".to_string() } else { format!("{} result(s)", indexes.len()) }),
            ExtractArchive { index } => format!("Extract result {index} (review)"),
            BackupFolder { folder, dest } => format!("Back up {folder} to {dest} (review)"),
            ScheduleRoutine { name, when } => format!("Schedule \"{name}\" {when} (review)"),
            ListSchedules => "List the schedules".into(),
            BrowseAuto { site } => format!("Open {site} in ZENO's browser"),
            NetworkTest => "Test the internet connection".into(),
            NetworkActivity => "Measure network activity".into(),
            DiskActivity => "Measure disk activity".into(),
            StartupApps => "List startup apps".into(),
            TempFiles { clean } => if *clean { "Clean temporary files (review)".into() } else { "Measure temporary files".into() },
            BackgroundApps => "Find background apps using resources".into(),
            GitStatus { project } => format!("Git status of {}", if project.is_empty() { "the project" } else { project }),
            ProjectInfo { project } => format!("Describe {}", if project.is_empty() { "the project" } else { project }),
            CheckErrors { project } => format!("Build {} and explain errors (review)", if project.is_empty() { "the project" } else { project }),
            ExplainBuild => "Explain the last build output".into(),
            ReplaceText { find, .. } => format!("Replace \"{find}\" in the note"),
            ContextMenu => "Open the context menu".into(),
            CalendarDay { offset_days } => format!("Read the calendar ({})", if *offset_days == 0 { "today" } else { "tomorrow" }),
            CalendarWeek { .. } => "Read this week's calendar".into(),
            CalendarNext => "Find the next calendar event".into(),
            PrepareEvent { title, .. } => format!("Prepare a calendar entry \"{title}\""),
            EmailCheck { unread_only } => if *unread_only { "Check unread email".into() } else { "Check email".into() },
            EmailImportant => "Find important email".into(),
            EmailFrom { name } => format!("Find email from {name}"),
            EmailReply { index, .. } => format!("Draft a reply to email {index} (review)"),
            ListWindows { app } => format!("List the {} windows", app_name(app)),
            SwitchWindow { app, which } => format!("Switch to {} {} window", if which == "other" { "the other".to_string() } else { format!("\"{which}\"") }, app.as_deref().map(app_name).unwrap_or_default()),
            OtherWindow => "Use the other window instead".into(),
            PointAt { name, how } => format!("{} \"{name}\"", if *how == crate::adapters::desktop::Mouse::Double { "Double-click" } else { "Right-click" }),
            FormFields => "List the form fields".into(),
            FocusField { name } => format!("Go to the \"{name}\" field"),
            Paste => "Paste the clipboard text (review)".into(),
            ModeOn { mode } => format!("Turn on {mode} mode (review)"),
            ModeOff => "End the performance mode".into(),
            BatteryReport => "Read the battery's health".into(),
            Temperatures => "Read the temperatures".into(),
            AudioInputs => "List the microphones".into(),
            OpenPreview { .. } => "Open the project preview".into(),
            RestoreBackup { folder } => format!("Restore the backup of {folder} (review)"),
            FrequentFolders { open } => if *open { "Open the most used folder".into() } else { "List the most used folders".into() },
            Diagnose => "Explain what went wrong".into(),
            SelectText { span } => format!("Select {}", span.label()),
            EditText { span, op } => match op {
                EditOp::Delete => format!("Delete {} (review)", span.label()),
                _ => format!("Change {} (review)", span.label()),
            },
            DragDrop { item, dest } => format!("Drag \"{item}\" onto \"{dest}\" (review)"),
            AudioOutputs => "List the sound outputs".into(),
            SetAudioOutput { name } => format!("Send sound to {name} (review)"),
            FixErrors { project } => format!("Suggest a fix for {} (review)", if project.is_empty() { "the project" } else { project }),
            InstallDeps { project, .. } => format!("Install the dependencies of {} (review)", if project.is_empty() { "the project" } else { project }),
            ExplainScreen { error } => if *error { "Explain the error on screen".into() } else { "Explain the window in front".into() },
            PageSummary => "Summarize the page".into(),
            PageRead => "Read the page".into(),
            FindOnPage { text } => format!("Find \"{text}\" on the page"),
            BrowserTabs => "List the browser tabs".into(),
            SwitchTab { n } => format!("Switch to tab {n}"),
            CloseTab { n } => format!("Close tab {n}"),
            FillField { field, value } => format!("Fill \"{field}\" ({} characters)", value.chars().count()),
            PageDownload { name } => format!("Download \"{name}\" (review)"),
            WatchFolder { folder, kind } => format!("Watch {folder} for a new {kind}"),
            WatchApp { app } => format!("Watch {} for freezes or crashes", app_name(app)),
            StopWatching { what } => format!("Stop watching {}", what.as_deref().unwrap_or("everything")),
            StopSchedule { name } => format!("Stop {}", name.as_ref().map(|n| format!("the \"{n}\" schedule")).unwrap_or_else(|| "all schedules".into())),
            Remind { .. } => "Create a reminder".into(),
            ListReminders => "List reminders".into(),
            CancelReminders { .. } => "Cancel reminders".into(),
            AlertRule { rule, on } => format!("Turn {} {} alerts", if *on { "on" } else { "off" }, if rule == "*last" { "the last".to_string() } else { crate::proactive::rule_name(rule).to_lowercase() }),
            ExplainNotice => "Explain the last notification".into(),
            Briefing => "Daily briefing".into(),
        }
    }
}

pub fn human_delay(s: u32) -> String {
    match s {
        s if s < 90 => format!("{s} seconds"),
        s if s < 5400 => format!("{} minutes", (s + 30) / 60),
        s => format!("{:.1} hours", s as f64 / 3600.0),
    }
}

/// Allow-listed Settings pages (ms-settings URIs) for manual routes.
pub const SETTINGS_PAGES: &[(&str, &str, &[&str])] = &[
    ("Bluetooth", "ms-settings:bluetooth", &["bluetooth", "bluetooth and devices", "devices"]),
    ("Wi-Fi", "ms-settings:network-wifi", &["wifi", "wi-fi", "wi fi", "wireless"]),
    ("Network", "ms-settings:network", &["network", "internet", "network and internet"]),
    ("Display", "ms-settings:display", &["display", "screen", "brightness", "monitor"]),
    ("Sound", "ms-settings:sound", &["sound", "audio", "speakers", "microphone"]),
    ("Power", "ms-settings:powersleep", &["power", "battery", "power and battery", "sleep", "power mode"]),
    ("Notifications", "ms-settings:notifications", &["notification", "notifications"]),
    ("Storage", "ms-settings:storagesense", &["storage", "disk", "storage sense"]),
    ("Startup apps", "ms-settings:startupapps", &["startup", "startup apps", "start up apps"]),
    ("Apps", "ms-settings:appsfeatures", &["apps", "installed apps"]),
    ("Privacy", "ms-settings:privacy", &["privacy", "privacy and security"]),
    ("Windows Update", "ms-settings:windowsupdate", &["update", "windows update", "updates"]),
];

pub fn settings_page(spoken: &str) -> Option<(&'static str, &'static str)> {
    let s = spoken.trim().trim_start_matches("the ").trim();
    SETTINGS_PAGES.iter().find(|(_, _, al)| al.contains(&s)).map(|(n, u, _)| (*n, *u))
}

pub fn app_name(id: &str) -> String {
    crate::adapters::desktop::app_by_id(id).map(|a| a.name.to_string()).unwrap_or_else(|| id.to_string())
}

// ------------------------------------------------------------------ numbers

/// "forty five" -> 45, "fifty percent" -> 50, "100" -> 100, Tamil tens
/// ("naarpathu" -> 40). Only for command slots.
pub fn number(s: &str) -> Option<u32> {
    let s = s.trim().trim_end_matches('%').trim_end_matches(" percent").trim_end_matches(" per cent").trim();
    if let Ok(n) = s.parse::<u32>() {
        return Some(n);
    }
    let unit = |w: &str| -> Option<u32> {
        Some(match w {
            "zero" => 0, "one" | "a" => 1, "two" => 2, "three" => 3, "four" => 4, "five" => 5, "six" => 6, "seven" => 7,
            "eight" => 8, "nine" => 9, "ten" => 10, "eleven" => 11, "twelve" => 12, "thirteen" => 13, "fourteen" => 14,
            "fifteen" => 15, "sixteen" => 16, "seventeen" => 17, "eighteen" => 18, "nineteen" => 19, "twenty" => 20,
            "thirty" => 30, "forty" | "fourty" => 40, "fifty" => 50, "sixty" => 60, "seventy" => 70, "eighty" => 80,
            "ninety" => 90, "hundred" => 100,
            // Tamil (romanised) tens and small numbers
            "ondru" | "onnu" => 1, "rendu" | "irandu" => 2, "moonu" | "moondru" => 3, "naalu" | "nangu" => 4, "anju" | "aindhu" => 5,
            "pathu" | "patthu" => 10, "irupathu" => 20, "muppathu" => 30, "naarpathu" | "narpathu" => 40,
            "aimpathu" | "ambathu" => 50, "arupathu" | "aruvathu" => 60, "ezhupathu" | "elupathu" => 70,
            "enpathu" | "embathu" => 80, "thonnooru" | "thonnuru" => 90, "nooru" => 100,
            _ => return None,
        })
    };
    let words: Vec<&str> = s.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty() && *w != "and").collect();
    if words.is_empty() || words.len() > 3 {
        return None;
    }
    if words.len() == 2 && words[1] == "hundred" {
        return unit(words[0]).map(|u| u * 100);
    }
    let mut total = 0;
    for w in words {
        total += unit(w)?;
    }
    Some(total)
}

// ------------------------------------------------------------------ parser

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap()
}

macro_rules! rx {
    ($name:ident, $p:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| re($p));
    };
}

const APP: &str = r"(?P<app>[\p{L}\p{M} .]{2,40}?)";
rx!(OPEN_APP, &format!(r"^(?:please\s+)?(?:open|launch|start|run)\s+(?:up\s+)?(?:the\s+|my\s+)?{APP}(?:\s+app)?$"));
rx!(SWITCH_APP, &format!(r"^(?:switch|go|change|move)\s+(?:back\s+)?(?:to|into)\s+(?:the\s+|my\s+)?{APP}(?:\s+app|\s+window)?$"));
rx!(BRING_APP, &format!(r"^(?:bring\s+(?:up\s+)?|show\s+(?:me\s+)?|focus\s+(?:on\s+)?)(?:the\s+|my\s+)?{APP}(?:\s+window)?$"));
rx!(TA_OPEN, &format!(r"^{APP}(?:-?a|-?ah|-?ai|-?vai|-?yai)?\s+(?:open\s+pannu(?:nga)?|thira(?:kkavum)?|thiranthu\s+vai|திற|திறக்கவும்|ஓபன்\s+பண்ணு)$"));
rx!(TA_SWITCH, &format!(r"^{APP}(?:-?ku|-?kku|க்கு)\s+(?:po|pongo|maaru|switch\s+pannu|போ|மாறு)$"));
rx!(WINDOW_CMD, r"^(?P<cmd>minimi[sz]e|maximi[sz]e|restore|un-?minimi[sz]e)\s+(?P<tgt>.+?)(?:\s+window)?$");
rx!(SNAP, r"^(?:snap|move|put)\s+(?P<tgt>.+?)\s+(?:to\s+|on\s+)?(?:the\s+)?(?P<dir>left|right)(?:\s+side|\s+half)?$");
rx!(TA_SNAP, r"^(?P<tgt>.+?)\s+(?P<dir>left|right)\s+side(?:-?la|-?le)?\s+(?:vai|vaiyi|vainga|podu)$");
rx!(PRESS, r"^(?:press|hit|push|tap)\s+(?P<keys>.+?)$");
rx!(CHOOSE, r"^(?:choose|pick|select|number|go\s+with|option|choose\s+number|pick\s+number|select\s+number|press\s+number|click\s+number|tap\s+number)\s+(?P<n>[\w -]+?)(?:\s+(?:pannu|please))?$");
rx!(GRID_ZOOM, r"^zoom\s+(?:in\s+)?(?:into|in\s+to|on|to)?\s*(?:cell\s+|square\s+|box\s+)?(?P<n>[\w-]+)$");
rx!(TO_DISPLAY, r"^(?:move|put|send|throw|take|drag)\s+(?P<tgt>.+?)\s+(?:over\s+)?(?:to|onto|on|into)\s+(?:the\s+|my\s+)?(?:(?:display|monitor|screen)\s+(?:number\s+)?(?P<n>[\w-]+)|(?P<ord>first|second|third|fourth|other|next|primary|main)\s+(?:display|monitor|screen))$");
rx!(TA_TO_DISPLAY, r"^(?P<tgt>idha|idhai|ithai|ithu|idhu|atha|adha|adhai|athu)\s+(?:(?:display|monitor|screen)\s+(?P<n>[\w]+)|(?P<ord>second|other|first|rendaavathu|rendavathu)\s+(?:display|monitor|screen))(?:-?ku|-?kku|-?la)?\s+(?:move\s+pannu|anuppu|maathu|podu|vai)$");
rx!(TYPE_FIELD, r"(?s)^(?:type|enter|write|search\s+for|find)\s+(?P<text>.+)$");
rx!(CLICK, r"^(?:click|press|select|choose|tap|activate|open)\s+(?:on\s+)?(?:the\s+)?(?P<name>.+?)(?:\s+(?:button|link|tab|menu|option|item))$");
rx!(CLICK_PLAIN, r"^(?:click|tap)\s+(?:on\s+)?(?:the\s+)?(?P<name>.+?)$");
rx!(SCROLL, r"^scroll\s+(?P<dir>up|down|left|right)(?:\s+(?:by\s+)?(?P<n>[\w -]+?)\s+(?:pages?|times|screens?))?$");
rx!(VOL_SET, r"^(?:set|change|put|turn)\s+(?:the\s+)?(?:volume|sound)\s+(?:to|at)\s+(?P<n>[\w -]+?)(?:\s*%|\s+percent)?$");
// "Turn the volume down to 20" names the level; "by 5" names the change.
rx!(LEVEL_TO, r"^(?:turn|bring|crank|lower|raise|increase|decrease|reduce|drop|put|set|keep|make|take)\s+(?:the\s+|my\s+)?(?P<what>volume|sound|(?:screen\s+)?brightness)\s+(?:(?:up|down|back)\s+)*(?:to|at)\s+(?P<n>[\w -]+?)(?:\s*%|\s+percent)?$");
rx!(LEVEL_BY, r"^(?:(?P<v>turn|bring|crank|lower|raise|increase|decrease|reduce|drop)\s+)?(?:the\s+|my\s+)?(?P<what>volume|sound|(?:screen\s+)?brightness)\s+(?:(?P<ud>up|down)\s+)?by\s+(?P<n>[\w -]+?)(?:\s*%|\s+percent)?$");
rx!(VOL_SET2, r"^(?:volume|sound)\s+(?:to\s+)?(?P<n>[\w -]+?)(?:\s*%|\s+percent)(?:\s+vai|\s+podu)?$");
rx!(VOL_UP, r"^(?:turn|crank)\s+(?:the\s+)?(?:volume|sound|it)\s+up|^(?:volume|sound)\s+up|^(?:raise|increase)\s+(?:the\s+)?(?:volume|sound)|^louder|^(?:volume|sound)\s+(?:koottu|kootu|athigam\s+pannu|increase\s+pannu)|^சத்தம்\s+கூட்டு");
rx!(VOL_DOWN, r"^(?:turn|bring)\s+(?:the\s+)?(?:volume|sound|it)\s+down|^(?:volume|sound)\s+down|^(?:lower|decrease|reduce)\s+(?:the\s+)?(?:volume|sound)|^quieter|^(?:volume|sound)\s+(?:kammi\s+pannu|korai|kurai|decrease\s+pannu)|^சத்தம்\s+குறை");
rx!(MUTE, r"^(?P<un>un)?mute(?:\s+(?:the\s+)?(?:sound|volume|audio|speakers?))?$|^(?:sound|volume)\s+(?P<off>off|on)$");
rx!(BRI_SET, r"^(?:set|change|put|turn)\s+(?:the\s+)?(?:screen\s+)?brightness\s+(?:to|at)\s+(?P<n>[\w -]+?)(?:\s*%|\s+percent)?$");
rx!(BRI_UP, r"^(?:increase|raise|turn\s+up)\s+(?:the\s+)?(?:screen\s+)?brightness|^brightness\s+up|^brighter|^brightness\s+(?:koottu|athigam\s+pannu)");
rx!(BRI_DOWN, r"^(?:decrease|lower|reduce|dim|turn\s+down)\s+(?:the\s+)?(?:screen\s+)?(?:brightness)?|^brightness\s+down|^dimmer|^brightness\s+(?:kammi\s+pannu|korai)");
rx!(FIND_FILES, r"^(?:find|search\s+for|look\s+for|show(?:\s+me)?|list)\s+(?:my\s+|all\s+)?(?P<what>.+?)(?:\s+(?:from|in|modified|changed)\s+(?P<period>today|yesterday|this\s+week|last\s+week|this\s+month))?$");
rx!(REFINE, r"^(?:only|just)\s+(?:show\s+|keep\s+)?(?:the\s+)?(?P<kw>.+?)$");
rx!(OPEN_RESULT, r"^open\s+(?:result\s+|file\s+|number\s+|the\s+)?(?P<n>[\w -]+?)(?:\s+(?:one|result|file))?$");
rx!(OPEN_FOLDER, r"^open\s+(?:the\s+|my\s+)?(?P<name>[\w .-]+?)\s+folder$");
rx!(CREATE_FOLDER, r#"^(?:create|make|new)\s+(?:a\s+)?(?:new\s+)?folder\s+(?:called|named)\s+["']?(?P<name>[^"'/\\:*?<>|]+?)["']?(?:\s+in\s+(?:my\s+|the\s+)?(?P<parent>[\w .-]+?))?$"#);
rx!(DELETE, r"^(?:delete|remove|trash|recycle)\s+(?:results?\s+|files?\s+|number\s+)?(?P<n>[\w ,-]+?)$");
rx!(RENAME, r#"^rename\s+(?:result\s+|file\s+|number\s+)?(?P<n>[\w -]+?)\s+to\s+["']?(?P<to>[^"'/\\:*?<>|]+?)["']?$"#);
rx!(MOVE_FILES, r"^move\s+(?:results?\s+|files?\s+|number\s+)?(?P<n>[\w ,-]+?|them|those|all)\s+(?:to|into)\s+(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?$");
rx!(OPEN_SITE, r"^(?:open|go\s+to|visit|navigate\s+to|browse\s+to)\s+(?P<site>(?:https?://)?[a-z0-9-]+(?:\.[a-z0-9-]+)+(?:/\S*)?)$");
rx!(WEB_SEARCH, r"^(?:search\s+the\s+web\s+for|web\s+search|google|search\s+online\s+for|look\s+up\s+online)\s+(?P<q>.+)$");
rx!(OPEN_PROJECT, r"^(?:open|start|load)\s+(?:the\s+|my\s+)?(?:project\s+)?(?P<name>[\w .-]+?)(?:\s+project)?\s+in\s+(?P<app>vs\s*code|visual\s+studio\s+code|antigravity|the\s+editor|my\s+editor|code)$");
rx!(OPEN_PROJECT2, r"^open\s+(?:the\s+|my\s+)?project\s+(?P<name>[\w .-]+?)$");
rx!(OPEN_PROJECT3, r"^(?:open|start|load)\s+(?:up\s+)?(?:the\s+|my\s+)?(?P<name>[\w .-]{0,40}?)\s*(?:project|workspace|code\s*base|repo|repository)(?:\s+folder)?$|^(?:en\s+|my\s+)?(?P<name2>[\w .-]{0,40}?)\s*project-?a?\s+(?:open\s+pannu|thira)$");
rx!(RUN_SCRIPT, r"^(?:run|start)\s+(?:the\s+)?(?:npm\s+)?(?:script\s+)?(?P<script>[a-z0-9:_-]+)(?:\s+(?:script|server))?\s+(?:in|for|on|of)\s+(?:the\s+|my\s+)?(?:project\s+)?(?P<project>[\w .-]+?)(?:\s+project)?$");
rx!(STOP_JOB, r"^(?:stop|kill|end|cancel)\s+(?:the\s+)?(?P<which>server|build|job|script|dev\s+server|download\s+alert|diagnostics|measurement)(?:\s+.*)?$");
rx!(RUN_ROUTINE, r#"^(?:start|run|begin|do|activate)\s+["']?(?P<name>[\w .'-]{2,40}?)["']?(?:\s+routine)?$"#);
rx!(SET_POWER_PLAN, r"^(?:switch|change|set|put)\s+(?:the\s+|my\s+)?(?:pc\s+|computer\s+|laptop\s+)?(?:power\s+(?:plan|mode)\s+)?(?:to|on)\s+(?:the\s+)?(?P<name>balanced|high\s+performance|power\s+saver|ultimate\s+performance|best\s+performance|battery\s+saver|power\s+saving)(?:\s+(?:mode|plan|power\s+plan))?$|^use\s+(?:the\s+)?(?P<name2>balanced|high\s+performance|power\s+saver|ultimate\s+performance)\s+(?:power\s+)?(?:plan|mode)$");
rx!(LOCK_PC, r"^(?:lock|lock\s+up)\s+(?:my\s+|the\s+)?(?:pc|computer|laptop|screen|workstation|system)$|^(?:pc|computer|laptop)\s+lock\s+pannu$");
rx!(SLEEP_PC, r"^(?:put|send)\s+(?:my\s+|the\s+)?(?:pc|computer|laptop|system)\s+to\s+sleep$|^sleep\s+(?:my\s+|the\s+)?(?:pc|computer|laptop)$");
rx!(POWER_OFF, r"^(?:please\s+)?(?:schedule\s+(?:a\s+)?)?(?P<op>restart|reboot|shut\s*down|turn\s+off|power\s+off)(?:\s+(?:my\s+|the\s+)?(?:pc|computer|laptop|system))?(?:\s+(?:in|after)\s+(?P<n>[\w -]+?)\s+(?P<u>minutes?|mins?|hours?|hrs?|seconds?|secs?))?$");
rx!(CANCEL_POWER, r"^(?:cancel|abort|stop)\s+(?:the\s+|my\s+)?(?:scheduled\s+|pending\s+)?(?:shut\s*down|restart|reboot)$");
rx!(OPEN_SETTINGS, r"^(?:open|show|go\s+to)\s+(?:the\s+|my\s+)?(?P<page>[a-z -]+?)\s+settings$");
rx!(ALERT_RULE, r"^(?P<verb>turn\s+on|enable|start|switch\s+on|turn\s+off|disable|stop|switch\s+off|mute)\s+(?:the\s+|my\s+)?(?P<what>low\s+battery|battery|high\s+cpu|cpu|high\s+memory|memory|ram|low\s+disk(?:\s+space)?|disk(?:\s+space)?|storage|network|internet|wifi|app\s+not\s+responding|not\s+responding|frozen\s+apps?|that|this)\s+(?:alerts?|warnings?|notifications?|notices?)$");
rx!(CANCEL_REMINDER, r"^(?:cancel|delete|remove|clear)\s+(?:all\s+)?(?:the\s+|my\s+)?(?:reminders?|timers?)(?:\s+(?:about|for|to)\s+(?P<about>.+))?$|^stop\s+(?:the\s+)?timer$");
rx!(OPEN_BESIDE, r"^(?:open|launch|start|put)\s+(?:the\s+|my\s+)?(?P<app>[\p{L}\p{M} .]{2,40}?)\s+(?:beside|next\s+to|alongside|to\s+the\s+side\s+of)\s+(?P<tgt>it|that|this|this\s+window|that\s+window|[\p{L}\p{M} .]{2,40}?)(?:\s+(?:on|to)\s+the\s+(?P<side>left|right)(?:\s+side)?)?$");
rx!(ORGANIZE, r"^(?:show\s+me\s+how\s+(?:you\s+)?(?:would|will|can)\s+|preview\s+|how\s+would\s+you\s+)(?:group|grouping|organi[sz]e|organi[sz]ing|sort|arrange)(?:\s+(?:these|those|them|the\s+results|the\s+files|my\s+files))?\s+by\s+(?P<by>month|type|year)(?:[.,;]?\s+(?:don'?t|do\s+not)\s+move\s+(?:them|anything)(?:\s+yet)?)?$");
rx!(WATCH_DOWNLOAD, r"^(?:tell\s+me|let\s+me\s+know|notify\s+me|ping\s+me)\s+when\s+(?:this|the|my)\s+download\s+(?:finishes|is\s+done|completes|is\s+finished|is\s+complete)$");
rx!(DRAFT_MSG, r"(?s)^(?:draft|write|compose)\s+(?:a\s+|an\s+)?(?:message|email|mail|reply|note)\s+to\s+(?P<to>[\p{L} .'-]{2,40}?)\s+(?:saying|that\s+says|:)\s+(?P<body>.+)$");
rx!(SEND_DRAFT, r"^send\s+(?:this|the|my)\s+(?:draft|message|email|mail|reply)\s+to\s+(?P<to>[\p{L} .'-]{2,40})$");
rx!(PLACE, r"^(?:put|move|snap|place|send)\s+(?P<tgt>.+?)\s+(?:in|to|on|into|at)\s+(?:the\s+)?(?P<pos>top[\s-]?left|top[\s-]?right|bottom[\s-]?left|bottom[\s-]?right|left\s+third|middle\s+third|cent(?:er|re)\s+third|right\s+third|top\s+half|bottom\s+half|top|bottom|cent(?:er|re)|middle)(?:\s+(?:corner|quarter|of\s+the\s+screen|part|side))?$");
rx!(CENTER, r"^cent(?:er|re)\s+(?P<tgt>.+?)(?:\s+window)?(?:\s+on\s+(?:the\s+)?screen)?$");
rx!(RESIZE, r"^(?:make|resize)\s+(?P<tgt>.+?)\s+(?:a\s+(?P<bit>(?:little|bit|lot)(?:\s+bit)?)\s+)?(?P<how>bigger|larger|smaller|wider|narrower|taller|shorter)$");
rx!(SIDE_BY_SIDE, r"^(?:put|place|arrange|show|set|keep|open)\s+(?:the\s+|my\s+)?(?P<a>[\p{L}\p{M} .]{2,40}?)\s+(?:and|&)\s+(?:the\s+|my\s+)?(?P<b>[\p{L}\p{M} .]{2,40}?)\s+(?P<how>side\s+by\s+side|next\s+to\s+each\s+other|one\s+above\s+the\s+other|stacked|top\s+and\s+bottom)$");
rx!(TILE, r"^(?:tile|arrange|organi[sz]e|split)\s+(?:all\s+)?(?:of\s+)?(?:my\s+|the\s+)?(?:open\s+)?windows(?:\s+(?:in\s+a\s+)?grid)?$|^(?:windows|window)\s+(?:ellam\s+)?arrange\s+pannu$");
rx!(FULLSCREEN, r"^(?:make|put|turn|set)\s+(?P<tgt>.+?)\s+(?:to\s+|in\s+|into\s+)?full[\s-]?screen(?:\s+mode)?$|^full[\s-]?screen\s+(?P<tgt2>.+?)$|^(?P<tgt3>.+?)\s+full[\s-]?screen(?:\s+(?:pannu|podu))$");
rx!(CLOSE_APP, r"^(?:close|quit|exit)\s+(?:the\s+|my\s+)?(?P<tgt>[\p{L}\p{M} .]{2,40}?)(?:\s+app|\s+window)?$|^(?P<tgt2>[\p{L}\p{M} .]{2,40}?)(?:-?a|-?ah|-?ai)?\s+(?:close\s+pannu|moodu|மூடு)$");
rx!(DOC_SUMMARY, r"^(?:summari[sz]e|sum\s+up|give\s+me\s+(?:a\s+)?(?:short\s+)?summary\s+of|what(?:'s|\s+is)\s+in|what\s+does)\s+(?P<doc>.+?)(?:\s+(?:say|about|briefly))?$|^(?P<doc2>.+?)\s+(?:summary\s+(?:kudu|sollu|podu)|summari[sz]e\s+pannu)$");
rx!(DOC_READ, r"^read\s+(?:out\s+)?(?:page\s+(?P<p>[\w-]+)\s+of\s+)?(?P<doc>.+?)(?:\s+(?:aloud|out\s+loud|to\s+me))?$|^(?P<doc2>.+?)\s+(?:padi|padinga|read\s+pannu)$");
rx!(DOC_SEARCH, r"^(?:search|look\s+(?:through|in))\s+(?P<doc>.+?)\s+for\s+(?P<q>.+)$|^find\s+[\x22']?(?P<q2>.+?)[\x22']?\s+in\s+(?P<doc2>.+)$");
rx!(DOC_EXTRACT, r"^(?:find|extract|list|get|pull\s+out|show(?:\s+me)?)\s+(?:all\s+)?(?:the\s+)?(?P<what>emails?|email\s+addresses|phone\s+numbers?|phones|dates|deadlines|amounts|prices|totals|money|links|urls|web\s+addresses)\s+(?:in|from|of)\s+(?P<doc>.+)$");
rx!(DOC_COMPARE, r"^compare\s+(?P<a>.+?)\s+(?:and|with|to|against)\s+(?P<b>.+)$|^(?P<a2>.+?)\s+(?:and|um)\s+(?P<b2>.+?)\s+compare\s+pannu$");
rx!(DOC_ASK, r"^(?:according\s+to|in|based\s+on)\s+(?P<doc>.+?)[,:]\s*(?P<q>.+\?)$|^(?P<q2>(?:what|when|who|whom|how|where|which|why|is|are|does|do|did|was|were)\b.+?)\s+(?:in|according\s+to|from)\s+(?P<doc2>result\s+[\w-]+|this\s+(?:document|file|pdf|sheet|spreadsheet|presentation)|it|that\s+(?:document|file)|[\p{L}\p{N} _.()-]+\.(?:pdf|docx|xlsx|pptx|txt|md|csv))\??$");
rx!(DOC_SAVE_SUMMARY, r"^(?:save|write|create|make)\s+(?:a\s+)?(?:short\s+)?summary\s+(?:file\s+)?(?:of|for)\s+(?P<doc>.+?)(?:\s+(?:as|to|in)\s+a\s+(?:file|document|text\s+file))?$");
rx!(COPY_FILES, r"^copy\s+(?:results?\s+|files?\s+|number\s+)?(?P<n>[\w ,-]+?|them|those|all|these)\s+(?:to|into)\s+(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?$");
rx!(CREATE_FILE, r#"(?is)^(?:create|make|new|start)\s+(?:a\s+)?(?:new\s+)?(?P<kind>text\s+file|text\s+document|note\s+file|markdown\s+file|notes\s+file|file|document)\s+(?:called|named)\s+["']?(?P<name>[^"'/\\:*?<>|]+?)["']?(?:\s+in\s+(?:my\s+|the\s+)?(?P<parent>[\w .-]+?))?(?:\s+(?:saying|with\s+the\s+text|containing|that\s+says)\s+(?P<body>.+))?$"#);
rx!(ORGANIZE_APPLY, r"^(?:organi[sz]e|sort|group|tidy\s+up|clean\s+up)\s+(?:my\s+|the\s+)?(?:(?P<what>them|these|those|the\s+results|the\s+files)|(?P<folder>[\w .-]+?)(?:\s+folder)?)\s+by\s+(?P<by>type|file\s+type|kind|month|year|date)$|^(?P<folder2>[\w .-]+?)\s+(?:folder-?a?\s+)?(?:type\s+wise|type\s+padi)\s+(?:organi[sz]e|arrange|sort)\s+pannu$");
rx!(DUPLICATES, r"^(?:find|show(?:\s+me)?|check\s+for|look\s+for|list|any)\s+(?:the\s+)?(?:duplicate|duplicated|same)\s*(?:files?|copies|photos|documents)?(?:\s+in\s+(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?)?$|^(?P<folder2>[\w .-]+?)-?la\s+duplicate\s+files?\s+(?:irukka|kandupidi|check\s+pannu)$");
rx!(SIZES, r"^(?:what(?:'s|\s+is)\s+(?:taking|using|eating)\s+(?:up\s+)?(?:the\s+most\s+|so\s+much\s+|all\s+the\s+|my\s+)?(?:disk\s+)?(?:space|storage)|show\s+(?:me\s+)?(?:the\s+)?(?:biggest|largest)\s+(?:files|folders|items)|how\s+big\s+is|how\s+much\s+space\s+(?:does|is)(?:\s+used\s+by)?)(?:\s+(?:in|on|of)\s+)?(?:\s*(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?(?:\s+(?:use|take|taking))?)?$");
rx!(COMPRESS, r#"^(?:zip|compress)\s+(?:up\s+)?(?:results?\s+|files?\s+|number\s+)?(?P<n>[\w ,-]+?|them|those|all|these|the\s+results)(?:\s+(?:into|as|to|in)\s+(?:a\s+zip\s+(?:file\s+)?(?:called|named)\s+)?["']?(?P<name>[^"'/\\:*?<>|]+?)["']?)?$"#);
rx!(EXTRACT_ZIP, r"^(?:extract|unzip|unpack|open\s+up)\s+(?:result\s+|file\s+|number\s+|archive\s+)?(?P<n>[\w-]+?)$");
rx!(BACKUP, r"^back\s*up\s+(?:my\s+|the\s+)?(?P<src>[\w .-]+?)(?:\s+folder)?\s+(?:to|into|in|on)\s+(?:my\s+|the\s+)?(?P<dst>[\w .-]+?)(?:\s+folder)?$");
rx!(SCHEDULE1, r#"^(?:run|start|do|play|open)\s+(?:the\s+|my\s+)?["']?(?P<name>[\w .'-]{2,40}?)["']?(?:\s+routine)?\s+(?P<when>(?:every|each|daily|everyday|on\s+weekdays|on\s+weekends|on\s+(?:mon|tues|wednes|thurs|fri|satur|sun)days?)\b.+)$"#);
rx!(SCHEDULE2, r#"^(?P<when>(?:every|each|daily|everyday|on\s+weekdays|on\s+weekends)\b.+?)\s*,?\s+(?:run|start|do)\s+(?:the\s+|my\s+)?["']?(?P<name>[\w .'-]{2,40}?)["']?(?:\s+routine)?$"#);
rx!(SCHEDULE3, r#"^schedule\s+(?:the\s+|my\s+)?["']?(?P<name>[\w .'-]{2,40}?)["']?(?:\s+routine)?\s+(?:for\s+|to\s+run\s+)?(?P<when>(?:every|each|daily|everyday|on\s+)\b.+)$"#);
rx!(STOP_SCHEDULE, r#"^(?:stop|cancel|delete|remove|turn\s+off|clear)\s+(?:all\s+)?(?:the\s+|my\s+)?(?:["']?(?P<name>[\w .'-]{2,40}?)["']?\s+)?(?:routine\s+)?schedules?$"#);
rx!(WATCH_FOLDER, r"^(?:tell\s+me|let\s+me\s+know|notify\s+me|alert\s+me|ping\s+me)\s+(?:when|if|once)\s+(?:a|an|any|the)?\s*(?:new\s+)?(?P<what>files?|pdfs?|photos?|images?|pictures?|screenshots?|videos?|documents?|zips?|archives?|songs?|downloads?)\s+(?:appears?|arrives?|comes?(?:\s+in)?|lands?|shows?\s+up|is\s+added|gets?\s+added|is\s+saved|gets?\s+saved|are\s+added)\s+(?:in|into|to)\s+(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?$");
rx!(WATCH_APP, r"^(?:tell\s+me|let\s+me\s+know|notify\s+me|alert\s+me|warn\s+me|watch)\s+(?:if|when|whether)?\s*(?:the\s+|my\s+)?(?P<app>[\p{L}\p{M} .]{2,40}?)\s+(?:crashes|freezes|stops\s+responding|hangs|closes|quits|is\s+not\s+responding|goes\s+unresponsive|for\s+crashes|for\s+freezes)(?:\s+or\s+(?:crashes|freezes|closes|hangs|stops\s+responding))?$");
rx!(STOP_WATCH, r"^(?:stop|cancel|quit)\s+watching(?:\s+(?:the\s+|my\s+)?(?P<what>[\w .-]+?))?$");
rx!(BROWSE_AUTO, r"^(?:open|go\s+to|visit|browse(?:\s+to)?|load)\s+(?P<site>(?:https?://)?[a-z0-9-]+(?:\.[a-z0-9-]+)+(?:/\S*)?)\s+(?:in|with|using|on)\s+(?:the\s+)?(?:zeno(?:'s)?\s+browser|automation(?:\s+browser)?|automated\s+browser|your\s+browser)$");
rx!(SWITCH_TAB, r"^(?:switch\s+to|go\s+to|show(?:\s+me)?|open)\s+(?:the\s+)?(?:tab\s+(?:number\s+)?(?P<n>[\w-]+)|(?P<ord>first|second|third|fourth|fifth|sixth|last)\s+tab)$");
rx!(CLOSE_TAB, r"^close\s+(?:the\s+)?(?:tab\s+(?:number\s+)?(?P<n>[\w-]+)|(?P<ord>first|second|third|fourth|fifth|sixth|last)\s+tab)$");
rx!(FILL_FIELD, r"(?is)^fill\s+(?:in\s+|out\s+)?(?:the\s+)?(?P<field>[\p{L}\p{N} .'-]{2,40}?)(?:\s+(?:field|box|input|bar))?\s+with\s+(?P<value>.+)$|^(?:enter|put)\s+(?P<value2>.+?)\s+in(?:to)?\s+the\s+(?P<field2>[\p{L}\p{N} .'-]{2,40}?)\s+(?:field|box|input|bar)$");
rx!(FIND_ON_PAGE, r#"(?is)^(?:find|search(?:\s+for)?|look\s+for|show(?:\s+me)?|where\s+is)\s+(?:the\s+(?:word|words|text|phrase)\s+)?["'“]?(?P<t>.+?)["'”]?\s+(?:on|in)\s+(?:this|the)\s+(?:web\s*)?(?:page|site|website|webpage)$|^(?:indha\s+)?(?:web\s*)?page-?la\s+(?P<t2>.+?)\s+(?:thedu|thedunga|find\s+pannu|search\s+pannu)$|^(?:இந்த\s+)?(?:page-ல்|பக்கத்தில்|பேஜ்ல)\s+(?P<t3>.+?)\s+(?:தேடு|தேடுங்க)$"#);
rx!(PAGE_DOWNLOAD, r"^download\s+(?:the\s+)?(?P<name>[\p{L}\p{N} .'()-]{2,80}?)(?:\s+(?:link|file|pdf|button))?(?:\s+(?:from\s+this\s+page|on\s+this\s+page))?$");
rx!(GIT_STATUS, r"^(?:git\s+status|show\s+(?:the\s+)?git\s+status|what(?:'s|\s+has|\s+have\s+i)?\s+changed)(?:\s+(?:of|for|in|on)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]+?)(?:\s+project)?)?$");
rx!(PROJECT_INFO, r"^(?:what(?:'s|\s+is)\s+in|describe|analy[sz]e|tell\s+me\s+about)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]*?)\s*(?:project|code\s*base|repo|repository)(?:\s+structure)?$");
rx!(CHECK_ERRORS, r"^(?:check|build|compile|test)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]*?)\s*(?:project\s+)?(?:for\s+errors|and\s+(?:check|show|find|explain)\s+(?:the\s+)?errors|errors)$|^(?:check|find|show)\s+(?:the\s+)?errors\s+in\s+(?:the\s+|my\s+)?(?P<p2>[\w .-]+?)(?:\s+project)?$");
rx!(REPLACE_TEXT, r#"(?is)^(?:in\s+(?:the\s+)?(?:note|notepad)\s*,?\s+)?(?:replace|change)\s+["'“”]?(?P<find>.+?)["'“”]?\s+(?:with|to|into)\s+["'“”]?(?P<with>.+?)["'“”]?(?:\s+in\s+(?:the\s+)?(?:note|notepad|document))?$"#);
rx!(EMAIL_FROM, r"^(?:show\s+(?:me\s+)?|find\s+|any\s+|check\s+(?:for\s+)?)?(?:the\s+|my\s+)?(?:latest\s+|recent\s+|new\s+)?(?:emails?|mails?|messages?)\s+from\s+(?P<name>[\p{L}\p{N} .@'-]{2,60})$|^(?P<name2>[\p{L} .'-]{2,40}?)\s+(?:kitta\s+irundhu|kittendhu)\s+(?:mail|email)\s+(?:vandhucha|irukka)$");
rx!(EMAIL_REPLY, r"(?is)^reply\s+to\s+(?:email|mail|message)\s+(?:number\s+)?(?P<n>[\w-]+)\s+(?:saying|with|:)\s+(?P<body>.+)$");
rx!(PREPARE_EVENT, r"(?is)^(?:prepare|create|make|add|draft)\s+(?:an?\s+)?(?:calendar\s+)?(?:entry|event|meeting|appointment)\s+(?:for\s+|called\s+)?(?P<title>.+?)\s+(?P<when>(?:today|tomorrow|at|in)\b.+?)(?:\s+for\s+(?P<mins>\d{1,3})\s+minutes)?$");
rx!(SAVE_ROUTINE, r#"^(?:when\s+i\s+say|create\s+(?:a\s+)?routine\s+(?:called|named))\s+["']?(?P<name>[\w .'-]{2,40}?)["']?\s*(?:,\s*(?:then\s+)?|\s+then\s+)(?:you\s+)?(?:should\s+)?(?P<steps>.+)$"#);

const UNIT: &str = r"(?:the\s+|that\s+|this\s+)?(?:(?P<pos>first|second|third|fourth|fifth|last|final|kadaisi|mudhal|previous)\s+)?(?P<unit>sentence|line|paragraph|word|vaarthai|vari)(?:\s+(?:number\s+)?(?P<n>[a-z0-9]+))?";
rx!(SEL_UNIT, &format!(r"(?i)^(?:select|highlight|mark)\s+{UNIT}$"));
rx!(SEL_UNIT_TA, &format!(r"(?i)^{UNIT}(?:-?a|-?ai|-?ah)?\s+(?:select|highlight)\s+pannu(?:nga)?$"));
rx!(SEL_BETWEEN, r#"(?i)^(?:select|highlight)\s+(?:the\s+text\s+|everything\s+)?from\s+["“']?(?P<a>.+?)["”']?\s+(?:to|until|through|up\s+to)\s+["”“']?(?P<b>.+?)["”']?$"#);
rx!(SEL_PHRASE, r#"(?i)^(?:select|highlight)\s+(?:the\s+)?(?:(?:text|words?|phrase)\s+["“']?(?P<a>.+?)["”']?|["“](?P<b>.+?)["”])$"#);
rx!(EDIT_CUR, r"(?is)^(?:replace|change)\s+(?:it|that|this|the\s+selection|the\s+selected\s+text|selected\s+text)\s+(?:with|to|by)\s+(?P<with>.+)$");
rx!(EDIT_UNIT, &format!(r"(?is)^(?:replace|change)\s+{UNIT}\s+(?:with|to|by)\s+(?P<with>.+)$"));
rx!(DEL_CUR, r"(?i)^(?:delete|remove|erase)\s+(?:the\s+selection|the\s+selected\s+text|selected\s+text)$");
rx!(DEL_UNIT, &format!(r"(?i)^(?:delete|remove|erase)\s+{UNIT}$"));
rx!(CASE_EDIT, &format!(r"(?i)^(?:make|change|turn|convert)\s+(?:(?P<cur>it|that|this|the\s+selection|the\s+selected\s+text)|{UNIT})\s+(?:in|into\s+|to\s+|)\s*(?P<case>upper\s*case|capitals?|all\s+caps|lower\s*case|small\s+letters)$"));
rx!(INSERT_AT, &format!(r"(?is)^(?:insert|add)\s+(?P<text>.+?)\s+(?P<where>before|after)\s+(?:(?P<cur>the\s+selection|the\s+selected\s+text)|{UNIT})$"));
rx!(DRAG, r#"(?i)^drag\s+(?:and\s+drop\s+)?(?:the\s+)?(?:file\s+|item\s+)?["“]?(?P<a>.+?)["”]?\s+(?:and\s+drop\s+(?:it\s+)?)?(?:onto|on\s+to|into|in\s+to|to|on|over)\s+(?:the\s+)?["“]?(?P<b>.+?)["”]?(?:\s+folder)?$"#);
const SOUND: &str = r"(?:sound|audio|music|output|speakers?|sound\s+output|audio\s+output|output\s+device|audio\s+device)";
rx!(OUT_LIST, &format!(r"^(?:what|which|list|show(?:\s+me)?)\s+(?:are\s+)?(?:the\s+|my\s+|all\s+)*(?:sound|audio|playback)\s+(?:outputs?|devices?|output\s+devices?)(?:\s+(?:do\s+i\s+have|are\s+(?:there|available|connected)))?$|^where\s+is\s+(?:the\s+|my\s+)?{SOUND}\s+(?:playing|going)$"));
rx!(OUT_SET, &format!(r"^(?:switch|change|move|send|route|set|put)\s+(?:the\s+|my\s+)?{SOUND}\s+(?:over\s+)?(?:to|through|on)\s+(?:the\s+|my\s+)?(?P<d>.+?)$|^(?:play|use)\s+(?:the\s+)?(?:sound|audio|music)\s+(?:through|on|from)\s+(?:the\s+|my\s+)?(?P<d2>.+?)$"));
rx!(OUT_SET2, r"^(?:switch|change)\s+to\s+(?:the\s+|my\s+)?(?P<d>headset|headphones?|earphones?|earbuds|buds|airpods|(?:laptop\s+)?speakers?|tv|hdmi)$|^use\s+(?:the\s+|my\s+)?(?P<d2>headset|headphones?|earphones?|earbuds|airpods|(?:laptop\s+)?speakers?)(?:\s+for\s+(?:sound|audio))?$|^(?:sound|audio)(?:-?a|-?ai)?\s+(?P<d3>.+?)(?:-?ku|-?kku|-?la)\s+(?:maathu|maatthu|anuppu|vai|podu|switch\s+pannu)$");
rx!(FIX_ERRORS, r"^(?:fix|correct|solve|repair)\s+(?:the\s+|that\s+|this\s+|those\s+)?(?:build\s+|compile\s+|code\s+|compiler\s+)?(?:errors?|bugs?|build|code)(?:\s+(?:in|of|for)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]+?)(?:\s+project)?)?$|^(?:suggest|propose|show(?:\s+me)?|give\s+me)\s+(?:a\s+|the\s+)?(?:fix|correction)(?:\s+for\s+(?:the\s+|that\s+|this\s+)?(?:build\s+)?(?:errors?|it|that))?(?:\s+(?:in|of|for)\s+(?:the\s+|my\s+)?(?P<p2>[\w .-]+?)(?:\s+project)?)?$|^(?:(?P<p3>[\w .-]+?)\s+)?errors?(?:-?a|-?ah|-?ai)?\s+(?:fix|sari)\s+pannu$");
rx!(INSTALL_DEPS, r"^(?:install|update|get|download)\s+(?:the\s+|all\s+|all\s+the\s+|my\s+)?(?:project\s+|npm\s+|python\s+|pip\s+)?(?:dependencies|deps|packages|node\s+modules|requirements)(?:\s+(?:in|of|for)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]+?)(?:\s+project)?)?(?P<s>\s+with\s+(?:the\s+)?install\s+scripts)?$|^(?:run\s+)?npm\s+(?:install|ci)(?:\s+(?:in|for)\s+(?:the\s+|my\s+)?(?P<p2>[\w .-]+?)(?:\s+project)?)?$|^(?P<p3>[\w .-]+?)\s+dependencies\s+install\s+pannu$");

rx!(WIN_LIST, &format!(r"^(?:which|what|list|show(?:\s+me)?)\s+(?:(?:my|the|all)\s+)*{APP}\s+windows(?:\s+are\s+open|\s+do\s+i\s+have(?:\s+open)?)?$"));
rx!(WIN_OTHER, r"^(?:switch|go|change)\s+to\s+(?:the\s+|my\s+)?(?:other|next|second)\s+(?:(?P<app>[\p{L}\p{M} .]{2,40}?)(?:\s+(?:window|instance))?)$");
rx!(WIN_NTH, r"^(?:switch|go|change)\s+to\s+(?:the\s+|my\s+)?(?P<app>[\p{L}\p{M} .]{2,40}?)\s+(?:window\s+(?:number\s+)?(?P<n>[\w-]+)|(?:window\s+)?(?:with|called|named|showing|that\s+says)\s+(?P<t>.+?)(?:\s+(?:in\s+(?:the|its)\s+title|open))?)$");
rx!(POINT, r"(?i)^(?P<how>double|right)[\s-]?click\s+(?:on\s+)?(?:the\s+)?(?P<name>.+?)$");
rx!(FOCUS_FIELD, r"^(?:go\s+to|jump\s+to|focus(?:\s+on)?|click\s+(?:on\s+|in(?:to)?\s+)?|move\s+to)\s*(?:the\s+)?(?P<name>[\p{L}\p{N} .'-]{2,60}?)\s+(?:field|box|input)$");
rx!(MODE_ON, r"^(?:turn\s+on|start|enable|activate|switch\s+to|go\s+(?:in)?to|enter|use)\s+(?:the\s+)?(?P<m>gaming|game|performance|productivity|work\s+performance|battery|battery\s+saving|power\s+saving)\s+mode$|^(?P<m2>gaming|game|battery|productivity)\s+mode\s+(?:on(?:\s+pannu)?|podu|start\s+pannu)$");
rx!(MODE_OFF, r"^(?:turn\s+off|end|stop|exit|leave|disable|quit)\s+(?:the\s+|this\s+)?(?:(?:gaming|game|performance|productivity|battery|battery\s+saving|power\s+saving)\s+)?mode$|^(?:gaming|game|battery|productivity)\s+mode\s+(?:off(?:\s+pannu)?|niruthu|stop\s+pannu)$");
rx!(PREVIEW, r"^(?:open|show(?:\s+me)?)\s+(?:the\s+|my\s+)?(?:web\s+|project\s+|app\s+|local\s+)?(?:preview|localhost|dev\s+server|local\s+server|local\s+site)(?:\s+(?:page|in\s+(?:the|my)\s+browser))?(?:\s+(?:of|for)\s+(?:the\s+|my\s+)?(?P<p>[\w .-]+?))?$");
rx!(RESTORE_BACKUP, r"^restore\s+(?:the\s+|my\s+|a\s+)?(?:(?:latest\s+|last\s+)?back\s*up\s+(?:of|for)\s+(?:my\s+|the\s+)?(?P<a>[\w .-]+?)|(?P<b>[\w .-]+?)\s+(?:folder\s+)?(?:from\s+(?:the\s+|its\s+|my\s+)?(?:last\s+|latest\s+)?)?back\s*up)(?:\s+folder)?$");

fn unit_span(c: &regex::Captures) -> Option<Span> {
    let pos = match (c.name("pos").map(|m| m.as_str().to_lowercase()), c.name("n")) {
        (Some(p), None) => match p.as_str() {
            "first" | "mudhal" => Pos::First,
            "last" | "final" | "kadaisi" | "previous" => Pos::Last,
            "second" => Pos::Nth(2),
            "third" => Pos::Nth(3),
            "fourth" => Pos::Nth(4),
            _ => Pos::Nth(5),
        },
        (None, Some(n)) => Pos::Nth(number(&n.as_str().to_lowercase()).filter(|n| *n >= 1)?),
        _ => return None,
    };
    Some(match c["unit"].to_lowercase().as_str() {
        "sentence" => Span::Sentence(pos),
        "line" | "vari" => Span::Line(pos),
        "paragraph" => Span::Paragraph(pos),
        _ => Span::Word(pos),
    })
}

/// The name in "start work mode", whatever else the words could mean.
pub fn routine_asked_for(raw: &str) -> Option<String> {
    let n = raw.trim().trim_end_matches(['.', '!', '?', ',']).to_lowercase();
    RUN_ROUTINE.captures(&n).map(|c| c["name"].trim().to_string())
}

/// Selecting and editing text, dragging, the sound output, code fixes and
/// dependencies. Tried first: "delete the last line" is not a file command.
fn parse_edit(n: &str, raw: &str) -> Option<Action> {
    use Action::*;
    let r = raw.trim();
    let r_cmd = r.trim_end_matches(['.', '!', '?', ',']).trim();
    let lit = |s: &str| Some(crate::parser::clean_literal(s)).filter(|t| !t.trim().is_empty() && t.chars().count() <= 2000);
    if matches!(n, "select all the text" | "select everything" | "select all text" | "select the whole text" | "ellathayum select pannu") {
        return Some(SelectText { span: Span::All });
    }
    if let Some(c) = FIND_ON_PAGE.captures(r_cmd) {
        let t = c.name("t").or(c.name("t2")).or(c.name("t3"))?.as_str().trim();
        if t.chars().count() <= 100 {
            return Some(FindOnPage { text: t.into() });
        }
    }
    if matches!(n, "select all" | "select all of it" | "ellam select pannu") {
        return Some(Keys { chord: "Ctrl+A".into() });
    }
    if matches!(n, "copy" | "copy it" | "copy that" | "copy this" | "copy the selection" | "copy the selected text" | "copy selected text" | "copy the text" | "idha copy pannu" | "adha copy pannu" | "copy pannu") {
        return Some(Keys { chord: "Ctrl+C".into() });
    }
    if let Some(c) = SEL_UNIT.captures(r_cmd).or_else(|| SEL_UNIT_TA.captures(r_cmd)) {
        return Some(SelectText { span: unit_span(&c)? });
    }
    if let Some(c) = SEL_BETWEEN.captures(r_cmd) {
        return Some(SelectText { span: Span::Between(c["a"].trim().into(), c["b"].trim().into()) });
    }
    if let Some(c) = SEL_PHRASE.captures(r_cmd) {
        return Some(SelectText { span: Span::Phrase(c.name("a").or(c.name("b"))?.as_str().trim().into()) });
    }
    if let Some(c) = CASE_EDIT.captures(r_cmd) {
        let span = if c.name("cur").is_some() { Span::Current } else { unit_span(&c)? };
        let up = { let k = c["case"].to_lowercase(); k.starts_with("upper") || k.contains("cap") };
        return Some(EditText { span, op: if up { EditOp::Upper } else { EditOp::Lower } });
    }
    if let Some(c) = EDIT_CUR.captures(r) {
        return Some(EditText { span: Span::Current, op: EditOp::Replace(lit(&c["with"])?) });
    }
    if let Some(c) = EDIT_UNIT.captures(r) {
        return Some(EditText { span: unit_span(&c)?, op: EditOp::Replace(lit(&c["with"])?) });
    }
    if DEL_CUR.is_match(r_cmd) {
        return Some(EditText { span: Span::Current, op: EditOp::Delete });
    }
    if let Some(c) = DEL_UNIT.captures(r_cmd) {
        return Some(EditText { span: unit_span(&c)?, op: EditOp::Delete });
    }
    if let Some(c) = INSERT_AT.captures(r_cmd) {
        let span = if c.name("cur").is_some() { Span::Current } else { unit_span(&c)? };
        let t = lit(&c["text"])?;
        return Some(EditText { span, op: if c["where"].eq_ignore_ascii_case("before") { EditOp::InsertBefore(t) } else { EditOp::InsertAfter(t) } });
    }
    match n {
        "paste" | "paste it" | "paste it here" | "paste that" | "paste here" | "paste the text" | "paste what i copied" | "paste the clipboard" | "inga paste pannu" | "paste pannu" => return Some(Paste),
        "redo" | "redo that" | "redo it" => return Some(Keys { chord: "Ctrl+Y".into() }),
        "next field" | "go to the next field" => return Some(Keys { chord: "Tab".into() }),
        "previous field" | "go to the previous field" => return Some(Keys { chord: "Shift+Tab".into() }),
        "what fields are on this form" | "what fields are there" | "list the fields" | "list the form fields" | "what do i have to fill in" | "what can i fill in" | "show the form fields" => return Some(FormFields),
        "use the other window" | "the other window" | "not this window" | "not that window" | "wrong window" | "i meant the other window" | "use the other one" | "the other one" | "adha illa andha window" => return Some(OtherWindow),
        "battery health" | "how healthy is my battery" | "how is my battery health" | "how's my battery health" | "check my battery health" | "check battery health" | "battery report" | "is my battery worn" | "is my battery worn out" | "how worn is my battery" | "how long will my battery last" | "how long does my battery last" | "battery health epdi irukku" | "battery eppadi irukku" => return Some(BatteryReport),
        "how hot is my pc" | "how hot is my laptop" | "how hot is my computer" | "how hot is my cpu" | "how hot is my gpu" | "is my laptop overheating" | "is my pc overheating" | "temperature" | "cpu temperature" | "gpu temperature" | "what's my cpu temperature" | "what's my gpu temperature" | "check the temperature" | "laptop soodu epdi irukku" | "laptop heat aagudha" => return Some(Temperatures),
        "what microphones do i have" | "which microphones do i have" | "list my microphones" | "list the microphones" | "which microphone is in use" | "which microphone am i using" => return Some(AudioInputs),
        "what folders do i use most" | "which folders do i use most" | "my frequent folders" | "show my frequent folders" | "what are my frequent folders" | "list my frequent folders" => return Some(FrequentFolders { open: false }),
        "open my usual folder" | "open my most used folder" | "open the folder i use most" => return Some(FrequentFolders { open: true }),
        "what went wrong" | "what happened" | "why did it fail" | "why did that fail" | "why didn't it work" | "why didn't that work" | "why did that not work" | "enna aachu" | "enna problem" | "yen fail aachu" | "yen work aagala" => return Some(Diagnose),
        _ => {}
    }
    if let Some(c) = POINT.captures(r_cmd) {
        let how = if c["how"].eq_ignore_ascii_case("double") { crate::adapters::desktop::Mouse::Double } else { crate::adapters::desktop::Mouse::Right };
        return Some(PointAt { name: c["name"].trim().trim_matches(['"', '“', '”']).into(), how });
    }
    if let Some(c) = FOCUS_FIELD.captures(n) {
        return Some(FocusField { name: c["name"].trim().into() });
    }
    if let Some(c) = WIN_LIST.captures(n) {
        if let Some(app) = crate::adapters::desktop::resolve_app(&c["app"]) {
            return Some(ListWindows { app: app.id.into() });
        }
    }
    if let Some(c) = WIN_OTHER.captures(n) {
        let a = c["app"].trim_end_matches(" window").trim();
        if a == "window" {
            return Some(SwitchWindow { app: None, which: "other".into() });
        }
        if let Some(app) = crate::adapters::desktop::resolve_app(a) {
            return Some(SwitchWindow { app: Some(app.id.into()), which: "other".into() });
        }
    }
    if let Some(c) = WIN_NTH.captures(n) {
        if let Some(app) = crate::adapters::desktop::resolve_app(&c["app"]) {
            let which = match (c.name("n"), c.name("t")) {
                (Some(k), _) => number(k.as_str()).map(|k| k.to_string()),
                (_, Some(t)) => Some(t.as_str().trim_matches(['"', '\'']).to_string()),
                _ => None,
            };
            if let Some(which) = which {
                return Some(SwitchWindow { app: Some(app.id.into()), which });
            }
        }
    }
    if let Some(c) = MODE_ON.captures(n) {
        let m = c.name("m").or(c.name("m2")).map(|m| m.as_str()).unwrap_or("");
        let mode = if m.contains("gam") || m == "performance" { "gaming" } else if m.contains("saving") || m == "battery" { "battery" } else { "productivity" };
        return Some(ModeOn { mode: mode.into() });
    }
    if MODE_OFF.is_match(n) {
        return Some(ModeOff);
    }
    if let Some(c) = PREVIEW.captures(n) {
        return Some(OpenPreview { project: c.name("p").map(|m| m.as_str().trim().to_string()).unwrap_or_default() });
    }
    if let Some(c) = RESTORE_BACKUP.captures(n) {
        return Some(RestoreBackup { folder: c.name("a").or(c.name("b"))?.as_str().trim().trim_end_matches(" from").to_string() });
    }
    if OUT_LIST.is_match(n) {
        return Some(AudioOutputs);
    }
    if let Some(c) = OUT_SET2.captures(n).or_else(|| OUT_SET.captures(n)) {
        let d = ["d", "d2", "d3"].iter().find_map(|k| c.name(k)).map(|m| m.as_str().trim().to_string())?;
        // "set the sound to 40", "turn the sound on" are volume commands.
        if number(&d).is_none() && !matches!(d.as_str(), "on" | "off" | "mute" | "max" | "maximum" | "full" | "minimum" | "half" | "zero") && d.chars().count() <= 60 {
            return Some(SetAudioOutput { name: d });
        }
    }
    if !TO_DISPLAY.is_match(n) {
        if let Some(c) = DRAG.captures(r_cmd) {
            let (a, b) = (c["a"].trim(), c["b"].trim());
            if !matches!(a.to_lowercase().as_str(), "it" | "this" | "that" | "this window" | "the window") && a.chars().count() <= 120 && b.chars().count() <= 120 {
                return Some(DragDrop { item: a.into(), dest: b.into() });
            }
        }
    }
    let project = |c: &regex::Captures| ["p", "p2", "p3"].iter().find_map(|k| c.name(k)).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    if let Some(c) = INSTALL_DEPS.captures(n) {
        return Some(InstallDeps { project: project(&c), scripts: c.name("s").is_some() });
    }
    if let Some(c) = FIX_ERRORS.captures(n) {
        return Some(FixErrors { project: project(&c) });
    }
    None
}

/// Split a multi-step command at top-level step separators.
pub fn split_steps(s: &str) -> Vec<String> {
    static SEP: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\s*(?:,\s*and\s+then\s+|,\s*then\s+|\s+and\s+then\s+|\s+then\s+|;\s*|\.\s+|,\s+and\s+|\s+and\s+|,\s+|\s+aprom\s+|\s+appuram\s+|\s+piragu\s+)"));
    SEP.split(s).map(|x| x.trim().trim_end_matches(['.', '!', '?']).trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn doc_label(d: &DocRef) -> String {
    match d {
        DocRef::Result(i) => format!("result {i}"),
        DocRef::Name(n) => format!("\"{n}\""),
        DocRef::This => "the document in front".into(),
        DocRef::Last => "the last document".into(),
    }
}

/// "result 2", "the second file", "this document", "it", "invoice.pdf",
/// "the budget spreadsheet". None when it isn't a document reference.
pub fn doc_ref(t: &str) -> Option<DocRef> {
    let t = t.trim().trim_end_matches(['.', '?']).trim();
    let t = t.strip_prefix("the ").unwrap_or(t);
    match t {
        "this" | "this document" | "this file" | "this pdf" | "this page" | "this sheet" | "this spreadsheet" | "this presentation" | "the document" | "idha" | "indha document" | "indha file" => {
            return Some(DocRef::This)
        }
        "it" | "that" | "that document" | "that file" | "the same document" | "adha" | "atha" => return Some(DocRef::Last),
        _ => {}
    }
    static RES: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:result|file|number|document|doc)\s+(?P<n>[\w-]+)$|^(?P<ord>first|second|third|fourth|fifth|1st|2nd|3rd|4th|5th)\s+(?:result|file|document|one)$"));
    if let Some(c) = RES.captures(t) {
        let n = match (c.name("n"), c.name("ord")) {
            (Some(n), _) => number(n.as_str()),
            (_, Some(o)) => Some(match o.as_str() {
                "first" | "1st" => 1,
                "second" | "2nd" => 2,
                "third" | "3rd" => 3,
                "fourth" | "4th" => 4,
                _ => 5,
            }),
            _ => None,
        }?;
        return (n >= 1).then_some(DocRef::Result(n as usize));
    }
    // A file name with a document extension.
    static NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^(?P<name>[\p{L}\p{N} _.()-]{1,120}\.(?:pdf|docx|xlsx|pptx|txt|md|csv|log|json))$"));
    if let Some(c) = NAME.captures(t) {
        return Some(DocRef::Name(c["name"].to_string()));
    }
    // "budget spreadsheet", "contract pdf", "the meeting notes document".
    static DESCR: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:my\s+)?(?P<name>[\p{L}\p{N} _-]{2,60}?)\s+(?:pdf|document|doc|file|spreadsheet|sheet|excel|word\s+file|presentation|slides|report)$"));
    DESCR.captures(t).map(|c| DocRef::Name(c["name"].trim().to_string()))
}

fn target_of(t: &str) -> Option<Target> {
    let t = t.trim().trim_start_matches("the ").trim();
    match t {
        "this" | "this window" | "the window" | "current window" | "this app" | "idha" | "idhai" | "ithai" | "ithu" | "idhu" => Some(Target::This),
        "it" | "that" | "that window" | "atha" | "adha" | "adhai" | "athu" => Some(Target::It),
        // Whichever approved browser has a window (resolved when it runs).
        "browser" | "web browser" | "my browser" | "browser window" => Some(Target::App("browser".into())),
        other => crate::adapters::desktop::resolve_app(other).map(|a| Target::App(a.id.to_string())),
    }
}

fn exts(what: &str) -> (Vec<String>, Option<String>) {
    let w = what.to_lowercase();
    let mut e: Vec<&str> = vec![];
    let table: &[(&[&str], &[&str])] = &[
        (&["pdf", "pdfs"], &["pdf"]),
        (&["image", "images", "photo", "photos", "picture", "pictures", "screenshot", "screenshots"], &["png", "jpg", "jpeg", "gif", "webp", "bmp"]),
        (&["document", "documents", "doc", "docs", "word file", "word files"], &["doc", "docx", "odt", "rtf", "txt", "md", "pdf"]),
        (&["spreadsheet", "spreadsheets", "excel file", "excel files", "csv", "csvs"], &["xlsx", "xls", "csv", "ods"]),
        (&["video", "videos"], &["mp4", "mkv", "mov", "avi", "webm"]),
        (&["music", "song", "songs", "audio file", "audio files"], &["mp3", "m4a", "wav", "flac", "ogg"]),
        (&["zip", "zips", "archive", "archives"], &["zip", "7z", "rar"]),
        (&["text file", "text files", "note", "notes"], &["txt", "md"]),
        (&["presentation", "presentations", "slides"], &["pptx", "ppt", "odp"]),
    ];
    // Whole-word matching, longest phrases first ("pdfs" before "pdf").
    let mut tokens: Vec<String> = w
        .split(|c: char| c.is_whitespace())
        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let mut phrases: Vec<(&str, &[&str])> = table.iter().flat_map(|(ws, xs)| ws.iter().map(move |w| (*w, *xs))).collect();
    phrases.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    for (ph, xs) in phrases {
        let pw: Vec<&str> = ph.split(' ').collect();
        if let Some(i) = (0..tokens.len()).find(|i| tokens.len() >= i + pw.len() && tokens[*i..i + pw.len()].iter().zip(&pw).all(|(a, b)| a == b)) {
            for x in xs.iter() {
                if !e.contains(x) {
                    e.push(x);
                }
            }
            tokens.drain(i..i + pw.len());
        }
    }
    let rest = tokens
        .into_iter()
        .filter(|x| {
            !matches!(
                x.as_str(),
                "the" | "my" | "all" | "of" | "with" | "a" | "files" | "file" | "named" | "called" | "this" | "week's" | "weeks" | "today's" | "week" | "today"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    (e.into_iter().map(String::from).collect(), (!rest.is_empty()).then_some(rest))
}

fn indexes(s: &str) -> Option<Vec<usize>> {
    let parts: Vec<&str> = s.split(|c| c == ',' || c == ' ').filter(|p| !p.is_empty() && *p != "and").collect();
    let mut v = Vec::new();
    for p in parts {
        v.push(number(p)? as usize);
    }
    (!v.is_empty() && v.iter().all(|i| *i >= 1)).then_some(v)
}

/// Parse one step. `n` is normalised (lower case, single spaces, no trailing
/// terminator); `raw` keeps the user's casing for literal text.
pub fn parse_one(n: &str, raw: &str) -> Option<Action> {
    use Action::*;
    if let Some(a) = parse_edit(n, raw) {
        return Some(a);
    }
    let simple: &[(&[&str], Action)] = &[
        (&["what's on my screen", "what is on my screen", "what's on the screen", "what am i looking at", "describe the screen", "describe this window", "describe my screen", "screen-la enna irukku", "screen la enna irukku", "திரையில் என்ன இருக்கு"], DescribeScreen),
        (&["read the screen", "read my screen", "read this window", "read the text on screen", "read what's on screen", "read this page"], ReadScreen),
        (&["pause the music", "pause music", "pause the song", "pause playback", "pause the video", "paatu nirutthu", "paatu niruthu", "pattu stop pannu", "பாட்டை நிறுத்து"], Media { op: MediaOp::Pause }),
        (&["play the music", "play music", "resume the music", "resume music", "resume playback", "play", "paatu podu", "pattu podu", "play pannu"], Media { op: MediaOp::Play }),
        (&["next song", "next track", "skip this song", "skip the song", "skip track", "adutha paatu", "next paatu"], Media { op: MediaOp::Next }),
        (&["previous song", "previous track", "last song", "go back a song", "munnadi paatu"], Media { op: MediaOp::Previous }),
        (&["play or pause", "toggle the music", "play pause"], Media { op: MediaOp::Toggle }),
        (&["stop the music", "stop playback", "stop the song"], Media { op: MediaOp::Stop }),
        (&["what's playing", "what is playing", "what song is this", "what's this song", "enna paatu"], MediaStatus),
        (&["what's my volume", "what is my volume", "what's the volume", "what is the volume", "how loud is it", "volume level", "current volume", "volume enna"], VolumeStatus),
        (&["what's the brightness", "what is the brightness", "what's my brightness", "screen brightness", "current brightness", "brightness level"], BrightnessStatus),
        (&["why is my pc slow", "why is my computer slow", "why is the pc slow", "why is my laptop slow", "what's slowing down my pc", "what is slowing my computer", "my pc is slow", "pc slow-a irukku", "en pc slow", "computer slow-a irukku"], SystemStatus { deep: true }),
        (&["system status", "how is my pc", "how's my pc doing", "pc status", "show system status", "check my system", "cpu usage", "memory usage", "ram usage", "gpu usage", "disk space", "how much disk space do i have", "how much free space", "battery level", "how much battery"], SystemStatus { deep: false }),
        (&["summarize this page", "summarise this page", "summarize the page", "summarise the page", "what's this page about", "what is this page about", "page summary", "summarize this website", "indha page summary sollu", "intha page-a summarize pannu"], PageSummary),
        (&["read the web page", "read this web page", "read the page text", "read the website"], PageRead),
        (&["list my tabs", "list tabs", "what tabs are open", "show my tabs", "which tabs are open", "list the tabs", "tabs list"], BrowserTabs),
        (&["test my internet", "test the internet", "run a network test", "network test", "check my connection", "test my connection", "is my internet slow", "why is my internet slow", "internet slow-a irukku", "net slow-a irukku check pannu", "internet speed test", "check internet speed"], NetworkTest),
        (&["what's using my network", "what is using my network", "network activity", "network usage", "how much bandwidth am i using", "what's using my internet"], NetworkActivity),
        (&["disk activity", "is my disk busy", "disk usage right now", "how busy is my disk", "what's my disk doing"], DiskActivity),
        (&["what starts with windows", "startup apps", "list startup apps", "list startup programs", "what runs at startup", "which apps start automatically", "startup programs"], StartupApps),
        (&["how much temp junk do i have", "how much space do temp files use", "temp files", "check temp files", "show temp files", "how big are my temp files"], TempFiles { clean: false }),
        (&["clean up temp files", "clean temp files", "delete temp files", "clear temp files", "remove temporary files", "clean my temp folder", "temp files clean pannu"], TempFiles { clean: true }),
        (&["which background apps use the most memory", "background apps", "what's running in the background", "which apps are using my memory", "what is eating my ram", "what's eating my ram", "which apps use the most memory"], BackgroundApps),
        (&["why did the build fail", "why did it fail", "explain the build errors", "explain the errors", "what went wrong with the build", "show the build errors"], ExplainBuild),
        (&["open the context menu", "context menu", "right click menu", "show the right click menu", "open context menu"], ContextMenu),
        (&["what's on my calendar today", "what's on my calendar", "what is on my calendar today", "my schedule today", "today's meetings", "what meetings do i have today", "any meetings today", "calendar today", "indha naal enna meeting", "inniku enna meeting"], CalendarDay { offset_days: 0 }),
        (&["what's on my calendar tomorrow", "what is on my calendar tomorrow", "tomorrow's meetings", "any meetings tomorrow", "my schedule tomorrow", "naalaiku enna meeting"], CalendarDay { offset_days: 1 }),
        (&["what's on my calendar this week", "this week's meetings", "my week", "calendar this week", "what meetings do i have this week"], CalendarWeek { offset_days: 0 }),
        (&["what's my next meeting", "what is my next meeting", "next meeting", "when is my next meeting", "what time is my next meeting", "what time is the next meeting", "do i have a meeting next", "what's next on my calendar", "upcoming meetings", "adutha meeting eppo"], CalendarNext),
        (&["check my email", "check my mail", "any new emails", "any new email", "do i have new email", "do i have any new emails", "unread emails", "read my unread emails", "summarize my unread emails", "summarise my unread emails", "mail check pannu", "puthu mail irukka"], EmailCheck { unread_only: true }),
        (&["show my inbox", "show my latest emails", "latest emails", "recent emails"], EmailCheck { unread_only: false }),
        (&["any important emails", "do i have important emails", "important emails", "anything important in my email", "important mail irukka"], EmailImportant),
        (&["what does this error mean", "what does that error mean", "explain this error", "explain the error", "why am i getting this error", "what is this error", "help me with this error", "indha error enna", "intha error-ku enna artham", "error explain pannu"], ExplainScreen { error: true }),
        (&["explain my screen", "explain this window", "explain what's on my screen", "what am i seeing", "explain this screen", "screen-a explain pannu"], ExplainScreen { error: false }),
        (&["what apps are open", "what apps are running", "which apps are open", "which apps are running", "what's open", "what is open", "what programs are open", "what programs are running", "list open apps", "list open windows", "what windows are open", "enna apps open-a irukku", "enna app open la irukku"], RunningApps),
        (&["jobs", "my jobs", "what jobs are running", "list jobs", "background jobs", "show jobs", "what is running in the background"], Jobs),
        (&["list routines", "show routines", "what routines do i have", "my routines"], ListRoutines),
        (&["list schedules", "show schedules", "show my schedules", "what's scheduled", "what is scheduled", "what schedules do i have", "my schedules", "schedules list"], ListSchedules),
        (&["read the text i just copied", "read what i copied", "read what i just copied", "read my clipboard", "read the clipboard", "what's in my clipboard", "what is in my clipboard", "what's on my clipboard", "what's on the clipboard", "what did i copy", "what did i just copy", "clipboard-la enna irukku", "clipboard la enna irukku", "copy pannadhu enna"], ReadClipboard),
        (&["list displays", "list my displays", "list monitors", "list my monitors", "what displays do i have", "which displays do i have", "how many monitors do i have", "how many displays do i have", "show monitor names", "show display names", "what monitors do i have"], ListDisplays),
        (&["show numbers", "show the numbers", "show me numbers", "number the buttons", "number everything", "number the controls", "label the buttons", "numbers kaattu", "numbers kaattunga", "number podu"], ShowNumbers),
        (&["show grid", "show the grid", "show me the grid", "show a grid", "grid kaattu", "grid podu", "mouse grid"], ShowGrid),
        (&["hide numbers", "hide the numbers", "clear numbers", "remove numbers", "hide grid", "hide the grid", "close the grid", "close grid", "clear the grid", "remove the grid", "numbers podhum", "grid podhum", "cancel numbers", "cancel grid"], HideMarks),
        (&["undo", "undo that", "undo the last change", "revert that", "put it back", "change it back"], Undo),
        (&["scroll down", "page down please"], Scroll { dir: ScrollDir::Down, pages: 1 }),
        (&["scroll up"], Scroll { dir: ScrollDir::Up, pages: 1 }),
        (&["mute", "mute the sound", "mute audio"], Volume { set: None, delta: None, mute: Some(true) }),
        (&["unmute", "unmute the sound"], Volume { set: None, delta: None, mute: Some(false) }),
        (&["go back"], Keys { chord: "Alt+Left".into() }),
        (&["go forward"], Keys { chord: "Alt+Right".into() }),
        (&["refresh", "reload", "refresh the page", "reload the page"], Keys { chord: "F5".into() }),
        (&["new tab", "open a new tab", "open new tab"], Keys { chord: "Ctrl+T".into() }),
        (&["zoom in"], Keys { chord: "Ctrl+Plus".into() }),
        (&["zoom out"], Keys { chord: "Ctrl+Minus".into() }),
    ];
    if let Some((_, a)) = simple.iter().find(|(forms, _)| forms.contains(&n)) {
        return Some(a.clone());
    }
    let device: &[(&[&str], &str)] = &[
        (&["wifi status", "wi-fi status", "is wifi on", "is wi-fi on", "am i connected to wifi", "am i on wifi", "what wifi am i on", "which wifi am i on", "what wi-fi am i on", "what network am i on", "wifi connect aagi irukka", "wifi irukka"], "wifi"),
        (&["bluetooth status", "is bluetooth on", "show bluetooth", "show my bluetooth", "show bluetooth devices", "what bluetooth devices are connected", "bluetooth devices", "connected devices", "what devices are connected", "bluetooth on-a irukka"], "bluetooth"),
        (&["network status", "am i online", "am i connected", "am i connected to the internet", "is the internet working", "is my internet working", "internet status", "do i have internet", "check the internet", "internet irukka", "net irukka"], "network"),
        (&["battery status", "am i charging", "is it charging", "is the laptop charging", "is my laptop charging", "is the battery charging", "charging status", "charge aagudha", "charge aaguthaa"], "battery"),
        (&["what power plan am i on", "which power plan am i on", "what's my power plan", "what is my power plan", "current power plan", "power plan status", "what power mode am i on"], "power"),
        (&["device status", "devices status", "show my devices", "show device status", "system information", "show system information", "system info"], "all"),
    ];
    if let Some((_, w)) = device.iter().find(|(forms, _)| forms.contains(&n)) {
        return Some(DeviceStatus { what: (*w).to_string() });
    }
    let more: &[(&[&str], Action)] = &[
        (&["list power plans", "show power plans", "what power plans do i have", "list power modes"], PowerPlans),
        (&["what are my reminders", "list reminders", "list my reminders", "show reminders", "show my reminders", "what reminders do i have", "any reminders", "do i have any reminders"], ListReminders),
        (&["why did you tell me", "why did you tell me that", "why did you notify me", "why that alert", "why that notification", "what was that alert", "what was that notification", "why did i get that alert"], ExplainNotice),
        (&["daily briefing", "give me a briefing", "give me my briefing", "brief me", "what did i miss", "what's next", "what is next", "morning briefing", "briefing"], Briefing),
    ];
    if let Some((_, a)) = more.iter().find(|(forms, _)| forms.contains(&n)) {
        return Some(a.clone());
    }
    if let Some((due, text)) = crate::reminders::parse(n, raw) {
        if !text.trim().is_empty() {
            return Some(Remind { due, text });
        }
    }
    if let Some(c) = CANCEL_REMINDER.captures(n) {
        return Some(CancelReminders { about: c.name("about").map(|m| m.as_str().trim().to_string()) });
    }
    if let Some(c) = SET_POWER_PLAN.captures(n) {
        let raw_name = c.name("name").or_else(|| c.name("name2")).map(|m| m.as_str()).unwrap_or("");
        let name = match raw_name.split_whitespace().collect::<Vec<_>>().join(" ").as_str() {
            "best performance" => "high performance".to_string(),
            "battery saver" | "power saving" => "power saver".to_string(),
            x => x.to_string(),
        };
        return Some(SetPowerPlan { name });
    }
    if LOCK_PC.is_match(n) {
        return Some(Session { op: SessionOp::Lock });
    }
    if SLEEP_PC.is_match(n) {
        return Some(Session { op: SessionOp::Sleep });
    }
    if CANCEL_POWER.is_match(n) {
        return Some(Session { op: SessionOp::CancelShutdown });
    }
    if let Some(c) = POWER_OFF.captures(n) {
        // A bare "restart" / "shut down" needs the device word or a delay,
        // so "restart the music" or "turn off the lights" never match here.
        let has_dev = ["pc", "computer", "laptop", "system"].iter().any(|w| n.split_whitespace().any(|x| x == *w));
        if has_dev || c.name("n").is_some() || n.starts_with("schedule") {
            let delay_s = match (c.name("n"), c.name("u")) {
                (Some(nn), Some(u)) => {
                    let v = number(nn.as_str())?;
                    let u = u.as_str();
                    let s = if u.starts_with('h') { v * 3600 } else if u.starts_with('s') { v } else { v * 60 };
                    s.clamp(30, 24 * 3600)
                }
                _ => 60,
            };
            let op = &c["op"];
            return Some(Session { op: if op.starts_with("re") { SessionOp::Restart { delay_s } } else { SessionOp::Shutdown { delay_s } } });
        }
    }
    if let Some(c) = OPEN_SETTINGS.captures(n) {
        if let Some((page, _)) = settings_page(&c["page"]) {
            return Some(OpenSettings { page: page.to_string() });
        }
    }
    if let Some(c) = ALERT_RULE.captures(n) {
        let v = &c["verb"];
        let on = v.contains("on") || v == "enable" || v == "start";
        let w = &c["what"];
        let rule = match w {
            x if x.contains("battery") => "battery_low",
            x if x.contains("cpu") => "cpu_high",
            x if x.contains("memory") || x == "ram" => "memory_high",
            x if x.contains("disk") || x == "storage" => "disk_low",
            "network" | "internet" | "wifi" => "network_down",
            "that" | "this" => "*last",
            _ => "app_not_responding",
        };
        return Some(AlertRule { rule: rule.into(), on });
    }
    if let Some(c) = OPEN_BESIDE.captures(n) {
        if let (Some(app), Some(of)) = (crate::adapters::desktop::resolve_app(&c["app"]), target_of(&c["tgt"])) {
            let left = c.name("side").map(|s| s.as_str() == "left");
            return Some(OpenBeside { app: app.id.into(), left, of });
        }
    }
    if let Some(c) = ORGANIZE.captures(n) {
        return Some(OrganizePreview { by: c["by"].to_string() });
    }
    if WATCH_DOWNLOAD.is_match(n) {
        return Some(WatchDownload);
    }
    if let Some(c) = DRAFT_MSG.captures(raw.trim()) {
        let body = crate::parser::clean_literal(&c["body"]);
        if !body.trim().is_empty() {
            return Some(DraftMessage { to: c["to"].trim().to_string(), body });
        }
    }
    if let Some(c) = SEND_DRAFT.captures(n) {
        return Some(SendDraft { to: c["to"].trim().to_string() });
    }
    if let Some(c) = SAVE_ROUTINE.captures(n) {
        let name = c["name"].trim().to_string();
        let raw_steps = &raw[raw.len() - c["steps"].len()..];
        let steps = parse_steps(raw_steps)?;
        if steps.iter().any(|s| matches!(s, SaveRoutine { .. } | RunRoutine { .. })) {
            return None;
        }
        return Some(SaveRoutine { name, steps });
    }
    if let Some(c) = DOC_EXTRACT.captures(n) {
        if let Some(d) = doc_ref(&c["doc"]) {
            let w = &c["what"];
            let what = match w {
                x if x.starts_with("email") => "emails",
                x if x.starts_with("phone") => "phones",
                "dates" | "deadlines" => "dates",
                "amounts" | "prices" | "totals" | "money" => "amounts",
                _ => "links",
            };
            return Some(DocExtract { doc: d, what: what.into() });
        }
    }
    if let Some(c) = DOC_COMPARE.captures(n) {
        let (a, b) = (c.name("a").or(c.name("a2")), c.name("b").or(c.name("b2")));
        if let (Some(a), Some(b)) = (a.and_then(|m| doc_ref(m.as_str())), b.and_then(|m| doc_ref(m.as_str()))) {
            return Some(DocCompare { a, b });
        }
    }
    if let Some(c) = DOC_SAVE_SUMMARY.captures(n) {
        if let Some(d) = doc_ref(&c["doc"]) {
            return Some(DocSaveSummary { doc: d });
        }
    }
    if let Some(c) = DOC_SUMMARY.captures(n) {
        if let Some(d) = c.name("doc").or(c.name("doc2")).and_then(|m| doc_ref(m.as_str())) {
            return Some(DocSummary { doc: d });
        }
    }
    if let Some(c) = DOC_ASK.captures(n) {
        let doc = c.name("doc").or(c.name("doc2")).and_then(|m| doc_ref(m.as_str()));
        let q = c.name("q").or(c.name("q2")).map(|m| m.as_str().to_string());
        if let (Some(doc), Some(q)) = (doc, q) {
            // The question keeps the user's own words (it may be quoted back).
            let question = raw.trim().chars().take(400).collect::<String>();
            let _ = q;
            return Some(DocAsk { doc, question });
        }
    }
    if let Some(c) = DOC_SEARCH.captures(n) {
        let doc = c.name("doc").or(c.name("doc2")).and_then(|m| doc_ref(m.as_str()));
        let q = c.name("q").or(c.name("q2")).map(|m| m.as_str().trim().trim_matches(['"', '\'']).to_string());
        if let (Some(doc), Some(q)) = (doc, q) {
            if !q.is_empty() {
                return Some(DocSearch { doc, query: q });
            }
        }
    }
    if let Some(c) = DOC_READ.captures(n) {
        if let Some(d) = c.name("doc").or(c.name("doc2")).and_then(|m| doc_ref(m.as_str())) {
            let page = c.name("p").and_then(|m| number(m.as_str()));
            return Some(DocRead { doc: d, page });
        }
    }
    if let Some(c) = CREATE_FILE.captures(raw.trim().trim_end_matches(['.', '!'])) {
        let kind = c["kind"].to_lowercase();
        let mut name = c["name"].trim().to_string();
        if !name.contains('.') {
            name.push_str(if kind.contains("markdown") { ".md" } else { ".txt" });
        }
        let body = c.name("body").map(|b| crate::parser::clean_literal(b.as_str())).filter(|b| !b.trim().is_empty());
        let parent = c.name("parent").map(|p| p.as_str().trim().to_lowercase());
        return Some(CreateFile { name, parent, body });
    }
    if let Some(c) = COPY_FILES.captures(n) {
        let w = c["n"].trim();
        let idx = if matches!(w, "them" | "those" | "all" | "these") { Some(vec![]) } else { indexes(w) };
        if let Some(indexes) = idx {
            return Some(CopyResults { indexes, folder: c["folder"].trim().to_string() });
        }
    }
    if let Some(c) = ORGANIZE_APPLY.captures(n) {
        let by = c.name("by").map(|b| b.as_str()).unwrap_or("type");
        let by = if by.contains("type") || by == "kind" { "type" } else if by == "date" { "month" } else { by };
        let folder = c.name("folder").or(c.name("folder2")).map(|f| f.as_str().trim().to_string());
        return Some(OrganizeApply { by: by.into(), folder });
    }
    if let Some(c) = DUPLICATES.captures(n) {
        return Some(FindDuplicates { folder: c.name("folder").or(c.name("folder2")).map(|f| f.as_str().trim().to_string()) });
    }
    if let Some(c) = SIZES.captures(n) {
        let f = c.name("folder").map(|f| f.as_str().trim().to_string()).filter(|f| !matches!(f.as_str(), "space" | "storage" | "disk" | "pc" | "computer" | "laptop"));
        return Some(FolderSizes { folder: f });
    }
    if let Some(c) = COMPRESS.captures(n) {
        let w = c["n"].trim();
        let idx = if matches!(w, "them" | "those" | "all" | "these" | "the results") { Some(vec![]) } else { indexes(w) };
        if let Some(indexes) = idx {
            return Some(Compress { indexes, name: c.name("name").map(|m| m.as_str().trim().to_string()) });
        }
    }
    if let Some(c) = EXTRACT_ZIP.captures(n) {
        if let Some(i) = number(&c["n"]).filter(|i| *i >= 1) {
            return Some(ExtractArchive { index: i as usize });
        }
    }
    if let Some(c) = BACKUP.captures(n) {
        return Some(BackupFolder { folder: c["src"].trim().to_string(), dest: c["dst"].trim().to_string() });
    }
    if let Some(c) = SIDE_BY_SIDE.captures(n) {
        if let (Some(a), Some(b)) = (target_of(&c["a"]), target_of(&c["b"])) {
            let how = &c["how"];
            let layout = if how.contains("above") || how.contains("stack") || how.contains("top") { "stacked" } else { "side_by_side" };
            return Some(Arrange { targets: vec![a, b], layout: layout.into() });
        }
    }
    if TILE.is_match(n) {
        return Some(Arrange { targets: vec![], layout: "grid".into() });
    }
    if let Some(c) = PLACE.captures(n) {
        if let Some(t) = target_of(&c["tgt"]) {
            let p = c["pos"].replace(['-', ' '], "_").replace("centre", "center").replace("middle", "center");
            let pos = match p.as_str() {
                "topleft" => "top_left".to_string(),
                "topright" => "top_right".into(),
                "bottomleft" => "bottom_left".into(),
                "bottomright" => "bottom_right".into(),
                "top" => "top_half".into(),
                "bottom" => "bottom_half".into(),
                "center_third" => "middle_third".into(),
                other => other.to_string(),
            };
            return Some(Place { target: t, pos });
        }
    }
    if let Some(c) = CENTER.captures(n) {
        if let Some(t) = target_of(&c["tgt"]) {
            return Some(Place { target: t, pos: "center".into() });
        }
    }
    if let Some(c) = RESIZE.captures(n) {
        if let Some(t) = target_of(&c["tgt"]) {
            let step = match c.name("bit").map(|m| m.as_str()) {
                Some(b) if b.contains("lot") => 40,
                Some(_) => 10,
                None => 20,
            };
            let grow = matches!(&c["how"], "bigger" | "larger" | "wider" | "taller");
            return Some(Resize { target: t, pct: if grow { step } else { -step } });
        }
    }
    if let Some(c) = FULLSCREEN.captures(n) {
        let t = c.name("tgt").or(c.name("tgt2")).or(c.name("tgt3")).map(|m| m.as_str()).unwrap_or("this");
        if let Some(t) = target_of(t) {
            return Some(FullScreen { target: t });
        }
    }
    if let Some(c) = CLOSE_APP.captures(n) {
        let t = c.name("tgt").or(c.name("tgt2")).map(|m| m.as_str()).unwrap_or("");
        // "close the grid / numbers / tab" are other commands.
        if !matches!(t, "grid" | "numbers" | "tab" | "this tab" | "the tab" | "reminder" | "it all") {
            if let Some(t) = target_of(t) {
                return Some(CloseApp { target: t });
            }
        }
    }
    if let Some(c) = SNAP.captures(n).or_else(|| TA_SNAP.captures(n)) {
        if let Some(t) = target_of(&c["tgt"]) {
            return Some(Snap { target: t, left: &c["dir"] == "left" });
        }
    }
    if let Some(c) = TO_DISPLAY.captures(n).or_else(|| TA_TO_DISPLAY.captures(n)) {
        let display = match (c.name("n"), c.name("ord").map(|m| m.as_str())) {
            (Some(m), _) => number(m.as_str()).filter(|d| (1..=8).contains(d)),
            (None, Some("first" | "primary" | "main")) => Some(1),
            (None, Some("second" | "rendaavathu" | "rendavathu")) => Some(2),
            (None, Some("third")) => Some(3),
            (None, Some("fourth")) => Some(4),
            (None, Some("other" | "next")) => Some(0),
            _ => None,
        };
        if let (Some(t), Some(d)) = (target_of(&c["tgt"]), display) {
            return Some(MoveToDisplay { target: t, display: d });
        }
    }
    if let Some(c) = WINDOW_CMD.captures(n) {
        let cmd = match &c["cmd"] {
            x if x.starts_with("minim") => ShowCmd::Minimize,
            x if x.starts_with("maxim") => ShowCmd::Maximize,
            _ => ShowCmd::Restore,
        };
        if let Some(t) = target_of(&c["tgt"]) {
            return Some(Window { target: t, cmd });
        }
    }
    if let Some(c) = OPEN_PROJECT.captures(n) {
        let app = match &c["app"] {
            a if a.contains("antigravity") => Some("antigravity".to_string()),
            a if a.contains("code") => Some("vscode".to_string()),
            _ => None,
        };
        return Some(OpenProject { name: c["name"].trim().to_string(), app });
    }
    if let Some(c) = OPEN_PROJECT2.captures(n) {
        return Some(OpenProject { name: c["name"].trim().to_string(), app: None });
    }
    if let Some(c) = OPEN_PROJECT3.captures(n) {
        let name = c.name("name").or(c.name("name2")).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        return Some(OpenProject { name, app: None });
    }
    if let Some(c) = RUN_SCRIPT.captures(n) {
        let script = if &c["script"] == "server" { "dev" } else { &c["script"] };
        return Some(RunScript { project: c["project"].trim().to_string(), script: script.to_string() });
    }
    if let Some(c) = OPEN_SITE.captures(n) {
        return Some(OpenSite { site: c["site"].to_string() });
    }
    if let Some(c) = WEB_SEARCH.captures(n) {
        let q = &raw[raw.len().saturating_sub(c["q"].len())..];
        return Some(WebSearch { query: q.trim().to_string() });
    }
    if let Some(c) = OPEN_FOLDER.captures(n) {
        return Some(OpenFolder { name: c["name"].trim().to_string() });
    }
    if let Some(c) = CREATE_FOLDER.captures(n) {
        let name_raw = raw.to_lowercase().find(&c["name"]).map(|i| raw[i..i + c["name"].len()].to_string()).unwrap_or_else(|| c["name"].to_string());
        return Some(CreateFolder { name: name_raw.trim().to_string(), parent: c.name("parent").map(|p| p.as_str().trim().to_string()) });
    }
    if let Some(c) = RENAME.captures(n) {
        let to_raw = raw.to_lowercase().rfind(&c["to"]).map(|i| raw[i..i + c["to"].len()].to_string()).unwrap_or_else(|| c["to"].to_string());
        return Some(RenameResult { index: number(&c["n"])? as usize, new_name: to_raw.trim().to_string() });
    }
    if let Some(c) = MOVE_FILES.captures(n) {
        let which = c["n"].trim();
        let idx = if matches!(which, "them" | "those" | "all") { vec![] } else { indexes(which)? };
        return Some(MoveResults { indexes: idx, folder: c["folder"].trim().to_string() });
    }
    if let Some(c) = DELETE.captures(n) {
        let which = c["n"].trim();
        let idx = if matches!(which, "them" | "those" | "those files" | "these" | "all of them") { vec![] } else { indexes(which)? };
        return Some(RecycleResults { indexes: idx });
    }
    if let Some(c) = SCROLL.captures(n) {
        let dir = match &c["dir"] {
            "up" => ScrollDir::Up,
            "down" => ScrollDir::Down,
            "left" => ScrollDir::Left,
            _ => ScrollDir::Right,
        };
        let pages = c.name("n").and_then(|m| number(m.as_str())).unwrap_or(1).clamp(1, 20);
        return Some(Scroll { dir, pages });
    }
    if let Some(c) = LEVEL_TO.captures(n) {
        let v = number(&c["n"]).filter(|v| *v <= 100)?;
        return Some(if c["what"].ends_with("brightness") { Brightness { set: Some(v), delta: None } } else { Volume { set: Some(v), delta: None, mute: None } });
    }
    if let Some(c) = LEVEL_BY.captures(n) {
        let v = number(&c["n"]).filter(|v| (1..=100).contains(v))? as i32;
        let down = match (c.name("ud").map(|m| m.as_str()), c.name("v").map(|m| m.as_str())) {
            (Some(d), _) => d == "down",
            (None, Some(v)) if matches!(v, "lower" | "decrease" | "reduce" | "drop") => true,
            (None, Some("raise" | "increase")) => false,
            _ => return None,
        };
        let delta = Some(if down { -v } else { v });
        return Some(if c["what"].ends_with("brightness") { Brightness { set: None, delta } } else { Volume { set: None, delta, mute: None } });
    }
    if let Some(c) = VOL_SET.captures(n).or_else(|| VOL_SET2.captures(n)) {
        return number(&c["n"]).filter(|v| *v <= 100).map(|v| Volume { set: Some(v), delta: None, mute: None });
    }
    if VOL_UP.is_match(n) {
        return Some(Volume { set: None, delta: Some(10), mute: None });
    }
    if VOL_DOWN.is_match(n) {
        return Some(Volume { set: None, delta: Some(-10), mute: None });
    }
    if let Some(c) = MUTE.captures(n) {
        let mute = c.name("un").is_none() && c.name("off").map(|m| m.as_str() == "off").unwrap_or(true) && c.name("off").map(|m| m.as_str() != "on").unwrap_or(true);
        return Some(Volume { set: None, delta: None, mute: Some(mute) });
    }
    if let Some(c) = BRI_SET.captures(n) {
        return number(&c["n"]).filter(|v| *v <= 100).map(|v| Brightness { set: Some(v), delta: None });
    }
    if BRI_UP.is_match(n) {
        return Some(Brightness { set: None, delta: Some(10) });
    }
    if n.contains("brightness") && BRI_DOWN.is_match(n) || n == "dimmer" {
        return Some(Brightness { set: None, delta: Some(-10) });
    }
    if let Some(c) = CHOOSE.captures(n) {
        let k = c["n"].trim().trim_start_matches("number ").trim_start_matches("cell ").trim();
        if let Some(k) = number(k).filter(|k| (1..=99).contains(k)) {
            return Some(Choose { n: k });
        }
    }
    if let Some(c) = GRID_ZOOM.captures(n) {
        if let Some(k) = number(&c["n"]).filter(|k| (1..=9).contains(k)) {
            return Some(GridZoom { cell: k });
        }
    }
    if let Some(c) = PRESS.captures(n) {
        let keys = c["keys"].trim();
        if let Some(ch) = crate::keys::parse_chord(keys) {
            return Some(Keys { chord: ch.label });
        }
        if crate::keys::refused(keys).is_some() {
            return Some(Keys { chord: format!("refused:{keys}") });
        }
    }
    for re in [&*OPEN_APP, &*SWITCH_APP, &*BRING_APP, &*TA_OPEN, &*TA_SWITCH] {
        if let Some(c) = re.captures(n) {
            if let Some(app) = crate::adapters::desktop::resolve_app(&c["app"]) {
                let switch = !std::ptr::eq(re, &*OPEN_APP) && !std::ptr::eq(re, &*TA_OPEN);
                return Some(if switch { SwitchApp { app: app.id.into() } } else { OpenApp { app: app.id.into() } });
            }
        }
    }
    if let Some(c) = OPEN_RESULT.captures(n) {
        if let Some(i) = number(&c["n"]) {
            if (1..=200).contains(&i) {
                return Some(OpenResult { index: i as usize });
            }
        }
    }
    if let Some(c) = REFINE.captures(n) {
        let kw = c["kw"].trim().trim_end_matches(" ones").trim();
        if !kw.is_empty() && kw.split_whitespace().count() <= 3 {
            return Some(RefineFiles { keyword: kw.to_string() });
        }
    }
    if let Some(c) = FIND_FILES.captures(n) {
        let what = c["what"].trim();
        let looks_like_files = ["file", "pdf", "document", "image", "photo", "picture", "screenshot", "video", "song", "spreadsheet", "presentation", "zip", "csv", "note"]
            .iter()
            .any(|w| what.contains(w));
        if looks_like_files {
            let (ext, query) = exts(what);
            let period = c.name("period").map(|m| m.as_str().replace("  ", " ")).or_else(|| {
                if n.contains("this week") {
                    Some("this week".into())
                } else if n.contains("today") {
                    Some("today".into())
                } else {
                    None
                }
            });
            // "… in Downloads": limit to that granted folder.
            let (query, folder) = match query {
                Some(q) if q.starts_with("in ") || q.contains(" in ") => {
                    let at = q.rfind("in ").unwrap_or(0);
                    let f = q[at + 3..].trim().to_string();
                    let rest = q[..at].trim().to_string();
                    (if rest.is_empty() { None } else { Some(rest) }, if f.is_empty() { None } else { Some(f) })
                }
                q => (q, None),
            };
            return Some(FindFiles { query, ext, period, folder });
        }
    }
    if let Some(c) = CLICK.captures(n).or_else(|| CLICK_PLAIN.captures(n)) {
        let name = c["name"].trim();
        if !name.is_empty() && name.split_whitespace().count() <= 6 {
            let start = raw.to_lowercase().find(name).unwrap_or(0);
            let nm = raw.get(start..start + name.len()).unwrap_or(name);
            return Some(Click { name: nm.to_string() });
        }
    }
    if let Some(c) = STOP_JOB.captures(n) {
        return Some(StopJob { which: Some(c["which"].to_string()) });
    }
    if let Some(c) = TYPE_FIELD.captures(raw.trim()) {
        let text = crate::parser::clean_literal(&c["text"]);
        if !text.trim().is_empty() {
            return Some(TypeText { text });
        }
    }
    if let Some(c) = EMAIL_FROM.captures(n) {
        let name = c.name("name").or(c.name("name2")).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        if !name.is_empty() {
            return Some(EmailFrom { name });
        }
    }
    if let Some(c) = EMAIL_REPLY.captures(raw.trim()) {
        if let Some(i) = number(&c["n"].to_lowercase()).filter(|i| *i >= 1) {
            let body = crate::parser::clean_literal(&c["body"]);
            if !body.trim().is_empty() {
                return Some(EmailReply { index: i as usize, body });
            }
        }
    }
    if let Some(c) = PREPARE_EVENT.captures(raw.trim().trim_end_matches(['.', '!'])) {
        let when = c["when"].to_lowercase();
        if let Some(due) = crate::reminders::parse_due(&when) {
            let title = c["title"].trim().trim_start_matches("the ").to_string();
            let minutes = c.name("mins").and_then(|m| m.as_str().parse().ok()).unwrap_or(30u32).clamp(5, 600);
            return Some(PrepareEvent { title, due, minutes });
        }
    }
    if let Some(c) = CHECK_ERRORS.captures(n) {
        let p = c.name("p").or(c.name("p2")).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        return Some(CheckErrors { project: p });
    }
    if let Some(c) = GIT_STATUS.captures(n) {
        return Some(GitStatus { project: c.name("p").map(|m| m.as_str().trim().to_string()).unwrap_or_default() });
    }
    if let Some(c) = PROJECT_INFO.captures(n) {
        return Some(ProjectInfo { project: c["p"].trim().to_string() });
    }
    if let Some(c) = REPLACE_TEXT.captures(raw.trim().trim_end_matches(['.', '!'])) {
        let find = c["find"].to_string();
        let with = crate::parser::clean_literal(&c["with"]);
        if !find.trim().is_empty() && find.chars().count() <= 200 && with.chars().count() <= 2000 {
            return Some(ReplaceText { find, with });
        }
    }
    if let Some(c) = BROWSE_AUTO.captures(n) {
        return Some(BrowseAuto { site: c["site"].to_string() });
    }
    if let Some(c) = SWITCH_TAB.captures(n).or_else(|| CLOSE_TAB.captures(n)) {
        let idx = match (c.name("n"), c.name("ord").map(|m| m.as_str())) {
            (Some(m), _) => number(m.as_str()),
            (None, Some(o)) => Some(match o {
                "first" => 1,
                "second" => 2,
                "third" => 3,
                "fourth" => 4,
                "fifth" => 5,
                "sixth" => 6,
                _ => 99,
            }),
            _ => None,
        };
        if let Some(i) = idx.filter(|i| *i >= 1) {
            return Some(if n.starts_with("close") { CloseTab { n: i } } else { SwitchTab { n: i } });
        }
    }
    if let Some(c) = FILL_FIELD.captures(raw.trim().trim_end_matches(['.', '!'])) {
        let field = c.name("field").or(c.name("field2")).map(|m| m.as_str().trim().to_string());
        let value = c.name("value").or(c.name("value2")).map(|m| crate::parser::clean_literal(m.as_str()));
        if let (Some(field), Some(value)) = (field, value) {
            if !value.trim().is_empty() {
                return Some(FillField { field, value });
            }
        }
    }
    if let Some(c) = PAGE_DOWNLOAD.captures(n) {
        let name = c["name"].trim().to_string();
        if !matches!(name.as_str(), "it" | "this" | "that") {
            return Some(PageDownload { name });
        }
    }
    if let Some(c) = WATCH_FOLDER.captures(n) {
        let w = c["what"].trim_end_matches('s').to_string();
        let kind = if w == "download" { "file".to_string() } else { w };
        return Some(WatchFolder { folder: c["folder"].trim().to_string(), kind });
    }
    if let Some(c) = WATCH_APP.captures(n) {
        if let Some(a) = crate::adapters::desktop::resolve_app(&c["app"]) {
            return Some(WatchApp { app: a.id.into() });
        }
    }
    if let Some(c) = STOP_WATCH.captures(n) {
        return Some(StopWatching { what: c.name("what").map(|m| m.as_str().trim().to_string()).filter(|w| !matches!(w.as_str(), "everything" | "all" | "it")) });
    }
    if let Some(c) = SCHEDULE1.captures(n).or_else(|| SCHEDULE2.captures(n)).or_else(|| SCHEDULE3.captures(n)) {
        let name = c["name"].trim().to_string();
        let when = c["when"].trim().to_string();
        return Some(ScheduleRoutine { name, when });
    }
    if let Some(c) = STOP_SCHEDULE.captures(n) {
        return Some(StopSchedule { name: c.name("name").map(|m| m.as_str().trim().to_string()).filter(|n| !matches!(n.as_str(), "the" | "my" | "all")) });
    }
    if let Some(c) = RUN_ROUTINE.captures(n) {
        return Some(RunRoutine { name: c["name"].trim().to_string() });
    }
    None
}

fn normalise(s: &str) -> String {
    let lc = s.to_lowercase().replace(['’', '‘'], "'");
    lc.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '!', '?', ',']).trim().to_string()
}

/// Parse a whole (possibly multi-step) command into actions.
pub fn parse_steps(raw: &str) -> Option<Vec<Action>> {
    let raw = raw.trim();
    // A routine definition or literal typing consumes the rest of the line.
    if let Some(a) = parse_one(&normalise(raw), raw) {
        if matches!(a, Action::SaveRoutine { .. } | Action::TypeText { .. } | Action::WebSearch { .. } | Action::Remind { .. } | Action::DraftMessage { .. } | Action::OrganizePreview { .. } | Action::Arrange { .. } | Action::DocCompare { .. } | Action::DocAsk { .. } | Action::DocSearch { .. } | Action::CreateFile { .. } | Action::CopyResults { .. } | Action::MoveResults { .. } | Action::RecycleResults { .. } | Action::Compress { .. } | Action::ScheduleRoutine { .. } | Action::FillField { .. } | Action::ReplaceText { .. } | Action::EditText { .. } | Action::DragDrop { .. } | Action::EmailReply { .. } | Action::PrepareEvent { .. }) || !looks_multi(raw) {
            return Some(vec![a]);
        }
    }
    let parts = split_steps(raw);
    if parts.len() < 2 {
        return parse_one(&normalise(raw), raw).map(|a| vec![a]);
    }
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let n = normalise(p);
        // "… and replace it with X": X is literal to the end.
        if i > 0 && (n.starts_with("replace ") || n.starts_with("change ")) {
            let start = parts[..i].iter().try_fold(0, |at, q| raw[at..].find(q.as_str()).map(|k| at + k + q.len())).and_then(|at| raw[at..].find(p.as_str()).map(|k| at + k))?;
            if let Some(a @ Action::EditText { op: EditOp::Replace(_), .. }) = parse_one(&normalise(&raw[start..]), &raw[start..]) {
                out.push(a);
                return Some(out);
            }
        }
        // "type X" swallows the rest of the utterance literally.
        if n.starts_with("type ") || n.starts_with("write ") || n.starts_with("search for ") || n.starts_with("find ") && i > 0 {
            let start = raw.find(p.as_str())?;
            if let Some(a) = parse_one(&normalise(&raw[start..]), &raw[start..]) {
                if matches!(a, Action::TypeText { .. }) {
                    out.push(a);
                    return Some(out);
                }
            }
        }
        match parse_one(&n, p) {
            Some(a) => out.push(a),
            None => {
                // "open Notepad, Calculator and Edge": a bare app name repeats
                // the previous open/switch verb.
                let app = crate::adapters::desktop::resolve_app(&n)?;
                match out.last()? {
                    Action::OpenApp { .. } => out.push(Action::OpenApp { app: app.id.into() }),
                    Action::SwitchApp { .. } => out.push(Action::SwitchApp { app: app.id.into() }),
                    _ => return None,
                }
            }
        }
    }
    (out.len() <= 10).then_some(out)
}

fn looks_multi(raw: &str) -> bool {
    let l = raw.to_lowercase();
    [" and ", " then ", ", ", "; ", ". ", " aprom ", " appuram "].iter().any(|s| l.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn p(s: &str) -> Vec<Action> {
        parse_steps(s).unwrap_or_else(|| panic!("no parse: {s}"))
    }

    #[test]
    fn devices_power_reminders_and_alerts_parse() {
        use crate::adapters::desktop::SessionOp;
        assert_eq!(p("What WiFi am I on?"), vec![DeviceStatus { what: "wifi".into() }]);
        assert_eq!(p("Show Bluetooth"), vec![DeviceStatus { what: "bluetooth".into() }]);
        assert_eq!(p("am I online"), vec![DeviceStatus { what: "network".into() }]);
        assert_eq!(p("is the laptop charging"), vec![DeviceStatus { what: "battery".into() }]);
        assert_eq!(p("switch to the power saver plan"), vec![SetPowerPlan { name: "power saver".into() }]);
        assert_eq!(p("set the power plan to high performance"), vec![SetPowerPlan { name: "high performance".into() }]);
        assert_eq!(p("use balanced power plan"), vec![SetPowerPlan { name: "balanced".into() }]);
        assert_eq!(p("lock my PC"), vec![Session { op: SessionOp::Lock }]);
        assert_eq!(p("put the computer to sleep"), vec![Session { op: SessionOp::Sleep }]);
        assert_eq!(p("restart my computer"), vec![Session { op: SessionOp::Restart { delay_s: 60 } }]);
        assert_eq!(p("shut down the pc in 30 minutes"), vec![Session { op: SessionOp::Shutdown { delay_s: 1800 } }]);
        assert_eq!(p("schedule a shutdown in 2 hours"), vec![Session { op: SessionOp::Shutdown { delay_s: 7200 } }]);
        assert_eq!(p("cancel the shutdown"), vec![Session { op: SessionOp::CancelShutdown }]);
        assert!(parse_steps("restart").is_none(), "a bare restart is not a power request");
        assert!(parse_steps("turn off the lights").is_none());
        assert_eq!(p("open bluetooth settings"), vec![OpenSettings { page: "Bluetooth".into() }]);
        assert!(parse_steps("open registry settings").is_none());
        assert_eq!(p("Remind me in 10 minutes to stretch and drink water"), vec![Remind { due: crate::reminders::Due::In { minutes: 10 }, text: "stretch and drink water".into() }]);
        assert_eq!(p("what are my reminders"), vec![ListReminders]);
        assert_eq!(p("cancel my reminders"), vec![CancelReminders { about: None }]);
        assert_eq!(p("cancel the reminder about the standup"), vec![CancelReminders { about: Some("the standup".into()) }]);
        assert_eq!(p("turn on low battery alerts"), vec![AlertRule { rule: "battery_low".into(), on: true }]);
        assert_eq!(p("disable that alert"), vec![AlertRule { rule: "*last".into(), on: false }]);
        assert_eq!(p("turn off cpu warnings"), vec![AlertRule { rule: "cpu_high".into(), on: false }]);
        assert_eq!(p("Why did you tell me?"), vec![ExplainNotice]);
        assert_eq!(p("what did I miss"), vec![Briefing]);
    }

    #[test]
    fn numbers() {
        assert_eq!(number("forty"), Some(40));
        assert_eq!(number("forty five"), Some(45));
        assert_eq!(number("forty-five percent"), Some(45));
        assert_eq!(number("100%"), Some(100));
        assert_eq!(number("naarpathu"), Some(40));
        assert_eq!(number("two hundred"), Some(200));
        assert_eq!(number("lots"), None);
    }

    #[test]
    fn sop_command_guide_examples() {
        assert_eq!(p("Open Calculator and switch back to VS Code"), vec![OpenApp { app: "calculator".into() }, SwitchApp { app: "vscode".into() }]);
        assert_eq!(p("Snap this left and put the browser on the right").len(), 2);
        assert_eq!(p("Snap this left")[0], Snap { target: Target::This, left: true });
        assert_eq!(p("Pause the music. What's my volume?"), vec![Media { op: MediaOp::Pause }, VolumeStatus]);
        assert_eq!(p("Press Control F and find billing"), vec![Keys { chord: "Ctrl+F".into() }, TypeText { text: "billing".into() }]);
        assert_eq!(p("Scroll down two pages"), vec![Scroll { dir: ScrollDir::Down, pages: 2 }]);
        assert_eq!(p("Why is my PC slow?"), vec![SystemStatus { deep: true }]);
        assert_eq!(p("Find this week's PDFs")[0], FindFiles { query: None, ext: vec!["pdf".into()], period: Some("this week".into()), folder: None });
        assert_eq!(p("Only show invoices"), vec![RefineFiles { keyword: "invoices".into() }]);
        assert_eq!(p("Open Stayzy in VS Code"), vec![OpenProject { name: "stayzy".into(), app: Some("vscode".into()) }]);
        assert_eq!(p("Run dev in Stayzy"), vec![RunScript { project: "stayzy".into(), script: "dev".into() }]);
    }

    #[test]
    fn volume_brightness_media() {
        assert_eq!(p("Set the volume to forty percent"), vec![Volume { set: Some(40), delta: None, mute: None }]);
        assert_eq!(p("turn the volume down"), vec![Volume { set: None, delta: Some(-10), mute: None }]);
        assert_eq!(p("turn the volume down to twenty"), vec![Volume { set: Some(20), delta: None, mute: None }]);
        assert_eq!(p("bring the sound down to 20 percent"), vec![Volume { set: Some(20), delta: None, mute: None }]);
        assert_eq!(p("lower the brightness to 40%"), vec![Brightness { set: Some(40), delta: None }]);
        assert_eq!(p("turn the volume up by 5"), vec![Volume { set: None, delta: Some(5), mute: None }]);
        assert_eq!(p("reduce the brightness by twenty"), vec![Brightness { set: None, delta: Some(-20) }]);
        assert_eq!(p("mute"), vec![Volume { set: None, delta: None, mute: Some(true) }]);
        assert_eq!(p("unmute"), vec![Volume { set: None, delta: None, mute: Some(false) }]);
        assert_eq!(p("set brightness to 60"), vec![Brightness { set: Some(60), delta: None }]);
        assert_eq!(p("dim the screen brightness"), vec![Brightness { set: None, delta: Some(-10) }]);
        assert_eq!(p("next song"), vec![Media { op: MediaOp::Next }]);
        assert!(parse_steps("set the volume to two hundred").is_none(), "out of range is not guessed");
    }

    #[test]
    fn tanglish_and_tamil_script() {
        assert_eq!(p("Calculator open pannu"), vec![OpenApp { app: "calculator".into() }]);
        assert_eq!(p("notepad-ku po"), vec![SwitchApp { app: "notepad".into() }]);
        assert_eq!(p("volume kammi pannu"), vec![Volume { set: None, delta: Some(-10), mute: None }]);
        assert_eq!(p("paatu nirutthu"), vec![Media { op: MediaOp::Pause }]);
        assert_eq!(p("screen-la enna irukku"), vec![DescribeScreen]);
        assert_eq!(p("Idha left side-la vai"), vec![Snap { target: Target::This, left: true }]);
        assert_eq!(p("நோட்பேட் திற"), vec![OpenApp { app: "notepad".into() }]);
        assert_eq!(p("சத்தம் குறை"), vec![Volume { set: None, delta: Some(-10), mute: None }]);
        assert_eq!(p("volume naarpathu percent vai"), vec![Volume { set: Some(40), delta: None, mute: None }]);
    }

    #[test]
    fn keys_and_literals() {
        assert_eq!(p("press control s"), vec![Keys { chord: "refused:control s".into() }]);
        // Literal text keeps casing and command words after "type".
        assert_eq!(p("type Delete The File and stop"), vec![TypeText { text: "Delete The File and stop".into() }]);
        assert_eq!(p("click the Sign in button"), vec![Click { name: "Sign in".into() }]);
    }

    #[test]
    fn files_and_web() {
        assert_eq!(p("open result two"), vec![OpenResult { index: 2 }]);
        assert_eq!(p("delete result 3"), vec![RecycleResults { indexes: vec![3] }]);
        assert_eq!(p("move them to archive"), vec![MoveResults { indexes: vec![], folder: "archive".into() }]);
        assert_eq!(p("rename result 1 to Invoice March"), vec![RenameResult { index: 1, new_name: "Invoice March".into() }]);
        assert_eq!(p("create a folder called Reports 2026")[0], CreateFolder { name: "Reports 2026".into(), parent: None });
        assert_eq!(p("open github.com"), vec![OpenSite { site: "github.com".into() }]);
        assert_eq!(p("search the web for Tauri overlay windows"), vec![WebSearch { query: "Tauri overlay windows".into() }]);
    }

    #[test]
    fn routines() {
        let a = p("When I say work mode, open Notepad, Calculator and Edge");
        assert_eq!(
            a,
            vec![SaveRoutine { name: "work mode".into(), steps: vec![OpenApp { app: "notepad".into() }, OpenApp { app: "calculator".into() }, OpenApp { app: "edge".into() }] }]
        );
        assert_eq!(p("start work mode"), vec![RunRoutine { name: "work mode".into() }]);
    }

    #[test]
    fn numbers_and_grid() {
        assert_eq!(p("Show numbers. Choose twelve."), vec![ShowNumbers, Choose { n: 12 }]);
        assert_eq!(p("pick number 3"), vec![Choose { n: 3 }]);
        assert_eq!(p("Show grid. Zoom into four. Scroll down two pages."), vec![ShowGrid, GridZoom { cell: 4 }, Scroll { dir: ScrollDir::Down, pages: 2 }]);
        assert_eq!(p("zoom in to 7"), vec![GridZoom { cell: 7 }]);
        assert_eq!(p("zoom in"), vec![Keys { chord: "Ctrl+Plus".into() }], "plain zoom in stays a shortcut");
        assert_eq!(p("hide the numbers"), vec![HideMarks]);
        assert_eq!(p("numbers kaattu"), vec![ShowNumbers]);
        assert!(parse_steps("zoom into twelve").is_none(), "grid cells are 1-9");
        // "click two" still means the control named "two" (Calculator).
        assert_eq!(p("click two"), vec![Click { name: "two".into() }]);
    }

    #[test]
    fn displays_and_clipboard() {
        assert_eq!(p("Move this to display two and maximize it"), vec![MoveToDisplay { target: Target::This, display: 2 }, Window { target: Target::It, cmd: ShowCmd::Maximize }]);
        assert_eq!(p("put it on the second monitor")[0], MoveToDisplay { target: Target::It, display: 2 });
        assert_eq!(p("move calculator to the other screen")[0], MoveToDisplay { target: Target::App("calculator".into()), display: 0 });
        assert_eq!(p("move this to the primary display")[0], MoveToDisplay { target: Target::This, display: 1 });
        assert_eq!(p("idha display two-ku move pannu")[0], MoveToDisplay { target: Target::This, display: 2 });
        assert!(parse_steps("move this to display ninety").is_none(), "no such display is not guessed");
        assert_eq!(p("Read the text I just copied"), vec![ReadClipboard]);
        assert_eq!(p("what's on my clipboard?"), vec![ReadClipboard]);
        assert_eq!(p("How many monitors do I have?"), vec![ListDisplays]);
    }

    #[test]
    fn unknown_is_never_partial() {
        assert!(parse_steps("open calculator and format the hard drive").is_none());
        assert!(parse_steps("open cmd").is_none());
        assert!(parse_steps("open powershell and run something").is_none());
    }

    #[test]
    fn layout_commands() {
        assert_eq!(p("put this in the top left corner"), vec![Place { target: Target::This, pos: "top_left".into() }]);
        assert_eq!(p("move notepad to the bottom-right quarter"), vec![Place { target: Target::App("notepad".into()), pos: "bottom_right".into() }]);
        assert_eq!(p("center calculator"), vec![Place { target: Target::App("calculator".into()), pos: "center".into() }]);
        assert_eq!(p("put it in the left third"), vec![Place { target: Target::It, pos: "left_third".into() }]);
        assert_eq!(p("make this window bigger"), vec![Resize { target: Target::This, pct: 20 }]);
        assert_eq!(p("make it a little smaller"), vec![Resize { target: Target::It, pct: -10 }]);
        assert_eq!(
            p("put notepad and calculator side by side"),
            vec![Arrange { targets: vec![Target::App("notepad".into()), Target::App("calculator".into())], layout: "side_by_side".into() }]
        );
        assert_eq!(p("arrange notepad and calculator one above the other")[0], Arrange { targets: vec![Target::App("notepad".into()), Target::App("calculator".into())], layout: "stacked".into() });
        assert_eq!(p("tile my windows"), vec![Arrange { targets: vec![], layout: "grid".into() }]);
        assert_eq!(p("make this full screen"), vec![FullScreen { target: Target::This }]);
        assert_eq!(p("close calculator"), vec![CloseApp { target: Target::App("calculator".into()) }]);
        assert_eq!(p("calculator close pannu"), vec![CloseApp { target: Target::App("calculator".into()) }]);
        assert_eq!(p("what apps are open"), vec![RunningApps]);
        // Not window closes.
        assert!(!matches!(parse_steps("close the grid").as_deref(), Some([CloseApp { .. }])));
    }

    #[test]
    fn document_commands() {
        assert_eq!(p("summarize result 2"), vec![DocSummary { doc: DocRef::Result(2) }]);
        assert_eq!(p("summarize this document"), vec![DocSummary { doc: DocRef::This }]);
        assert_eq!(p("what does invoice.pdf say"), vec![DocSummary { doc: DocRef::Name("invoice.pdf".into()) }]);
        assert_eq!(p("summarize the budget spreadsheet"), vec![DocSummary { doc: DocRef::Name("budget".into()) }]);
        assert_eq!(p("read page 3 of result 1"), vec![DocRead { doc: DocRef::Result(1), page: Some(3) }]);
        assert_eq!(p("read it aloud"), vec![DocRead { doc: DocRef::Last, page: None }]);
        assert_eq!(p("search result 1 for refund policy"), vec![DocSearch { doc: DocRef::Result(1), query: "refund policy".into() }]);
        assert_eq!(p("find \"total amount\" in this pdf"), vec![DocSearch { doc: DocRef::This, query: "total amount".into() }]);
        assert_eq!(p("find the emails in result 2"), vec![DocExtract { doc: DocRef::Result(2), what: "emails".into() }]);
        assert_eq!(p("extract the dates from it"), vec![DocExtract { doc: DocRef::Last, what: "dates".into() }]);
        assert_eq!(p("compare result 1 and result 2"), vec![DocCompare { a: DocRef::Result(1), b: DocRef::Result(2) }]);
        assert!(matches!(p("what is the due date in this document?").as_slice(), [DocAsk { doc: DocRef::This, .. }]));
        assert_eq!(p("save a summary of result 1"), vec![DocSaveSummary { doc: DocRef::Result(1) }]);
        // Not documents: these stay what they were.
        assert_eq!(p("read the screen"), vec![ReadScreen]);
        assert!(!matches!(p("find pdfs in downloads").as_slice(), [DocSearch { .. }]));
    }

    #[test]
    fn file_commands() {
        assert_eq!(p("copy results 1 and 2 to documents"), vec![CopyResults { indexes: vec![1, 2], folder: "documents".into() }]);
        assert_eq!(p("Create a text file called shopping in documents saying Milk, eggs"), vec![CreateFile { name: "shopping.txt".into(), parent: Some("documents".into()), body: Some("Milk, eggs".into()) }]);
        assert_eq!(p("organize my downloads by type"), vec![OrganizeApply { by: "type".into(), folder: Some("downloads".into()) }]);
        assert_eq!(p("organize them by month"), vec![OrganizeApply { by: "month".into(), folder: None }]);
        assert_eq!(p("find duplicate files in downloads"), vec![FindDuplicates { folder: Some("downloads".into()) }]);
        assert_eq!(p("what's taking space in downloads"), vec![FolderSizes { folder: Some("downloads".into()) }]);
        assert_eq!(p("what's taking up space"), vec![FolderSizes { folder: None }]);
        assert_eq!(p("zip results 1 and 2"), vec![Compress { indexes: vec![1, 2], name: None }]);
        assert_eq!(p("zip them as photos"), vec![Compress { indexes: vec![], name: Some("photos".into()) }]);
        assert_eq!(p("unzip result 2"), vec![ExtractArchive { index: 2 }]);
        assert_eq!(p("back up my documents to backups"), vec![BackupFolder { folder: "documents".into(), dest: "backups".into() }]);
    }

    #[test]
    fn schedule_commands() {
        assert_eq!(p("run work mode every weekday at 9 am"), vec![ScheduleRoutine { name: "work mode".into(), when: "every weekday at 9 am".into() }]);
        assert_eq!(p("every day at 6 pm, start the evening routine"), vec![ScheduleRoutine { name: "evening".into(), when: "every day at 6 pm".into() }]);
        assert_eq!(p("schedule focus for every monday at 10:30"), vec![ScheduleRoutine { name: "focus".into(), when: "every monday at 10:30".into() }]);
        assert_eq!(p("what's scheduled"), vec![ListSchedules]);
        assert_eq!(p("stop the work mode schedule"), vec![StopSchedule { name: Some("work mode".into()) }]);
        assert_eq!(p("cancel all schedules"), vec![StopSchedule { name: None }]);
        // A plain routine run is unchanged.
        assert_eq!(p("start work mode"), vec![RunRoutine { name: "work mode".into() }]);
    }

    #[test]
    fn watcher_commands() {
        assert_eq!(p("tell me when a pdf lands in downloads"), vec![WatchFolder { folder: "downloads".into(), kind: "pdf".into() }]);
        assert_eq!(p("let me know when a new file appears in my documents folder"), vec![WatchFolder { folder: "documents".into(), kind: "file".into() }]);
        assert_eq!(p("tell me if calculator crashes"), vec![WatchApp { app: "calculator".into() }]);
        assert_eq!(p("warn me if notepad stops responding"), vec![WatchApp { app: "notepad".into() }]);
        assert_eq!(p("stop watching downloads"), vec![StopWatching { what: Some("downloads".into()) }]);
        assert_eq!(p("stop watching"), vec![StopWatching { what: None }]);
        // The download watcher stays as it was.
        assert_eq!(p("tell me when this download finishes"), vec![WatchDownload]);
    }

    #[test]
    fn generic_project_references() {
        assert_eq!(p("open my development project"), vec![OpenProject { name: "development".into(), app: None }]);
        assert_eq!(p("open my project"), vec![OpenProject { name: "".into(), app: None }]);
        assert_eq!(p("open the stayzy project"), vec![OpenProject { name: "stayzy".into(), app: None }]);
        assert_eq!(p("en project-a open pannu"), vec![OpenProject { name: "".into(), app: None }]);
    }

    #[test]
    fn browser_commands() {
        assert_eq!(p("open github.com in zeno's browser"), vec![BrowseAuto { site: "github.com".into() }]);
        assert_eq!(p("summarize this page"), vec![PageSummary]);
        assert_eq!(p("list my tabs"), vec![BrowserTabs]);
        for q in ["start the dev server in stayzy", "run dev in stayzy", "start the server for stayzy"] {
            assert_eq!(p(q), vec![RunScript { project: "stayzy".into(), script: "dev".into() }], "{q}");
        }
        assert_eq!(p("Find Refund Policy on this page"), vec![FindOnPage { text: "Refund Policy".into() }]);
        assert_eq!(p("search for the word tamil in the website"), vec![FindOnPage { text: "tamil".into() }]);
        assert_eq!(p("page-la price thedu"), vec![FindOnPage { text: "price".into() }]);
        assert!(!matches!(p("find invoice files in documents").as_slice(), [FindOnPage { .. }]));
        assert_eq!(p("switch to tab 2"), vec![SwitchTab { n: 2 }]);
        assert_eq!(p("go to the third tab"), vec![SwitchTab { n: 3 }]);
        assert_eq!(p("close tab two"), vec![CloseTab { n: 2 }]);
        assert_eq!(p("Fill the search box with Rust tutorials"), vec![FillField { field: "search".into(), value: "Rust tutorials".into() }]);
        assert_eq!(p("fill in the city field with Chennai"), vec![FillField { field: "city".into(), value: "Chennai".into() }]);
        assert_eq!(p("download the annual report"), vec![PageDownload { name: "annual report".into() }]);
        // Plain site opens stay as they were.
        assert_eq!(p("open github.com"), vec![OpenSite { site: "github.com".into() }]);
    }

    #[test]
    fn diagnostics_developer_and_text_commands() {
        assert_eq!(p("test my internet"), vec![NetworkTest]);
        assert_eq!(p("what's using my network"), vec![NetworkActivity]);
        assert_eq!(p("is my disk busy"), vec![DiskActivity]);
        assert_eq!(p("what starts with windows"), vec![StartupApps]);
        assert_eq!(p("clean up temp files"), vec![TempFiles { clean: true }]);
        assert_eq!(p("what's eating my ram"), vec![BackgroundApps]);
        assert_eq!(p("git status of stayzy"), vec![GitStatus { project: "stayzy".into() }]);
        assert_eq!(p("git status"), vec![GitStatus { project: "".into() }]);
        assert_eq!(p("what's in the stayzy project"), vec![ProjectInfo { project: "stayzy".into() }]);
        assert_eq!(p("check stayzy for errors"), vec![CheckErrors { project: "stayzy".into() }]);
        assert!(matches!(p("check errors in my project").as_slice(), [CheckErrors { .. }]));
        assert_eq!(p("why did the build fail"), vec![ExplainBuild]);
        assert_eq!(p("Replace 'Monday' with 'Tuesday'"), vec![ReplaceText { find: "Monday".into(), with: "Tuesday".into() }]);
        assert_eq!(p("open the context menu"), vec![ContextMenu]);
    }

    #[test]
    fn calendar_and_email_commands() {
        assert_eq!(p("what's on my calendar today"), vec![CalendarDay { offset_days: 0 }]);
        assert_eq!(p("any meetings tomorrow"), vec![CalendarDay { offset_days: 1 }]);
        assert_eq!(p("what's my next meeting"), vec![CalendarNext]);
        assert_eq!(p("what time is my next meeting"), vec![CalendarNext]);
        assert!(matches!(p("prepare an event for dentist tomorrow at 5 pm for 30 minutes").as_slice(), [PrepareEvent { .. }]));
        assert_eq!(p("select all"), vec![Keys { chord: "Ctrl+A".into() }]);
        for q in ["copy it", "copy that", "copy the selection", "idha copy pannu"] {
            assert_eq!(p(q), vec![Keys { chord: "Ctrl+C".into() }], "{q}");
        }
        assert!(matches!(p("prepare a calendar entry for the dentist tomorrow at 10 am").as_slice(), [PrepareEvent { title, minutes: 30, .. }] if title == "dentist"));
        assert_eq!(p("check my email"), vec![EmailCheck { unread_only: true }]);
        assert_eq!(p("any important emails"), vec![EmailImportant]);
        assert_eq!(p("emails from Arun"), vec![EmailFrom { name: "arun".into() }]);
        assert_eq!(p("reply to email 2 saying Thanks, I'll send it today"), vec![EmailReply { index: 2, body: "Thanks, I'll send it today".into() }]);
    }
}
