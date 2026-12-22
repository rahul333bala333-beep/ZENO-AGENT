//! File and folder operations inside granted folders only (SOP p. 7).
//!
//! * Every path is canonicalised and must stay inside a live folder grant;
//!   links that lead outside a grant are skipped, never followed.
//! * Searches preserve their result set so the user can refine it.
//! * Only documents and folders are opened (never programs or scripts).
//! * Names are validated (no separators, reserved device names or trailing
//!   dots); existing files are never overwritten.

use crate::policy::Grant;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone)]
pub struct FileHit {
    pub path: PathBuf,
    pub name: String,
    /// Grant key (normalised folder) the hit lives in.
    pub folder: String,
    pub modified: Option<SystemTime>,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileHitView {
    pub index: usize,
    pub name: String,
    pub path: String,
    pub modified: String,
    pub size_kb: u64,
    pub is_dir: bool,
}

/// Document types ZENO may open with their default app.
pub const OPENABLE: &[&str] = &[
    "pdf", "txt", "md", "rtf", "doc", "docx", "odt", "xls", "xlsx", "csv", "ods", "ppt", "pptx", "odp", "png", "jpg", "jpeg", "gif",
    "webp", "bmp", "svg", "mp3", "m4a", "wav", "flac", "ogg", "mp4", "mkv", "mov", "avi", "webm", "json", "log",
];

/// Canonical path text used as the grant key (lower case, no \\?\ prefix,
/// no trailing separator). `None` if the folder doesn't exist.
pub fn folder_key(p: &Path) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?;
    if !c.is_dir() {
        return None;
    }
    Some(display(&c).trim_end_matches(['\\', '/']).to_lowercase())
}

/// Path for display (without the verbatim prefix).
pub fn display(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s)
}

/// Live folder grants as (key, canonical path).
pub fn roots(grants: &[Grant], now: time::OffsetDateTime) -> Vec<(String, PathBuf)> {
    grants
        .iter()
        .filter(|g| g.scope_kind == "folder" && g.is_live(now))
        .filter_map(|g| {
            let p = std::fs::canonicalize(&g.scope_value).ok()?;
            p.is_dir().then(|| (g.scope_value.clone(), p))
        })
        .collect()
}

/// Is `p` (after resolving links) inside `root`?
pub fn inside(root: &Path, p: &Path) -> bool {
    let (Ok(r), Ok(c)) = (std::fs::canonicalize(root), std::fs::canonicalize(p)) else { return false };
    c.starts_with(&r)
}

/// The grant a path belongs to.
pub fn root_of<'a>(roots: &'a [(String, PathBuf)], p: &Path) -> Option<&'a (String, PathBuf)> {
    roots.iter().filter(|(_, r)| inside(r, p)).max_by_key(|(_, r)| r.as_os_str().len())
}

pub fn safe_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 200 {
        return Err("the name is empty or too long".into());
    }
    if n.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err("the name contains characters Windows doesn't allow in file names".into());
    }
    if n.ends_with('.') || n == "." || n == ".." {
        return Err("the name can't end with a dot".into());
    }
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3"];
    if reserved.contains(&stem.as_str()) {
        return Err("that name is reserved by Windows".into());
    }
    Ok(n.to_string())
}

fn period_start(period: &str, now: SystemTime) -> Option<SystemTime> {
    let day = Duration::from_secs(86_400);
    // Local midnight is approximated in UTC offset terms by the time crate.
    let off = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    let now_dt = time::OffsetDateTime::from(now).to_offset(off);
    let midnight = now_dt.replace_time(time::Time::MIDNIGHT);
    let start = match period {
        "today" => midnight,
        "yesterday" => midnight - time::Duration::days(1),
        "this week" => midnight - time::Duration::days(now_dt.weekday().number_days_from_monday() as i64),
        "last week" => midnight - time::Duration::days(now_dt.weekday().number_days_from_monday() as i64 + 7),
        "this month" => midnight.replace_day(1).ok()?,
        _ => return None,
    };
    let _ = day;
    Some(SystemTime::from(start))
}

/// Search one granted folder (depth-limited, links not followed).
pub fn find(root: &Path, key: &str, query: Option<&str>, ext: &[String], period: Option<&str>, now: SystemTime, max: usize) -> Vec<FileHit> {
    let words: Vec<String> = query
        .map(|q| q.to_lowercase().split_whitespace().map(|w| w.trim_end_matches('s').to_string()).filter(|w| w.len() >= 2).collect())
        .unwrap_or_default();
    let since = period.and_then(|p| period_start(p, now));
    let until = if period == Some("yesterday") || period == Some("last week") {
        since.map(|s| s + if period == Some("yesterday") { Duration::from_secs(86_400) } else { Duration::from_secs(7 * 86_400) })
    } else {
        None
    };
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            visited += 1;
            if visited > 20_000 || out.len() >= max {
                break;
            }
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue; // never follow links (they may leave the grant)
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.eq_ignore_ascii_case("node_modules") || name.eq_ignore_ascii_case("$recycle.bin") {
                continue;
            }
            if meta.is_dir() {
                if depth < 5 {
                    stack.push((e.path(), depth + 1));
                }
                if !ext.is_empty() {
                    continue;
                }
            }
            let lname = name.to_lowercase();
            if !ext.is_empty() {
                let x = Path::new(&lname).extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if !ext.contains(&x) {
                    continue;
                }
            }
            if !words.iter().all(|w| lname.contains(w.as_str())) {
                continue;
            }
            let modified = meta.modified().ok();
            if let Some(s) = since {
                if modified.map(|m| m < s).unwrap_or(true) {
                    continue;
                }
            }
            if let Some(u) = until {
                if modified.map(|m| m >= u).unwrap_or(true) {
                    continue;
                }
            }
            if words.is_empty() && ext.is_empty() && since.is_none() {
                continue; // refuse to list everything
            }
            out.push(FileHit { path: e.path(), name, folder: key.to_string(), modified, size: meta.len(), is_dir: meta.is_dir() });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// Every file under `root` (links skipped, depth 6, at most `max`): for
/// analyses such as duplicates. Not for listing to the user.
pub fn all_files(root: &Path, key: &str, max: usize) -> Vec<FileHit> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if out.len() >= max {
                return out;
            }
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if meta.is_dir() {
                if depth < 6 && !name.starts_with('.') && !name.eq_ignore_ascii_case("node_modules") && !name.eq_ignore_ascii_case("$recycle.bin") {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            out.push(FileHit { path: e.path(), name, folder: key.to_string(), modified: meta.modified().ok(), size: meta.len(), is_dir: false });
        }
    }
    out
}

pub fn view(hits: &[FileHit]) -> Vec<FileHitView> {
    let off = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    hits.iter()
        .enumerate()
        .map(|(i, h)| FileHitView {
            index: i + 1,
            name: h.name.clone(),
            path: display(&h.path),
            modified: h
                .modified
                .map(|m| {
                    let t = time::OffsetDateTime::from(m).to_offset(off);
                    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year(), t.month() as u8, t.day(), t.hour(), t.minute())
                })
                .unwrap_or_default(),
            size_kb: h.size / 1024,
            is_dir: h.is_dir,
        })
        .collect()
}

/// Resolve a spoken folder name: a granted root by its own name, or a
/// direct sub-folder of a root (near spellings allowed).
pub fn resolve_folder(roots: &[(String, PathBuf)], spoken: &str) -> Vec<PathBuf> {
    let s = spoken.trim().to_lowercase();
    let mut names: Vec<(String, PathBuf)> = Vec::new();
    for (_, r) in roots {
        if let Some(n) = r.file_name() {
            names.push((n.to_string_lossy().to_string(), r.clone()));
        }
        if let Ok(rd) = std::fs::read_dir(r) {
            for e in rd.flatten() {
                if let Ok(m) = std::fs::symlink_metadata(e.path()) {
                    if m.is_dir() && !m.file_type().is_symlink() {
                        names.push((e.file_name().to_string_lossy().to_string(), e.path()));
                    }
                }
            }
        }
    }
    let exact: Vec<PathBuf> = names.iter().filter(|(n, _)| n.to_lowercase() == s).map(|(_, p)| p.clone()).collect();
    if !exact.is_empty() {
        return exact;
    }
    let list: Vec<String> = names.iter().map(|(n, _)| n.clone()).collect();
    match crate::fuzzy::best_match(&s, &list) {
        Some(m) => names.iter().filter(|(n, _)| n == m).map(|(_, p)| p.clone()).collect(),
        None => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_validated() {
        assert!(safe_name("Reports 2026").is_ok());
        for bad in ["a/b", "..", "CON", "con.txt", "x:y", "trail.", "", "a\\b"] {
            assert!(safe_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn search_stays_in_grant_and_filters() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::write(root.join("invoice-march.pdf"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub").join("invoice-april.PDF"), b"x").unwrap();
        let now = SystemTime::now();
        let hits = find(root, "k", None, &["pdf".into()], None, now, 50);
        assert_eq!(hits.len(), 2);
        let hits = find(root, "k", Some("invoices"), &[], None, now, 50);
        assert_eq!(hits.len(), 2, "plural matches singular");
        let hits = find(root, "k", None, &[], Some("today"), now, 50);
        assert!(hits.iter().any(|h| h.name == "notes.txt"));
        assert!(find(root, "k", None, &[], None, now, 50).is_empty(), "no filter lists nothing");
        let outside = tempfile::tempdir().unwrap();
        assert!(!inside(root, outside.path()));
        assert!(inside(root, &root.join("sub")));
    }

    #[test]
    fn folder_resolution() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("Archive")).unwrap();
        let roots = vec![(folder_key(d.path()).unwrap(), std::fs::canonicalize(d.path()).unwrap())];
        assert_eq!(resolve_folder(&roots, "archive").len(), 1);
        assert_eq!(resolve_folder(&roots, "archiv").len(), 1);
        assert!(resolve_folder(&roots, "music").is_empty());
    }
}
