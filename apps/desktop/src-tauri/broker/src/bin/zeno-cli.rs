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
        "zeno-cli <parse|run|t01|inspect|stop-latency> [--grant APP]... [--voice] [--db PATH] [--runs N] [--report PATH] [TEXT]"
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
}

fn parse_args() -> Args {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_else(|| usage());
    let mut a = Args { cmd, grants: vec![], voice: false, db: None, runs: 10, report: None, text: None, quiet: false };
    while let Some(x) = it.next() {
        match x.as_str() {
            "--grant" => a.grants.push(it.next().unwrap_or_else(|| usage())),
            "--voice" => a.voice = true,
            "--quiet" => a.quiet = true,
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
    let sink: zeno_broker::EventSink = Arc::new(move |e: BrokerEvent| {
        if !quiet {
            println!("{}", serde_json::to_string(&e).unwrap_or_default());
        }
    });
    let (np, win) = adapters::platform_adapters();
    let cfg = BrokerConfig { db_path: a.db.clone().map(Into::into) };
    let b = Broker::new(cfg, np, win, adapters::current_session_id(), sink).expect("broker");
    for g in &a.grants {
        b.set_grant("app", g, true).expect("grant");
    }
    b
}

fn main() {
    dpi_aware();
    let a = parse_args();
    let source = if a.voice { Source::Voice } else { Source::Typed };
    match a.cmd.as_str() {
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
        "t01" => t01(&a),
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
        "inspect" => inspect(),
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
