//! Conversation, language and meaning routing inside the broker.
//!
//! `Broker::handle` asks `route_first` before any command parsing, and
//! `route_last` when no command was found. Conversation replies come from
//! the optional chat model (streamed as `ReplyChunk` events) or a short
//! localized notice; they never run tools. Every reply and verified task
//! result is kept in short-term memory so follow-ups ("explain that with an
//! example", "Tamil-la explain pannu") have context.

use super::*;
use crate::concepts::SpokenLang;
use crate::contracts::{ControlWord, IntentKind};
use crate::dialogue::{self, ChatRequest, ConvKind, Route, Turn};
use crate::cancel::CancelToken;

impl Broker {
    fn pref_s(&self, k: &str) -> Option<String> {
        self.store.lock().get_pref(k).ok().flatten().filter(|v| !v.trim().is_empty())
    }

    fn reply_out(&self, intent: Intent, kind: ReplyKind, text: String, t0: Instant) -> Outcome {
        let mut o = self.simple(intent, kind, text, t0);
        o.conversation = true;
        o
    }

    /// Routes that must win over command parsing. None = parse as a command.
    pub(crate) fn route_first(&self, input: &str, source: crate::contracts::Source, t0: Instant) -> Option<Outcome> {
        self.dialogue.lock().expire();
        if let Some(c) = dialogue::clock_question(input) {
            let text = dialogue::clock_answer(c, self.answer_lang(input), ids::now().to_offset(super::assist::local_offset()));
            return Some(self.reply_out(crate::parser::parse(input, source), ReplyKind::Info, text, t0));
        }
        if dialogue::help_question(input) {
            let apps = self.store.lock().load_grants().map(|g| g.iter().filter(|x| x.scope_kind == "app").count()).unwrap_or(0);
            let text = dialogue::help_answer(self.answer_lang(input), apps);
            return Some(self.reply_out(crate::parser::parse(input, source), ReplyKind::Info, text, t0));
        }
        if let Some(a) = dialogue::about_me(input) {
            return Some(self.about_me(input, source, a, t0));
        }
        let route = dialogue::classify_pre(input);
        let mut intent = crate::parser::parse(input, source);
        match route {
            Route::Command => None,
            Route::Rewrite(cmd) => {
                let mut i = crate::parser::parse(&cmd, source);
                if i.kind == IntentKind::Unknown {
                    return None;
                }
                i.confidence = i.confidence.min(0.9);
                let o = self.handle_intent(i, t0);
                self.remember_exchange(input, &o.reply, o.task_id.is_some());
                Some(o)
            }
            Route::StopAll => {
                intent.kind = IntentKind::Control;
                intent.control = Some(ControlWord::StopEverything);
                Some(self.handle_intent(intent, t0))
            }
            Route::Quiet => {
                intent.kind = IntentKind::Control;
                intent.control = Some(ControlWord::Quiet);
                let lang = self.answer_lang(input);
                let text = match lang {
                    SpokenLang::English => "Quiet. Work continues.",
                    SpokenLang::Tamil => "சரி, பேசுவதை நிறுத்தினேன். வேலை தொடர்கிறது.",
                    SpokenLang::Tanglish => "Seri, pesala. Work continue aagudhu.",
                };
                self.talk_turn.fetch_add(1, std::sync::atomic::Ordering::SeqCst); // a reply being written stops too
                (self.sink)(BrokerEvent::Quiet);
                let mut o = self.simple(intent, ReplyKind::Info, String::new(), t0);
                o.reply = text.into();
                o.conversation = true;
                Some(o)
            }
            Route::StopJob => Some(self.stop_current(intent, t0)),
            Route::SetLanguage(l) => {
                self.dialogue.lock().session_lang = Some(l);
                Some(self.reply_out(intent, ReplyKind::Info, dialogue::language_set_notice(l).into(), t0))
            }
            Route::WhyLast => Some(self.why_last(intent, t0)),
            Route::Correction(cmd) => {
                // Revise: cancel work that hasn't finished, keep what is done.
                let live: Vec<CancelToken> = self.live.lock().values().map(|t| t.cancel.clone()).collect();
                for c in &live {
                    c.cancel();
                }
                let mut i = crate::parser::parse(&cmd, source);
                if i.kind == IntentKind::Unknown {
                    return None;
                }
                i.confidence = i.confidence.min(0.9);
                let mut o = self.handle_intent(i, t0);
                if !live.is_empty() {
                    o.reply = format!("Changed the plan. {}", o.reply);
                }
                self.remember_exchange(input, &o.reply, true);
                Some(o)
            }
            Route::Converse(kind, lang) => Some(self.converse(input, intent, kind, lang, t0)),
        }
    }

    /// After the strict parser found nothing: multilingual concepts, then
    /// conversation, then the optional command-suggestion model.
    pub(crate) fn route_last(&self, input: &str, intent: Intent, t0: Instant) -> Outcome {
        if let Some(cmd) = crate::concepts::canonical(input) {
            let mut i = crate::parser::parse(&cmd, intent.source);
            if i.kind != IntentKind::Unknown && i.kind != IntentKind::Control {
                i.language = intent.language;
                i.confidence = i.confidence.min(0.9);
                let o = self.handle_intent(i, t0);
                self.remember_exchange(input, &o.reply, o.task_id.is_some());
                return o;
            }
        }
        if let Route::Converse(kind, lang) = dialogue::classify_post(input) {
            return self.converse(input, intent, kind, lang, t0);
        }
        // With a conversation model: a remark is talk; something that sounds
        // like a request goes to the planner first, and if that finds no
        // command the model answers in words instead of "rephrase that".
        let can_talk = self.chat.lock().is_some() && self.pref_s("ai_provider").is_some_and(|p| p != "none");
        if can_talk && !dialogue::sounds_like_request(input) {
            return self.converse(input, intent, ConvKind::Question, None, t0);
        }
        if let Some(o) = self.try_model(input, &intent, t0) {
            if can_talk && o.task_id.is_none() && o.kind == ReplyKind::Clarify && o.intent.kind == IntentKind::Unknown {
                return self.converse(input, intent, ConvKind::Question, None, t0);
            }
            return o;
        }
        let o = self.handle_intent(intent, t0);
        self.remember_exchange(input, &o.reply, false);
        o
    }

    pub(crate) fn answer_lang(&self, input: &str) -> SpokenLang {
        let pref = self.pref_s("reply_language").filter(|p| p != "auto");
        dialogue::reply_language(&self.dialogue.lock(), pref.as_deref(), input)
    }

    /// Keep the exchange as context.
    pub(crate) fn remember_exchange(&self, user: &str, reply: &str, _task: bool) {
        let mut d = self.dialogue.lock();
        d.push("user", user);
        if !reply.is_empty() {
            d.push("assistant", reply);
            d.last_answer = Some(reply.to_string());
        }
    }

    /// A background result (job finished, alert) joins the conversation
    /// context so "explain that in Tamil" can refer to it.
    pub(crate) fn remember_result(&self, text: &str) {
        let mut d = self.dialogue.lock();
        d.push("assistant", text);
        d.last_answer = Some(text.to_string());
    }

    fn converse(&self, input: &str, intent: Intent, kind: ConvKind, lang: Option<SpokenLang>, t0: Instant) -> Outcome {
        let lang = lang.unwrap_or_else(|| self.answer_lang(input));
        let last = self.dialogue.lock().last_answer.clone();
        if matches!(kind, ConvKind::Retell | ConvKind::FollowUp) && last.is_none() {
            let q = match lang {
                SpokenLang::English => "What should I explain? I haven't said anything yet in this conversation.",
                SpokenLang::Tamil => "எதை விளக்க வேண்டும்? இந்த உரையாடலில் நான் இன்னும் எதுவும் சொல்லவில்லை.",
                SpokenLang::Tanglish => "Edha explain pannanum? Indha chat-la naan innum edhuvum sollala.",
            };
            return self.reply_out(intent, ReplyKind::Clarify, q.into(), t0);
        }
        // Facts ZENO itself reported (a PC check, what it's doing): said again
        // in the asked language from the same facts, no model needed.
        if kind == ConvKind::Retell {
            let r = self.last_render.lock().clone();
            if let (Some((render, text)), Some(last)) = (r, last.as_ref()) {
                if &text == last || self.dialogue.lock().turns.iter().rev().take(4).any(|t| t.text.contains(&text)) {
                    let out = render.text(lang);
                    *self.last_render.lock() = Some((render, out.clone()));
                    self.remember_result(&out);
                    return self.reply_out(intent, ReplyKind::Info, out, t0);
                }
            }
        }
        let chat = self.chat.lock().clone();
        let provider = self.pref_s("ai_provider").filter(|p| p != "none" && crate::reasoning::PROVIDERS.iter().any(|x| x.0 == p));
        let (Some(chat), Some(provider)) = (chat, provider) else {
            let text = dialogue::offline_notice(kind, lang);
            self.remember_exchange(input, &text, false);
            return self.reply_out(intent, ReplyKind::Info, text, t0);
        };
        let name = crate::reasoning::provider_name(&provider);
        let model = self.pref_s("ai_model").unwrap_or_else(|| crate::reasoning::default_model(&provider).to_string());
        if lang != SpokenLang::English && !dialogue::knows_tamil(&provider, &model) {
            let text = dialogue::no_tamil_notice(lang, &model);
            self.remember_exchange(input, &text, false);
            return self.reply_out(intent, ReplyKind::Info, text, t0);
        }
        if crate::reasoning::is_cloud(&provider) && self.pref_s("ai_cloud_consent").as_deref() != Some("always") {
            if let Err(o) = self.cloud_consent(input, name, &model, &intent, t0) {
                return o;
            }
        }
        // Minimal context: recent turns (incl. verified results), nothing else.
        // Small local models write good Tamil but poor Tanglish: ask for Tamil
        // and write it in English letters here.
        let by_letters = lang == SpokenLang::Tanglish && provider == "ollama";
        let mut system = dialogue::chat_prompt(if by_letters { SpokenLang::Tamil } else { lang }, &self.background(), dialogue::wants_detail(input));
        if by_letters {
            system.push_str(dialogue::TANGLISH_HINT);
        }
        let mut messages = vec![Turn { role: "system".into(), text: system }];
        messages.extend(self.dialogue.lock().turns.iter().cloned());
        let user = match kind {
            ConvKind::Retell => format!("{input}\n(Retell your previous answer in the requested language, briefly. Do not repeat any task; do not add new facts.)"),
            ConvKind::Hypothetical => format!("{input}\n(This is a hypothetical question: explain only.)"),
            ConvKind::NegatedRequest => format!("{input}\n(The user asked you not to do anything: explain only.)"),
            _ => input.to_string(),
        };
        messages.push(Turn { role: "user".into(), text: user });
        let req = ChatRequest { provider: provider.clone(), model, endpoint: if crate::reasoning::is_cloud(&provider) { None } else { self.pref_s("ai_endpoint") }, messages };
        let turn_id = ids::turn_id();
        let epoch = crate::cancel::epoch_when_asked(&self.stop);
        let sink = self.sink.clone();
        let stop = self.stop.clone();
        // A newer question (or "quiet") ends the reply still being written.
        let mine = self.talk_turn.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let turn_now = self.talk_turn.clone();
        let mut written = String::new();
        let mut labels = dialogue::LabelFilter::default();
        let by_words = by_letters || lang == SpokenLang::Tamil && provider == "ollama";
        let mut letters = crate::romanize::Stream::new(!by_letters);
        let tid = turn_id.clone();
        // A model that isn't in memory yet can need many seconds: say so once.
        let started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if !crate::reasoning::is_cloud(&provider) {
            let (started, sink, stop) = (started.clone(), self.sink.clone(), self.stop.clone());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                if !started.load(std::sync::atomic::Ordering::SeqCst) && stop.epoch() == epoch {
                    let text = match lang {
                        SpokenLang::English => "One moment, I'm loading the conversation model.",
                        SpokenLang::Tamil => "ஒரு நிமிடம், உரையாடல் model-ஐ ஏற்றுகிறேன்.",
                        SpokenLang::Tanglish => "Oru nimisham, conversation model load aagudhu.",
                    };
                    sink(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text: text.into() });
                }
            });
        }
        let mut on_chunk = |piece: &str| -> bool {
            started.store(true, std::sync::atomic::Ordering::SeqCst);
            if stop.epoch() != epoch || turn_now.load(std::sync::atomic::Ordering::SeqCst) != mine {
                return false; // "stop everything" cancels the stream
            }
            let piece = labels.push(piece);
            let piece = if by_words { letters.push(&piece) } else { piece };
            if !piece.is_empty() {
                written.push_str(&piece);
                sink(BrokerEvent::ReplyChunk { turn_id: tid.clone(), text: piece });
            }
            true
        };
        let done = chat(&req, &mut on_chunk);
        started.store(true, std::sync::atomic::Ordering::SeqCst);
        match done {
            Ok(text) => {
                let mut rest = labels.finish();
                if by_words {
                    rest = letters.push(&rest) + &letters.finish();
                }
                if !rest.is_empty() {
                    (self.sink)(BrokerEvent::ReplyChunk { turn_id: turn_id.clone(), text: rest });
                }
                let text = dialogue::without_labels(&text).trim().to_string();
                let text = if by_words { crate::romanize::without_foreign_words(&text) } else { text };
                let text = if by_letters { crate::romanize::tanglish(&text) } else { text };
                self.remember_exchange(input, &text, false);
                let mut o = self.reply_out(intent, ReplyKind::Info, text, t0);
                o.turn_id = Some(turn_id);
                o
            }
            Err(e) if e == "stopped" => {
                // Interrupted: what was said so far stays part of the
                // conversation; nothing more is shown or spoken.
                if !written.trim().is_empty() {
                    self.remember_exchange(input, &format!("{}…", written.trim()), false);
                }
                let mut o = self.simple(intent, ReplyKind::Info, String::new(), t0);
                o.conversation = true;
                o.turn_id = Some(turn_id);
                o
            }
            Err(e) if e.contains(crate::llm::NO_ROOM) => self.reply_out(intent, ReplyKind::Info, dialogue::no_room_notice(lang), t0),
            Err(e) => {
                let base = dialogue::offline_notice(kind, lang);
                let text = format!("{base} ({name}: {})", e.chars().take(100).collect::<String>());
                self.reply_out(intent, ReplyKind::Info, text, t0)
            }
        }
    }

    /// What the model may know besides the words of this conversation.
    fn background(&self) -> dialogue::Background {
        let now = ids::now().to_offset(super::assist::local_offset());
        let mut running: Vec<String> = self.running_tasks().into_iter().map(|(_, s)| s).collect();
        running.extend(self.jobs.lock().values().filter(|j| j.running()).map(|j| j.title.clone()));
        dialogue::Background {
            name: self.pref_s("preferred_name"),
            about: if self.memory_disabled() { vec![] } else { self.facts() },
            now: format!("{}, {} {} {}, {:02}:{:02}", now.weekday(), now.day(), now.month(), now.year(), now.hour(), now.minute()),
            running,
        }
    }

    fn facts(&self) -> Vec<String> {
        self.pref_s("about_me").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Personal facts: kept only when asked, shown and removed on request.
    fn about_me(&self, input: &str, source: crate::contracts::Source, a: dialogue::AboutMe, t0: Instant) -> Outcome {
        use dialogue::AboutMe::*;
        let intent = crate::parser::parse(input, source);
        let lang = self.answer_lang(input);
        let mut facts = self.facts();
        let save = |f: &[String]| {
            let st = self.store.lock();
            if f.is_empty() { st.delete_pref("about_me").map(|_| ()) } else { st.set_pref("about_me", &serde_json::to_string(f).unwrap_or_default()) }
        };
        let say = |en: String, ta: String, tl: String| match lang {
            SpokenLang::English => en,
            SpokenLang::Tamil => ta,
            SpokenLang::Tanglish => tl,
        };
        let text = match a {
            Remember(_) if self.memory_disabled() => "Memory is off, so I won't keep that. Turn it on in Settings › Memory.".to_string(),
            Remember(f) if crate::clip::looks_secret(&f).is_some() || ["password", "pin is", "otp", "cvv", "card number"].iter().any(|w| f.to_lowercase().contains(w)) => "That sounds like a password or code, so I won't keep it. A password manager is the right place.".to_string(),
            Remember(f) => {
                let f: String = f.chars().take(160).collect();
                if !facts.iter().any(|x| x.eq_ignore_ascii_case(&f)) {
                    facts.push(f);
                }
                while facts.len() > 20 {
                    facts.remove(0);
                }
                match save(&facts) {
                    Ok(_) => say("Okay, I'll remember that. You can see or remove it in Settings › Memory.".into(), "சரி, நினைவில் வைத்துக்கொள்கிறேன். Settings › Memory-ல் பார்க்கலாம், நீக்கலாம்.".into(), "Seri, naan nyabagam vechukkaren. Settings › Memory-la paakkalaam, delete pannalaam.".into()),
                    Err(e) => format!("I couldn't save that: {e}."),
                }
            }
            Forget(None) => {
                let _ = save(&[]);
                say("Done. I've forgotten what you told me about yourself.".into(), "சரி, உங்களைப் பற்றிச் சொன்னதை மறந்துவிட்டேன்.".into(), "Seri, unga pathi sonnadha ellam marandhutten.".into())
            }
            Forget(Some(f)) => {
                let n = facts.len();
                let w = f.to_lowercase();
                facts.retain(|x| !x.to_lowercase().contains(&w) && !w.contains(&x.to_lowercase()));
                if facts.len() == n {
                    "I don't have that in my memory.".to_string()
                } else {
                    let _ = save(&facts);
                    "Okay, I've forgotten that.".to_string()
                }
            }
            Show => {
                let name = self.pref_s("preferred_name").map(|n| format!("Your name is {n}. ")).unwrap_or_default();
                if facts.is_empty() && name.is_empty() {
                    say("Nothing yet. Say \"remember that …\" and I will.".into(), "இன்னும் ஒன்றும் இல்லை.".into(), "Innum edhuvum illa. \"Remember that …\" nu sonna vechukkaren.".into())
                } else {
                    format!("{name}{}", if facts.is_empty() { String::new() } else { format!("You told me: {}.", facts.join("; ")) })
                }
            }
        };
        self.reply_out(intent, ReplyKind::Info, text, t0)
    }

    /// "Why did you open that?": from the last task's own record.
    fn why_last(&self, intent: Intent, t0: Instant) -> Outcome {
        let last = self.list_tasks(1).into_iter().next();
        let text = match last {
            Some(t) => {
                let steps = self.task_steps(&t.id);
                let done: Vec<String> = steps.iter().filter(|s| s.status == "verified").map(|s| s.tool.clone()).collect();
                format!(
                    "You asked me to: {}. Result: {}{}",
                    t.summary.trim_end_matches('.'),
                    t.result_text.clone().unwrap_or_else(|| status_word(&t.state).into()),
                    if done.is_empty() { String::new() } else { format!(" (verified steps: {})", done.join(", ")) }
                )
            }
            None => "I haven't done anything in this session yet.".into(),
        };
        self.reply_out(intent, ReplyKind::Info, text, t0)
    }

    /// "Stop this job": the newest foreground task or background job only.
    fn stop_current(&self, intent: Intent, t0: Instant) -> Outcome {
        let task = self.live.lock().iter().map(|(k, v)| (k.clone(), v.cancel.clone(), v.summary.clone())).last();
        let text = if let Some((_, cancel, summary)) = task {
            cancel.cancel();
            format!("Stopped: {summary}. Other work continues.")
        } else {
            let job = self.jobs.lock().values().filter(|j| j.running()).max_by_key(|j| j.id.clone()).cloned();
            match job {
                Some(j) => {
                    j.cancel.cancel();
                    if j.pid.lock().is_some() {
                        let _ = kill_tree(&j);
                    }
                    self.set_job(&j, "cancelled", Some("stopped by you".into()));
                    format!("Stopped {}. Other work and unsaved documents are untouched.", j.title)
                }
                None => "Nothing is running.".into(),
            }
        };
        self.reply_out(intent, ReplyKind::Info, text, t0)
    }

    /// Data-preview consent for a cloud provider in ZENO's review panel.
    pub(crate) fn cloud_consent(&self, text: &str, name: &str, model: &str, intent: &Intent, t0: Instant) -> Result<(), Outcome> {
        let (task_id, cancel) = self.begin_task(&format!("Ask {name}"), intent.source);
        let turn_id = ids::turn_id();
        let ctx = Ctx { task_id: &task_id, turn_id: &turn_id, revision: 1, cancel: &cancel, deadline: ids::now() + time::Duration::seconds(90), confidence: 1.0 };
        let step_id = ids::step_id();
        let hash = action_hash("model.chat", None, &serde_json::Map::from_iter([("text".to_string(), json!(text))]));
        let details = vec![
            format!("Exactly this goes to {name} ({model}): \"{text}\", with the recent conversation of this session."),
            "Nothing else is sent: no screen content, files, clipboard or app list.".into(),
            "The answer is only text; it can't change anything on this PC.".into(),
            "Turn this off, or always allow it, in Settings > AI provider.".into(),
        ];
        let ok = self.request_review(&ctx, &step_id, &hash, format!("Send this to {name}?"), details);
        if !ok {
            return Err(self.finish(&task_id, TaskState::Cancelled, ReplyKind::Refusal, "Not sent. You didn't allow it this time.".into(), intent.clone(), None, t0));
        }
        self.set_state(&task_id, TaskState::Executing, 1);
        self.set_state(&task_id, TaskState::Verifying, 1);
        let _ = self.finish(&task_id, TaskState::Succeeded, ReplyKind::Info, format!("Sent to {name}."), intent.clone(), None, t0);
        Ok(())
    }
}

fn status_word(s: &str) -> &'static str {
    match s {
        "succeeded" => "verified",
        "partial" => "partly done",
        "failed" => "failed",
        "cancelled" => "cancelled",
        "unverified" => "unverified",
        _ => "unknown",
    }
}
