//! ZENO trusted action broker.
//!
//! Listen -> Resolve -> Authorize -> Act -> Verify.
//!
//! A planner (the deterministic parser here, or an optional schema-constrained
//! model in the sidecar) can only *propose* steps. The broker independently
//! validates every proposal against the versioned tool registry, the consent
//! policy, the live target registry, the plan revision, the deadline and the
//! cancellation state, at the last point before dispatch. Evidence read back
//! from the target decides the outcome; "verified" is only reported on
//! matching evidence.

pub mod actions;
pub mod adapters;
pub mod broker;
pub mod calendar;
pub mod browser;
pub mod cancel;
pub mod clip;
pub mod codefix;
pub mod concepts;
pub mod contracts;
pub mod desktop_exec;
pub mod devtools;
pub mod dialogue;
pub mod email;
pub mod docs;
pub mod everyday;
pub mod files;
pub mod jobs;
pub mod llm;
pub mod local_model;
pub mod fuzzy;
pub mod hardware;
pub mod keys;
pub mod marks;
pub mod nlg;
pub mod nlu;
pub mod ids;
pub mod parser;
pub mod plugins;
pub mod policy;
pub mod proactive;
pub mod reasoning;
pub mod registry;
pub mod romanize;
pub mod reminders;
pub mod schedules;
pub mod store;
pub mod targets;
pub mod task;
pub mod text;
pub mod textedit;
pub mod winselect;

pub use broker::{Broker, BrokerConfig, BrokerEvent, EventSink};
