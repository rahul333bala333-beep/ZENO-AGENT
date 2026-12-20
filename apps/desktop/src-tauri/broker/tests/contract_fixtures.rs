//! The Rust contracts must accept every valid shared fixture and reject the
//! unknown-field fixtures (fail closed). Schema-pattern checks are covered by
//! the TypeScript/ajv suite in packages/contracts.

use std::path::PathBuf;
use zeno_broker::contracts::{Intent, Proposal, StepResult};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/contract/fixtures")
}

fn check<T: serde::de::DeserializeOwned>(prefix: &str) -> usize {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).expect("fixtures dir") {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with(&format!("{prefix}.")) {
            continue;
        }
        let raw = std::fs::read_to_string(&p).unwrap();
        let parsed = serde_json::from_str::<T>(&raw);
        if name.contains(".valid.") {
            assert!(parsed.is_ok(), "{name} should parse: {:?}", parsed.err());
            n += 1;
        } else if name.contains("unknown-field") || name.contains("unknown-status") {
            assert!(parsed.is_err(), "{name} must be rejected");
            n += 1;
        }
    }
    n
}

#[test]
fn proposals() {
    assert!(check::<Proposal>("proposal") >= 3);
}

#[test]
fn step_results() {
    assert!(check::<StepResult>("step-result") >= 4);
}

#[test]
fn intents() {
    assert!(check::<Intent>("intent") >= 3);
}
