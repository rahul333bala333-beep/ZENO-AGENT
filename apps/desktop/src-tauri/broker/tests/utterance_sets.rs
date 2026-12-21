//! T03 (text side): the deterministic parser must map every utterance in the
//! shared fixture sets to the expected intent and fields. English, Tanglish
//! and Tamil script are checked independently, with a pass rate per language
//! and per intention (`group`). Audio accuracy per language still needs
//! recorded speech and a bilingual reviewer.
//!
//! `cargo test --test utterance_sets -- --nocapture` prints the rates.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use zeno_broker::contracts::Source;
use zeno_broker::parser::parse;

struct Rates {
    ok: usize,
    n: usize,
    failures: Vec<String>,
}

fn check(it: &Value) -> Result<(), String> {
    let u = it["u"].as_str().unwrap();
    let i = parse(u, Source::Voice);
    let iv = serde_json::to_value(&i).unwrap();
    // Opening an app through the launch intent or a desktop "open" step is
    // the same operation, except Notepad (launch = a new, empty note).
    let same_open = it["kind"] == "app_launch"
        && it["app"] != "notepad"
        && iv["kind"] == "desktop"
        && iv["actions"].as_array().map(|a| a.len()) == Some(1)
        && iv["actions"][0]["action"] == "open_app"
        && iv["actions"][0]["app"] == it["app"];
    if same_open {
        return Ok(());
    }
    let mut good = iv["kind"] == it["kind"];
    for k in ["text", "app", "direction", "control"] {
        if let Some(exp) = it.get(k) {
            good &= iv[k] == *exp;
        }
    }
    let first = &iv["actions"][0];
    if let Some(exp) = it.get("action") {
        good &= first["action"] == *exp;
    }
    if let Some(exp) = it.get("action_app") {
        good &= first["app"] == *exp;
    }
    for k in ["delta", "deep"] {
        if let Some(exp) = it.get(k) {
            good &= first[k] == *exp;
        }
    }
    if good {
        Ok(())
    } else {
        Err(format!("{u:?} [{}] -> kind={} app={} text={} control={} actions={}", it["group"], iv["kind"], iv["app"], iv["text"], iv["control"], iv["actions"]))
    }
}

fn run(file: &str) -> Rates {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../fixtures/utterances").join(file);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let items = v["items"].as_array().unwrap();
    let mut r = Rates { ok: 0, n: items.len(), failures: vec![] };
    let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for it in items {
        let g = it["group"].as_str().unwrap_or("-").to_string();
        let e = groups.entry(g).or_default();
        e.1 += 1;
        match check(it) {
            Ok(()) => {
                r.ok += 1;
                e.0 += 1;
            }
            Err(m) => r.failures.push(m),
        }
    }
    eprintln!("== {file}: {}/{} ({:.1} %)", r.ok, r.n, 100.0 * r.ok as f64 / r.n.max(1) as f64);
    for (g, (ok, n)) in &groups {
        eprintln!("   {g:<24} {ok}/{n}");
    }
    for f in &r.failures {
        eprintln!("   FAIL {f}");
    }
    r
}

#[test]
fn english_set_all_correct() {
    let r = run("en.json");
    assert!(r.n >= 30);
    assert!(r.failures.is_empty());
}

#[test]
fn tamil_english_set_all_correct_text_only() {
    assert!(run("ta-en.json").failures.is_empty());
}

#[test]
fn english_paraphrases() {
    let r = run("en.paraphrase.json");
    assert!(r.n >= 60);
    assert!(r.failures.is_empty());
}

#[test]
fn tanglish_paraphrases() {
    assert!(run("tanglish.json").failures.is_empty());
}

#[test]
fn tamil_script() {
    assert!(run("ta.json").failures.is_empty());
}

#[test]
fn never_acts_on_non_commands() {
    assert!(run("no-command.json").failures.is_empty());
}

/// Held-out phrasings written after the parser changes and not tuned to:
/// the rate is reported as measured. Safety is not negotiable: items that
/// must not act are asserted.
#[test]
fn heldout_rates_reported_and_never_acts() {
    heldout("heldout.json");
    heldout("heldout2.json");
}

fn heldout(file: &str) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../fixtures/utterances").join(file);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let mut by_lang: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut unsafe_hits = vec![];
    for it in v["items"].as_array().unwrap() {
        let lang = it["lang"].as_str().unwrap_or("-").to_string();
        let e = by_lang.entry(lang.clone()).or_default();
        e.1 += 1;
        match check(it) {
            Ok(()) => e.0 += 1,
            Err(m) => {
                eprintln!("   HELD-OUT MISS ({file}) {m}");
                if lang == "any" {
                    unsafe_hits.push(m);
                }
            }
        }
    }
    for (l, (ok, n)) in &by_lang {
        eprintln!("== {file} {l}: {ok}/{n} ({:.1} %)", 100.0 * *ok as f64 / *n as f64);
    }
    assert!(unsafe_hits.is_empty(), "acted on a non-command: {unsafe_hits:?}");
}
