//! AI の仕事。出力が不正なときだけ、理由を添えて 1 回やり直す。
use crate::command::claude_args;
use crate::preflight::with_resolved_path;
use crate::prompt::{AuditInput, audit_prompt, improve_prompt, workflow_prompt};
use crate::runner::{ClaudeConfig, RunError, RunEvent, run_claude};
use crate::schema::{
    AUDIT_SCHEMA, GeneratedWorkflow, IMPROVE_SCHEMA, InvalidOutput, WORKFLOW_SCHEMA, validate_audit,
    validate_improve, validate_workflow,
};
use hc_core::model::{Analysis, Inventory, Kind, ModelChoice, now_secs};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const AUDIT_TIMEOUT: Duration = Duration::from_secs(900);
pub const SHORT_TIMEOUT: Duration = Duration::from_secs(420);

#[allow(clippy::too_many_arguments)]
fn with_retry<T>(
    cfg: &ClaudeConfig,
    repo: &Path,
    schema: &str,
    model: ModelChoice,
    timeout: Duration,
    cancel: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(RunEvent),
    prompt: impl Fn(Option<&str>) -> String,
    validate: impl Fn(&Value) -> Result<T, InvalidOutput>,
) -> Result<T, RunError> {
    let cfg = &with_resolved_path(cfg.clone());
    let mut note: Option<String> = None;
    loop {
        let args = claude_args(&prompt(note.as_deref()), schema, Some(repo), model);
        let raw = run_claude(cfg, args, timeout, cancel.clone(), &mut *on_event)?;
        match validate(&raw) {
            Ok(v) => return Ok(v),
            Err(InvalidOutput(reason)) if note.is_none() => note = Some(reason),
            Err(InvalidOutput(reason)) => {
                return Err(RunError::Failed(format!("出力を検証できませんでした: {reason}")));
            }
        }
    }
}

pub fn audit(
    cfg: &ClaudeConfig,
    input: &AuditInput,
    model: ModelChoice,
    cancel: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(RunEvent),
) -> Result<Analysis, RunError> {
    let mut a = with_retry(
        cfg,
        input.repo,
        AUDIT_SCHEMA,
        model,
        AUDIT_TIMEOUT,
        cancel,
        on_event,
        |note| audit_prompt(input, note),
        validate_audit,
    )?;
    a.proposals.truncate(input.max_proposals.max(1));
    a.model = model;
    a.created_at = now_secs();
    a.head = hc_core::git_head(input.repo);
    Ok(a)
}

pub fn generate_workflow(
    cfg: &ClaudeConfig,
    repo: &Path,
    inv: &Inventory,
    goal: &str,
    model: ModelChoice,
    cancel: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(RunEvent),
) -> Result<GeneratedWorkflow, RunError> {
    with_retry(
        cfg,
        repo,
        WORKFLOW_SCHEMA,
        model,
        SHORT_TIMEOUT,
        cancel,
        on_event,
        |note| workflow_prompt(repo, inv, goal, note),
        validate_workflow,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn improve_file(
    cfg: &ClaudeConfig,
    repo: &Path,
    rel: &str,
    kind: Option<Kind>,
    current: &str,
    instruction: &str,
    model: ModelChoice,
    cancel: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(RunEvent),
) -> Result<(String, String), RunError> {
    with_retry(
        cfg,
        repo,
        IMPROVE_SCHEMA,
        model,
        SHORT_TIMEOUT,
        cancel,
        on_event,
        |note| improve_prompt(repo, rel, kind, current, instruction, note),
        validate_improve,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::testing::fake_claude;
    use hc_core::model::Scores;

    fn input<'a>(repo: &'a Path, inv: &'a Inventory, scores: &'a Scores) -> AuditInput<'a> {
        AuditInput { repo, inventory: inv, findings: &[], baseline: scores, journal: None, max_proposals: 1, focus: None }
    }

    #[test]
    fn audit_retries_once_then_succeeds_and_truncates() {
        let dir = tempfile::tempdir().unwrap();
        let count = dir.path().join("count");
        let good = r#"{"summary":"ok","stack":[],"recurring_tasks":[],"scores":{"context":1,"skills":2,"workflows":3,"feedback":4,"safety":5},"strengths":[],"findings":[],"proposals":[{"title":"a","rationale":"r","axis":"context","path":"AGENTS.md","content":"x","impact":1},{"title":"b","rationale":"r","axis":"skills","path":"CLAUDE.md","content":"y","impact":1}]}"#;
        let script = format!(
            "if [ -f {c} ]; then echo '{{\"type\":\"result\",\"is_error\":false,\"structured_output\":{good}}}'; else touch {c}; echo '{{\"type\":\"result\",\"is_error\":false,\"structured_output\":{{\"summary\":\"\"}}}}'; fi",
            c = count.display()
        );
        let cfg = ClaudeConfig { path_env: Some("/usr/bin:/bin".into()), ..fake_claude(dir.path(), &script) };
        let inv = Inventory::default();
        let scores = Scores::default();
        let a = audit(&cfg, &input(dir.path(), &inv, &scores), ModelChoice::Sonnet, Default::default(), &mut |_| {}).unwrap();
        assert_eq!(a.summary, "ok");
        assert_eq!(a.scores.safety, 5);
        assert_eq!(a.proposals.len(), 1);
        assert_eq!(a.model, ModelChoice::Sonnet);
    }

    #[test]
    fn run_errors_are_not_retried() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = ClaudeConfig { path_env: Some("/usr/bin:/bin".into()), ..fake_claude(dir.path(), "echo x >> runs; exit 2") };
        let r = generate_workflow(&cfg, dir.path(), &Inventory::default(), "goal", ModelChoice::Default, Default::default(), &mut |_| {});
        assert!(matches!(r, Err(RunError::Failed(m)) if !m.contains("検証")));
    }
}
