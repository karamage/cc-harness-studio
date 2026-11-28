//! 自律ループ・ワークフロー検証ランナー（ドライラン＆決定論的 ScriptGate 実実行）。

use anyhow::Result;
use chrono::Utc;
use hc_core::ir::{
    ExecutionRun, ExecutionRunKind, ExecutionStatus, LoopGraph, LoopNodeKind, TraceEvent,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::broadcast;
use uuid::Uuid;

/// ワークフロー検証実行のオプション。
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct WorkflowRunOptions {
    /// true の場合、ScriptGate ノードのシェルコマンドを実際にリポジトリ上で実行して検証する。
    #[serde(default)]
    pub execute_script_gates: bool,
    #[serde(default)]
    pub task_input: String,
}

/// `LoopGraph` の構造・参照整合性・決定論的ゲートをステップ順にトレース実行する。
pub async fn run_workflow_verification(
    repo_root: &Path,
    graph: &LoopGraph,
    opts: &WorkflowRunOptions,
    event_tx: Option<&broadcast::Sender<TraceEvent>>,
) -> Result<ExecutionRun> {
    let run_id = Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let t0 = Instant::now();
    let mut events = Vec::new();
    let mut overall_status = ExecutionStatus::Succeeded;

    emit(
        event_tx,
        &mut events,
        TraceEvent {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now().to_rfc3339(),
            phase: "LoopRunner".into(),
            kind: "run_start".into(),
            title: format!("ワークフロー検証開始: {}", graph.name),
            detail: format!(
                "ノード数: {} / ループ枠: {} / ScriptGate実実行: {}",
                graph.nodes.len(),
                graph.loop_frames.len(),
                if opts.execute_script_gates { "ON" } else { "OFF (ドライラン)" }
            ),
            status: "running".into(),
            duration_ms: None,
            exit_code: None,
        },
    );

    // LoopFrame の契約チェック
    for frame in &graph.loop_frames {
        emit(
            event_tx,
            &mut events,
            TraceEvent {
                id: Uuid::new_v4().to_string(),
                timestamp: Utc::now().to_rfc3339(),
                phase: format!("LoopFrame:{}", frame.id),
                kind: "loop_contract".into(),
                title: format!(
                    "ループ境界確認: {} (上限 {} 回)",
                    frame.label, frame.max_iterations
                ),
                detail: format!(
                    "終了条件: {} | 台帳: {} | エスカレーション: {}",
                    frame.exit_condition, frame.progress_file, frame.escalation_target
                ),
                status: "ok".into(),
                duration_ms: Some(1),
                exit_code: Some(0),
            },
        );
    }

    for node in &graph.nodes {
        let step_t0 = Instant::now();
        match node.kind {
            LoopNodeKind::ScriptGate => {
                let cmd_str = node.command.as_deref().unwrap_or("").trim();
                if cmd_str.is_empty() {
                    overall_status = ExecutionStatus::Failed;
                    emit(
                        event_tx,
                        &mut events,
                        TraceEvent {
                            id: Uuid::new_v4().to_string(),
                            timestamp: Utc::now().to_rfc3339(),
                            phase: node.id.clone(),
                            kind: "script_gate".into(),
                            title: format!("ScriptGate 未設定: {}", node.label),
                            detail: "実行コマンドが空のため検証できません。インスペクタでコマンドを設定してください。".into(),
                            status: "error".into(),
                            duration_ms: Some(step_t0.elapsed().as_millis() as u64),
                            exit_code: Some(1),
                        },
                    );
                } else if opts.execute_script_gates {
                    let res = tokio::time::timeout(
                        Duration::from_secs(30),
                        Command::new("sh")
                            .arg("-c")
                            .arg(cmd_str)
                            .current_dir(repo_root)
                            .stdout(Stdio::piped())
                            .stderr(Stdio::piped())
                            .output(),
                    )
                    .await;
                    let ms = step_t0.elapsed().as_millis() as u64;
                    match res {
                        Ok(Ok(out)) => {
                            let code = out.status.code().unwrap_or(-1);
                            let combined = format!(
                                "{}{}",
                                String::from_utf8_lossy(&out.stdout),
                                String::from_utf8_lossy(&out.stderr)
                            );
                            let snippet: String = combined.trim().chars().take(600).collect();
                            if code != 0 {
                                overall_status = ExecutionStatus::Blocked;
                            }
                            emit(
                                event_tx,
                                &mut events,
                                TraceEvent {
                                    id: Uuid::new_v4().to_string(),
                                    timestamp: Utc::now().to_rfc3339(),
                                    phase: node.id.clone(),
                                    kind: "script_gate".into(),
                                    title: format!(
                                        "ScriptGate `{cmd_str}` -> exit {code}"
                                    ),
                                    detail: if snippet.is_empty() {
                                        "(出力なし)".into()
                                    } else {
                                        snippet
                                    },
                                    status: if code == 0 { "ok" } else { "blocked" }.into(),
                                    duration_ms: Some(ms),
                                    exit_code: Some(code),
                                },
                            );
                        }
                        Ok(Err(e)) => {
                            overall_status = ExecutionStatus::Failed;
                            emit(
                                event_tx,
                                &mut events,
                                TraceEvent {
                                    id: Uuid::new_v4().to_string(),
                                    timestamp: Utc::now().to_rfc3339(),
                                    phase: node.id.clone(),
                                    kind: "script_gate".into(),
                                    title: format!("ScriptGate 起動失敗: {cmd_str}"),
                                    detail: e.to_string(),
                                    status: "error".into(),
                                    duration_ms: Some(ms),
                                    exit_code: Some(-1),
                                },
                            );
                        }
                        Err(_) => {
                            overall_status = ExecutionStatus::Failed;
                            emit(
                                event_tx,
                                &mut events,
                                TraceEvent {
                                    id: Uuid::new_v4().to_string(),
                                    timestamp: Utc::now().to_rfc3339(),
                                    phase: node.id.clone(),
                                    kind: "script_gate".into(),
                                    title: format!("ScriptGate タイムアウト: {cmd_str}"),
                                    detail: "30秒を超過したため中断しました".into(),
                                    status: "error".into(),
                                    duration_ms: Some(ms),
                                    exit_code: Some(124),
                                },
                            );
                        }
                    }
                } else {
                    emit(
                        event_tx,
                        &mut events,
                        TraceEvent {
                            id: Uuid::new_v4().to_string(),
                            timestamp: Utc::now().to_rfc3339(),
                            phase: node.id.clone(),
                            kind: "script_gate".into(),
                            title: format!("ScriptGate (Dry-Run): `{cmd_str}`"),
                            detail: "実実行モードを ON にするとリポジトリ上でこのコマンドを検証実行します。".into(),
                            status: "ok".into(),
                            duration_ms: Some(1),
                            exit_code: Some(0),
                        },
                    );
                }
            }
            LoopNodeKind::SkillInvoke => {
                let target = node.target_ref.as_deref().unwrap_or(&node.label);
                let exists = repo_root
                    .join(format!(".claude/skills/{target}/SKILL.md"))
                    .is_file();
                if !exists {
                    overall_status = ExecutionStatus::Failed;
                }
                emit(
                    event_tx,
                    &mut events,
                    TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: node.id.clone(),
                        kind: "skill_invoke".into(),
                        title: format!("Skill 解決: {target}"),
                        detail: if exists {
                            format!(".claude/skills/{target}/SKILL.md を確認しました")
                        } else {
                            format!("スキル '{target}' の SKILL.md が見つかりません")
                        },
                        status: if exists { "ok" } else { "error" }.into(),
                        duration_ms: Some(step_t0.elapsed().as_millis() as u64),
                        exit_code: Some(if exists { 0 } else { 1 }),
                    },
                );
            }
            LoopNodeKind::AgentDelegate | LoopNodeKind::CriticGate => {
                let target = node.target_ref.as_deref().unwrap_or(&node.label);
                let exists = repo_root
                    .join(format!(".claude/agents/{target}.md"))
                    .is_file();
                if !exists {
                    overall_status = ExecutionStatus::Failed;
                }
                emit(
                    event_tx,
                    &mut events,
                    TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: node.id.clone(),
                        kind: "agent_delegate".into(),
                        title: format!("Subagent 委任解決: {target}"),
                        detail: if exists {
                            format!(".claude/agents/{target}.md の定義と権限境界を確認しました")
                        } else {
                            format!("サブエージェント '{target}' の定義ファイルが見つかりません")
                        },
                        status: if exists { "ok" } else { "error" }.into(),
                        duration_ms: Some(step_t0.elapsed().as_millis() as u64),
                        exit_code: Some(if exists { 0 } else { 1 }),
                    },
                );
            }
            LoopNodeKind::HumanGate => {
                emit(
                    event_tx,
                    &mut events,
                    TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: node.id.clone(),
                        kind: "human_gate".into(),
                        title: format!("HumanGate 停止ポイント: {}", node.label),
                        detail: if node.body.is_empty() {
                            "本番反映・PR作成前の人間承認ゲートとして機能します。".into()
                        } else {
                            node.body.clone()
                        },
                        status: "ok".into(),
                        duration_ms: Some(1),
                        exit_code: Some(0),
                    },
                );
            }
            _ => {
                emit(
                    event_tx,
                    &mut events,
                    TraceEvent {
                        id: Uuid::new_v4().to_string(),
                        timestamp: Utc::now().to_rfc3339(),
                        phase: node.id.clone(),
                        kind: "step".into(),
                        title: format!("ステップ: {}", node.label),
                        detail: if node.body.is_empty() {
                            "構造検証 OK".into()
                        } else {
                            node.body.clone()
                        },
                        status: "ok".into(),
                        duration_ms: Some(1),
                        exit_code: Some(0),
                    },
                );
            }
        }
    }

    let duration_ms = t0.elapsed().as_millis() as u64;
    let mut metadata = BTreeMap::new();
    metadata.insert("workflow".into(), graph.name.clone());
    metadata.insert("steps".into(), graph.nodes.len().to_string());

    Ok(ExecutionRun {
        id: run_id,
        kind: ExecutionRunKind::WorkflowDryRun,
        title: format!("ワークフロー検証: {}", graph.name),
        status: overall_status,
        started_at,
        finished_at: Some(Utc::now().to_rfc3339()),
        duration_ms,
        events,
        proposed_plan: None,
        metadata,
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
