//! Versioned deterministic intent parser. Core commands never need an AI key,
//! a cloud model or network access. Everything it does not recognise becomes
//! `IntentKind::Unknown` with a focused clarification; it never guesses.
//!
//! Literal text rule (documented in docs/capabilities.md):
//! * Text after "type"/"write"/"enter" is literal data, case preserved.
//! * If it is wrapped in matching quotes, the inside is used exactly.
//! * Otherwise surrounding whitespace and ONE trailing sentence terminator
//!   (`.`, `!`, `?`) are removed, because it terminates the spoken/typed
//!   command rather than the note.

use crate::contracts::{
    ControlWord, Direction, Intent, IntentKind, Language, ParserKind, Source, SCHEMA_VERSION,
};
use regex::Regex;
use std::sync::LazyLock;

/// 1.1.0: conversational rewrites (crate::nlu), Tamil-script loanwords,
/// status questions in English/Tanglish/Tamil.
/// 1.2.0: device / network / battery / power-plan status, power-plan
/// changes, lock / sleep / delayed restart and shutdown (reviewed),
/// Settings routes, reminders and timers, opt-in alert rules, "why did you
/// tell me", daily briefing.
/// 1.3.0: selecting and editing text, drag and drop, sound output, code
/// corrections, dependency installs.
pub const PARSER_VERSION: &str = "1.3.0";
pub const MAX_INPUT_CHARS: usize = 10_000;

/// Wake word, including common speech-recognition spellings of "Zeno"
/// (Whisper often writes "Xeno"). Accepting them matters most for the
/// reserved "Zeno, stop": a missed stop is worse than an extra alias.
static WAKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:(?:hey|hi|ok|okay)\s*,?\s+)?(?:zeno|xeno|zeeno|zenno|zino|zenu|zenoh)\b[\s,.:;!\-]*").unwrap()
});

static NOTEPAD_TYPE_EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)^(?:please\s+)?(?:open|launch|start)\s+(?:up\s+)?(?:a\s+new\s+|the\s+|a\s+)?notepad(?:\s+app)?\s*,?\s*(?:and\s+then|and|then)\s+(?:type|write|enter|put)\s+(?P<text>.+)$",
    )
    .unwrap()
});

static NOTEPAD_TYPE_TA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)^notepad(?:-?a|-?ah|-?ai)?\s+open\s+panni\s+(?P<text>.+?)\s+(?:type|ezhudhu|eluthu|ezhuthu)\s+pannu\s*[.!?]?$",
    )
    .unwrap()
});

static APP_LAUNCH_EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:please\s+)?(?:open|launch|start)\s+(?:up\s+)?(?:a\s+new\s+|the\s+)?(?P<app>notepad|calculator|vs\s*code|visual\s+studio\s+code)(?:\s+app)?$",
    )
    .unwrap()
});

static APP_LAUNCH_TA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?P<app>notepad|calculator)(?:-?a|-?ah|-?ai)?\s+(?:open\s+pannu|open\s+pannunga|thira|thirakkavum)$",
    )
    .unwrap()
});

static WINDOW_MOVE_EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:move|snap|put)\s+(?:it|this|that)(?:\s+window)?\s+(?:(?:to|on|onto)\s+(?:the\s+)?)?(?P<dir>left|right)(?:\s+side|\s+half)?$",
    )
    .unwrap()
});

static WINDOW_MOVE_TA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:idha|idhai|ithai|ithu|idhu|atha|adha|adhai)\s+(?P<dir>left|right)\s+side(?:-?la|-?le)?\s+(?:vai|vaiyi|vainga|podu)$",
    )
    .unwrap()
});

fn base(source: Source, kind: IntentKind) -> Intent {
    Intent {
        schema_version: SCHEMA_VERSION.into(),
        parser: ParserKind::Deterministic,
        parser_version: PARSER_VERSION.into(),
        kind,
        source,
        language: Some(Language::En),
        app: None,
        text: None,
        control: None,
        direction: None,
        confidence: 1.0,
        clarification: None,
        actions: None,
    }
}

fn unknown(source: Source, why: &str) -> Intent {
    let mut i = base(source, IntentKind::Unknown);
    i.language = Some(Language::Unknown);
    i.confidence = 0.0;
    i.clarification = Some(why.into());
    i
}

/// Normalise for phrase matching: ASCII-lowercase, collapse whitespace,
/// strip trailing terminators.
fn norm(s: &str) -> String {
    let lc = s.to_ascii_lowercase();
    let collapsed = lc.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_end_matches(|c: char| c == '.' || c == '!' || c == '?' || c == ',')
        .trim()
        .to_string()
}

/// Apply the literal text rule.
pub fn clean_literal(text: &str) -> String {
    let t = text.trim();
    let pairs = [('"', '"'), ('\'', '\''), ('\u{201C}', '\u{201D}'), ('\u{2018}', '\u{2019}')];
    for (open, close) in pairs {
        let mut chars = t.chars();
        if t.chars().count() >= 2 && chars.next() == Some(open) && t.ends_with(close) {
            let inner: String = {
                let v: Vec<char> = t.chars().collect();
                v[1..v.len() - 1].iter().collect()
            };
            return inner;
        }
        // Quote followed by a command terminator: "text".
        for term in ['.', '!', '?'] {
            let mut suffix = String::new();
            suffix.push(close);
            suffix.push(term);
            if t.chars().count() >= 3 && t.starts_with(open) && t.ends_with(&suffix) {
                let v: Vec<char> = t.chars().collect();
                return v[1..v.len() - 2].iter().collect();
            }
        }
    }
    let mut out = t.to_string();
    if out.ends_with(['.', '!', '?']) {
        out.pop();
    }
    out.trim_end().to_string()
}

/// Hands-free wake check on a transcribed segment. Returns `Some(rest)` when
/// the segment *starts* with the wake word ("Hey Zeno", "Zeno," and common
/// mis-hearings); `rest` is the command that followed it, possibly empty.
/// A wake word in the middle of a sentence ("I told Zeno yesterday") does
/// not wake ZENO: the wake phrase indicates attention only, never consent.
pub fn split_wake(input: &str) -> Option<String> {
    let t = input.trim_start_matches(|c: char| c.is_whitespace() || c == '.' || c == ',' || c == '"' || c == '\'');
    if !WAKE.is_match(t) {
        return None;
    }
    let rest = WAKE.replace(t, "");
    Some(rest.trim().trim_end_matches(['.', ',']).trim().to_string())
}

/// Detect the locally reserved stop phrase. This runs on every transcript
/// before any planning so stop never depends on inference.
pub fn is_reserved_stop(input: &str) -> Option<ControlWord> {
    let had_wake = WAKE.is_match(input);
    let stripped = WAKE.replace(input, "");
    let n = norm(&stripped);
    match n.as_str() {
        "stop everything" | "cancel everything" | "stop all" => Some(ControlWord::StopEverything),
        "stop" | "stop now" | "stop listening" => Some(ControlWord::Stop),
        _ if had_wake && n.is_empty() => None,
        _ => None,
    }
}

/// Parse an utterance. The original wording is tried first; only if it is
/// not understood are the conversational rewrites from [`crate::nlu`] tried,
/// in order (see that module for the safety rules).
pub fn parse(input: &str, source: Source) -> Intent {
    let first = parse_exact(input, source);
    // "start <anything>" also reads as "run the routine <anything>", so a
    // lone routine run is weak: a clearer rewrite ("start a blank note" ->
    // "open notepad") wins. Saved routine names still run as before.
    let weak = matches!(first.actions.as_deref(), Some([crate::actions::Action::RunRoutine { .. }]));
    if (first.kind != IntentKind::Unknown && !weak) || input.trim().is_empty() || input.chars().count() > MAX_INPUT_CHARS {
        return first;
    }
    if first.kind == IntentKind::Unknown && first.clarification.as_deref() != Some(GENERIC_UNKNOWN) {
        return first;
    }
    let stripped = WAKE.replace(input.trim(), "").trim().to_string();
    if crate::nlu::is_status_question(&stripped) {
        let mut i = base(source, IntentKind::QueryStatus);
        i.language = Some(language_of(&stripped));
        return i;
    }
    for rw in crate::nlu::rewrites(&stripped) {
        let mut i = parse_exact(&rw.text, source);
        if i.kind == IntentKind::Unknown {
            continue;
        }
        if rw.lossy && carries_user_text(&i) {
            continue; // never trim or change what the user wants typed/named
        }
        if weak && matches!(i.actions.as_deref(), Some([crate::actions::Action::RunRoutine { .. }])) {
            continue;
        }
        i.language = Some(if rw.from_tamil { Language::Ta } else { language_of(&stripped) });
        return i;
    }
    first
}

/// The intent holds text the user chose (to type, search, name or click).
fn carries_user_text(i: &Intent) -> bool {
    use crate::actions::Action::*;
    i.text.is_some()
        || i.actions.as_ref().is_some_and(|a| {
            a.iter().any(|x| {
                matches!(
                    x,
                    TypeText { .. }
                        | WebSearch { .. }
                        | CreateFolder { .. }
                        | RenameResult { .. }
                        | MoveResults { .. }
                        | Click { .. }
                        | FindFiles { query: Some(_), .. }
                        | RefineFiles { .. }
                        | SaveRoutine { .. }
                        | RunRoutine { .. }
                        | OpenSite { .. }
                        | OpenProject { .. }
                        | RunScript { .. }
                        | OpenFolder { .. }
                        | SelectText { .. }
                        | EditText { .. }
                        | DragDrop { .. }
                        | SetAudioOutput { .. }
                )
            })
        })
}

fn parse_exact(input: &str, source: Source) -> Intent {
    let raw = input.trim();
    if raw.is_empty() {
        return unknown(source, "I didn't get a command. Type or say what you want me to do.");
    }
    if raw.chars().count() > MAX_INPUT_CHARS {
        return unknown(source, "That command is too long. Keep it under 10,000 characters.");
    }
    let stripped_cow = WAKE.replace(raw, "");
    let stripped = stripped_cow.trim();
    let n = norm(stripped);

    // Reserved controls first.
    let control = match n.as_str() {
        "stop everything" | "cancel everything" | "stop all" => Some(ControlWord::StopEverything),
        "stop" | "stop now" | "stop listening" | "stop it" | "stop that" => Some(ControlWord::Stop),
        // Tanglish (also reached from Tamil script via crate::nlu).
        "nirutthu" | "niruthu" | "stop pannu" | "podhum" | "pothum" => Some(ControlWord::Stop),
        "quiet" | "be quiet" | "stop speaking" | "stop talking" | "silence" => Some(ControlWord::Quiet),
        "pause" | "wait" | "hold on" => Some(ControlWord::Pause),
        "resume" | "continue" | "go on" | "carry on" => Some(ControlWord::Resume),
        "cancel" | "cancel that" | "cancel the move" | "never mind" | "nevermind" => Some(ControlWord::Cancel),
        "forget this session" | "forget the session" => Some(ControlWord::ForgetSession),
        _ => None,
    };
    if let Some(c) = control {
        let mut i = base(source, IntentKind::Control);
        i.control = Some(c);
        return i;
    }
    match n.as_str() {
        "start dictation" | "begin dictation" => return base(source, IntentKind::DictationStart),
        "end dictation" | "stop dictation" => return base(source, IntentKind::DictationEnd),
        _ => {}
    }
    if n.starts_with("what is still running")
        || n.starts_with("what's still running")
        || n.starts_with("what did you finish")
        || n.starts_with("how far along")
        || n == "status"
    {
        return base(source, IntentKind::QueryStatus);
    }

    for (re, lang) in [(&*NOTEPAD_TYPE_EN, Language::En), (&*NOTEPAD_TYPE_TA, Language::TaEn)] {
        if let Some(c) = re.captures(stripped) {
            let text = clean_literal(c.name("text").map(|m| m.as_str()).unwrap_or(""));
            if text.trim().is_empty() {
                return unknown(source, "What should I type in the new note?");
            }
            let mut i = base(source, IntentKind::NotepadType);
            i.app = Some("notepad".into());
            i.text = Some(text);
            i.language = Some(lang);
            return i;
        }
    }

    for (re, lang) in [(&*APP_LAUNCH_EN, Language::En), (&*APP_LAUNCH_TA, Language::TaEn)] {
        if let Some(c) = re.captures(&n) {
            let app = c.name("app").map(|m| m.as_str()).unwrap_or("");
            let app = match app {
                a if a.starts_with("vs") || a.starts_with("visual") => "vscode",
                a => a,
            };
            let mut i = base(source, IntentKind::AppLaunch);
            i.app = Some(app.to_string());
            i.language = Some(lang);
            return i;
        }
    }

    for (re, lang) in [(&*WINDOW_MOVE_EN, Language::En), (&*WINDOW_MOVE_TA, Language::TaEn)] {
        if let Some(c) = re.captures(&n) {
            let dir = match c.name("dir").map(|m| m.as_str()) {
                Some("left") => Direction::Left,
                _ => Direction::Right,
            };
            let mut i = base(source, IntentKind::WindowMove);
            i.direction = Some(dir);
            i.language = Some(lang);
            // "this" = the window in front (or behind ZENO); "it"/"that" =
            // the last verified window.
            let first = n.split_whitespace().nth(if lang == Language::TaEn { 0 } else { 1 }).unwrap_or("");
            if matches!(first, "this" | "idha" | "idhai" | "ithai" | "ithu" | "idhu") {
                i.app = Some("this".into());
            }
            return i;
        }
    }

    // Desktop actions (apps, windows, keys, screen, media, files, web,
    // projects, routines), possibly several steps. All or nothing.
    if let Some(actions) = crate::actions::parse_steps(stripped) {
        let mut i = base(source, IntentKind::Desktop);
        i.language = Some(language_of(stripped));
        i.actions = Some(actions);
        return i;
    }

    unknown(source, GENERIC_UNKNOWN)
}

/// Drop a leading discourse marker ("meanwhile", "at the same time",
/// "idhukkulla" …) when what follows is a request of its own.
pub fn strip_discourse(input: &str) -> String {
    static RX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\s*(?:hey\s+zeno[,\s]+|zeno[,\s]+)?(?:meanwhile|in\s+the\s+meantime|at\s+the\s+same\s+time|while\s+(?:that|it)(?:'s|\s+is)?\s+(?:runs?|running|going\s+on)|and\s+also|also|plus|oh\s+and|idhukkulla|idhukulla|adhukkulla|athukulla|ithukulla|appadiye|kooda)\s*[,:]?\s+(?P<rest>.{3,})$").unwrap()
    });
    match RX.captures(input) {
        Some(c) => c["rest"].to_string(),
        None => input.to_string(),
    }
}

/// A desktop intent for actions ZENO itself starts (schedules).
pub fn desktop_intent(source: Source, actions: Vec<crate::actions::Action>) -> Intent {
    let mut i = base(source, IntentKind::Desktop);
    i.actions = Some(actions);
    i
}

/// The "not understood" reply. Only this one lets [`parse`] try rewrites; a
/// specific clarification ("What should I type in the new note?") stands.
const GENERIC_UNKNOWN: &str =
    "I can't do that yet. Try \"Open Calculator\", \"Snap this left\", \"What's my volume?\", \"Why is my PC slow?\" or \"Open Notepad and type …\".";

/// Tamil script or common Tanglish words mark a mixed-language command.
fn language_of(s: &str) -> Language {
    if s.chars().any(|c| ('\u{0B80}'..='\u{0BFF}').contains(&c)) {
        return Language::Ta;
    }
    let l = s.to_lowercase();
    // Whole words (with "-la"/"-ku"/"-a" suffixes split off), so English such
    // as "open the power settings" is not mistaken for Tanglish "po".
    const TANGLISH: &[&str] = &[
        "pannu", "panni", "panna", "pannunga", "po", "vai", "podu", "kammi", "koottu", "korai", "paatu", "irukku", "irukka", "thira",
        "aprom", "appuram", "piragu", "enna", "ippo", "konjam", "nirutthu", "niruthu", "venum", "idha", "idhu", "idhai", "adhu",
        "adhai", "la", "ku", "nga", "da", "mudiyuma", "velai", "nadakkudhu", "panra", "side-la", "maaru",
    ];
    let hit = l
        .split(|c: char| c.is_whitespace() || c == '-' || c == ',' || c == '.' || c == '?' || c == '!')
        .filter(|w| !w.is_empty())
        .any(|w| TANGLISH.contains(&w));
    if hit {
        Language::TaEn
    } else {
        Language::En
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Intent {
        parse(s, Source::Typed)
    }

    #[test]
    fn first_demonstration_phrase() {
        let i = p("Open Notepad and type project review at four");
        assert_eq!(i.kind, IntentKind::NotepadType);
        assert_eq!(i.app.as_deref(), Some("notepad"));
        assert_eq!(i.text.as_deref(), Some("project review at four"));
        assert_eq!(i.parser_version, PARSER_VERSION);
    }

    #[test]
    fn trailing_terminator_removed_once_and_case_preserved() {
        let i = p("Hey Zeno, open notepad and type Check The Booking Screen.");
        assert_eq!(i.text.as_deref(), Some("Check The Booking Screen"));
        let i = p("open notepad and type wow!!");
        assert_eq!(i.text.as_deref(), Some("wow!"));
    }

    #[test]
    fn quoted_text_is_exact() {
        let i = p("open notepad and type \"delete the file.\"");
        assert_eq!(i.text.as_deref(), Some("delete the file."));
        let i = p("open notepad and type \u{201C}  spaced  \u{201D}.");
        assert_eq!(i.text.as_deref(), Some("  spaced  "));
    }

    #[test]
    fn literal_phrases_are_not_commands() {
        // "stop" inside literal text is data, not the control word.
        let i = p("open notepad and type stop everything now");
        assert_eq!(i.kind, IntentKind::NotepadType);
        assert_eq!(i.text.as_deref(), Some("stop everything now"));
    }

    #[test]
    fn controls() {
        assert_eq!(p("Zeno, stop").control, Some(ControlWord::Stop));
        assert_eq!(p("stop everything").control, Some(ControlWord::StopEverything));
        assert_eq!(p("Quiet").control, Some(ControlWord::Quiet));
        assert_eq!(p("pause").control, Some(ControlWord::Pause));
        assert_eq!(p("Resume.").control, Some(ControlWord::Resume));
        assert_eq!(p("forget this session").control, Some(ControlWord::ForgetSession));
        assert_eq!(is_reserved_stop("Zeno, stop."), Some(ControlWord::Stop));
        assert_eq!(is_reserved_stop("stop the music please"), None);
        // Observed Whisper transcripts of "Zeno, stop".
        assert_eq!(is_reserved_stop("Xeno, stop."), Some(ControlWord::Stop));
        assert_eq!(is_reserved_stop("Zino stop"), Some(ControlWord::Stop));
        assert_eq!(p("Hey Xeno, open notepad and type hi").text.as_deref(), Some("hi"));
    }

    #[test]
    fn wake_split() {
        assert_eq!(split_wake("Hey Zeno, open Notepad.").as_deref(), Some("open Notepad"));
        assert_eq!(split_wake("Zeno.").as_deref(), Some(""));
        assert_eq!(split_wake("Hey Xeno").as_deref(), Some(""));
        assert_eq!(split_wake("okay zino stop").as_deref(), Some("stop"));
        assert_eq!(split_wake("I told Zeno to open Notepad"), None);
        assert_eq!(split_wake("Xenophobia is a word"), None);
        assert_eq!(split_wake("open notepad"), None);
        assert_eq!(split_wake(""), None);
    }

    #[test]
    fn tamil_english_mixed() {
        let i = p("Zeno, Notepad open pannu");
        assert_eq!(i.kind, IntentKind::AppLaunch);
        assert_eq!(i.app.as_deref(), Some("notepad"));
        assert_eq!(i.language, Some(Language::TaEn));
        let i = p("Idha left side-la vai");
        assert_eq!(i.kind, IntentKind::WindowMove);
        assert_eq!(i.direction, Some(Direction::Left));
        let i = p("notepad open panni Stayzy review type pannu");
        assert_eq!(i.kind, IntentKind::NotepadType);
        assert_eq!(i.text.as_deref(), Some("Stayzy review"));
    }

    #[test]
    fn window_move_english() {
        let i = p("move it left");
        assert_eq!(i.kind, IntentKind::WindowMove);
        assert_eq!(i.direction, Some(Direction::Left));
        assert_eq!(p("Snap this to the right.").direction, Some(Direction::Right));
    }

    #[test]
    fn unknown_fails_closed_with_clarification() {
        let i = p("delete everything in downloads");
        assert_eq!(i.kind, IntentKind::Unknown);
        assert!(i.clarification.is_some());
        assert_eq!(i.confidence, 0.0);
        assert_eq!(p("").kind, IntentKind::Unknown);
        assert_eq!(p("open notepad and type   ").kind, IntentKind::Unknown);
        assert_eq!(p("open notepad and type .").kind, IntentKind::Unknown);
    }

    #[test]
    fn app_launch() {
        assert_eq!(p("Open Notepad").kind, IntentKind::AppLaunch);
        assert_eq!(p("open vs code").app.as_deref(), Some("vscode"));
    }

    #[test]
    fn multiline_literal_kept() {
        let i = p("open notepad and type line one\nline two");
        assert_eq!(i.text.as_deref(), Some("line one\nline two"));
    }
}
