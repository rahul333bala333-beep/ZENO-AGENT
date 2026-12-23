//! Developer helpers (SOP Phase 3, DA03–DA13): understand build output,
//! read `git status` (read-only) and describe a project folder. Nothing
//! here runs project code; scripts still run only through the reviewed
//! `project.run_script` path.

use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BuildError {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub code: Option<String>,
    pub message: String,
}

/// Errors in compiler / bundler / test output: TypeScript, Rust, ESLint,
/// Vite/webpack/esbuild, Python tracebacks, npm. Newest-format first; de-duplicated.
pub fn build_errors(lines: &[String]) -> Vec<BuildError> {
    static TS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?P<file>[^\s(][^(]*?)\((?P<line>\d+),\d+\): error (?P<code>TS\d+): (?P<msg>.+)$").unwrap());
    static TS2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?P<file>\S+?):(?P<line>\d+):\d+ - error (?P<code>TS\d+): (?P<msg>.+)$").unwrap());
    static RUST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^error(?:\[(?P<code>E\d+)\])?: (?P<msg>.+)$").unwrap());
    static RUST_AT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*--> (?P<file>[^:]+(?::[A-Za-z][^:]*)?):(?P<line>\d+):\d+").unwrap());
    static ESBUILD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:✘ \[ERROR\]|\[ERROR\]|ERROR in|Error:|SyntaxError:|TypeError:|ReferenceError:|ModuleNotFoundError:|ImportError:)\s*(?P<msg>.+)$").unwrap());
    static AT_FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?P<file>[\w./\\-]+\.(?:tsx?|jsx?|vue|svelte|css|py|rs)):(?P<line>\d+)(?::\d+)?").unwrap());
    static PY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*File "(?P<file>[^"]+)", line (?P<line>\d+)"#).unwrap());
    static NPM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^npm (?:ERR!|error) (?P<msg>(?:Missing script|code|enoent|ERESOLVE|command failed).*)$").unwrap());
    let mut out: Vec<BuildError> = Vec::new();
    let push = |e: BuildError, out: &mut Vec<BuildError>| {
        if !out.iter().any(|x| x.message == e.message && x.file == e.file && x.line == e.line) {
            out.push(e);
        }
    };
    let mut pending_rust: Option<usize> = None;
    let mut last_py: Option<(String, u32)> = None;
    for l in lines {
        let l = l.trim_end();
        if let Some(c) = TS.captures(l).or_else(|| TS2.captures(l)) {
            push(BuildError { file: Some(c["file"].trim().to_string()), line: c["line"].parse().ok(), code: Some(c["code"].to_string()), message: c["msg"].trim().to_string() }, &mut out);
            continue;
        }
        if let Some(c) = RUST.captures(l) {
            let msg = c["msg"].trim().to_string();
            if msg.starts_with("could not compile") || msg.starts_with("aborting due to") {
                continue;
            }
            push(BuildError { file: None, line: None, code: c.name("code").map(|m| m.as_str().to_string()), message: msg }, &mut out);
            pending_rust = Some(out.len() - 1);
            continue;
        }
        if let (Some(i), Some(c)) = (pending_rust, RUST_AT.captures(l)) {
            if out[i].file.is_none() {
                out[i].file = Some(c["file"].to_string());
                out[i].line = c["line"].parse().ok();
            }
            pending_rust = None;
            continue;
        }
        if let Some(c) = PY.captures(l) {
            last_py = Some((c["file"].to_string(), c["line"].parse().unwrap_or(0)));
            continue;
        }
        if let Some(c) = ESBUILD.captures(l) {
            let (file, line) = match last_py.take() {
                Some((f, n)) => (Some(f), Some(n)),
                None => (None, None),
            };
            push(BuildError { file, line, code: None, message: c["msg"].trim().to_string() }, &mut out);
            continue;
        }
        if let Some(c) = AT_FILE.captures(l) {
            if let Some(last) = out.last_mut() {
                if last.file.is_none() {
                    last.file = Some(c["file"].to_string());
                    last.line = c["line"].parse().ok();
                }
            }
            continue;
        }
        if let Some(c) = NPM.captures(l) {
            push(BuildError { file: None, line: None, code: None, message: c["msg"].trim().to_string() }, &mut out);
        }
    }
    out
}

/// "3 errors. src/App.tsx line 12: Type 'string' is not assignable … (TS2322); …"
pub fn describe_errors(errs: &[BuildError]) -> String {
    if errs.is_empty() {
        return "No compiler errors were recognised in the output.".into();
    }
    let shown: Vec<String> = errs
        .iter()
        .take(5)
        .map(|e| {
            let at = match (&e.file, e.line) {
                (Some(f), Some(n)) => format!("{} line {n}: ", Path::new(f).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| f.clone())),
                (Some(f), None) => format!("{f}: "),
                _ => String::new(),
            };
            let code = e.code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default();
            format!("{at}{}{code}", e.message.chars().take(160).collect::<String>())
        })
        .collect();
    format!("{} error(s). {}{}", errs.len(), shown.join("; "), if errs.len() > 5 { "; …" } else { "." })
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct GitStatus {
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub modified: u32,
    pub added: u32,
    pub deleted: u32,
    pub renamed: u32,
    pub untracked: u32,
    pub conflicted: u32,
    pub files: Vec<String>,
}

/// Parse `git status --porcelain=v1 -b`.
pub fn parse_git_status(out: &str) -> GitStatus {
    let mut g = GitStatus::default();
    for l in out.lines() {
        if let Some(h) = l.strip_prefix("## ") {
            let (head, rest) = h.split_once(" [").map(|(a, b)| (a, Some(b))).unwrap_or((h, None));
            let (b, up) = head.split_once("...").map(|(a, b)| (a, Some(b))).unwrap_or((head, None));
            g.branch = b.trim_start_matches("No commits yet on ").to_string();
            g.upstream = up.map(String::from);
            if let Some(r) = rest {
                for part in r.trim_end_matches(']').split(", ") {
                    if let Some(n) = part.strip_prefix("ahead ") {
                        g.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix("behind ") {
                        g.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        if l.len() < 3 {
            continue;
        }
        let (x, y) = (l.as_bytes()[0] as char, l.as_bytes()[1] as char);
        let path = l[3..].to_string();
        match (x, y) {
            ('?', '?') => g.untracked += 1,
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => g.conflicted += 1,
            ('R', _) => g.renamed += 1,
            ('A', _) => g.added += 1,
            ('D', _) | (_, 'D') => g.deleted += 1,
            _ => g.modified += 1,
        }
        if g.files.len() < 10 {
            g.files.push(path);
        }
    }
    g
}

pub fn describe_git(g: &GitStatus) -> String {
    let mut parts = Vec::new();
    for (n, w) in [(g.modified, "modified"), (g.added, "added"), (g.deleted, "deleted"), (g.renamed, "renamed"), (g.untracked, "new (untracked)"), (g.conflicted, "with conflicts")] {
        if n > 0 {
            parts.push(format!("{n} {w}"));
        }
    }
    let sync = match (g.ahead, g.behind, &g.upstream) {
        (0, 0, Some(u)) => format!(", up to date with {u}"),
        (a, 0, Some(_)) => format!(", {a} commit(s) not pushed"),
        (0, b, Some(_)) => format!(", {b} commit(s) to pull"),
        (a, b, Some(_)) => format!(", {a} ahead and {b} behind"),
        _ => ", no upstream branch".to_string(),
    };
    if parts.is_empty() {
        format!("On {}{sync}. Nothing changed.", g.branch)
    } else {
        format!("On {}{sync}. Changes: {}. For example: {}.", g.branch, parts.join(", "), g.files.iter().take(4).cloned().collect::<Vec<_>>().join(", "))
    }
}

/// Git for Windows in its usual places, else an absolute PATH entry (portable Git).
pub fn git_exe() -> Option<PathBuf> {
    let mut c = Vec::new();
    for v in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(p) = std::env::var_os(v) {
            c.push(PathBuf::from(p).join("Git\\cmd\\git.exe"));
        }
    }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        c.push(PathBuf::from(p).join("Programs\\Git\\cmd\\git.exe"));
    }
    if let Some(p) = c.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    // Portable installs: an absolute PATH directory holding git.exe (never
    // the current directory, never a relative entry).
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .filter(|d| d.is_absolute() && !d.as_os_str().is_empty())
            .map(|d| d.join("git.exe"))
            .find(|p| p.is_file())
    })
}

/// A real Python for a project's own .venv (never the Store placeholder).
pub fn python_exe() -> Option<PathBuf> {
    let mut c = Vec::new();
    for (v, sub) in [("LOCALAPPDATA", "Programs\\Python"), ("ProgramFiles", "")] {
        let Some(base) = std::env::var_os(v).map(PathBuf::from) else { continue };
        let Ok(rd) = std::fs::read_dir(base.join(sub)) else { continue };
        c.extend(rd.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Python3")).map(|e| e.path().join("python.exe")));
    }
    // Newest version first ("Python313" after "Python39").
    c.sort_by_key(|p| std::cmp::Reverse(p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_string_lossy().trim_start_matches("Python3").split('-').next().and_then(|n| n.parse::<u32>().ok())).unwrap_or(0)));
    c.into_iter().find(|p| p.is_file()).or_else(|| {
        std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).filter(|d| d.is_absolute() && !d.to_string_lossy().contains("WindowsApps")).map(|d| d.join("python.exe")).find(|p| p.is_file()))
    })
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ProjectInfo {
    pub files: usize,
    pub languages: Vec<(String, usize)>,
    pub scripts: Vec<String>,
    pub manifests: Vec<String>,
    pub readme: Option<String>,
}

/// What a project folder holds (bounded walk; dependency folders skipped).
pub fn project_info(root: &Path) -> ProjectInfo {
    let mut info = ProjectInfo::default();
    let mut langs: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if info.files > 20_000 {
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.is_dir() {
                if depth < 8 && !matches!(name.as_str(), "node_modules" | "target" | ".git" | "dist" | "build" | ".venv" | "venv" | "__pycache__" | ".next" | "out") && !name.starts_with('.') {
                    stack.push((e.path(), depth + 1));
                }
                continue;
            }
            info.files += 1;
            if depth == 0 && matches!(name.as_str(), "package.json" | "Cargo.toml" | "pyproject.toml" | "requirements.txt" | "go.mod" | "pom.xml" | "build.gradle" | "composer.json" | "Gemfile") {
                info.manifests.push(name.clone());
            }
            if depth == 0 && name.to_lowercase().starts_with("readme") {
                info.readme = std::fs::read_to_string(e.path()).ok().and_then(|t| t.lines().map(|l| l.trim_start_matches('#').trim().to_string()).find(|l| !l.is_empty()));
            }
            let lang = match Path::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).as_deref() {
                Some("ts" | "tsx") => "TypeScript",
                Some("js" | "jsx" | "mjs" | "cjs") => "JavaScript",
                Some("rs") => "Rust",
                Some("py") => "Python",
                Some("java") => "Java",
                Some("kt") => "Kotlin",
                Some("go") => "Go",
                Some("cs") => "C#",
                Some("cpp" | "cc" | "cxx" | "h" | "hpp") => "C++",
                Some("c") => "C",
                Some("php") => "PHP",
                Some("rb") => "Ruby",
                Some("swift") => "Swift",
                Some("dart") => "Dart",
                Some("css" | "scss" | "sass") => "CSS",
                Some("html" | "htm") => "HTML",
                Some("vue") => "Vue",
                Some("svelte") => "Svelte",
                _ => "",
            };
            if !lang.is_empty() {
                *langs.entry(lang).or_default() += 1;
            }
        }
    }
    let mut l: Vec<(String, usize)> = langs.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    l.sort_by(|a, b| b.1.cmp(&a.1));
    info.languages = l;
    if let Ok(pj) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&pj) {
            if let Some(m) = v["scripts"].as_object() {
                info.scripts = m.keys().cloned().collect();
            }
        }
    }
    info
}

pub fn describe_project(name: &str, p: &ProjectInfo) -> String {
    let langs: Vec<String> = p.languages.iter().take(4).map(|(l, n)| format!("{l} ({n})")).collect();
    let mut t = format!("{name}: {} file(s)", p.files);
    if !langs.is_empty() {
        t.push_str(&format!(", mostly {}", langs.join(", ")));
    }
    if !p.manifests.is_empty() {
        t.push_str(&format!(". Manifests: {}", p.manifests.join(", ")));
    }
    if !p.scripts.is_empty() {
        t.push_str(&format!(". npm scripts: {}", p.scripts.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    if let Some(r) = &p.readme {
        t.push_str(&format!(". README: \"{}\"", r.chars().take(120).collect::<String>()));
    }
    t.push('.');
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn typescript_rust_vite_python_and_npm_errors() {
        let ts = v("src/App.tsx(12,5): error TS2322: Type 'string' is not assignable to type 'number'.\nsrc/lib/x.ts:3:1 - error TS2304: Cannot find name 'foo'.");
        let e = build_errors(&ts);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].file.as_deref(), e[0].line, e[0].code.as_deref()), (Some("src/App.tsx"), Some(12), Some("TS2322")));
        let rs = v("error[E0425]: cannot find value `x` in this scope\n  --> src/main.rs:4:13\nerror: could not compile `app`");
        let e = build_errors(&rs);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].file.as_deref(), e[0].line), (Some("src/main.rs"), Some(4)));
        let vite = v("✘ [ERROR] Could not resolve \"./missing\"\n    src/main.ts:2:7:");
        let e = build_errors(&vite);
        assert_eq!(e[0].message, "Could not resolve \"./missing\"");
        assert_eq!(e[0].file.as_deref(), Some("src/main.ts"));
        let py = v("Traceback (most recent call last):\n  File \"app.py\", line 9, in <module>\nModuleNotFoundError: No module named 'flask'");
        let e = build_errors(&py);
        assert_eq!((e[0].file.as_deref(), e[0].line), (Some("app.py"), Some(9)));
        let npm = v("npm error Missing script: \"buildx\"");
        assert_eq!(build_errors(&npm)[0].message, "Missing script: \"buildx\"");
        assert!(describe_errors(&build_errors(&ts)).starts_with("2 error(s). App.tsx line 12:"));
        assert!(build_errors(&v("compiled successfully in 1.2s")).is_empty());
    }

    #[test]
    fn git_status_porcelain() {
        let g = parse_git_status("## main...origin/main [ahead 2, behind 1]\n M src/a.rs\nA  src/b.rs\n D old.txt\n?? new.txt\nUU both.txt\nR  x -> y\n");
        assert_eq!((g.branch.as_str(), g.ahead, g.behind), ("main", 2, 1));
        assert_eq!((g.modified, g.added, g.deleted, g.untracked, g.conflicted, g.renamed), (1, 1, 1, 1, 1, 1));
        assert!(describe_git(&g).contains("2 ahead and 1 behind"));
        let clean = parse_git_status("## feature\n");
        assert_eq!(describe_git(&clean), "On feature, no upstream branch. Nothing changed.");
    }

    #[test]
    fn project_overview() {
        let d = std::env::temp_dir().join(format!("zeno-proj-{}", crate::ids::new_id("t")));
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts":{"dev":"vite","build":"tsc && vite build"}}"#).unwrap();
        std::fs::write(d.join("README.md"), "# Stayzy\nBooking app").unwrap();
        std::fs::write(d.join("src/a.tsx"), "").unwrap();
        std::fs::write(d.join("src/b.ts"), "").unwrap();
        std::fs::write(d.join("node_modules/x/i.js"), "").unwrap();
        let p = project_info(&d);
        assert_eq!(p.languages, vec![("TypeScript".to_string(), 2)], "node_modules skipped");
        assert_eq!(p.scripts.len(), 2);
        let t = describe_project("stayzy", &p);
        assert!(t.contains("TypeScript (2)") && t.contains("README: \"Stayzy\""), "{t}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
