//! 読み取り専用隔離 AI ストリーム実行器（`claude -p --output-format stream-json`）。
//!
//! セキュリティ境界:
//! - `claude` には `Write` / `Edit` / `Bash` 権限を絶対に付与しない（`Read,Grep,Glob` のみ）。
//! - `LOCKDOWN_SETTINGS` により `.env`・秘密鍵・`.aws`・`.ssh`・`CLAUDE.local.md` の読取を遮断する。
//! - すべてのファイル変更提案は構造化 JSON として受け取り、`hc_core::sandbox` を通して Diff レビュー後に適用する。

use crate::claude_cli::resolve_claude;
use anyhow::{Context, Result, anyhow, bail};
use chrono::Utc;
use hc_core::i18n::{Locale, tr_loc, with_locale};
use hc_core::ir::{
    ExecutionRun, ExecutionRunKind, ExecutionStatus, HarnessGraph, ModelChoice, TraceEvent,
    TransactionPlan,
};
use hc_core::sandbox::{build_transaction_plan, is_allowed_path};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::broadcast;
use uuid::Uuid;

/// 読み取り専用＆秘密情報遮断のロックダウン設定。
pub const LOCKDOWN_SETTINGS: &str = r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true,"deny":["Read(//**/.env)","Read(//**/.env.*)","Read(//**/*.pem)","Read(//**/*.key)","Read(//**/*.p12)","Read(//**/id_rsa*)","Read(//**/id_ed25519*)","Read(//**/.aws/**)","Read(//**/.ssh/**)","Read(//**/.npmrc)","Read(//**/.netrc)","Read(//**/credentials*)","Read(//**/secrets*)","Read(//**/CLAUDE.local.md)"]}}"#;

/// 提案 JSON スキーマ。
const PROPOSAL_SCHEMA: &str = r#"{
  "type": "object",
  "required": ["summary", "findings", "proposed_files"],
  "properties": {
    "summary": { "type": "string" },
    "findings": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["severity", "title", "detail"],
        "properties": {
          "severity": { "type": "string", "enum": ["blocker", "warning", "optimization"] },
          "title": { "type": "string" },
          "detail": { "type": "string" },
          "file_path": { "type": "string" }
        }
      }
    },
    "proposed_files": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["rel_path", "content", "rationale"],
        "properties": {
          "rel_path": { "type": "string" },
          "content": { "type": "string" },
          "rationale": { "type": "string" }
        }
      }
    }
  }
}"#;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AiPreflightStatus {
    pub available: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    /// 利用できない理由
    pub issue: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AiTaskRequest {
    /// "audit" | "improve" | "design_workflow"
    pub mode: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub model: ModelChoice,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AiStructuredProposal {
    summary: String,
    #[serde(default)]
    findings: Vec<AiFinding>,
    #[serde(default)]
    proposed_files: Vec<AiProposedFile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AiFinding {
    severity: String,
    title: String,
    detail: String,
    #[serde(default)]
    file_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AiProposedFile {
    rel_path: String,
    content: String,
    #[serde(default)]
    rationale: String,
}

/// ローカルの `claude` CLI が、AI 機能に必要なバージョンで利用できるか確認する。
pub async fn check_claude_preflight(locale: Locale) -> AiPreflightStatus {
    match resolve_claude(locale).await {
        Ok(cli) => AiPreflightStatus {
            available: true,
            binary_path: Some(cli.path.display().to_string()),
            version: Some(cli.version),
            issue: None,
        },
        Err(e) => AiPreflightStatus {
            available: false,
            binary_path: None,
            version: None,
            issue: Some(e.to_string()),
        },
    }
}

/// 読み取り専用の `claude -p` 引数を構築する（Write/Edit/Bash は絶対に含めない）。
pub fn build_readonly_claude_args(
    prompt: &str,
    schema: &str,
    repo: Option<&Path>,
    model: &ModelChoice,
) -> Vec<String> {
    let mut args = vec!["-p".into(), prompt.into()];
    args.extend(readonly_flags(repo, model));
    args.push("--json-schema".into());
    args.push(schema.into());
    args
}

/// 会話用の引数。長いプロンプトを渡せるよう本文は標準入力から読み、応答は部分テキストごとに受け取る。
/// 権限の境界は `build_readonly_claude_args` と同じ。
pub fn build_readonly_chat_args(repo: &Path, model: &ModelChoice) -> Vec<String> {
    let mut args = vec!["-p".into()];
    args.extend(readonly_flags(Some(repo), model));
    args.push("--include-partial-messages".into());
    args
}

/// すべての `claude -p` 実行で共通の、読み取り専用の権限境界。
fn readonly_flags(repo: Option<&Path>, model: &ModelChoice) -> Vec<String> {
    let tools = if repo.is_some() { "Read,Grep,Glob" } else { "" };
    let mut args: Vec<String> = vec![
        "--restricted".into(),
        "--strict-mcp-config".into(),
        "--tools".into(),
        tools.into(),
        "--permission-mode".into(),
        "dontAsk".into(),
        "--settings".into(),
        LOCKDOWN_SETTINGS.into(),
        "--no-session-persistence".into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
    ];
    if let Some(repo_path) = repo {
        args.push("--allowedTools".into());
        args.push(tools.into());
        args.push("--add-dir".into());
        args.push(repo_path.display().to_string());
    }
    if let Some(alias) = model.cli_alias() {
        args.push("--model".into());
        args.push(alias.into());
    }
    args
}

/// 読み取り専用の `claude -p`（Read / Grep / Glob のみ + `LOCKDOWN_SETTINGS`）を起動し、
/// `--json-schema` に従った最終応答の JSON 文字列を返す。
///
/// 作業ディレクトリは使い捨ての一時ディレクトリにし、対象リポジトリは `--add-dir` で読み取りのみ許可する。
pub async fn run_readonly_claude_json(
    repo_root: &Path,
    prompt: &str,
    schema: &str,
    model: &ModelChoice,
    timeout: Duration,
    label: &str,
    locale: Locale,
) -> Result<String> {
    let args = build_readonly_claude_args(prompt, schema, Some(repo_root), model);
    Ok(run_claude_json(args, timeout, label, locale).await?.json)
}

/// `claude -p` の構造化された応答。
pub struct JsonReply {
    pub json: String,
    /// 実際に応答したモデルの ID
    pub model: Option<String>,
}

/// ツールもリポジトリも渡さずに尋ねる。権限の境界は `run_readonly_claude_json` より狭い。
pub async fn run_claude_json_without_tools(
    prompt: &str,
    schema: &str,
    model: &ModelChoice,
    timeout: Duration,
    label: &str,
    locale: Locale,
) -> Result<JsonReply> {
    run_claude_json(build_readonly_claude_args(prompt, schema, None, model), timeout, label, locale).await
}

async fn run_claude_json(args: Vec<String>, timeout: Duration, label: &str, locale: Locale) -> Result<JsonReply> {
    let claude = resolve_claude(locale).await?;
    let sandbox_cwd = tempfile::tempdir()?;

    let mut child = Command::new(&claude.path)
        .args(&args)
        .current_dir(sandbox_cwd.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // HTTP リクエストが中断されたら子プロセスも止める
        .kill_on_drop(true)
        .spawn()
        .context(tr_loc(
            locale,
            "`claude` CLI の起動に失敗しました（インストール・ログイン状態を確認してください）",
            "Failed to start the `claude` CLI (check that it is installed and logged in)",
        ))?;

    let stdout = child.stdout.take().ok_or_else(|| {
        anyhow!("{}", tr_loc(locale, "stdout の取得に失敗", "Failed to capture stdout"))
    })?;
    // stderr を読み続けないとパイプが詰まるため、別タスクで末尾だけ保持する
    let stderr_task = child.stderr.take().map(|stderr| {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            let mut tail: Vec<String> = Vec::new();
            while let Ok(Some(line)) = lines.next_line().await {
                tail.push(line);
                if tail.len() > 20 {
                    tail.remove(0);
                }
            }
            tail.join("\n")
        })
    });

    let mut reader = BufReader::new(stdout).lines();
    let mut final_json_text: Option<String> = None;
    // 未ログインなどの理由は stderr ではなく result イベントに入る
    let mut result_error: Option<String> = None;
    let mut used_model: Option<String> = None;

    let stream_fut = async {
        while let Ok(Some(line)) = reader.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if val["type"] == "system" && val["subtype"] == "init" {
                    used_model = val["model"].as_str().map(String::from);
                }
                if val.get("type").and_then(|v| v.as_str()) == Some("result") {
                    if val.get("is_error").and_then(|v| v.as_bool()) == Some(true) {
                        result_error = Some(
                            val.get("result")
                                .and_then(|v| v.as_str())
                                .or_else(|| val.get("subtype").and_then(|v| v.as_str()))
                                .unwrap_or(tr_loc(locale, "不明なエラー", "unknown error"))
                                .to_string(),
                        );
                    } else if let Some(structured) = val.get("structured_output") {
                        final_json_text = Some(structured.to_string());
                    } else if let Some(res_str) = val.get("result").and_then(|v| v.as_str()) {
                        final_json_text = Some(res_str.to_string());
                    }
                }
            }
        }
    };

    if tokio::time::timeout(timeout, stream_fut).await.is_err() {
        let _ = child.kill().await;
        let secs = timeout.as_secs();
        if locale.is_en() {
            bail!("{label} timed out after {secs} seconds");
        }
        bail!("{label}がタイムアウト（{secs}秒）しました");
    }

    let status = child.wait().await?;
    let stderr_tail = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if let Some(reason) = result_error {
        if locale.is_en() {
            bail!("{label} failed: {reason}");
        }
        bail!("{label}に失敗しました: {reason}");
    }
    if !status.success() {
        let detail = if stderr_tail.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", stderr_tail.trim())
        };
        let code = status.code();
        if locale.is_en() {
            bail!("`claude` CLI exited abnormally (code: {code:?}){detail}");
        }
        bail!("`claude` CLI が異常終了しました (code: {code:?}){detail}");
    }

    let raw = final_json_text.ok_or_else(|| {
        anyhow!(
            "{}",
            tr_loc(
                locale,
                "AI からの構造化応答が空でした",
                "The structured response from AI was empty",
            )
        )
    })?;
    Ok(JsonReply { json: extract_json_object(&raw).unwrap_or(&raw).to_string(), model: used_model })
}

/// `claude -p --output-format stream-json` を起動し、リアルタイムに `TraceEvent` を配信しつつ
/// 最終的に `TransactionPlan`（複数ファイル Diff 提案）付きの `ExecutionRun` を返す。
pub async fn run_ai_harness_task(
    repo_root: &Path,
    graph: &HarnessGraph,
    req: &AiTaskRequest,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
) -> Result<ExecutionRun> {
    run_ai_harness_task_with_locale(repo_root, graph, req, event_tx, Locale::Ja).await
}

pub async fn run_ai_harness_task_with_locale(
    repo_root: &Path,
    graph: &HarnessGraph,
    req: &AiTaskRequest,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
    locale: Locale,
) -> Result<ExecutionRun> {
    let en = locale.is_en();
    let run_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let t0 = Instant::now();
    let mut events = Vec::new();

    let kind = match req.mode.as_str() {
        "design_workflow" => ExecutionRunKind::AiWorkflowDesign,
        "improve" => ExecutionRunKind::AiImprove,
        _ => ExecutionRunKind::AiAudit,
    };
    let title = match kind {
        ExecutionRunKind::AiWorkflowDesign => {
            tr_loc(locale, "AI 自律ワークフロー設計", "AI Autonomous Workflow Design").to_string()
        }
        ExecutionRunKind::AiImprove => {
            tr_loc(locale, "AI ハーネス改善提案生成", "AI Harness Improvement Proposal").to_string()
        }
        _ => tr_loc(locale, "AI ハーネス監査 (Read-Only)", "AI Harness Audit (Read-Only)")
            .to_string(),
    };

    emit(
        event_tx,
        &mut events,
        TraceEvent {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now().to_rfc3339(),
            phase: "Preflight".into(),
            kind: "ai_start".into(),
            title: if en {
                format!("Started {title} (Read-Only Isolated Mode)")
            } else {
                format!("{title} を開始（読み取り専用隔離モード）")
            },
            detail: tr_loc(
                locale,
                "Tools: Read, Grep, Glob のみ許可 / 秘密ファイル遮断有効",
                "Tools: Read, Grep, Glob only / Secret file denylist active",
            )
            .into(),
            status: "running".into(),
            duration_ms: None,
            exit_code: None,
        },
    );

    let prompt = build_task_prompt(graph, req, locale);
    let args = build_readonly_claude_args(&prompt, PROPOSAL_SCHEMA, Some(repo_root), &req.model);

    // 作業ディレクトリは空の一時ディレクトリにして隔離を徹底する
    let claude = resolve_claude(locale).await?;
    let sandbox_cwd = tempfile::tempdir()?;
    let mut child = Command::new(&claude.path)
        .args(&args)
        .current_dir(sandbox_cwd.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(tr_loc(
            locale,
            "`claude` CLI の起動に失敗しました（インストール・ログイン状態を確認してください）",
            "Failed to launch `claude` CLI (check installation and login status)",
        ))?;

    let stdout = child.stdout.take().ok_or_else(|| anyhow!("failed to capture stdout"))?;
    let mut reader = BufReader::new(stdout).lines();

    let mut final_json_text: Option<String> = None;

    let stream_future = async {
        while let Ok(Some(line)) = reader.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(evt) = parse_stream_event(&val, locale) {
                    emit(event_tx, &mut events, evt);
                }
                if val.get("type").and_then(|v| v.as_str()) == Some("result") {
                    if let Some(structured) = val.get("structured_output") {
                        final_json_text = Some(structured.to_string());
                    } else if let Some(res_str) = val.get("result").and_then(|v| v.as_str()) {
                        final_json_text = Some(res_str.to_string());
                    }
                }
            }
        }
    };

    let timed = tokio::time::timeout(Duration::from_secs(240), stream_future).await;
    if timed.is_err() {
        let _ = child.kill().await;
        bail!(
            "{}",
            tr_loc(
                locale,
                "AI 実行がタイムアウト（240秒）しました",
                "AI execution timed out after 240s"
            )
        );
    }

    let status_res = child.wait().await?;
    let duration_ms = t0.elapsed().as_millis() as u64;

    let mut proposed_plan: Option<TransactionPlan> = None;
    let mut exec_status = if status_res.success() {
        ExecutionStatus::Succeeded
    } else {
        ExecutionStatus::Failed
    };

    if let Some(raw_json) = final_json_text {
        let cleaned = extract_json_object(&raw_json).unwrap_or(&raw_json);
        if let Ok(proposal) = serde_json::from_str::<AiStructuredProposal>(cleaned) {
            emit(
                event_tx,
                &mut events,
                TraceEvent {
                    id: Uuid::new_v4().to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                    phase: "Result".into(),
                    kind: "ai_summary".into(),
                    title: tr_loc(locale, "AI 監査・提案完了", "AI audit & proposal complete").into(),
                    detail: proposal.summary.clone(),
                    status: "ok".into(),
                    duration_ms: Some(duration_ms),
                    exit_code: Some(0),
                },
            );

            for finding in &proposal.findings {
                emit(
                    event_tx,
                    &mut events,
                    TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: finding.severity.clone(),
                        kind: "ai_finding".into(),
                        title: finding.title.clone(),
                        detail: finding.detail.clone(),
                        status: if finding.severity == "blocker" {
                            "error"
                        } else {
                            "ok"
                        }
                        .into(),
                        duration_ms: None,
                        exit_code: None,
                    },
                );
            }

            // 安全境界（is_allowed_path）を通過するファイルのみ TransactionPlan 化
            let safe_writes: Vec<(String, String)> = proposal
                .proposed_files
                .into_iter()
                .filter(|f| is_allowed_path(&f.rel_path))
                .map(|f| (f.rel_path, f.content))
                .collect();

            if !safe_writes.is_empty() {
                let plan_title = if en {
                    format!("Proposed diff from {title}")
                } else {
                    format!("{title} の提案差分")
                };
                match with_locale(locale, || {
                    build_transaction_plan(repo_root, plan_title, proposal.summary, safe_writes)
                }) {
                    Ok(plan) => proposed_plan = Some(plan),
                    Err(e) => {
                        emit(
                            event_tx,
                            &mut events,
                            TraceEvent {
                                id: Uuid::new_v4().to_string(),
                                timestamp: Utc::now().to_rfc3339(),
                                phase: "Sandbox".into(),
                                kind: "validation_error".into(),
                                title: tr_loc(
                                    locale,
                                    "提案ファイルの一部が安全検証に失敗",
                                    "Some proposed files failed safety validation",
                                )
                                .into(),
                                detail: e.to_string(),
                                status: "error".into(),
                                duration_ms: None,
                                exit_code: Some(1),
                            },
                        );
                    }
                }
            }
        } else {
            exec_status = ExecutionStatus::Failed;
        }
    }

    let mut metadata = BTreeMap::new();
    metadata.insert("mode".into(), req.mode.clone());

    Ok(ExecutionRun {
        id: run_id,
        kind,
        title,
        status: exec_status,
        started_at,
        finished_at: Some(Utc::now().to_rfc3339()),
        duration_ms,
        events,
        proposed_plan,
        metadata,
    })
}

fn parse_stream_event(val: &serde_json::Value, locale: Locale) -> Option<TraceEvent> {
    let en = locale.is_en();
    let msg_type = val.get("type").and_then(|v| v.as_str())?;
    if msg_type == "assistant" {
        let content_arr = val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_array())?;
        for item in content_arr {
            let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if item_type == "tool_use" {
                let tool = item.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                let input = item.get("input").map(|v| v.to_string()).unwrap_or_default();
                let snippet: String = input.chars().take(180).collect();
                return Some(TraceEvent {
                    id: Uuid::new_v4().to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                    phase: "Read-Only Tool".into(),
                    kind: "tool_use".into(),
                    title: if en {
                        format!("Tool call: {tool}")
                    } else {
                        format!("ツール呼出: {tool}")
                    },
                    detail: snippet,
                    status: "running".into(),
                    duration_ms: None,
                    exit_code: None,
                });
            }
            if item_type == "text" {
                let txt = item.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !txt.is_empty() && !txt.starts_with('{') {
                    let snippet: String = txt.chars().take(200).collect();
                    return Some(TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: "Reasoning".into(),
                        kind: "ai_thought".into(),
                        title: tr_loc(locale, "AI 分析中", "AI analyzing").into(),
                        detail: snippet,
                        status: "running".into(),
                        duration_ms: None,
                        exit_code: None,
                    });
                }
            }
        }
    }
    None
}

fn build_task_prompt(graph: &HarnessGraph, req: &AiTaskRequest, locale: Locale) -> String {
    let diag_summary: String = graph
        .diagnostics
        .iter()
        .take(12)
        .map(|d| format!("- [{:?}] {} ({})", d.severity, d.title, d.detail))
        .collect::<Vec<_>>()
        .join("\n");

    if locale.is_en() {
        let mode_instruction = match req.mode.as_str() {
            "design_workflow" => format!(
                "Inspect the repository structure and existing skills/agents, then design an autonomous loop (`.harness/workflows/<name>.md` plus helper scripts/hooks if needed) in `proposed_files` for the following goal.\nGoal: {}",
                if req.goal.is_empty() {
                    "A safe feature development loop with deterministic tests and a read-only review gate"
                } else {
                    &req.goal
                }
            ),
            "improve" => format!(
                "Inspect the static diagnostics below and the repository files, then propose the highest-impact harness improvements (context consolidation, skill helper scripts, PreToolUse/Stop hooks, subagent least-privilege fixes) as concrete file contents in `proposed_files`.\nAdditional instructions: {}",
                req.goal
            ),
            _ => "Audit the repository's harness configuration in detail and report runaway, oversight, or context-bloat risks in `findings`. Include concrete fixes in `proposed_files` if applicable.".to_string(),
        };

        return format!(
            r#"You are an expert in autonomous AI development harness engineering.
Target repository: {} (Always-on context: {} tokens)

Current static diagnostics summary:
{}

Task:
{}

Constraints:
- Strictly follow the specified JSON schema and write concise, concrete English descriptions.
- `proposed_files` may ONLY include harness files (AGENTS.md, CLAUDE.md, .claude/**, .harness/**, .mcp.json). Do not propose edits to application source code.
"#,
            graph.repo_name, graph.always_on_tokens, diag_summary, mode_instruction
        );
    }

    let mode_instruction = match req.mode.as_str() {
        "design_workflow" => format!(
            "リポジトリの構成と既存スキル・エージェントを読み取り、次の目的に最適な自律ループ（`.harness/workflows/<name>.md` と必要なら補助スクリプト・フック）を設計して `proposed_files` に出力せよ。\n目的: {}",
            if req.goal.is_empty() {
                "テストと読み取り専用レビューを含む安全な機能開発ループ"
            } else {
                &req.goal
            }
        ),
        "improve" => format!(
            "以下の静的診断とリポジトリ内の実態を読み取り、最も効果の高いハーネス改善（コンテキスト整理、スキル同梱スクリプト、PreToolUse/Stopフック、サブエージェント権限是正）を具体的なファイル内容として `proposed_files` に提案せよ。\n追加指示: {}",
            req.goal
        ),
        _ => "リポジトリのハーネス構成を詳細に監査し、自律運用時の暴走・見落とし・コンテキスト肥大リスクを `findings` に報告せよ。修正案があれば `proposed_files` にも含めよ。".to_string(),
    };

    format!(
        r#"あなたは AI 自律開発ハーネス設計の専門家です。
対象リポジトリ: {} (常時コンテキスト: {} tokens)

現在の静的診断サマリ:
{}

タスク:
{}

制約:
- 出力は必ず指定 JSON スキーマに従い、日本語で簡潔かつ具体的に記述すること。
- `proposed_files` に含めてよいのはハーネス関連ファイル（AGENTS.md, CLAUDE.md, .claude/**, .harness/**, .mcp.json）のみ。アプリ本体コードは変更提案しないこと。
"#,
        graph.repo_name, graph.always_on_tokens, diag_summary, mode_instruction
    )
}

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end >= start {
        Some(&s[start..=end])
    } else {
        None
    }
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

    #[test]
    fn claude_args_strictly_enforce_readonly_boundary() {
        let repo = Path::new("/repo");
        for args in [
            build_readonly_claude_args("audit", "{}", Some(repo), &ModelChoice::Sonnet),
            build_readonly_chat_args(repo, &ModelChoice::Sonnet),
        ] {
            let joined = args.join(" ");
            assert!(joined.contains("--restricted --strict-mcp-config"));
            assert!(joined.contains("--tools Read,Grep,Glob"));
            assert!(joined.contains("--permission-mode dontAsk"));
            assert!(joined.contains("--output-format stream-json"));
            assert!(args.iter().any(|a| a == LOCKDOWN_SETTINGS));
            let non_settings: Vec<_> = args.iter().filter(|a| *a != LOCKDOWN_SETTINGS).collect();
            for banned in ["Write", "Edit", "Bash", "WebFetch"] {
                assert!(!non_settings.iter().any(|a| a.contains(banned)), "banned tool found: {banned}");
            }
        }
    }

    #[test]
    fn model_flag_follows_choice() {
        let custom = ModelChoice::Custom("claude-opus-5-5".into());
        let args = build_readonly_claude_args("audit", "{}", None, &custom);
        let pos = args.iter().position(|a| a == "--model").expect("--model がない");
        assert_eq!(args[pos + 1], "claude-opus-5-5");

        let args = build_readonly_claude_args("audit", "{}", None, &ModelChoice::Default);
        assert!(!args.iter().any(|a| a == "--model"));
    }
}
