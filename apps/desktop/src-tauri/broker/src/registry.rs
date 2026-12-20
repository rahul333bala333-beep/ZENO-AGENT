//! Versioned tool registry. Each entry declares its allowed arguments, target
//! resolver, risk, required scope, timeout, possible effects, evidence reader
//! and optional rollback. Unknown tools and unknown fields fail closed.

use crate::contracts::{ErrorCode, Proposal, SCHEMA_VERSION};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub const REGISTRY_VERSION: &str = "1.0.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Run automatically on a clear request inside a grant.
    ActWithinGrant,
    /// Overwrite, delete, move, settings, install, run code, submit, send,
    /// restart: requires a trusted local review. Voice alone cannot approve.
    ReviewLocally,
    /// Passwords, codes, payments, elevation, protected apps.
    HandBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArgKind {
    String { max_len: usize },
    Bool,
    Enum { values: Vec<&'static str> },
}

#[derive(Debug, Clone, Serialize)]
pub struct ArgSpec {
    pub name: &'static str,
    pub kind: ArgKind,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetResolver {
    /// The tool creates its own target and mints a new reference.
    CreatesTarget,
    /// Requires a live editor reference from the target registry.
    EditorRef,
    /// Requires a live top-level window reference.
    WindowRef,
    /// Requires an approved project alias resolved in a granted folder.
    ProjectAlias,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Scope {
    App(String),
    Folder(String),
    Site(String),
    Connector(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    LaunchesProcess,
    CreatesWindow,
    ModifiesUnsavedDocument,
    MovesWindow,
    ReadsDocument,
    RunsProjectCode,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub version: &'static str,
    pub args: Vec<ArgSpec>,
    pub target: TargetResolver,
    pub risk: Risk,
    pub scope: Scope,
    pub timeout_ms: u64,
    pub effects: Vec<Effect>,
    pub evidence: &'static str,
    pub rollback: Option<&'static str>,
    /// False when the registry knows the tool but this build has no
    /// qualified adapter: the broker refuses it with a manual route.
    pub adapter_available: bool,
}

#[derive(Debug, Clone)]
pub struct Registry {
    tools: BTreeMap<&'static str, ToolSpec>,
}

fn s(max_len: usize) -> ArgKind {
    ArgKind::String { max_len }
}

impl Registry {
    pub fn v1() -> Self {
        let notepad = || Scope::App("notepad".into());
        let specs = vec![
            ToolSpec {
                name: "notepad.open_new_document",
                version: "1.0.0",
                args: vec![],
                target: TargetResolver::CreatesTarget,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 10_000,
                effects: vec![Effect::LaunchesProcess, Effect::CreatesWindow],
                evidence: "uia: new top-level window not present before launch; editor empty; editor focused",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.insert_literal_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 5_000,
                effects: vec![Effect::ModifiesUnsavedDocument],
                evidence: "uia: TextPattern/ValuePattern read-back compared exactly",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.verify_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::ReadsDocument],
                evidence: "uia: read-back compared exactly",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.append_literal_text",
                version: "1.0.0",
                args: vec![ArgSpec { name: "text", kind: s(10_000), required: true }],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 5_000,
                effects: vec![Effect::ModifiesUnsavedDocument],
                evidence: "uia: document equals the last verified text before the write; read-back equals it plus the new text",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "notepad.check_unsaved",
                version: "1.0.0",
                args: vec![],
                target: TargetResolver::EditorRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::ReadsDocument],
                evidence: "uia/win32: document is untitled (no backing file) and window still open",
                rollback: None,
                adapter_available: true,
            },
            ToolSpec {
                name: "window.snap",
                version: "1.0.0",
                args: vec![ArgSpec {
                    name: "direction",
                    kind: ArgKind::Enum { values: vec!["left", "right"] },
                    required: true,
                }],
                target: TargetResolver::WindowRef,
                risk: Risk::ActWithinGrant,
                scope: notepad(),
                timeout_ms: 3_000,
                effects: vec![Effect::MovesWindow],
                evidence: "win32: DWM extended frame bounds match the requested half of the monitor work area",
                rollback: Some("restore previous window bounds if the window has not moved since"),
                adapter_available: true,
            },
            ToolSpec {
                name: "project.run_script",
                version: "1.0.0",
                args: vec![ArgSpec { name: "script", kind: s(128), required: true }],
                target: TargetResolver::ProjectAlias,
                risk: Risk::ReviewLocally,
                scope: Scope::Folder("<approved project folder>".into()),
                timeout_ms: 600_000,
                effects: vec![Effect::RunsProjectCode, Effect::LaunchesProcess],
                evidence: "tracked child process + expected local address responds with project marker",
                rollback: Some("stop only the process ZENO started"),
                adapter_available: false,
            },
        ];
        let mut tools = BTreeMap::new();
        for t in specs {
            tools.insert(t.name, t);
        }
        Registry { tools }
    }

    pub fn get(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.get(name)
    }

    pub fn list(&self) -> impl Iterator<Item = &ToolSpec> {
        self.tools.values()
    }

    /// Validate a proposal's shape against the registry. Does not authorise.
    pub fn validate(&self, p: &Proposal) -> Result<&ToolSpec, (ErrorCode, String)> {
        if p.schema_version != SCHEMA_VERSION {
            return Err((ErrorCode::InvalidArgument, format!("unsupported schema_version {}", p.schema_version)));
        }
        let spec = self
            .tools
            .get(p.tool.as_str())
            .ok_or((ErrorCode::UnknownTool, format!("unknown tool '{}'", p.tool)))?;
        for key in p.args.keys() {
            if !spec.args.iter().any(|a| a.name == key) {
                return Err((ErrorCode::UnknownField, format!("unknown argument '{key}' for {}", spec.name)));
            }
        }
        for a in &spec.args {
            match (p.args.get(a.name), a.required) {
                (None, true) => {
                    return Err((ErrorCode::InvalidArgument, format!("missing argument '{}'", a.name)))
                }
                (None, false) => {}
                (Some(v), _) => check_arg(a, v)?,
            }
        }
        match spec.target {
            TargetResolver::CreatesTarget => {
                if p.target_ref.is_some() {
                    return Err((ErrorCode::InvalidArgument, "this tool creates its own target".into()));
                }
            }
            _ => {
                if p.target_ref.is_none() {
                    return Err((ErrorCode::TargetStale, "a live target reference is required".into()));
                }
            }
        }
        Ok(spec)
    }
}

fn check_arg(a: &ArgSpec, v: &Value) -> Result<(), (ErrorCode, String)> {
    let bad = |m: &str| Err((ErrorCode::InvalidArgument, format!("argument '{}' {m}", a.name)));
    match &a.kind {
        ArgKind::String { max_len } => match v.as_str() {
            Some(s) if s.chars().count() <= *max_len => Ok(()),
            Some(_) => bad("is too long"),
            None => bad("must be a string"),
        },
        ArgKind::Bool => {
            if v.is_boolean() {
                Ok(())
            } else {
                bad("must be a boolean")
            }
        }
        ArgKind::Enum { values } => match v.as_str() {
            Some(s) if values.contains(&s) => Ok(()),
            _ => bad("is not an allowed value"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::Expected;
    use crate::ids;
    use serde_json::json;

    fn prop(tool: &str, args: Value, target: Option<String>) -> Proposal {
        Proposal {
            schema_version: SCHEMA_VERSION.into(),
            task_id: ids::task_id(),
            turn_id: ids::turn_id(),
            revision: 1,
            step_id: ids::step_id(),
            depends_on: vec![],
            tool: tool.into(),
            target_ref: target,
            args: args.as_object().cloned().unwrap_or_default(),
            expected: Expected::default(),
            deadline: ids::now_rfc3339(),
        }
    }

    #[test]
    fn unknown_tool_fails_closed() {
        let r = Registry::v1();
        let e = r.validate(&prop("shell.exec", json!({}), None)).unwrap_err();
        assert_eq!(e.0, ErrorCode::UnknownTool);
    }

    #[test]
    fn unknown_field_fails_closed() {
        let r = Registry::v1();
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text":"a","cmd":"x"}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::UnknownField);
    }

    #[test]
    fn arg_types_checked() {
        let r = Registry::v1();
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text": 5}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
        let e = r
            .validate(&prop("window.snap", json!({"direction":"up"}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
        let long = "x".repeat(10_001);
        let e = r
            .validate(&prop("notepad.insert_literal_text", json!({"text": long}), Some(ids::target_ref())))
            .unwrap_err();
        assert_eq!(e.0, ErrorCode::InvalidArgument);
    }

    #[test]
    fn target_requirements() {
        let r = Registry::v1();
        assert_eq!(
            r.validate(&prop("notepad.verify_text", json!({"text":"a"}), None)).unwrap_err().0,
            ErrorCode::TargetStale
        );
        assert!(r.validate(&prop("notepad.open_new_document", json!({}), None)).is_ok());
        assert!(r
            .validate(&prop("notepad.open_new_document", json!({}), Some(ids::target_ref())))
            .is_err());
    }

    #[test]
    fn project_run_requires_local_review() {
        let r = Registry::v1();
        assert_eq!(r.get("project.run_script").unwrap().risk, Risk::ReviewLocally);
    }

    #[test]
    fn unknown_proposal_fields_rejected_by_serde() {
        let v = json!({
            "schema_version":"1.0.0","task_id":ids::task_id(),"turn_id":ids::turn_id(),"revision":1,
            "step_id":ids::step_id(),"depends_on":[],"tool":"notepad.open_new_document","target_ref":null,
            "args":{},"expected":{},"deadline":ids::now_rfc3339(),"approved":true
        });
        assert!(serde_json::from_value::<Proposal>(v).is_err());
    }
}
