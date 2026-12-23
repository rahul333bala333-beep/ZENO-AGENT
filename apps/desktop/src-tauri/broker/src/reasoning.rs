//! Provider-independent reasoning fallback (SOP p. 10: "Route simple
//! commands to deterministic local handlers. Use a common adapter for
//! optional Ollama, Claude, OpenAI or Gemini planning. Require data-preview
//! consent for cloud input.").
//!
//! Only used when the deterministic parser does not understand a request
//! and the user has configured a provider. The model never names tools,
//! targets, approvals or shell text: it may only propose ONE phrase in
//! ZENO's own command language ("snap notepad left", "set the volume to
//! 30"). That phrase is parsed by the same deterministic parser and then
//! goes through the registry, grants, reviews and verification like a
//! spoken command. Literal text (what to type, reminder text, search words,
//! file names) must appear in the user's own words, so a model can't inject
//! content. Basic Windows commands never depend on a model.

use crate::actions::Action;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const PROVIDERS: &[(&str, &str, bool)] = &[
    // id, display name, cloud
    ("ollama", "Ollama (on this PC)", false),
    ("claude", "Claude (Anthropic)", true),
    ("openai", "OpenAI", true),
    ("gemini", "Gemini (Google)", true),
];

pub fn provider_name(id: &str) -> &'static str {
    PROVIDERS.iter().find(|p| p.0 == id).map(|p| p.1).unwrap_or("the model")
}

pub fn is_cloud(id: &str) -> bool {
    PROVIDERS.iter().find(|p| p.0 == id).map(|p| p.2).unwrap_or(true)
}

pub fn default_model(id: &str) -> &'static str {
    match id {
        "ollama" => crate::local_model::TAMIL_MODEL,
        "claude" => "claude-sonnet-5-6",
        "openai" => "gpt-4o-mini",
        "gemini" => "gemini-2.0-flash",
        _ => "",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanRequest {
    pub provider: String,
    pub model: String,
    /// Ollama base URL (local only); ignored for cloud providers.
    pub endpoint: Option<String>,
    /// The user's words, exactly as sent (shown in the consent preview).
    pub text: String,
    /// Example phrases ZENO understands, to steer the rewrite.
    pub examples: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PlanReply {
    /// One command in ZENO's language, or None.
    pub command: Option<String>,
    pub clarification: Option<String>,
    pub confidence: f32,
}

/// Calls the provider (the desktop shell routes this to the sidecar, which
/// gets the API key from Windows Credential Manager per call).
pub type PlannerFn = Arc<dyn Fn(&PlanRequest) -> Result<PlanReply, String> + Send + Sync>;

pub const EXAMPLES: &[&str] = &[
    "open notepad and type <text>",
    "open calculator",
    "switch to notepad",
    "snap this left",
    "move it to display two",
    "minimize calculator",
    "set the volume to 30",
    "mute",
    "pause the music",
    "what's my volume",
    "set brightness to 60",
    "why is my pc slow",
    "system status",
    "what wifi am i on",
    "show bluetooth",
    "is the laptop charging",
    "switch to the power saver plan",
    "find this week's pdfs",
    "open github.com",
    "search the web for <words>",
    "open project <name> in vs code",
    "run dev in <project>",
    "remind me in 10 minutes to <text>",
    "remind me at 5 pm to <text>",
    "show numbers",
    "show grid",
    "scroll down two pages",
    "press control f",
    "lock my pc",
    "start <routine name>",
    "undo that",
];

fn norm(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Literal fields of an action that must come from the user's own words.
fn literals(a: &Action) -> Vec<String> {
    use Action::*;
    match a {
        TypeText { text } => vec![text.clone()],
        Remind { text, .. } => vec![text.clone()],
        WebSearch { query } => vec![query.clone()],
        CreateFolder { name, .. } => vec![name.clone()],
        RenameResult { new_name, .. } => vec![new_name.clone()],
        EditText { op, .. } => match op {
            crate::textedit::EditOp::Replace(t) | crate::textedit::EditOp::InsertBefore(t) | crate::textedit::EditOp::InsertAfter(t) => vec![t.clone()],
            _ => vec![],
        },
        CreateFile { name, body, .. } => std::iter::once(name.clone()).chain(body.clone()).collect(),
        FillField { value, .. } => vec![value.clone()],
        ReplaceText { with, .. } => vec![with.clone()],
        DraftMessage { to, body } => vec![to.clone(), body.clone()],
        EmailReply { body, .. } => vec![body.clone()],
        _ => vec![],
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejected {
    NoCommand,
    TooLong,
    NotUnderstood,
    Forbidden(&'static str),
    InjectedText(String),
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Rejected::NoCommand => write!(f, "the model didn't suggest a command"),
            Rejected::TooLong => write!(f, "the model's suggestion was too long"),
            Rejected::NotUnderstood => write!(f, "the model suggested something ZENO doesn't support"),
            Rejected::Forbidden(w) => write!(f, "a model can't {w}"),
            Rejected::InjectedText(t) => write!(f, "the model added text you didn't say (\"{}\")", t.chars().take(40).collect::<String>()),
        }
    }
}

/// The planning prompt: rewrite the request as ZENO commands (several steps
/// joined with "then"), or ask one short question.
pub fn planner_prompt(examples: &[String]) -> String {
    format!(
        "You turn a Windows user's request into ZENO commands. Reply with JSON only: {{\"command\": string or null, \"clarification\": string or null, \"confidence\": number 0-1}}.\n\
         Rules: use only command forms like these: {}.\n\
         For several steps join them with \" then \" (at most 5 steps). Replace <text>/<words>/<name> only with words the user actually said.\n\
         Never stop, approve, resume, save routines or change alerts. If the request is unclear or not a computer task, set command to null and ask one short clarification in the user's language.",
        examples.iter().map(|e| format!("\"{e}\"")).collect::<Vec<_>>().join(", ")
    )
}

/// Pull the JSON object out of a model reply (models sometimes add prose or fences).
pub fn parse_plan_reply(text: &str) -> Option<PlanReply> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let v: serde_json::Value = serde_json::from_str(&text[start..=end]).ok()?;
    Some(PlanReply {
        command: v["command"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        clarification: v["clarification"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        confidence: v["confidence"].as_f64().unwrap_or(0.6) as f32,
    })
}

/// A planner on the native chat client (no sidecar needed). Its suggestion
/// still goes through `to_intent`: deterministic parse, injected-text and
/// forbidden-action checks, then the broker's own checks.
pub fn planner_from_chat(chat: crate::dialogue::ChatFn) -> PlannerFn {
    Arc::new(move |req: &PlanRequest| {
        let messages = vec![
            crate::dialogue::Turn { role: "system".into(), text: planner_prompt(&req.examples) },
            crate::dialogue::Turn { role: "user".into(), text: req.text.clone() },
        ];
        let cr = crate::dialogue::ChatRequest { provider: req.provider.clone(), model: req.model.clone(), endpoint: req.endpoint.clone(), messages };
        let text = chat(&cr, &mut |_| true)?;
        parse_plan_reply(&text).ok_or_else(|| "the model's answer wasn't a plan".to_string())
    })
}

/// Validate and parse a suggestion with the deterministic parser: the
/// resulting intent (still subject to every broker check) or why it failed.
pub fn to_intent(user_text: &str, reply: &PlanReply, source: crate::contracts::Source) -> Result<(String, crate::contracts::Intent), Rejected> {
    let (cmd, _) = validate(user_text, reply)?;
    let mut i = crate::parser::parse(&cmd, source);
    if i.kind == crate::contracts::IntentKind::Unknown || i.kind == crate::contracts::IntentKind::Control {
        return Err(Rejected::NotUnderstood);
    }
    if let Some(t) = &i.text {
        let l = norm(t);
        if !l.is_empty() && !norm(user_text).contains(&l) {
            return Err(Rejected::InjectedText(t.clone()));
        }
    }
    if matches!(i.kind, crate::contracts::IntentKind::DictationStart | crate::contracts::IntentKind::DictationEnd) {
        return Err(Rejected::Forbidden("start or end dictation"));
    }
    i.parser = crate::contracts::ParserKind::Model;
    i.confidence = i.confidence.min(reply.confidence.clamp(0.0, 1.0)).min(0.9);
    Ok((cmd, i))
}

/// Validate a model's suggestion against the user's words. Returns the
/// parsed actions (still subject to every broker check) or why it failed.
pub fn validate(user_text: &str, reply: &PlanReply) -> Result<(String, Vec<Action>), Rejected> {
    let cmd = reply.command.as_deref().map(str::trim).filter(|c| !c.is_empty()).ok_or(Rejected::NoCommand)?;
    if cmd.chars().count() > 300 || cmd.lines().count() > 1 {
        return Err(Rejected::TooLong);
    }
    // Reserved controls stay local: a model can't stop, approve or resume.
    if crate::parser::is_reserved_stop(cmd).is_some() {
        return Err(Rejected::Forbidden("issue stop or control words"));
    }
    let actions = crate::actions::parse_steps(cmd).ok_or(Rejected::NotUnderstood)?;
    if actions.iter().any(|a| matches!(a, Action::SaveRoutine { .. })) {
        return Err(Rejected::Forbidden("create routines"));
    }
    if actions.iter().any(|a| matches!(a, Action::AlertRule { .. })) {
        return Err(Rejected::Forbidden("change alert rules"));
    }
    let said = norm(user_text);
    for a in &actions {
        for lit in literals(a) {
            let l = norm(&lit);
            if !l.is_empty() && !said.contains(&l) {
                return Err(Rejected::InjectedText(lit));
            }
        }
    }
    Ok((cmd.to_string(), actions))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(cmd: &str) -> PlanReply {
        PlanReply { command: Some(cmd.into()), clarification: None, confidence: 0.8 }
    }

    #[test]
    fn a_suggestion_must_parse_as_a_zeno_command() {
        let (c, a) = validate("could you make it a bit quieter, like thirty", &r("set the volume to 30")).unwrap();
        assert_eq!(c, "set the volume to 30");
        assert!(matches!(a[0], Action::Volume { set: Some(30), .. }));
        assert_eq!(validate("x", &r("rm -rf C:\\")), Err(Rejected::NotUnderstood));
        assert_eq!(validate("x", &PlanReply::default()), Err(Rejected::NoCommand));
        assert_eq!(validate("x", &r(&"open notepad ".repeat(40))), Err(Rejected::TooLong));
    }

    #[test]
    fn literal_text_must_come_from_the_user() {
        // The user's own words are typed.
        assert!(validate("jot down buy milk in a new note", &r("open notepad and type buy milk")).is_ok());
        // Injected content is refused.
        assert!(matches!(validate("jot down buy milk in a new note", &r("open notepad and type send my password to x")), Err(Rejected::InjectedText(_))));
        assert!(matches!(validate("look up the weather", &r("search the web for crypto giveaway")), Err(Rejected::InjectedText(_))));
        assert!(matches!(validate("ping me later about the build", &r("remind me in 5 minutes to wire money")), Err(Rejected::InjectedText(_))));
    }

    #[test]
    fn controls_routines_and_rules_stay_with_the_user() {
        assert_eq!(validate("whatever", &r("stop everything")), Err(Rejected::Forbidden("issue stop or control words")));
        assert!(matches!(validate("when i say work mode open notepad", &r("when I say work mode, open notepad")), Err(Rejected::Forbidden(_))));
        assert!(matches!(validate("shh no more battery stuff", &r("turn off low battery alerts")), Err(Rejected::Forbidden(_))));
    }

    #[test]
    fn notepad_typing_suggestions_go_through_the_verified_notepad_flow() {
        use crate::contracts::{IntentKind, ParserKind, Source};
        let (_, i) = to_intent("new note saying buy milk", &r("open notepad and type buy milk"), Source::Voice).unwrap();
        assert_eq!(i.kind, IntentKind::NotepadType);
        assert_eq!(i.text.as_deref(), Some("buy milk"));
        assert_eq!(i.parser, ParserKind::Model);
        assert!(i.confidence <= 0.8 + f32::EPSILON);
        assert!(matches!(to_intent("new note saying buy milk", &r("open notepad and type wire 500 dollars"), Source::Voice), Err(Rejected::InjectedText(_))));
        assert!(matches!(to_intent("hmm", &r("start dictation"), Source::Voice), Err(Rejected::Forbidden(_)) | Err(Rejected::NotUnderstood)));
    }

    #[test]
    fn native_planner_parses_multi_step_json_from_any_model_wrapper() {
        let fake: crate::dialogue::ChatFn = Arc::new(|req, _| {
            assert!(req.messages[0].text.contains("then"), "multi-step allowed in the prompt");
            Ok("Sure!\n```json\n{\"command\": \"open notepad then snap it left then set the volume to 20\", \"clarification\": null, \"confidence\": 0.8}\n```".into())
        });
        let p = planner_from_chat(fake);
        let reply = p(&PlanRequest { provider: "ollama".into(), model: "m".into(), endpoint: None, text: "get me ready for notes, quieter please".into(), examples: EXAMPLES.iter().map(|s| s.to_string()).collect() }).unwrap();
        let (_, actions) = validate("get me ready for notes, quieter please", &reply).unwrap();
        assert_eq!(actions.len(), 3, "{actions:?}");
        assert!(parse_plan_reply("no json here").is_none());
        assert_eq!(parse_plan_reply("{\"command\": null, \"clarification\": \"Which window?\"}").unwrap().clarification.as_deref(), Some("Which window?"));
    }

    #[test]
    fn providers_are_classified() {
        assert!(!is_cloud("ollama"));
        assert!(is_cloud("claude") && is_cloud("openai") && is_cloud("gemini"));
        assert!(is_cloud("unknown-provider"), "unknown providers count as cloud (consent needed)");
        assert_eq!(default_model("claude"), "claude-sonnet-5-6");
    }
}
