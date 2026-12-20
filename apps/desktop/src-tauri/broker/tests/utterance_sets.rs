//! T03 (text side): the deterministic parser must map every utterance in the
//! shared fixture sets to the expected intent kind and literal fields. Audio
//! accuracy per language still needs recorded speech and a bilingual reviewer.

use serde_json::Value;
use std::path::PathBuf;
use zeno_broker::contracts::Source;
use zeno_broker::parser::parse;

fn run(file: &str) -> (usize, usize) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../fixtures/utterances").join(file);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut ok = 0;
    let items = v["items"].as_array().unwrap();
    for it in items {
        let i = parse(it["u"].as_str().unwrap(), Source::Voice);
        let iv = serde_json::to_value(&i).unwrap();
        let mut good = iv["kind"] == it["kind"];
        for k in ["text", "app", "direction", "control"] {
            if let Some(exp) = it.get(k) {
                good &= iv[k] == *exp;
            }
        }
        if good {
            ok += 1;
        } else {
            eprintln!("MISMATCH {}: got {}", it["u"], iv);
        }
    }
    (ok, items.len())
}

#[test]
fn english_set_all_correct() {
    let (ok, n) = run("en.json");
    assert!(n >= 30);
    assert_eq!(ok, n);
}

#[test]
fn tamil_english_set_all_correct_text_only() {
    let (ok, n) = run("ta-en.json");
    assert_eq!(ok, n);
}
