//! ハーネスの単体テストの実行（`hc_core::harness_test` の照合で一致した Hook だけを起動する）。
//!
//! 実際のコマンドを動かすため、利用者が明示的に始めたときだけ呼ぶこと。

use crate::hook_test::{HookTestRequest, run_hook_test_with_locale};
use hc_core::harness_test::{HookExecution, Outcome, TestReport, command_words};
use hc_core::i18n::{Locale, tr_loc, with_locale};
use hc_core::ir::{HookStage, TraceEvent};
use serde_json::Value;
use std::path::Path;
use tokio::sync::broadcast;

/// 指定したケース（省略時は全件）の Hook を順に実行し、合否を決め直す。
pub async fn execute(
    report: &mut TestReport,
    ids: Option<&[String]>,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
    locale: Locale,
) {
    let repo_root = Path::new(&report.repo_root);
    for case in &mut report.cases {
        if !case.needs_execution() || ids.is_some_and(|ids| !ids.contains(&case.id)) {
            continue;
        }
        let given = &case.case.given;
        let payload = given.payload(repo_root).to_string();
        let mut executions = Vec::new();
        for hook in &case.matching.hooks {
            let req = HookTestRequest {
                stage: given.stage,
                command: hook.shell_command.clone(),
                tool_name: given.tool.clone().unwrap_or_default(),
                file_path: given.target.clone().unwrap_or_default(),
                shell_command: given.command.clone().unwrap_or_default(),
                custom_payload_json: Some(payload.clone()),
            };
            let run = run_hook_test_with_locale(repo_root, &req, event_tx, locale).await;
            executions.push(match run {
                Ok(r) => {
                    let stops = matches!(r.outcome, Outcome::Ask | Outcome::Blocked);
                    let (outcome, reason) = if hook.background && stops {
                        let why = tr_loc(
                            locale,
                            "async の Hook は、拒否を返しても操作を止めません",
                            "An async hook cannot stop the action, even when it blocks",
                        );
                        (Outcome::Allowed, why.to_string())
                    } else {
                        (r.outcome, r.outcome_reason)
                    };
                    HookExecution {
                        command: hook.command.clone(),
                        outcome,
                        reason,
                        exit_code: r.exit_code,
                        stdout: r.stdout,
                        stderr: r.stderr,
                        duration_ms: r.run.duration_ms,
                    }
                }
                Err(e) => HookExecution {
                    command: hook.command.clone(),
                    outcome: Outcome::Error,
                    reason: format!("{e:#}"),
                    exit_code: -1,
                    stdout: String::new(),
                    stderr: String::new(),
                    duration_ms: 0,
                },
            });
        }
        case.executions = executions;
        with_locale(locale, || case.judge());
    }
}

/// 終了コードと標準出力の JSON から、Claude Code が操作をどう扱うかを求める。
pub(crate) fn interpret(
    repo_root: &Path,
    command: &str,
    stage: HookStage,
    exit_code: i32,
    stdout: &str,
    stderr: &str,
    locale: Locale,
) -> (Outcome, String) {
    let en = locale.is_en();
    let said = |fallback: &str| {
        let line = stderr.lines().map(str::trim).find(|l| !l.is_empty());
        line.map_or_else(|| fallback.to_string(), String::from)
    };
    let out = stdout.trim();

    // sh や python は、スクリプトが見つからないだけでも exit 2 を返すことがある。拒否と取り違えない
    if exit_code != 0 && out.is_empty() {
        let missing = command_words(command)
            .into_iter()
            .find(|w| w.contains(['/', '.']) && stderr.contains(w.as_str()) && !repo_root.join(w).exists());
        if let Some(path) = missing {
            let reason = if en { format!("{path} does not exist") } else { format!("{path} が見つかりません") };
            return (Outcome::Error, reason);
        }
    }

    let json = (out.starts_with('{') && out.ends_with('}')).then(|| serde_json::from_str::<Value>(out));
    if exit_code == 2 {
        let keeps_going = matches!(stage, HookStage::Stop | HookStage::SubagentStop)
            && matches!(&json, Some(Ok(v)) if v["continue"] == Value::Bool(false));
        return if stage == HookStage::SessionStart || keeps_going {
            let why = tr_loc(locale, "exit 2 ですが、このイベントは止められません", "Exit 2 does not stop this event");
            (Outcome::Allowed, why.into())
        } else {
            (Outcome::Blocked, said("exit 2"))
        };
    }
    match json {
        Some(Ok(v)) => decision(stage, &v, locale),
        Some(Err(e)) => {
            let head = tr_loc(locale, "標準出力の JSON を読めません", "Invalid JSON on stdout");
            (Outcome::Error, format!("{head}: {e}"))
        }
        None if exit_code == 0 => (Outcome::Allowed, "exit 0".into()),
        None => {
            let head = if en {
                format!("Exit {exit_code} is a hook failure, not a block (use exit 2 to block)")
            } else {
                format!("exit {exit_code} は拒否ではなく Hook の失敗として扱われます（拒否するには exit 2）")
            };
            (Outcome::Error, format!("{head}: {}", said("-")))
        }
    }
}

fn decision(stage: HookStage, v: &Value, locale: Locale) -> (Outcome, String) {
    let text = |v: &Value, fallback: &str| v.as_str().unwrap_or(fallback).to_string();
    let specific = &v["hookSpecificOutput"];
    if specific.is_object() && specific["hookEventName"] != stage.as_str() {
        let why = tr_loc(
            locale,
            "hookSpecificOutput の hookEventName がイベント名と一致しないため、出力は無視されます",
            "hookSpecificOutput is ignored because hookEventName does not match the event",
        );
        return (Outcome::Error, why.into());
    }
    if stage == HookStage::PreToolUse {
        if let Some(d) = specific["permissionDecision"].as_str() {
            let outcome = match d {
                "deny" => Outcome::Blocked,
                "ask" => Outcome::Ask,
                "allow" => Outcome::Allowed,
                _ => Outcome::Error,
            };
            let label = format!("permissionDecision: {d}");
            return (outcome, text(&specific["permissionDecisionReason"], &label));
        }
    }
    if stage != HookStage::SessionStart && v["decision"] == "block" {
        return (Outcome::Blocked, text(&v["reason"], "decision: block"));
    }
    (Outcome::Allowed, tr_loc(locale, "拒否の指定なし", "no blocking decision").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::harness_test::{CaseStatus, build_report};
    use std::fs;

    fn judge(stage: HookStage, exit: i32, stdout: &str, stderr: &str) -> Outcome {
        interpret(Path::new("/repo"), "sh hooks/a.sh", stage, exit, stdout, stderr, Locale::Ja).0
    }

    #[test]
    fn 終了コードと_json_を公式の規則で読む() {
        use HookStage::*;
        let pre = |d: &str| {
            format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"{d}"}}}}"#)
        };
        for (stage, exit, out, err, want) in [
            (PreToolUse, 0, "", "", Outcome::Allowed),
            (PreToolUse, 2, "", "だめ", Outcome::Blocked),
            // exit 2 は allow より優先される
            (PreToolUse, 2, pre("allow").as_str(), "", Outcome::Blocked),
            (PreToolUse, 0, pre("deny").as_str(), "", Outcome::Blocked),
            (PreToolUse, 0, pre("ask").as_str(), "", Outcome::Ask),
            (PreToolUse, 0, r#"{"hookSpecificOutput":{"permissionDecision":"deny"}}"#, "", Outcome::Error),
            (PreToolUse, 0, "{ broken }", "", Outcome::Error),
            (PreToolUse, 1, "", "だめ", Outcome::Error),
            (PreToolUse, 2, "", "sh: hooks/a.sh: No such file or directory", Outcome::Error),
            (Stop, 0, r#"{"decision":"block","reason":"x"}"#, "", Outcome::Blocked),
            (Stop, 2, r#"{"continue":false}"#, "", Outcome::Allowed),
            (SessionStart, 2, "", "", Outcome::Allowed),
        ] {
            assert_eq!(judge(stage, exit, out, err), want, "{stage:?} exit {exit} {out} {err}");
        }
    }

    const CASES: &str = r#"
- name: 拒否
  given: { stage: PreToolUse, tool: Write, target: gen/a.sql }
  expect: { hook: guard.sh, result: blocked }
- name: 通過
  given: { stage: PreToolUse, tool: Write, target: src/a.ts }
  expect: { hook: guard.sh, result: allowed }
"#;

    fn repo(hook: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".claude")).unwrap();
        fs::create_dir_all(dir.path().join(".harness/tests")).unwrap();
        fs::write(dir.path().join(".harness/tests/a.yaml"), CASES).unwrap();
        fs::write(dir.path().join("guard.sh"), "touch ran\ncase \"$(cat)\" in *gen/*) echo no >&2; exit 2;; esac\n").unwrap();
        let settings = format!(r#"{{"hooks":{{"PreToolUse":[{{"matcher":"Write","hooks":[{hook}]}}]}}}}"#);
        fs::write(dir.path().join(".claude/settings.json"), settings).unwrap();
        dir
    }

    async fn run(dir: &Path, ids: Option<&[String]>) -> Vec<CaseStatus> {
        let mut r = build_report(dir).unwrap();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        execute(&mut r, ids, None, Locale::Ja).await;
        r.cases.iter().map(|c| c.status).collect()
    }

    #[tokio::test]
    async fn 拒否と通過を実際のスクリプトで確かめる() {
        for hook in [
            r#"{"type":"command","command":"sh guard.sh"}"#,
            r#"{"type":"command","command":"sh \"$CLAUDE_PROJECT_DIR\"/guard.sh"}"#,
            r#"{"type":"command","command":"sh","args":["${CLAUDE_PROJECT_DIR}/guard.sh"]}"#,
        ] {
            let dir = repo(hook);
            assert_eq!(run(dir.path(), None).await, [CaseStatus::Passed, CaseStatus::Passed], "{hook}");
        }
    }

    #[tokio::test]
    async fn 選んだケースだけを実行し_照合だけでは起動しない() {
        let dir = repo(r#"{"type":"command","command":"sh guard.sh"}"#);
        assert_eq!(run(dir.path(), Some(&[])).await, [CaseStatus::NotRun, CaseStatus::NotRun]);
        assert!(!dir.path().join("ran").exists());
        let ids = [".harness/tests/a.yaml#1".to_string()];
        assert_eq!(run(dir.path(), Some(&ids)).await, [CaseStatus::NotRun, CaseStatus::Passed]);
    }

    #[tokio::test]
    async fn 裏で動く_hook_の拒否は通過とみなす() {
        let dir = repo(r#"{"type":"command","command":"sh guard.sh","async":true}"#);
        assert_eq!(run(dir.path(), None).await, [CaseStatus::Failed, CaseStatus::Passed]);
    }

    #[tokio::test]
    async fn スクリプトが無ければ拒否とも通過とも扱わない() {
        let dir = repo(r#"{"type":"command","command":"sh guard.sh"}"#);
        fs::remove_file(dir.path().join("guard.sh")).unwrap();
        assert_eq!(run(dir.path(), None).await, [CaseStatus::Failed, CaseStatus::Failed]);
    }
}
