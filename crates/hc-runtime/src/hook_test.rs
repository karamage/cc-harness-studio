//! フック・テストベンチ実行器（模擬 JSON ペイロードによる決定論的フックの即時検証）。

use anyhow::Result;
use chrono::Utc;
use crate::harness_test::interpret;
use hc_core::harness_test::Outcome;
use hc_core::i18n::{Locale, tr_loc};
use hc_core::ir::{ExecutionRun, ExecutionRunKind, ExecutionStatus, HookStage, TraceEvent};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::broadcast;
use uuid::Uuid;

/// フックテストベンチへの入力リクエスト。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HookTestRequest {
    pub stage: HookStage,
    pub command: String,
    #[serde(default = "default_tool_name")]
    pub tool_name: String,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub shell_command: String,
    #[serde(default)]
    pub custom_payload_json: Option<String>,
}

fn default_tool_name() -> String {
    "Edit".to_string()
}

/// フックテストベンチの実行結果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookTestResult {
    pub run: ExecutionRun,
    pub verdict: String,
    /// 終了コードと標準出力の JSON から求めた、操作の扱い
    pub outcome: Outcome,
    pub outcome_reason: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub payload_sent: String,
    pub hints: Vec<String>,
}

/// 模擬イベントペイロードを標準入力へ流し込み、フックコマンドをタイムアウト付きで検証実行する。
pub async fn run_hook_test(
    repo_root: &Path,
    req: &HookTestRequest,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
) -> Result<HookTestResult> {
    run_hook_test_with_locale(repo_root, req, event_tx, Locale::Ja).await
}

/// ロケール指定付きでフックテストベンチを実行する。
pub async fn run_hook_test_with_locale(
    repo_root: &Path,
    req: &HookTestRequest,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
    locale: Locale,
) -> Result<HookTestResult> {
    let en = locale.is_en();
    let run_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let t0 = Instant::now();
    let mut events = Vec::new();

    let payload_sent = match &req.custom_payload_json {
        Some(raw) if !raw.trim().is_empty() => raw.clone(),
        _ => serde_json::to_string_pretty(&serde_json::json!({
            "session_id": "hc-studio-testbench",
            "hook_event_name": req.stage.as_str(),
            "cwd": repo_root.to_string_lossy(),
            "tool_name": req.tool_name,
            "tool_input": {
                // Claude Code は常に絶対パスを渡す
                "file_path": if req.file_path.is_empty() {
                    String::new()
                } else {
                    repo_root.join(&req.file_path).to_string_lossy().into_owned()
                },
                "command": req.shell_command
            }
        }))?,
    };

    let start_evt = TraceEvent {
        id: Uuid::new_v4().to_string(),
        timestamp: Utc::now().to_rfc3339(),
        phase: req.stage.as_str().into(),
        kind: "hook_start".into(),
        title: if en {
            format!("Hook test started: {}", req.command)
        } else {
            format!("フック検証開始: {}", req.command)
        },
        detail: if en {
            format!("Mock tool: {} / Target: {}", req.tool_name, req.file_path)
        } else {
            format!("模擬ツール: {} / 対象: {}", req.tool_name, req.file_path)
        },
        status: "running".into(),
        duration_ms: None,
        exit_code: None,
    };
    emit(event_tx, &mut events, start_evt);

    let mut hints = Vec::new();
    if req.command.contains("$CLAUDE_FILE_PATHS") || req.command.contains("${CLAUDE_FILE_PATHS}") {
        hints.push(
            tr_loc(
                locale,
                "コマンドが未定義環境変数 `$CLAUDE_FILE_PATHS` を参照しています。Claude Code は標準入力 JSON (`tool_input.file_path`) でパスを渡すため、期待通り動作しません。",
                "Command references undefined `$CLAUDE_FILE_PATHS`. Claude Code passes target paths via stdin JSON (`tool_input.file_path`).",
            )
            .into(),
        );
    }

    let mut child = Command::new("sh")
        .arg("-c")
        .arg(&req.command)
        .current_dir(repo_root)
        .env("HC_STUDIO_TESTBENCH", "1")
        .env("CLAUDE_PROJECT_DIR", repo_root)
        // 時間切れのとき、Hook を動かしたまま残さない
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload_sent.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let output_res = tokio::time::timeout(Duration::from_secs(12), child.wait_with_output()).await;
    let duration_ms = t0.elapsed().as_millis() as u64;

    let completed = matches!(output_res, Ok(Ok(_)));

    let (exit_code, stdout, stderr, mut verdict, mut status) = match output_res {
        Ok(Ok(out)) => {
            let code = out.status.code().unwrap_or(-1);
            let stdout_s = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr_s = String::from_utf8_lossy(&out.stderr).to_string();
            let (verdict, st) = match code {
                0 => (
                    tr_loc(locale, "ALLOWED (通過 · exit 0)", "ALLOWED (pass · exit 0)").to_string(),
                    ExecutionStatus::Succeeded,
                ),
                2 => (
                    tr_loc(
                        locale,
                        "BLOCKED (決定論的ブロック＆AIへフィードバック注入 · exit 2)",
                        "BLOCKED (deterministic block & AI feedback · exit 2)",
                    )
                    .to_string(),
                    ExecutionStatus::Blocked,
                ),
                other => (
                    if en {
                        format!("ERROR (non-standard exit · exit {other})")
                    } else {
                        format!("ERROR (非標準エラー終了 · exit {other})")
                    },
                    ExecutionStatus::Failed,
                ),
            };
            (code, stdout_s, stderr_s, verdict, st)
        }
        Ok(Err(e)) => (
            -1,
            String::new(),
            if en {
                format!("Process execution error: {e}")
            } else {
                format!("プロセス実行エラー: {e}")
            },
            tr_loc(locale, "ERROR (起動失敗)", "ERROR (spawn failed)").to_string(),
            ExecutionStatus::Failed,
        ),
        Err(_) => (
            124,
            String::new(),
            tr_loc(
                locale,
                "タイムアウト（12秒超過）のため強制終了しました",
                "Terminated after exceeding 12s timeout",
            )
            .to_string(),
            tr_loc(locale, "TIMEOUT (12秒超過)", "TIMEOUT (>12s)").to_string(),
            ExecutionStatus::Failed,
        ),
    };

    let (outcome, outcome_reason) = if completed {
        interpret(repo_root, &req.command, req.stage, exit_code, &stdout, &stderr, locale)
    } else {
        (Outcome::Error, stderr.clone())
    };
    if exit_code == 0 && outcome == Outcome::Blocked {
        verdict = tr_loc(locale, "BLOCKED (JSON による拒否 · exit 0)", "BLOCKED (JSON decision · exit 0)").into();
        status = ExecutionStatus::Blocked;
    }

    if exit_code == 2 && stderr.trim().is_empty() {
        hints.push(
            tr_loc(
                locale,
                "exit 2 でブロックしていますが stderr が空です。AI が自力で軌道修正できるよう、理由と代替手順を stderr に出力してください。",
                "Hook blocked with exit 2 but stderr is empty. Print the reason and remediation steps to stderr so the AI can self-correct.",
            )
            .into(),
        );
    }

    let finish_evt = TraceEvent {
        id: Uuid::new_v4().to_string(),
        timestamp: Utc::now().to_rfc3339(),
        phase: req.stage.as_str().into(),
        kind: "hook_result".into(),
        title: verdict.clone(),
        detail: if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            tr_loc(locale, "(出力なし)", "(no output)").to_string()
        },
        status: match status {
            ExecutionStatus::Succeeded => "ok",
            ExecutionStatus::Blocked => "blocked",
            _ => "error",
        }
        .into(),
        duration_ms: Some(duration_ms),
        exit_code: Some(exit_code),
    };
    emit(event_tx, &mut events, finish_evt);

    let mut metadata = BTreeMap::new();
    metadata.insert("stage".into(), req.stage.as_str().into());
    metadata.insert("tool_name".into(), req.tool_name.clone());
    metadata.insert("file_path".into(), req.file_path.clone());
    metadata.insert("verdict".into(), verdict.clone());

    let run = ExecutionRun {
        id: run_id,
        kind: ExecutionRunKind::HookTest,
        title: if en {
            format!("Hook Test: {} [{}]", req.stage.as_str(), req.tool_name)
        } else {
            format!("Hook テスト: {} [{}]", req.stage.as_str(), req.tool_name)
        },
        status,
        started_at,
        finished_at: Some(Utc::now().to_rfc3339()),
        duration_ms,
        events,
        proposed_plan: None,
        metadata,
    };

    Ok(HookTestResult {
        run,
        verdict,
        outcome,
        outcome_reason,
        exit_code,
        stdout,
        stderr,
        payload_sent,
        hints,
    })
}

fn emit(
    tx: Option<&broadcast::Sender<TraceEvent>>,
    events: &mut Vec<TraceEvent>,
    evt: TraceEvent,
) {
    if let Some(sender) = tx {
        let _ = sender.send(evt.clone());
    }
    events.push(evt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn verifies_blocking_hook_with_exit_code_2() {
        let tmp = TempDir::new().unwrap();
        let req = HookTestRequest {
            stage: HookStage::PreToolUse,
            command: r#"PAYLOAD=$(cat); case "$PAYLOAD" in *drizzle*) echo "blocked drizzle edit" >&2; exit 2;; esac; exit 0"#.into(),
            tool_name: "Edit".into(),
            file_path: "packages/api/drizzle/0001.sql".into(),
            shell_command: String::new(),
            custom_payload_json: None,
        };
        let res = run_hook_test(tmp.path(), &req, None).await.unwrap();
        assert_eq!(res.exit_code, 2);
        assert_eq!(res.run.status, ExecutionStatus::Blocked);
        assert!(res.stderr.contains("blocked drizzle edit"));
    }
}
