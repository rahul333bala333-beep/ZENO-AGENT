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
//! * the connectors for audio, media, display, devices, system status,
//!   screen reading of approved windows and power (power actions are still
//!   reviewed),
//! * the user's Desktop, Documents, Downloads, Pictures, Music and Videos.
//!
//! Nothing about risk changes: moving, deleting, renaming, running code,
//! sending, settings and power still need a trusted local review, and
//! passwords/payments are still handed back. The clipboard and websites stay
//! manual. Turning the preset off removes exactly the grants it added (grants
//! the user made by hand stay).

use crate::adapters::desktop::{self, Discovered};
use crate::broker::Broker;
use serde::Serialize;
use std::collections::BTreeSet;

/// Connectors in the preset. Not "clipboard" (reads whatever was copied).
pub const EVERYDAY_CONNECTORS: &[&str] = &["audio", "media", "display", "devices", "system", "screen_reading", "power"];

/// Personal folders in the preset (Windows known folders of this user).
pub const EVERYDAY_FOLDERS: &[&str] = &["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"];

#[derive(Debug, Clone, Default, Serialize)]
pub struct EverydayReport {
    pub enabled: bool,
    pub apps: Vec<String>,
    pub connectors: Vec<String>,
    pub folders: Vec<String>,
    /// Apps left out because they are sensitive (grant them by hand if wanted).
    pub sensitive_skipped: Vec<String>,
    /// Apps the user excluded from the preset.
    pub excluded: Vec<String>,
}

/// The user's known folders that exist on this PC.
pub fn personal_folders() -> Vec<std::path::PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else { return vec![] };
    let mut out = Vec::new();
    for f in EVERYDAY_FOLDERS {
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

    /// Ask Windows for the Start-menu apps, update the catalog and the cache,
    /// and extend Everyday PC Controls to new everyday apps. Returns the
    /// number of discovered apps (0 keeps the previous list).
    pub fn refresh_apps(&self) -> usize {
        let items = self.desktop.discover_apps();
        if items.is_empty() {
            return desktop::discovered_apps().len();
        }
        let n = desktop::set_discovered(&items);
        if let Ok(j) = serde_json::to_string(&items) {
            let _ = self.store.lock().set_pref("discovered_apps", &j);
        }
        if self.everyday_enabled() {
            let _ = self.apply_everyday();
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
        let mut r = EverydayReport { enabled: self.everyday_enabled(), ..Default::default() };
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
        r.connectors = EVERYDAY_CONNECTORS.iter().map(|s| s.to_string()).collect();
        r.folders = personal_folders().iter().filter_map(|p| crate::files::folder_key(p)).collect();
        r
    }

    /// Turn the preset on or off (owner's choice in Permissions / setup).
    pub fn set_everyday_controls(&self, on: bool) -> Result<EverydayReport, String> {
        if on {
            self.store.lock().set_pref("everyday_controls", "on").map_err(|e| e.to_string())?;
            self.apply_everyday()
        } else {
            let added = self.everyday_added();
            for k in &added {
                if let Some((kind, value)) = k.split_once(':') {
                    let _ = self.set_grant(kind, value, false);
                }
            }
            let _ = self.store.lock().delete_pref("everyday_granted");
            self.store.lock().set_pref("everyday_controls", "off").map_err(|e| e.to_string())?;
            Ok(EverydayReport { enabled: false, ..self.everyday_plan() })
        }
    }

    /// Add the preset's grants that are missing; remember which ones it added.
    fn apply_everyday(&self) -> Result<EverydayReport, String> {
        let plan = self.everyday_plan();
        let have: BTreeSet<String> = self.grants().iter().map(|g| scope_key(&g.scope_kind, &g.scope_value)).collect();
        let mut added = self.everyday_added();
        let mut want: Vec<(&str, String)> = Vec::new();
        want.extend(plan.apps.iter().map(|a| ("app", a.clone())));
        want.extend(plan.connectors.iter().map(|c| ("connector", c.clone())));
        want.extend(plan.folders.iter().map(|f| ("folder", f.clone())));
        for (kind, value) in want {
            let key = scope_key(kind, &value);
            if have.contains(&key) {
                continue;
            }
            if self.set_grant(kind, &value, true).is_ok() {
                // The stored value is the normalized one.
                let norm = Broker::normalize_scope(kind, &value).unwrap_or(value);
                added.insert(scope_key(kind, &norm));
            }
        }
        // Apps the user excluded since: take back what the preset gave.
        let excl = self.everyday_exclusions();
        for k in added.clone() {
            if let Some(app) = k.strip_prefix("app:") {
                if excl.contains(app) {
                    let _ = self.set_grant("app", app, false);
                    added.remove(&k);
                }
            }
        }
        let _ = self.store.lock().set_pref("everyday_granted", &serde_json::to_string(&added).unwrap_or_default());
        Ok(EverydayReport { enabled: true, ..plan })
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

