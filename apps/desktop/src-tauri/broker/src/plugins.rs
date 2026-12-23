//! Plugins (SOP Phase 4, I57–I63): declarative command packs.
//!
//! A plugin is a folder with a `plugin.json` manifest. It never contains
//! code ZENO runs: each command expands to steps written in ZENO's own
//! command language, parsed by the deterministic parser when the plugin is
//! loaded. So a plugin can do only what the user could ask for directly,
//! with the user's grants, through the same policy, reviews and evidence.
//!
//! * Registration: manifests in `<data>/plugins/*/plugin.json`.
//! * Capabilities: the commands (phrases → steps) it adds.
//! * Permissions: declared scopes ("app:spotify", "connector:audio",
//!   "folder:downloads"); a plugin can't grant anything itself and its steps
//!   are refused without the user's grant, like any other request.
//! * Versions: semver of the plugin, and the ZENO range it supports.
//! * Enable/disable: off until the user turns it on; remembered.
//! * Isolation: no code, no nesting (routines/plugins), no shadowing of
//!   built-in commands or stop words, size limits.
//! * Health: load errors per plugin, last run and its result.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const ZENO_VERSION: &str = "0.4.0";
/// Versions whose plugin format this one still reads: a plugin made for one
/// of them keeps working after an upgrade.
pub const COMPATIBLE: &[&str] = &[ZENO_VERSION, "0.3.0"];
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_COMMANDS: usize = 32;
const MAX_STEPS: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// What the user says (any of these), English / Tamil / Tanglish.
    pub phrases: Vec<String>,
    /// ZENO commands, one per step ("open spotify", "set the volume to 20").
    pub steps: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Supported ZENO versions, e.g. ">=0.3.0 <0.4.0".
    pub zeno: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub commands: Vec<Command>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plugin {
    pub manifest: Manifest,
    pub folder: String,
    pub enabled: bool,
    /// Load problems; a plugin with errors never runs.
    pub errors: Vec<String>,
    /// Phrases ignored because they would shadow a built-in command.
    pub warnings: Vec<String>,
    pub last_run: Option<String>,
    pub last_result: Option<String>,
}

impl Plugin {
    pub fn healthy(&self) -> bool {
        self.errors.is_empty()
    }
}

fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next().unwrap_or("0").parse().ok()?;
    let c = it.next().unwrap_or("0").parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

/// ">=0.3.0 <0.4.0", "^0.3", "0.3.x", "*".
pub fn version_ok(range: &str, version: &str) -> Result<bool, String> {
    let v = parse_semver(version).ok_or("bad version")?;
    let r = range.trim();
    if r == "*" || r.is_empty() {
        return Ok(true);
    }
    if let Some(c) = r.strip_prefix('^') {
        let b = parse_semver(c).ok_or("bad range")?;
        let upper = if b.0 > 0 { (b.0 + 1, 0, 0) } else if b.1 > 0 { (0, b.1 + 1, 0) } else { (0, 0, b.2 + 1) };
        return Ok(v >= b && v < upper);
    }
    if r.ends_with(".x") {
        let p: Vec<&str> = r.trim_end_matches(".x").split('.').collect();
        return Ok(p.iter().enumerate().all(|(i, x)| x.parse::<u64>().ok() == Some([v.0, v.1, v.2][i])));
    }
    for part in r.split_whitespace() {
        let (op, ver) = if let Some(x) = part.strip_prefix(">=") {
            (">=", x)
        } else if let Some(x) = part.strip_prefix("<=") {
            ("<=", x)
        } else if let Some(x) = part.strip_prefix('>') {
            (">", x)
        } else if let Some(x) = part.strip_prefix('<') {
            ("<", x)
        } else if let Some(x) = part.strip_prefix('=') {
            ("=", x)
        } else {
            ("=", part)
        };
        let b = parse_semver(ver).ok_or("bad range")?;
        let ok = match op {
            ">=" => v >= b,
            "<=" => v <= b,
            ">" => v > b,
            "<" => v < b,
            _ => v == b,
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn normalize(s: &str) -> String {
    s.to_lowercase().replace(['’', '‘'], "'").split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '!', '?', ',']).trim().to_string()
}

/// Words a plugin phrase may never take over.
const RESERVED: &[&str] = &["stop", "stop everything", "quiet", "cancel", "pause", "resume", "undo", "undo that", "zeno stop", "help", "yes", "no"];

/// Validate a manifest. `builtin(phrase)` says whether ZENO itself already
/// understands a phrase (those are ignored with a warning).
pub fn validate(m: &Manifest, builtin: &dyn Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if m.id.is_empty() || m.id.len() > 48 || !m.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        errors.push("id must be 1–48 lower-case letters, digits, '-' or '_'".into());
    }
    if m.name.trim().is_empty() || m.name.len() > 64 {
        errors.push("name must be 1–64 characters".into());
    }
    if parse_semver(&m.version).is_none() {
        errors.push(format!("version \"{}\" is not a semantic version", m.version));
    }
    let fits = COMPATIBLE.iter().try_fold(false, |ok, v| version_ok(&m.zeno, v).map(|x| ok || x));
    match fits {
        Ok(true) => {}
        Ok(false) => errors.push(format!("made for ZENO {}, this is {ZENO_VERSION}", m.zeno)),
        Err(_) => errors.push(format!("\"zeno\" range \"{}\" can't be read", m.zeno)),
    }
    for p in &m.permissions {
        let ok = p.split_once(':').map(|(k, v)| matches!(k, "app" | "connector" | "folder" | "site") && !v.trim().is_empty() && v.len() <= 260).unwrap_or(false);
        if !ok {
            errors.push(format!("permission \"{p}\" must look like app:<id>, connector:<name>, folder:<name> or site:<host>"));
        }
    }
    if m.commands.is_empty() || m.commands.len() > MAX_COMMANDS {
        errors.push(format!("a plugin needs 1–{MAX_COMMANDS} commands"));
    }
    for (i, c) in m.commands.iter().enumerate() {
        if c.phrases.is_empty() || c.phrases.len() > 10 {
            errors.push(format!("command {}: 1–10 phrases", i + 1));
        }
        if c.steps.is_empty() || c.steps.len() > MAX_STEPS {
            errors.push(format!("command {}: 1–{MAX_STEPS} steps", i + 1));
        }
        for ph in &c.phrases {
            let n = normalize(ph);
            if n.chars().count() < 3 || n.chars().count() > 80 {
                errors.push(format!("phrase \"{ph}\" must be 3–80 characters"));
            } else if RESERVED.contains(&n.as_str()) {
                errors.push(format!("phrase \"{ph}\" is reserved"));
            } else if builtin(&n) {
                warnings.push(format!("\"{ph}\" is already a ZENO command; the plugin's version is ignored"));
            }
        }
        for st in &c.steps {
            if st.chars().count() > 400 {
                errors.push(format!("command {}: a step is longer than 400 characters", i + 1));
            }
        }
    }
    (errors, warnings)
}

/// Read `plugin.json` from every subfolder of `dir`.
pub fn scan(dir: &Path) -> Vec<(PathBuf, Result<Manifest, String>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let f = e.path().join("plugin.json");
        if !f.is_file() {
            continue;
        }
        let r = match std::fs::metadata(&f) {
            Ok(m) if m.len() > MAX_MANIFEST => Err("plugin.json is larger than 64 KB".to_string()),
            _ => std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Manifest>(s.trim_start_matches('\u{feff}')).map_err(|e| format!("plugin.json: {e}"))),
        };
        out.push((e.path(), r));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The enabled, healthy plugin command an utterance means: exact phrase, or
/// one spelling slip in a phrase of 8+ characters.
pub fn match_command<'a>(plugins: &'a [Plugin], input: &str) -> Option<(&'a Plugin, &'a Command)> {
    let n = normalize(input);
    // "Zeno, …" / "Hey Zeno …" address ZENO; they aren't part of the phrase.
    let n = n.strip_prefix("hey ").unwrap_or(&n);
    let n = n.strip_prefix("zeno").map(|r| r.trim_start_matches([',', ' '])).unwrap_or(n).to_string();
    let mut best: Option<(usize, &Plugin, &Command)> = None;
    for p in plugins.iter().filter(|p| p.enabled && p.healthy()) {
        for c in &p.manifest.commands {
            for ph in &c.phrases {
                let ph = normalize(ph);
                if p.warnings.iter().any(|w| w.starts_with(&format!("\"{ph}\""))) {
                    continue;
                }
                let d = if ph == n { 0 } else if ph.chars().count() >= 8 { crate::fuzzy::distance(&ph, &n) } else { usize::MAX };
                if d <= 1 && best.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                    best = Some((d, p, c));
                }
            }
        }
    }
    best.map(|(_, p, c)| (p, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(json: &str) -> Manifest {
        serde_json::from_str(json).unwrap()
    }

    const GOOD: &str = r#"{"id":"focus","name":"Focus","version":"1.0.0","zeno":">=0.3.0 <0.4.0","permissions":["connector:audio"],
        "commands":[{"phrases":["start focus time","focus time start pannu"],"steps":["set the volume to 20","remind me in 25 minutes to take a break"]}]}"#;

    #[test]
    fn versions() {
        assert!(version_ok(">=0.3.0 <0.4.0", "0.3.0").unwrap());
        assert!(!version_ok(">=0.3.0 <0.4.0", "0.4.0").unwrap());
        // A plugin made for 0.3 still loads after the upgrade to 0.4.
        assert!(COMPATIBLE.iter().any(|v| version_ok(">=0.3.0 <0.4.0", v).unwrap()));
        assert!(version_ok("^0.3", "0.3.9").unwrap());
        assert!(!version_ok("^0.3", "0.4.0").unwrap());
        assert!(version_ok("0.3.x", "0.3.2").unwrap());
        assert!(version_ok("*", "9.9.9").unwrap());
        assert!(version_ok("nonsense", "0.3.0").is_err());
    }

    #[test]
    fn validation_rejects_bad_plugins_and_warns_on_shadowing() {
        let (e, w) = validate(&m(GOOD), &|_| false);
        assert!(e.is_empty() && w.is_empty(), "{e:?} {w:?}");
        let bad = m(r#"{"id":"Bad Id","name":"","version":"x","zeno":">=9.0.0","permissions":["root"],"commands":[{"phrases":["stop"],"steps":[]}]}"#);
        let (e, _) = validate(&bad, &|_| false);
        assert!(e.len() >= 6, "{e:?}");
        let (_, w) = validate(&m(GOOD), &|p| p == "start focus time");
        assert_eq!(w.len(), 1);
        // Unknown fields (e.g. "script") are refused outright.
        assert!(serde_json::from_str::<Manifest>(r#"{"id":"x","name":"x","version":"1.0.0","zeno":"*","commands":[],"script":"rm -rf"}"#).is_err());
    }

    #[test]
    fn matching_needs_enabled_and_healthy_plugins() {
        let mk = |enabled: bool, errors: Vec<String>| Plugin { manifest: m(GOOD), folder: "x".into(), enabled, errors, warnings: vec![], last_run: None, last_result: None };
        let ps = vec![mk(true, vec![])];
        assert!(match_command(&ps, "Start focus time.").is_some());
        assert!(match_command(&ps, "Zeno, start focus time").is_some());
        assert!(match_command(&ps, "start focus tme").is_some(), "one slip");
        assert!(match_command(&ps, "start the focus timer now").is_none());
        assert!(match_command(&[mk(false, vec![])], "start focus time").is_none(), "disabled");
        assert!(match_command(&[mk(true, vec!["broken".into()])], "start focus time").is_none(), "unhealthy");
    }

    #[test]
    fn scan_reads_manifests_and_reports_bad_ones() {
        let d = std::env::temp_dir().join(format!("zeno-plugins-{}", crate::ids::new_id("t")));
        std::fs::create_dir_all(d.join("focus")).unwrap();
        std::fs::create_dir_all(d.join("broken")).unwrap();
        std::fs::write(d.join("focus").join("plugin.json"), GOOD).unwrap();
        std::fs::write(d.join("broken").join("plugin.json"), "{not json").unwrap();
        let s = scan(&d);
        assert_eq!(s.len(), 2);
        assert!(s.iter().any(|(_, r)| r.as_ref().map(|m| m.id == "focus").unwrap_or(false)));
        assert!(s.iter().any(|(_, r)| r.is_err()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
