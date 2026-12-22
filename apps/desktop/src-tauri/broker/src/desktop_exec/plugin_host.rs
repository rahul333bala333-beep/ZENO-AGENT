//! Loading, enabling and running plugins (see `plugins.rs`). A plugin
//! command runs as one ordinary task: the same grants, reviews, evidence,
//! stop and undo as when the user says the steps themselves.

use super::*;
use crate::contracts::IntentKind;
use crate::plugins::{self, Plugin};

impl Broker {
    fn plugins_dir(&self) -> Option<PathBuf> {
        self.plugin_dir.clone()
    }

    fn enabled_plugin_ids(&self) -> Vec<String> {
        self.store.lock().get_pref("plugins_enabled").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// (Re)load every plugin manifest. Returns how many are healthy.
    pub fn reload_plugins(&self) -> usize {
        let Some(dir) = self.plugins_dir() else { return 0 };
        let _ = std::fs::create_dir_all(&dir);
        let enabled = self.enabled_plugin_ids();
        let old = self.plugins.lock().clone();
        let mut out: Vec<Plugin> = Vec::new();
        for (folder, r) in plugins::scan(&dir) {
            let folder_s = folder.to_string_lossy().to_string();
            let m = match r {
                Ok(m) => m,
                Err(e) => {
                    let id = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let manifest = plugins::Manifest { id: id.clone(), name: id, version: "0.0.0".into(), zeno: "*".into(), description: None, author: None, permissions: vec![], commands: vec![] };
                    out.push(Plugin { manifest, folder: folder_s, enabled: false, errors: vec![e], warnings: vec![], last_run: None, last_result: None });
                    continue;
                }
            };
            let routines: Vec<String> = self.list_routines().into_iter().map(|r| r.name).collect();
            let builtin = |p: &str| {
                let i = crate::parser::parse(p, crate::contracts::Source::Typed);
                match i.actions.as_deref() {
                    // "start X" reads as a routine run: a conflict only if that routine exists.
                    Some([Action::RunRoutine { name }]) => routines.iter().any(|r| r == &name.to_lowercase()),
                    _ => i.kind != IntentKind::Unknown,
                }
            };
            let (mut errors, warnings) = plugins::validate(&m, &builtin);
            for (ci, c) in m.commands.iter().enumerate() {
                for st in &c.steps {
                    match crate::actions::parse_steps(st) {
                        Some(acts) if acts.iter().any(|a| matches!(a, Action::RunRoutine { .. } | Action::SaveRoutine { .. } | Action::ScheduleRoutine { .. })) => {
                            errors.push(format!("command {}: \"{st}\" runs or saves a routine (plugins can't nest)", ci + 1))
                        }
                        Some(_) => {}
                        None => errors.push(format!("command {}: ZENO doesn't understand the step \"{st}\"", ci + 1)),
                    }
                }
            }
            if out.iter().any(|p| p.manifest.id == m.id) {
                errors.push(format!("another plugin already uses the id \"{}\"", m.id));
            }
            let prev = old.iter().find(|p| p.manifest.id == m.id);
            out.push(Plugin {
                enabled: enabled.contains(&m.id) && errors.is_empty(),
                folder: folder_s,
                errors,
                warnings,
                last_run: prev.and_then(|p| p.last_run.clone()),
                last_result: prev.and_then(|p| p.last_result.clone()),
                manifest: m,
            });
        }
        let healthy = out.iter().filter(|p| p.healthy()).count();
        *self.plugins.lock() = out;
        healthy
    }

    /// Plugins with their health and which declared permissions are granted.
    pub fn list_plugins(&self) -> Vec<serde_json::Value> {
        let grants = self.grants();
        self.plugins
            .lock()
            .iter()
            .map(|p| {
                let perms: Vec<serde_json::Value> = p
                    .manifest
                    .permissions
                    .iter()
                    .map(|s| {
                        let (k, v) = s.split_once(':').unwrap_or(("", ""));
                        let norm = Broker::normalize_scope(k, v).unwrap_or_else(|_| v.to_lowercase());
                        json!({"scope": s, "granted": grants.iter().any(|g| g.scope_kind == k && g.scope_value == norm)})
                    })
                    .collect();
                json!({
                    "id": p.manifest.id, "name": p.manifest.name, "version": p.manifest.version, "zeno": p.manifest.zeno,
                    "description": p.manifest.description, "author": p.manifest.author, "folder": p.folder,
                    "enabled": p.enabled, "healthy": p.healthy(), "errors": p.errors, "warnings": p.warnings,
                    "permissions": perms,
                    "commands": p.manifest.commands.iter().map(|c| json!({"phrases": c.phrases, "steps": c.steps})).collect::<Vec<_>>(),
                    "last_run": p.last_run, "last_result": p.last_result,
                })
            })
            .collect()
    }

    /// Turn a plugin on or off (Permissions › Plugins). Unhealthy ones can't be enabled.
    pub fn set_plugin_enabled(&self, id: &str, on: bool) -> Result<(), String> {
        let mut ps = self.plugins.lock();
        let p = ps.iter_mut().find(|p| p.manifest.id == id).ok_or("no such plugin")?;
        if on && !p.healthy() {
            return Err(format!("\"{}\" has problems: {}", p.manifest.name, p.errors.join("; ")));
        }
        p.enabled = on;
        let ids: Vec<String> = ps.iter().filter(|p| p.enabled).map(|p| p.manifest.id.clone()).collect();
        drop(ps);
        self.store.lock().set_pref("plugins_enabled", &serde_json::to_string(&ids).unwrap_or_default()).map_err(|e| e.to_string())
    }

    /// An utterance that is an enabled plugin's phrase runs its steps as one task.
    pub(crate) fn try_plugin(&self, input: &str, source: crate::contracts::Source, t0: Instant) -> Option<Outcome> {
        let (pid, name, steps) = {
            let ps = self.plugins.lock();
            let (p, c) = plugins::match_command(&ps, input)?;
            (p.manifest.id.clone(), p.manifest.name.clone(), c.steps.clone())
        };
        let mut actions = Vec::new();
        for st in &steps {
            actions.extend(crate::actions::parse_steps(st)?);
        }
        if actions.len() > 10 {
            return None;
        }
        let intent = crate::parser::desktop_intent(source, actions.clone());
        let o = self.run_actions(intent, actions, t0, Some(format!("plugin {name}")));
        if let Some(p) = self.plugins.lock().iter_mut().find(|p| p.manifest.id == pid) {
            p.last_run = Some(ids::now_rfc3339());
            p.last_result = Some(format!("{} {}", o.label.unwrap_or("-"), o.reply.chars().take(160).collect::<String>()));
        }
        self.remember_exchange(input, &o.reply, o.task_id.is_some());
        Some(o)
    }
}
