//! ZENO interactive desktop test harness (no UI, no AI, no network).
//!
//! Usage (PowerShell, from apps/desktop/src-tauri):
//!   cargo run -p zeno-broker --bin zeno-cli -- parse "Open Notepad and type project review at four"
//!   cargo run -p zeno-broker --bin zeno-cli -- run --grant notepad "Open Notepad and type project review at four"
//!   cargo run -p zeno-broker --bin zeno-cli -- t01 --grant notepad --runs 10 --report ..\..\..\tests\reports\t01.json
//!   cargo run -p zeno-broker --bin zeno-cli -- inspect
//!
//! Every write requires an explicit `--grant notepad` on the command line.
//! The CLI uses an in-memory database unless `--db <path>` is given.

use std::sync::Arc;
use std::time::Instant;
use zeno_broker::adapters;
use zeno_broker::contracts::Source;
use zeno_broker::{Broker, BrokerConfig, BrokerEvent};

fn usage() -> ! {
    eprintln!(
        "zeno-cli <parse|run|session|t01|talk-eval|inspect|windows|probe|stop-latency|db-check|db-restore|db-upgrade-test> [--grant APP]... [--voice] [--db PATH] [--runs N] [--report PATH] [TEXT]"
    );
    std::process::exit(2)
}

struct Args {
    cmd: String,
    grants: Vec<String>,
    voice: bool,
    db: Option<String>,
    runs: usize,
    report: Option<String>,
    text: Option<String>,
    quiet: bool,
    scopes: Vec<String>,
    prefs: Vec<String>,
    /// Test harness only: answer reviews as the person at the keyboard would
    /// ("yes" or "no"), printed with the review so the run is auditable.
    review: Option<bool>,
}

fn parse_args() -> Args {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_else(|| usage());
    let mut a = Args { cmd, grants: vec![], voice: false, db: None, runs: 10, report: None, text: None, quiet: false, scopes: vec![], prefs: vec![], review: None };
    while let Some(x) = it.next() {
        match x.as_str() {
            "--grant" => a.grants.push(it.next().unwrap_or_else(|| usage())),
            // kind:value, e.g. connector:audio, folder:C:\path, site:example.com
            "--allow" => a.scopes.push(it.next().unwrap_or_else(|| usage())),
            "--pref" => a.prefs.push(it.next().unwrap_or_else(|| usage())),
            "--voice" => a.voice = true,
            "--quiet" => a.quiet = true,
            "--review" => a.review = Some(it.next().map(|v| v == "yes").unwrap_or_else(|| usage())),
            "--db" => a.db = Some(it.next().unwrap_or_else(|| usage())),
            "--runs" => a.runs = it.next().and_then(|n| n.parse().ok()).unwrap_or_else(|| usage()),
            "--report" => a.report = Some(it.next().unwrap_or_else(|| usage())),
            _ => a.text = Some(x),
        }
    }
    a
}

#[cfg(windows)]
fn dpi_aware() {
    use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}
#[cfg(not(windows))]
fn dpi_aware() {}

fn make_broker(a: &Args) -> Arc<Broker> {
    let quiet = a.quiet;
    let answer = a.review;
    let me: Arc<std::sync::OnceLock<std::sync::Weak<Broker>>> = Arc::new(std::sync::OnceLock::new());
    let me2 = me.clone();
    let sink: zeno_broker::EventSink = Arc::new(move |e: BrokerEvent| {
        if !quiet {
            println!("{}", serde_json::to_string(&e).unwrap_or_default());
        }
        if let (Some(yes), BrokerEvent::Review { review_id, title, details, .. }) = (answer, &e) {
            println!("REVIEW {title} -> {}\n  {}", if yes { "approved" } else { "denied" }, details.join("\n  "));
            let (id, w) = (review_id.clone(), me2.get().cloned());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(150));
                if let Some(b) = w.and_then(|w| w.upgrade()) {
                    let _ = b.resolve_review(&id, yes);
                }
            });
        }
    });
    let (np, win) = adapters::platform_adapters();
    let cfg = BrokerConfig { db_path: a.db.clone().map(Into::into) };
    let b = Broker::new_with_desktop(cfg, np, win, adapters::platform_desktop(), adapters::current_session_id(), sink).expect("broker");
    let _ = me.set(Arc::downgrade(&b));
    // ZENO's automation browser (the assistant venv's Playwright on Edge).
    let py = std::env::var_os("ZENO_ASSISTANT_PYTHON").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../workers/assistant/.venv/Scripts/python.exe"));
    if py.exists() {
        let cwd = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../workers/assistant");
        let profile = a.db.as_ref().and_then(|d| std::path::Path::new(d).parent().map(|p| p.join("browser-profile"))).unwrap_or_else(|| std::env::temp_dir().join("zeno-cli-browser-profile"));
        let w = zeno_broker::browser::Worker::new(py, vec!["-m".into(), "zeno_assistant.browser".into()], cwd, profile);
        b.set_browser(Some(w.as_fn()));
    }
    // The conversation model, exactly as the app sets it up (local only here).
    let chat = zeno_broker::llm::chat_fn(Arc::new(|_: &str| None));
    b.set_planner(Some(zeno_broker::reasoning::planner_from_chat(chat.clone())));
    b.set_chat(Some(chat));
    // Apps on this PC's Start menu (so discovered apps can be granted/run).
    b.refresh_apps();
    for g in &a.grants {
        b.set_grant("app", g, true).expect("grant");
    }
    for p in &a.prefs {
        let (k, v) = p.split_once('=').unwrap_or_else(|| usage());
        b.set_preference(k, v).expect("preference");
    }
    for sc in &a.scopes {
        let (k, v) = sc.split_once(':').unwrap_or_else(|| usage());
        b.set_grant(k, v, true).expect("grant");
    }
    b
}

fn main() {
    dpi_aware();
    let a = parse_args();
    let source = if a.voice { Source::Voice } else { Source::Typed };
    match a.cmd.as_str() {
        // Start-menu apps on this PC as ZENO sees them, with the Everyday plan.
        "apps" => {
            let b = make_broker(&a);
            let t0 = Instant::now();
            let n = b.refresh_apps();
            let ms = t0.elapsed().as_millis();
            let cat = b.app_catalog();
            let plan = b.everyday_plan();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "discovered": n, "refresh_ms": ms, "catalog_size": cat.len(),
                    "everyday_apps": plan.apps.len(), "sensitive_skipped": plan.sensitive_skipped, "folders": plan.folders,
                    "catalog": cat,
                }))
                .unwrap()
            );
        }
        // Plugins from <db folder>/plugins with their health.
        "plugins" => {
            let b = make_broker(&a);
            println!("{}", serde_json::to_string_pretty(&b.list_plugins()).unwrap());
        }
        // This PC's hardware and what ZENO would install/use on it.
        "profile" => {
            let t0 = Instant::now();
            let h = zeno_broker::hardware::detect();
            let ms = t0.elapsed().as_millis();
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({"hardware": h, "detect_ms": ms, "recommendation": zeno_broker::hardware::recommend(&h, true)})).unwrap());
        }
        "parse" => {
            let t = a.text.clone().unwrap_or_else(|| usage());
            let i = zeno_broker::parser::parse(&t, source);
            println!("{}", serde_json::to_string_pretty(&i).unwrap());
        }
        "run" => {
            let t = a.text.clone().unwrap_or_else(|| usage());
            let b = make_broker(&a);
            let o = b.handle(&t, source);
            println!("{}", serde_json::to_string_pretty(&o).unwrap());
            if o.label != Some("Verified") && o.task_id.is_some() {
                std::process::exit(1);
            }
        }
        "session" => {
            // One command per stdin line, same broker (follow-ups, undo, results).
            let b = make_broker(&a);
            use std::io::BufRead;
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                // Harness: "!wait 3" lets background watchers/schedules run;
                // "!notices" prints the newest notifications.
                if let Some(n) = t.strip_prefix("!wait ") {
                    std::thread::sleep(std::time::Duration::from_secs_f64(n.trim().parse().unwrap_or(1.0)));
                    continue;
                }
                // "!alerts {json}": thresholds, as the notification page sets them.
                if let Some(j) = t.strip_prefix("!alerts ") {
                    println!("ALERTS {:?}", b.set_alert_config(&serde_json::from_str(j).expect("alert config")).map(|_| "saved"));
                    continue;
                }
                if t == "!notices" {
                    for n in b.notifications(5) {
                        println!("NOTICE {}: {}", n.title, n.body);
                    }
                    continue;
                }
                let o = b.handle(t, source);
                println!(">>> {t}\n<<< [{}] {} (ack {} ms, total {} ms)", o.label.unwrap_or("-"), o.reply, o.ack_ms.unwrap_or(0), o.duration_ms);
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        }
        "t01" => t01(&a),
        "talk-eval" => talk_eval(&a),
        "stop-latency" => {
            let b = make_broker(&a);
            let mut samples = vec![];
            for _ in 0..100 {
                let t0 = Instant::now();
                let r = b.stop_all();
                samples.push((t0.elapsed().as_micros(), r.broker_cancel_us));
            }
            samples.sort();
            let p95 = samples[94].0;
            println!("{{\"stop_calls\":100,\"p50_us\":{},\"p95_us\":{}}}", samples[49].0, p95);
        }
        "stop-inflight" => {
            // SOP p. 14: stop recognition -> broker cancellation, measured on
            // real work: a running 30 s diagnostics job (real adapter) is
            // stopped and the time until the job reports "cancelled" is taken.
            use std::sync::mpsc;
            let (tx, rx) = mpsc::channel::<(String, Instant)>();
            let tx = parking_lot::Mutex::new(tx);
            let sink: zeno_broker::EventSink = Arc::new(move |e: BrokerEvent| {
                if let BrokerEvent::Job { state, .. } = &e {
                    let _ = tx.lock().send((state.clone(), Instant::now()));
                }
            });
            let (np, win) = adapters::platform_adapters();
            let b = Broker::new_with_desktop(BrokerConfig::default(), np, win, adapters::platform_desktop(), adapters::current_session_id(), sink).expect("broker");
            b.set_grant("connector", "system", true).expect("grant");
            let mut samples: Vec<u128> = Vec::new();
            let mut worker: Vec<u128> = Vec::new();
            for _ in 0..a.runs.max(1) {
                let o = b.handle("why is my pc slow", Source::Typed);
                assert!(o.reply.contains("30 seconds"), "{}", o.reply);
                // Wait for "running", then let it work for a moment.
                while let Ok((s, _)) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
                    if s == "running" {
                        break;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(700));
                let t0 = Instant::now();
                let r = b.stop_all();
                let mut done = None;
                while let Ok((s, at)) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
                    if s == "cancelled" {
                        done = Some(at.duration_since(t0).as_micros());
                        break;
                    }
                }
                let us = done.expect("job did not report cancelled within 5 s");
                // The measuring thread's own acknowledgement (it polls the token).
                let mut ack = None;
                while let Ok((s, at)) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
                    if s == "cancelled" {
                        ack = Some(at.duration_since(t0).as_micros());
                        break;
                    }
                }
                let ack = ack.unwrap_or(u128::MAX);
                eprintln!("stop_all {} us, broker cancelled after {} us, worker stopped after {} us", r.broker_cancel_us, us, ack);
                samples.push(us);
                worker.push(ack);
            }
            worker.sort();
            let w = |q: f64| worker[((worker.len() as f64 * q).ceil() as usize).clamp(1, worker.len()) - 1];
            println!("{{\"worker_median_us\":{},\"worker_p95_us\":{},\"worker_max_us\":{}}}", w(0.5), w(0.95), worker[worker.len() - 1]);
            samples.sort();
            let p = |q: f64| samples[((samples.len() as f64 * q).ceil() as usize).clamp(1, samples.len()) - 1];
            println!("{{\"runs\":{},\"median_us\":{},\"p95_us\":{},\"max_us\":{}}}", samples.len(), p(0.5), p(0.95), samples[samples.len() - 1]);
        }
        // Read-only: integrity, schema and rows of a database or backup file.
        "db-check" => {
            let p = a.text.clone().unwrap_or_else(|| usage());
            let path = std::path::Path::new(&p);
            let info = zeno_broker::store::inspect_backup(path);
            let wal = std::fs::metadata(format!("{p}-wal")).map(|m| m.len()).unwrap_or(0);
            let main = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "file": info, "main_bytes": main, "wal_bytes": wal,
                    "risk": if main <= 4096 && wal > 0 { "all data is only in the WAL; keep zeno.db and zeno.db-wal together" } else { "none" },
                    "backups": zeno_broker::store::list_backups(path),
                }))
                .unwrap()
            );
        }
        // Restore a backup in place of --db (ZENO must be closed). The current
        // files are moved aside, never deleted.
        "db-restore" => {
            let from = a.text.clone().unwrap_or_else(|| usage());
            let db = a.db.clone().unwrap_or_else(|| usage());
            match zeno_broker::store::restore_backup(std::path::Path::new(&db), std::path::Path::new(&from)) {
                Ok(moved) => println!("{}", serde_json::json!({"ok": true, "restored": from, "moved_aside": moved})),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1)
                }
            }
        }
        "db-upgrade-test" => {
            let p = a.text.clone().unwrap_or_else(|| usage());
            match zeno_broker::store::upgrade_copy_report(std::path::Path::new(&p)) {
                Ok(r) => println!("{}", serde_json::to_string_pretty(&r).unwrap()),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1)
                }
            }
        }
        "route" => {
            let t = a.text.clone().unwrap_or_else(|| usage());
            let pre = zeno_broker::dialogue::classify_pre(&t);
            let strict = zeno_broker::parser::parse(&t, source);
            let canon = zeno_broker::concepts::canonical(&t);
            let canon_kind = canon.as_ref().map(|c| zeno_broker::parser::parse(c, source));
            let post = zeno_broker::dialogue::classify_post(&t);
            println!("{}", serde_json::json!({
                "pre": format!("{pre:?}"), "strict": strict.kind, "strict_actions": strict.actions,
                "canonical": canon, "canonical_kind": canon_kind.as_ref().map(|i| i.kind), "canonical_actions": canon_kind.and_then(|i| i.actions),
                "post": format!("{post:?}"), "lang": zeno_broker::concepts::spoken_language(&t).code(),
            }));
        }
        "inspect" => inspect(),
        "windows" => windows(a.runs),
        "probe" => probe(a.text.as_deref().unwrap_or("all")),
        _ => usage(),
    }
}

#[cfg(windows)]
fn inspect() {
    use zeno_broker::adapters::windows_notepad::{inspect, notepad_windows};
    let wins = notepad_windows();
    if wins.is_empty() {
        println!("no visible Notepad windows");
    }
    for w in wins {
        for line in inspect(w) {
            println!("{line}");
        }
        println!("----");
    }
}
#[cfg(not(windows))]
fn inspect() {
    println!("inspect is Windows-only");
}

/// Every visible top-level window with the reason it can or can't be "this",
/// then what "this" resolves to. With --runs N, watch the foreground for N
/// seconds first so the tracker has history (switch windows meanwhile).
#[cfg(windows)]
fn windows(watch_s: usize) {
    use zeno_broker::adapters::desktop::{DesktopAdapter, ThisWindow};
    use zeno_broker::adapters::windows_desktop::{explain_windows, start_foreground_tracker, WinDesktop};
    dpi_aware();
    start_foreground_tracker();
    if watch_s > 0 && watch_s != 10 {
        eprintln!("watching the foreground for {watch_s} s...");
        std::thread::sleep(std::time::Duration::from_secs(watch_s as u64));
    } else {
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
    let (list, remembered) = explain_windows();
    for (c, x) in &list {
        let r = format!("{}x{}", c.rect.right - c.rect.left, c.rect.bottom - c.rect.top);
        println!(
            "{:<12} {:<28} {:<26} {:<34} {:>9} {}{}",
            x.map(|e| format!("{e:?}")).unwrap_or_else(|| "ELIGIBLE".into()),
            c.exe.chars().take(28).collect::<String>(),
            c.class.chars().take(26).collect::<String>(),
            c.title.chars().take(34).collect::<String>(),
            r,
            if c.topmost { "topmost " } else { "" },
            if c.zeno { "zeno" } else { "" }
        );
    }
    println!("remembered foreground: {remembered:?}");
    match WinDesktop.this_window(std::process::id()) {
        ThisWindow::One(w) => println!("\"this\" = {} [{}] \"{}\"", w.identity.app, w.exe, w.title),
        ThisWindow::Ambiguous(ws) => println!("\"this\" is ambiguous: {:?}", ws.iter().map(|w| w.title.clone()).collect::<Vec<_>>()),
        ThisWindow::None => println!("\"this\" = none"),
    }
}
#[cfg(not(windows))]
fn windows(_: usize) {
    println!("windows is Windows-only");
}

/// T01: repeat the Notepad task, record each run.
fn t01(a: &Args) {
    let phrase = a.text.clone().unwrap_or_else(|| "Open Notepad and type project review at four".into());
    let source = if a.voice { Source::Voice } else { Source::Typed };
    let b = make_broker(a);
    let mut rows = vec![];
    let mut pass = 0;
    for i in 0..a.runs {
        let o = b.handle(&phrase, source);
        let ok = o.label == Some("Verified");
        if ok {
            pass += 1;
        }
        eprintln!("run {:>2}: {:<10} {:>5} ms  {}", i + 1, o.label.unwrap_or("-"), o.duration_ms, o.reply);
        rows.push(serde_json::json!({
            "run": i + 1, "label": o.label, "state": o.state, "ack_ms": o.ack_ms,
            "duration_ms": o.duration_ms, "reply": o.reply, "task_id": o.task_id
        }));
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    let mut durs: Vec<u128> = rows.iter().filter_map(|r| r["duration_ms"].as_u64().map(|x| x as u128)).collect();
    durs.sort();
    let median = durs.get(durs.len() / 2).copied().unwrap_or(0);
    let p95 = durs.get(((durs.len() as f64) * 0.95).ceil() as usize - 1).copied().unwrap_or(0);
    let report = serde_json::json!({
        "test": "T01", "phrase": phrase, "source": if a.voice {"voice"} else {"typed"},
        "runs": a.runs, "passed": pass, "median_ms": median, "p95_ms": p95,
        "os": std::env::consts::OS, "results": rows,
        "note": "Each run must create one fresh note, type the phrase once, verify it and leave it unsaved."
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    if let Some(p) = &a.report {
        if let Some(dir) = std::path::Path::new(p).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(p, serde_json::to_string_pretty(&report).unwrap()).expect("write report");
    }
    if pass != a.runs {
        std::process::exit(1);
    }
}

/// Real-model conversation checks (fixtures/conversation/eval.json): the
/// broker's own path, a fresh conversation per dialogue. Prints each answer
/// so a person can judge what the automatic checks can't.
fn talk_eval(a: &Args) {
    use parking_lot::Mutex;
    let file = a.text.clone().unwrap_or_else(|| usage());
    let fx: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("fixture")).expect("json");
    let only = std::env::var("ZENO_EVAL_ONLY").unwrap_or_default();
    let first: Arc<Mutex<Option<Instant>>> = Default::default();
    let f2 = first.clone();
    let mk = |f: Arc<Mutex<Option<Instant>>>| {
        let sink: zeno_broker::EventSink = Arc::new(move |e: BrokerEvent| {
            if matches!(e, BrokerEvent::ReplyChunk { .. }) {
                f.lock().get_or_insert_with(Instant::now);
            }
        });
        let b = Broker::new_with_desktop(BrokerConfig::default(), Arc::new(adapters::Unsupported), Arc::new(adapters::Unsupported), Arc::new(adapters::desktop::NoDesktop), 1, sink).expect("broker");
        let chat = zeno_broker::llm::chat_fn(Arc::new(|_: &str| None));
        b.set_planner(Some(zeno_broker::reasoning::planner_from_chat(chat.clone())));
        b.set_chat(Some(chat));
        for p in &a.prefs {
            let (k, v) = p.split_once('=').unwrap_or_else(|| usage());
            b.set_preference(k, v).expect("preference");
        }
        b
    };
    let list = |v: &serde_json::Value| -> Vec<String> { v.as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(|s| s.to_lowercase())).collect()).unwrap_or_default() };
    let (mut pass, mut total, mut firsts, mut fulls, mut rows) = (0, 0, vec![], vec![], vec![]);
    for d in fx["dialogues"].as_array().into_iter().flatten().filter(|d| only.is_empty() || d["id"].as_str().unwrap_or("").contains(&only)) {
        let b = mk(f2.clone());
        println!("\n## {}", d["id"].as_str().unwrap_or("?"));
        for t in d["turns"].as_array().into_iter().flatten() {
            let say = t["say"].as_str().unwrap_or("");
            *first.lock() = None;
            let t0 = Instant::now();
            let o = b.handle(say, Source::Typed);
            let full = t0.elapsed().as_millis();
            let ttft = first.lock().map(|x| x.duration_since(t0).as_millis());
            let r = o.reply.to_lowercase();
            let tamil = o.reply.chars().filter(|c| ('\u{0B80}'..='\u{0BFF}').contains(c)).count();
            let latin = o.reply.chars().filter(|c| c.is_ascii_alphabetic()).count();
            let foreign = o.reply.chars().any(|c| ('\u{3040}'..='\u{9FFF}').contains(&c) || ('\u{0900}'..='\u{0B7F}').contains(&c) || ('\u{0400}'..='\u{04FF}').contains(&c) || ('\u{0C00}'..='\u{0D7F}').contains(&c));
            let mut bad = vec![];
            match t["lang"].as_str() {
                Some("ta") if tamil <= latin => bad.push("not in Tamil".to_string()),
                Some("en") if tamil > 0 => bad.push("not in English".into()),
                Some("tl") if tamil > latin / 4 || zeno_broker::concepts::spoken_language(&o.reply) != zeno_broker::concepts::SpokenLang::Tanglish => bad.push("not in Tanglish".into()),
                _ => {}
            }
            if foreign {
                bad.push("other script mixed in".into());
            }
            let any = list(&t["any"]);
            if !any.is_empty() && !any.iter().any(|w| r.contains(w.as_str())) {
                bad.push(format!("none of {any:?}"));
            }
            bad.extend(list(&t["none"]).into_iter().filter(|w| r.contains(w.as_str())).map(|w| format!("says {w:?}")));
            if o.task_id.is_some() || r.is_empty() {
                bad.push("no conversational answer".into());
            }
            total += 1;
            pass += bad.is_empty() as usize;
            if let Some(f) = ttft {
                firsts.push(f);
                fulls.push(full);
            }
            println!("> {say}\n< {}\n  [{}] first words {} ms, all {full} ms", o.reply, if bad.is_empty() { "ok".into() } else { bad.join("; ") }, ttft.map(|f| f.to_string()).unwrap_or("-".into()));
            rows.push(serde_json::json!({"dialogue": d["id"], "say": say, "reply": o.reply, "problems": bad, "first_ms": ttft, "full_ms": full}));
        }
    }
    // Free wording that must become a ZENO command (parsed and checked; this
    // harness has no desktop, so nothing can happen).
    for t in fx["commands"].as_array().into_iter().flatten().filter(|_| only.is_empty() || only == "commands") {
        let b = mk(f2.clone());
        let say = t["say"].as_str().unwrap_or("");
        let t0 = Instant::now();
        let o = b.handle(say, Source::Typed);
        let did = b.list_tasks(1).first().map(|t| t.summary.clone()).unwrap_or_default();
        let ok = list(&t["any"]).iter().any(|w| did.to_lowercase().contains(w.as_str()));
        total += 1;
        pass += ok as usize;
        println!("$ {say}\n  -> {did:?} [{}] {} ms ({})", if ok { "ok" } else { "wrong" }, t0.elapsed().as_millis(), o.reply);
        rows.push(serde_json::json!({"command": say, "understood": did, "ok": ok, "full_ms": t0.elapsed().as_millis()}));
    }
    firsts.sort();
    fulls.sort();
    let q = |v: &Vec<u128>, p: f64| v.get(((v.len() as f64 * p).ceil() as usize).saturating_sub(1)).copied().unwrap_or(0);
    let sum = serde_json::json!({"prefs": a.prefs, "passed": pass, "total": total, "first_words_ms": {"median": q(&firsts, 0.5), "p95": q(&firsts, 0.95)}, "whole_answer_ms": {"median": q(&fulls, 0.5), "p95": q(&fulls, 0.95)}});
    println!("\n{sum}");
    if let Some(p) = &a.report {
        std::fs::write(p, serde_json::to_string_pretty(&serde_json::json!({"summary": sum, "answers": rows})).unwrap()).expect("report");
    }
}

/// Read-only live probes of the desktop adapter (no writes).
fn probe(what: &str) {
    use zeno_broker::cancel::CancelToken;
    let d = adapters::platform_desktop();
    let show = |label: &str, v: serde_json::Value| println!("{label}: {v}");
    let all = what == "all";
    if all || what == "fg" {
        show("foreground", serde_json::to_value(d.foreground()).unwrap());
    }
    if all || what == "apps" {
        for app in adapters::desktop::catalog() {
            let installed = app.shell_id().is_some() || app.exe_paths().iter().any(|p| p.is_file());
            let wins: Vec<String> = d.windows_of(&app).into_iter().map(|w| w.title).collect();
            println!("app {:<12} installed={installed} windows={wins:?}", app.id);
        }
    }
    if all || what == "audio" {
        show("audio", d.audio().map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
    }
    // Sets the output that is already the default: exercises the real switch
    // call without changing what the user hears.
    if what == "audio-output" {
        let now = d.audio_outputs();
        show("outputs", now.as_ref().map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
        if let Some(cur) = now.ok().and_then(|v| v.into_iter().find(|o| o.default)) {
            show("set the current one again", d.set_audio_output(&cur.id).map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
        }
    }
    if all || what == "media" {
        show("media", d.media().map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
    }
    if all || what == "brightness" {
        show("brightness", d.brightness().map(|a| a.into()).unwrap_or_else(|e| e.to_string().into()));
    }
    if all || what == "devices" {
        let t0 = Instant::now();
        show("devices", d.devices().map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
        println!("devices read in {} ms", t0.elapsed().as_millis());
        show("power_plans", d.power_plans().map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
        show("unsaved", serde_json::to_value(d.unsaved_windows()).unwrap());
        show("hung", serde_json::to_value(d.hung_windows()).unwrap());
    }
    if all || what == "sys" {
        show("system", d.system_snapshot(1500, &CancelToken::detached()).map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
    }
    if what == "describe" || what == "ocr" {
        let Some(fg) = d.foreground() else { return };
        if what == "describe" {
            show("screen", d.describe(&fg.identity).map(|a| serde_json::to_value(a).unwrap()).unwrap_or_else(|e| e.to_string().into()));
        } else {
            show("ocr", d.ocr(&fg.identity).map(|t| t.into()).unwrap_or_else(|e| e.to_string().into()));
        }
    }
}
