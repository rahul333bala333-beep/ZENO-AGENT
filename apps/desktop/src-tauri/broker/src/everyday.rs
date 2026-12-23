//! App discovery for this PC and the "Everyday PC Controls" permission
//! preset.
//!
//! Discovery: the Start menu's apps (desktop and Store) become launchable
//! catalog entries, cached in the database so the next start doesn't wait
//! for Windows to list them. Shells, terminals and the registry editor are
//! never added.
//!
//! Everyday PC Controls, chosen once by the computer's owner, grants in one
//! step what routine use needs, so ordinary requests don't stop for a grant
//! per app:
//! * every discovered or built-in app that is not sensitive (admin consoles,
//!   security, remote access, password managers stay manual),
//! * the connectors for audio, media, display, devices, system status and
//!   power (power actions are still reviewed).
//!
//! Private folders, screen reading (capture), connected accounts, the
//! clipboard, websites, the microphone and cloud processing are never part of
//! it: each is its own permission (0.4.0; the 0.3.0 preset also covered
//! folders and screen reading, and grants it made then are kept until the
//! owner removes them).
//!
//! It cannot turn itself on. Only `set_everyday_controls(true)` adds grants,
//! and the shell calls it only for a click in ZENO's main window that names
//! the exact list shown (`EverydayReport::digest`). Preferences, voice, model
//! output, plugins and app discovery cannot reach it; newly found apps are
//! listed, never granted. An app the owner removes by hand is an explicit
//! exclusion and stays removed.
//!
//! Nothing about risk changes: moving, deleting, renaming, running code,
//! sending, settings and power still need a trusted local review, and
//! passwords/payments are still handed back. Turning the preset off removes exactly the grants it added (grants
//! the user made by hand stay).

use crate::adapters::desktop::{self, Discovered};
use crate::broker::Broker;
use serde::Serialize;
use std::collections::BTreeSet;

/// Connectors in the preset.
pub const EVERYDAY_CONNECTORS: &[&str] = &["audio", "media", "display", "devices", "system", "power"];

/// Permissions that are always asked for on their own, never by a preset.
pub const SEPARATE_CONNECTORS: &[&str] = &["screen_reading", "clipboard", "calendar", "email"];

/// Personal folders the Permissions page offers one by one (Windows known
/// folders of this user). Never part of the preset.
pub const PERSONAL_FOLDERS: &[&str] = &["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"];

#[derive(Debug, Clone, Default, Serialize)]
pub struct EverydayReport {
    pub enabled: bool,
    pub apps: Vec<String>,
    pub connectors: Vec<String>,
    /// Personal folders on this PC, offered separately (not granted by the preset).
    pub folders: Vec<String>,
    /// Apps left out because they are sensitive (grant them by hand if wanted).
    pub sensitive_skipped: Vec<String>,
    /// Apps and capabilities the owner excluded or removed by hand.
    pub excluded: Vec<String>,
    /// Covered by the preset but not granted yet (apps found since it was
    /// turned on). Only the owner can add them.
    pub new_apps: Vec<String>,
    /// Grants an older preset made that today's preset no longer covers
    /// (folders, screen reading). Kept until the owner removes them.
    pub kept_from_older: Vec<String>,
    /// When and where it was turned on ("2026-12-23T08:00:00Z, setup").
    pub chosen: Option<String>,
    /// Identifies exactly this list: turning the preset on must name it.
    pub digest: String,
}

/// The user's known folders that exist on this PC.
pub fn personal_folders() -> Vec<std::path::PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else { return vec![] };
    let mut out = Vec::new();
    for f in PERSONAL_FOLDERS {
        // OneDrive-redirected folders (Desktop/Documents/Pictures) first.
        let od = std::env::var_os("OneDrive").map(|o| std::path::PathBuf::from(o).join(f));
        let p = od.filter(|p| p.is_dir()).unwrap_or_else(|| home.join(f));
        if p.is_dir() {
            out.push(p);
        }
    }
    out
}

fn scope_key(kind: &str, value: &str) -> String {
    format!("{kind}:{value}")
}

fn plan_digest(r: &EverydayReport) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for v in r.apps.iter().chain(&r.connectors) {
        h.update(v.as_bytes());
        h.update([0]);
    }
    hex::encode(&h.finalize()[..12])
}

impl Broker {
    /// Load the cached app list (instant); call `refresh_apps` to re-list.
    pub fn load_discovered_apps(&self) -> usize {
        let cached = self.store.lock().get_pref("discovered_apps").ok().flatten();
        let items: Vec<Discovered> = cached.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if items.is_empty() {
            return desktop::discovered_apps().len();
        }
        desktop::set_discovered(&items)
    }

    /// Ask Windows for the Start-menu apps and update the catalog and the
    /// cache. Never changes a permission: new everyday apps are only listed
    /// (`EverydayReport::new_apps`). Returns the number of discovered apps
    /// (0 keeps the previous list).
    pub fn refresh_apps(&self) -> usize {
        let items = self.desktop.discover_apps();
        if items.is_empty() {
            return desktop::discovered_apps().len();
        }
        let n = desktop::set_discovered(&items);
        if let Ok(j) = serde_json::to_string(&items) {
            let _ = self.store.lock().set_pref("discovered_apps", &j);
        }
        n
    }

    /// Catalog view for the Permissions page.
    pub fn app_catalog(&self) -> Vec<serde_json::Value> {
        desktop::catalog()
            .into_iter()
            .map(|a| {
                serde_json::json!({
                    "id": a.id, "name": a.name, "discovered": a.discovered, "browser": a.browser,
                    "installed": self.desktop.is_installed(&a),
                    "sensitive": desktop::sensitive_app(a.name, a.shell_id().unwrap_or("")),
                })
            })
            .collect()
    }

    pub fn everyday_enabled(&self) -> bool {
        self.store.lock().get_pref("everyday_controls").ok().flatten().as_deref() == Some("on")
    }

    fn everyday_exclusions(&self) -> BTreeSet<String> {
        self.store
            .lock()
            .get_pref("everyday_exclusions")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.to_lowercase())
            .collect()
    }

    /// The owner removed (or allowed again) this grant by hand. Removing is an
    /// explicit exclusion the preset must respect; allowing makes the grant
    /// theirs, so turning the preset off leaves it.
    pub(crate) fn note_manual_grant(&self, kind: &str, value: &str, allow: bool) {
        if !matches!(kind, "app" | "connector") {
            return;
        }
        let mut excl = self.everyday_exclusions();
        let name = if kind == "app" { value.to_string() } else { scope_key(kind, value) };
        let changed = if allow { excl.remove(&name) } else { excl.insert(name) };
        if changed {
            let _ = self.store.lock().set_pref("everyday_exclusions", &serde_json::to_string(&excl).unwrap_or_default());
        }
        let mut added = self.everyday_added();
        if added.remove(&scope_key(kind, value)) {
            let _ = self.store.lock().set_pref("everyday_granted", &serde_json::to_string(&added).unwrap_or_default());
        }
    }

    /// Exclusions arriving as a preference can only add to the list: leaving
    /// one out must not bring back something the owner removed.
    pub(crate) fn merge_exclusions(&self, value: &str) -> Result<String, String> {
        let new: Vec<String> = serde_json::from_str(value).map_err(|_| "exclusions must be a list".to_string())?;
        let mut all = self.everyday_exclusions();
        all.extend(new.into_iter().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()));
        serde_json::to_string(&all).map_err(|e| e.to_string())
    }

    /// Grants the preset added (so turning it off removes only those).
    fn everyday_added(&self) -> BTreeSet<String> {
        self.store
            .lock()
            .get_pref("everyday_granted")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<BTreeSet<String>>(&s).ok())
            .unwrap_or_default()
    }

    /// What the preset covers on this PC right now (nothing is changed).
    pub fn everyday_plan(&self) -> EverydayReport {
        let excl = self.everyday_exclusions();
        let enabled = self.everyday_enabled();
        let mut r = EverydayReport { enabled, ..Default::default() };
        for a in desktop::catalog() {
            if !self.desktop.is_installed(&a) {
                continue;
            }
            if excl.contains(a.id) {
                r.excluded.push(a.id.to_string());
            } else if desktop::sensitive_app(a.name, a.shell_id().unwrap_or("")) {
                r.sensitive_skipped.push(a.id.to_string());
            } else {
                r.apps.push(a.id.to_string());
            }
        }
        for c in EVERYDAY_CONNECTORS {
            if excl.contains(&scope_key("connector", c)) {
                r.excluded.push(c.to_string());
            } else {
                r.connectors.push(c.to_string());
            }
        }
        r.folders = personal_folders().iter().filter_map(|p| crate::files::folder_key(p)).collect();
        let have = self.granted_keys();
        if enabled {
            r.new_apps = r.apps.iter().filter(|a| !have.contains(&scope_key("app", a))).cloned().collect();
        }
        r.kept_from_older = self
            .everyday_added()
            .into_iter()
            .filter(|k| have.contains(k))
            .filter(|k| match k.split_once(':') {
                Some(("folder", _)) => true,
                Some(("connector", c)) => !EVERYDAY_CONNECTORS.contains(&c),
                _ => false,
            })
            .collect();
        r.chosen = self.store.lock().get_pref("everyday_chosen").ok().flatten().filter(|_| enabled);
        r.digest = plan_digest(&r);
        r
    }

    fn granted_keys(&self) -> BTreeSet<String> {
        self.grants().iter().map(|g| scope_key(&g.scope_kind, &g.scope_value)).collect()
    }

    /// The owner confirmed the preset in ZENO's own window. `digest` names the
    /// exact list they were shown; if apps changed since, nothing is granted
    /// and they look again.
    pub fn confirm_everyday_controls(&self, digest: &str, place: &str) -> Result<EverydayReport, String> {
        if self.everyday_plan().digest != digest {
            return Err("the list of apps changed since you saw it. Check it again, then turn it on".into());
        }
        let place: String = place.chars().filter(|c| c.is_ascii_alphanumeric()).take(20).collect();
        self.enable_everyday(&place)
    }

    /// Turn the preset on or off (owner's choice in Permissions / setup).
    pub fn set_everyday_controls(&self, on: bool) -> Result<EverydayReport, String> {
        if on {
            return self.enable_everyday("owner");
        }
        for k in &self.everyday_added() {
            if let Some((kind, value)) = k.split_once(':') {
                let _ = self.change_grant(kind, value, false);
            }
        }
        {
            let st = self.store.lock();
            let _ = st.delete_pref("everyday_granted");
            let _ = st.delete_pref("everyday_chosen");
            st.set_pref("everyday_controls", "off").map_err(|e| e.to_string())?;
        }
        Ok(self.everyday_plan())
    }

    /// Add the preset's missing grants and remember which ones it added.
    fn enable_everyday(&self, place: &str) -> Result<EverydayReport, String> {
        let was_on = self.everyday_enabled();
        let plan = self.everyday_plan();
        let have = self.granted_keys();
        let mut added = self.everyday_added();
        let want = plan.apps.iter().map(|a| ("app", a)).chain(plan.connectors.iter().map(|c| ("connector", c)));
        let mut n = 0;
        for (kind, value) in want {
            let key = scope_key(kind, value);
            if !have.contains(&key) && self.change_grant(kind, value, true).is_ok() {
                added.insert(key);
                n += 1;
            }
        }
        // Excluded since: take back what the preset gave.
        let excl = self.everyday_exclusions();
        added.retain(|k| {
            let gone = excl.contains(k.strip_prefix("app:").unwrap_or(k));
            if gone {
                if let Some((kind, value)) = k.split_once(':') {
                    let _ = self.change_grant(kind, value, false);
                }
            }
            !gone
        });
        {
            let st = self.store.lock();
            st.set_pref("everyday_granted", &serde_json::to_string(&added).unwrap_or_default()).map_err(|e| e.to_string())?;
            st.set_pref("everyday_controls", "on").map_err(|e| e.to_string())?;
            if !was_on {
                let _ = st.set_pref("everyday_chosen", &format!("{}, {place}", crate::ids::now_rfc3339()));
            }
        }
        if !was_on {
            // Leaves a visible trace: if it wasn't you, turn it off.
            self.record_notice(
                "permissions",
                None,
                "Everyday PC Controls turned on",
                &format!("{n} permissions were added from ZENO's window. If this wasn't you, turn it off in Permissions; that removes exactly these."),
                "permission change",
                false,
                None,
            );
        }
        Ok(self.everyday_plan())
    }

    /// Optional capabilities and whether this PC has them now (for the
    /// setup wizard and System page). Read-only checks, a few seconds at most.
    pub fn capabilities(&self) -> Vec<serde_json::Value> {
        use serde_json::json;
        let pref = |k: &str| self.store.lock().get_pref(k).ok().flatten();
        let mut v = Vec::new();
        let ollama = crate::llm::ollama_models(pref("ai_endpoint").as_deref());
        let provider = pref("ai_provider").unwrap_or_else(|| "none".into());
        v.push(json!({"id": "conversation", "name": "Conversation model", "ok": provider != "none" && (crate::reasoning::is_cloud(&provider) || ollama.as_ref().map(|m| !m.is_empty()).unwrap_or(false)),
            "detail": match (&provider[..], &ollama) {
                ("none", Ok(m)) if !m.is_empty() => format!("Ollama has {} model(s); choose it in Settings", m.len()),
                ("none", _) => "Not chosen (commands work offline without it)".to_string(),
                ("ollama", Ok(m)) => format!("Ollama: {}", if m.is_empty() { "no models pulled".to_string() } else { m.join(", ") }),
                ("ollama", Err(e)) => e.clone(),
                (p, _) => format!("{} (cloud, with your consent)", crate::reasoning::provider_name(p)),
            }}));
        let edge = desktop::app_by_id("edge").map(|a| self.desktop.is_installed(&a)).unwrap_or(false);
        v.push(json!({"id": "browser", "name": "Automation browser", "ok": edge && self.browser_fn.lock().is_some(), "detail": if !edge { "Microsoft Edge not found" } else if self.browser_fn.lock().is_none() { "Needs the assistant engine (Setup)" } else { "Playwright on Edge, own profile" }}));
        let git = crate::devtools::git_exe();
        v.push(json!({"id": "git", "name": "Git", "ok": git.is_some(), "detail": git.map(|g| g.display().to_string()).unwrap_or_else(|| "Not installed".into())}));
        let editors: Vec<String> = desktop::catalog().into_iter().filter(|a| a.opens_folders && a.id != "explorer" && self.desktop.is_installed(a)).map(|a| a.name.to_string()).collect();
        v.push(json!({"id": "editor", "name": "Code editor", "ok": !editors.is_empty(), "detail": if editors.is_empty() { "None found".to_string() } else { editors.join(", ") }}));
        let ds = self.window.displays();
        v.push(json!({"id": "displays", "name": "Displays", "ok": !ds.is_empty(), "detail": ds.iter().map(|d| format!("{}: {}×{} at {}%", d.index, d.bounds.right - d.bounds.left, d.bounds.bottom - d.bounds.top, d.scale_percent)).collect::<Vec<_>>().join("; ")}));
        v.push(json!({"id": "apps", "name": "Apps found", "ok": true, "detail": format!("{} apps on the Start menu", desktop::discovered_apps().len())}));
        v.push(json!({"id": "calendar", "name": "Calendar", "ok": self.secret_present("calendar_ics") || pref("calendar_file").is_some(), "detail": "Settings › Connectors"}));
        v.push(json!({"id": "email", "name": "Email", "ok": self.secret_present("email_imap") && pref("email_host").is_some(), "detail": "Settings › Connectors"}));
        v.push(json!({"id": "everyday", "name": "Everyday PC Controls", "ok": self.everyday_enabled(), "detail": if self.everyday_enabled() { "On" } else { "Off (Permissions)" }}));
        v
    }
}

