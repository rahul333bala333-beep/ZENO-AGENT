//! Desktop actions and their deterministic parser (English, Tanglish and
//! Tamil script). An utterance may hold several steps ("open Calculator and
//! switch back to Notepad"); every step must parse or the whole command is
//! "unknown" with a clarification (never a partial guess).
//!
//! Spoken numbers are converted only for command slots (volume, brightness,
//! scroll pages, result numbers). Literal text ("type ...") is never changed.

use crate::adapters::desktop::{MediaOp, ScrollDir, ShowCmd};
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
    FindFiles { query: Option<String>, ext: Vec<String>, period: Option<String> },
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
        }
    }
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
rx!(DELETE, r"^(?:delete|remove|trash|recycle)\s+(?:result\s+|file\s+|number\s+)?(?P<n>[\w ,-]+?)$");
rx!(RENAME, r#"^rename\s+(?:result\s+|file\s+|number\s+)?(?P<n>[\w -]+?)\s+to\s+["']?(?P<to>[^"'/\\:*?<>|]+?)["']?$"#);
rx!(MOVE_FILES, r"^move\s+(?:results?\s+|files?\s+|number\s+)?(?P<n>[\w ,-]+?|them|those|all)\s+(?:to|into)\s+(?:my\s+|the\s+)?(?P<folder>[\w .-]+?)(?:\s+folder)?$");
rx!(OPEN_SITE, r"^(?:open|go\s+to|visit|navigate\s+to|browse\s+to)\s+(?P<site>(?:https?://)?[a-z0-9-]+(?:\.[a-z0-9-]+)+(?:/\S*)?)$");
rx!(WEB_SEARCH, r"^(?:search\s+the\s+web\s+for|web\s+search|google|search\s+online\s+for|look\s+up\s+online)\s+(?P<q>.+)$");
rx!(OPEN_PROJECT, r"^(?:open|start|load)\s+(?:the\s+|my\s+)?(?:project\s+)?(?P<name>[\w .-]+?)(?:\s+project)?\s+in\s+(?P<app>vs\s*code|visual\s+studio\s+code|antigravity|the\s+editor|my\s+editor|code)$");
rx!(OPEN_PROJECT2, r"^open\s+(?:the\s+|my\s+)?project\s+(?P<name>[\w .-]+?)$");
rx!(RUN_SCRIPT, r"^(?:run|start)\s+(?:the\s+)?(?:npm\s+)?(?:script\s+)?(?P<script>[a-z0-9:_-]+)(?:\s+script)?\s+(?:in|for|on)\s+(?:the\s+|my\s+)?(?:project\s+)?(?P<project>[\w .-]+?)(?:\s+project)?$");
rx!(STOP_JOB, r"^(?:stop|kill|end|cancel)\s+(?:the\s+)?(?P<which>server|build|job|script|dev\s+server|download\s+alert|diagnostics|measurement)(?:\s+.*)?$");
rx!(RUN_ROUTINE, r#"^(?:start|run|begin|do|activate)\s+["']?(?P<name>[\w .'-]{2,40}?)["']?(?:\s+routine)?$"#);
rx!(SAVE_ROUTINE, r#"^(?:when\s+i\s+say|create\s+(?:a\s+)?routine\s+(?:called|named))\s+["']?(?P<name>[\w .'-]{2,40}?)["']?\s*(?:,\s*(?:then\s+)?|\s+then\s+)(?:you\s+)?(?:should\s+)?(?P<steps>.+)$"#);

/// Split a multi-step command at top-level step separators.
pub fn split_steps(s: &str) -> Vec<String> {
    static SEP: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\s*(?:,\s*and\s+then\s+|,\s*then\s+|\s+and\s+then\s+|\s+then\s+|;\s*|\.\s+|,\s+and\s+|\s+and\s+|,\s+|\s+aprom\s+|\s+appuram\s+|\s+piragu\s+)"));
    SEP.split(s).map(|x| x.trim().trim_end_matches(['.', '!', '?']).trim().to_string()).filter(|x| !x.is_empty()).collect()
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
        (&["what's the brightness", "what is the brightness", "what's my brightness", "screen brightness", "current brightness"], BrightnessStatus),
        (&["why is my pc slow", "why is my computer slow", "why is the pc slow", "why is my laptop slow", "what's slowing down my pc", "what is slowing my computer", "my pc is slow", "pc slow-a irukku", "en pc slow", "computer slow-a irukku"], SystemStatus { deep: true }),
        (&["system status", "how is my pc", "how's my pc doing", "pc status", "show system status", "check my system", "cpu usage", "memory usage", "ram usage", "gpu usage", "disk space", "how much disk space do i have", "how much free space", "battery level", "how much battery"], SystemStatus { deep: false }),
        (&["what jobs are running", "list jobs", "background jobs", "show jobs", "what is running in the background"], Jobs),
        (&["list routines", "show routines", "what routines do i have", "my routines"], ListRoutines),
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
    if let Some(c) = SAVE_ROUTINE.captures(n) {
        let name = c["name"].trim().to_string();
        let raw_steps = &raw[raw.len() - c["steps"].len()..];
        let steps = parse_steps(raw_steps)?;
        if steps.iter().any(|s| matches!(s, SaveRoutine { .. } | RunRoutine { .. })) {
            return None;
        }
        return Some(SaveRoutine { name, steps });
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
    if let Some(c) = RUN_SCRIPT.captures(n) {
        return Some(RunScript { project: c["project"].trim().to_string(), script: c["script"].to_string() });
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
            return Some(FindFiles { query, ext, period });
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
    if let Some(c) = RUN_ROUTINE.captures(n) {
        return Some(RunRoutine { name: c["name"].trim().to_string() });
    }
    None
}

fn normalise(s: &str) -> String {
    let lc = s.to_lowercase();
    lc.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '!', '?', ',']).trim().to_string()
}

/// Parse a whole (possibly multi-step) command into actions.
pub fn parse_steps(raw: &str) -> Option<Vec<Action>> {
    let raw = raw.trim();
    // A routine definition or literal typing consumes the rest of the line.
    if let Some(a) = parse_one(&normalise(raw), raw) {
        if matches!(a, Action::SaveRoutine { .. } | Action::TypeText { .. } | Action::WebSearch { .. }) || !looks_multi(raw) {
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
        assert_eq!(p("Find this week's PDFs")[0], FindFiles { query: None, ext: vec!["pdf".into()], period: Some("this week".into()) });
        assert_eq!(p("Only show invoices"), vec![RefineFiles { keyword: "invoices".into() }]);
        assert_eq!(p("Open Stayzy in VS Code"), vec![OpenProject { name: "stayzy".into(), app: Some("vscode".into()) }]);
        assert_eq!(p("Run dev in Stayzy"), vec![RunScript { project: "stayzy".into(), script: "dev".into() }]);
    }

    #[test]
    fn volume_brightness_media() {
        assert_eq!(p("Set the volume to forty percent"), vec![Volume { set: Some(40), delta: None, mute: None }]);
        assert_eq!(p("turn the volume down"), vec![Volume { set: None, delta: Some(-10), mute: None }]);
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
}
