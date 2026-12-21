//! Model fallback for requests the deterministic parser doesn't understand
//! (see `reasoning`). Cloud providers need data-preview consent: the exact
//! text is shown in ZENO's trusted review panel before anything is sent,
//! unless the user chose "always allow" in Settings. A model suggestion is
//! re-parsed and then checked like any spoken command.

use super::*;
use crate::reasoning::{self, PlanRequest, Rejected};

impl Broker {
    fn pref(&self, k: &str) -> Option<String> {
        self.store.lock().get_pref(k).ok().flatten().filter(|v| !v.trim().is_empty())
    }

    /// None = no model configured (the caller replies as before).
    pub(crate) fn try_model(&self, input: &str, intent: &Intent, t0: Instant) -> Option<Outcome> {
        let planner = self.planner.lock().clone()?;
        let provider = self.pref("ai_provider").filter(|p| p != "none")?;
        if !reasoning::PROVIDERS.iter().any(|p| p.0 == provider) {
            return None;
        }
        let text = input.trim();
        if text.chars().count() < 3 || text.chars().count() > 500 {
            return None;
        }
        let name = reasoning::provider_name(&provider);
        let cloud = reasoning::is_cloud(&provider);
        let model = self.pref("ai_model").unwrap_or_else(|| reasoning::default_model(&provider).to_string());
        if cloud && self.pref("ai_cloud_consent").as_deref() != Some("always") {
            // Data preview through the trusted review panel.
            let (task_id, cancel) = self.begin_task(&format!("Ask {name} to interpret a request"), intent.source);
            let turn_id = ids::turn_id();
            let ctx = Ctx { task_id: &task_id, turn_id: &turn_id, revision: 1, cancel: &cancel, deadline: ids::now() + time::Duration::seconds(90), confidence: 1.0 };
            let step_id = ids::step_id();
            let hash = action_hash("model.plan", None, &serde_json::Map::from_iter([("text".to_string(), json!(text))]));
            let details = vec![
                format!("Exactly this text goes to {name} ({model}): \"{text}\""),
                "Nothing else is sent: no screen content, files, clipboard, history or names of your apps.".into(),
                "The reply can only suggest one ZENO command, which is then checked like a spoken one.".into(),
                "Turn this off, or always allow it, in Settings > AI provider.".into(),
            ];
            let ok = self.request_review(&ctx, &step_id, &hash, format!("Send this request to {name}?"), details);
            let st = if ok { TaskState::Succeeded } else { TaskState::Cancelled };
            if !ok {
                return Some(self.finish(&task_id, st, ReplyKind::Refusal, "Not sent. I only understand that with a model, and you didn't allow it this time.".into(), intent.clone(), None, t0));
            }
            self.set_state(&task_id, TaskState::Executing, 1);
            self.set_state(&task_id, TaskState::Verifying, 1);
            let _ = self.finish(&task_id, st, ReplyKind::Info, format!("Sent to {name}."), intent.clone(), None, t0);
        }
        let req = PlanRequest {
            provider: provider.clone(),
            model,
            endpoint: if cloud { None } else { self.pref("ai_endpoint") },
            text: text.to_string(),
            examples: reasoning::EXAMPLES.iter().map(|s| s.to_string()).collect(),
        };
        let reply = match planner(&req) {
            Ok(r) => r,
            Err(e) => {
                return Some(self.simple(intent.clone(), ReplyKind::Clarify, format!("I didn't understand that, and {name} couldn't help ({e}). Basic commands work without it.", e = e.chars().take(120).collect::<String>()), t0));
            }
        };
        match reasoning::to_intent(text, &reply, intent.source) {
            Ok((cmd, mut i)) => {
                (self.sink)(BrokerEvent::Reply { task_id: None, kind: ReplyKind::Info, text: format!("I understood: \"{cmd}\" (suggested by {name})."), });
                i.source = intent.source;
                Some(self.handle_intent(i, t0))
            }
            Err(Rejected::NoCommand) | Err(Rejected::NotUnderstood) => {
                let q = reply.clarification.filter(|c| !c.trim().is_empty()).map(|c| c.chars().take(200).collect::<String>()).unwrap_or_else(|| "I'm not sure what you'd like me to do. Can you say it another way?".into());
                Some(self.simple(intent.clone(), ReplyKind::Clarify, q, t0))
            }
            Err(e) => Some(self.simple(intent.clone(), ReplyKind::Refusal, format!("I didn't act: {e}."), t0)),
        }
    }
}
