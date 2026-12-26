//! ハーネスコンパイラ（LoopGraph -> 実行可能な Command / 検証ゲートスクリプト / Stop フック）。
//!
//! キャンバス上で設計した自律ループを「死んだ図」にせず、Claude Code 等がそのまま実行できる
//! スラッシュコマンド・決定論的検証ゲートスクリプト・進捗台帳雛形へコンパイルする。

use crate::i18n::current_locale;
use crate::ir::{ContextIsolationMode, LoopGraph, LoopNodeKind, TransactionPlan};
use crate::sandbox::{build_transaction_plan, merge_settings_json};
use crate::shell::sh_quote;
use crate::workflow::serialize_workflow_md;
use anyhow::Result;
use std::fs;
use std::path::Path;

/// コンパイルオプション。
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct CompileOptions {
    #[serde(default = "default_true")]
    pub save_workflow_md: bool,
    #[serde(default = "default_true")]
    pub emit_slash_command: bool,
    #[serde(default = "default_true")]
    pub emit_gate_script: bool,
    #[serde(default)]
    pub wire_stop_hook: bool,
}

fn default_true() -> bool {
    true
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            save_workflow_md: true,
            emit_slash_command: true,
            emit_gate_script: true,
            wire_stop_hook: false,
        }
    }
}

/// `LoopGraph` を実行可能ハーネス資産群へコンパイルし、Diff プレビュー可能な `TransactionPlan` を生成する。
pub fn compile_loop_graph(
    repo_root: &Path,
    graph: &LoopGraph,
    opts: &CompileOptions,
) -> Result<TransactionPlan> {
    let mut writes: Vec<(String, String)> = Vec::new();
    let slug = sanitize_slug(&graph.name);

    // 1. 正本ワークフロー Markdown の保存
    if opts.save_workflow_md {
        let wf_path = if graph.rel_path.is_empty() {
            format!(".harness/workflows/{slug}.md")
        } else {
            graph.rel_path.clone()
        };
        writes.push((wf_path, serialize_workflow_md(graph)));
    }

    // 2. ScriptGate ノードを集約した決定論的ゲートスクリプト `.harness/scripts/run-<slug>-gate.sh`
    let gate_script_path = format!(".harness/scripts/run-{slug}-gate.sh");
    let gate_commands: Vec<(String, String)> = graph
        .nodes
        .iter()
        .filter(|n| n.kind == LoopNodeKind::ScriptGate)
        .filter_map(|n| {
            n.command
                .as_ref()
                .map(|cmd| (n.id.clone(), cmd.trim().to_string()))
        })
        .filter(|(_, cmd)| !cmd.is_empty())
        .collect();

    if opts.emit_gate_script && !gate_commands.is_empty() {
        writes.push((gate_script_path.clone(), render_gate_script(graph, &gate_commands)));
    }

    // 3. Claude Code 用スラッシュコマンド `.claude/commands/run-<slug>.md`
    if opts.emit_slash_command {
        let cmd_path = format!(".claude/commands/run-{slug}.md");
        let cmd_content = render_slash_command(
            graph,
            if opts.emit_gate_script && !gate_commands.is_empty() {
                Some(gate_script_path.as_str())
            } else {
                None
            },
        );
        writes.push((cmd_path, cmd_content));
    }

    // 4. オプション: Stop フックへの自動配線
    if opts.wire_stop_hook && !gate_commands.is_empty() {
        let settings_path = ".claude/settings.json";
        let existing = fs::read_to_string(repo_root.join(settings_path)).ok();
        let root_val = existing
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        let hooks_obj = root_val
            .get("hooks")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let mut hooks_map = hooks_obj.as_object().cloned().unwrap_or_default();
        let stop_arr = hooks_map
            .entry("Stop".to_string())
            .or_insert_with(|| serde_json::json!([]));
        if let Some(arr) = stop_arr.as_array_mut() {
            let cmd_str = format!("sh {gate_script_path}");
            let already = arr.iter().any(|item| item.to_string().contains(&gate_script_path));
            if !already {
                arr.push(serde_json::json!({
                    "hooks": [{
                        "type": "command",
                        "command": cmd_str
                    }]
                }));
            }
        }
        let merged = merge_settings_json(
            existing.as_deref(),
            Some(serde_json::Value::Object(hooks_map)),
            None,
        )?;
        writes.push((settings_path.to_string(), merged));
    }

    let en = current_locale().is_en();
    build_transaction_plan(
        repo_root,
        if en {
            format!("Compile harness: {}", graph.name)
        } else {
            format!("ハーネスコンパイル: {}", graph.name)
        },
        if en {
            format!(
                "Compile loop graph '{}' into executable command & verification script ({} files)",
                graph.name,
                writes.len()
            )
        } else {
            format!(
                "ループグラフ '{}' を実行可能なコマンド・検証スクリプトへコンパイルします（{}ファイル）",
                graph.name,
                writes.len()
            )
        },
        writes,
    )
}

fn render_gate_script(graph: &LoopGraph, commands: &[(String, String)]) -> String {
    let mut s = String::new();
    s.push_str("#!/usr/bin/env sh\n");
    s.push_str(&format!(
        "# Auto-compiled verification gate for workflow: {}\n",
        graph.name
    ));
    s.push_str("# Exit 0 = all gates passed; Exit 2 = gate failed (blocks Stop hook & feeds stderr back to AI).\n");
    s.push_str("set -eu\n\n");
    for (node_id, cmd) in commands {
        let running = sh_quote(&format!("[harness-gate:{node_id}] Running: {cmd}"));
        let failed = sh_quote(&format!("[harness-gate:{node_id}] FAILED: {cmd}"));
        // `!` は直後の 1 コマンドにしか効かないので、`&&` などを含むコマンド全体を括弧で囲む。
        // 末尾のコメントで閉じ括弧が消えないよう、改行してから閉じる
        s.push_str(&format!(
            "echo {running}\nif ! (\n{cmd}\n); then\n  echo {failed} >&2\n  exit 2\nfi\n\n"
        ));
    }
    s.push_str("echo \"[harness-gate] All deterministic checks passed.\"\nexit 0\n");
    s
}

fn render_slash_command(graph: &LoopGraph, gate_script: Option<&str>) -> String {
    let mut s = String::new();
    s.push_str("---\n");
    s.push_str(&format!("description: {}\n", graph.description.replace('\n', " ")));
    s.push_str("argument-hint: \"<task description or issue URL>\"\n");
    s.push_str("---\n\n");
    s.push_str(&format!("# Autonomous Loop: `{}`\n\n", graph.name));
    s.push_str(&format!(
        "<!-- Compiled by CC Harness Studio from `{}` -->\n\n",
        graph.rel_path
    ));
    s.push_str("Task input: `$ARGUMENTS`\n\n");

    if !graph.loop_frames.is_empty() {
        s.push_str("## Autonomous Loop Control Contract\n\n");
        for frame in &graph.loop_frames {
            let iso = match frame.context_isolation {
                ContextIsolationMode::FreshSubagent => {
                    "各周回でフレッシュなサブエージェントを起動し、コンテキスト汚染を防ぐ"
                }
                ContextIsolationMode::ProgressLedger => {
                    "周回ごとに進捗台帳ファイルへ要約を書き出し、完了済みステップを再読込しない"
                }
                ContextIsolationMode::SharedWindow => "同一コンテキストウィンドウで継続する",
            };
            s.push_str(&format!("### Frame: {}\n", frame.label));
            s.push_str(&format!("- **Max iterations**: `{}`\n", frame.max_iterations));
            s.push_str(&format!("- **Exit condition**: {}\n", frame.exit_condition));
            s.push_str(&format!("- **Context hygiene**: {iso}\n"));
            s.push_str(&format!("- **Progress ledger**: `{}`\n", frame.progress_file));
            s.push_str(&format!("- **On limit reached**: {}\n\n", frame.escalation_target));
        }
    }

    if let Some(script) = gate_script {
        s.push_str("## Deterministic Verification Gate\n\n");
        s.push_str(&format!(
            "完了を宣言する前に必ず次のゲートスクリプトを実行し、終了コード `0` を確認すること:\n\n```sh\nsh {script}\n```\n\n"
        ));
    }

    s.push_str("## Execution Steps\n\n");
    for (idx, node) in graph.nodes.iter().enumerate() {
        let kind_tag = match node.kind {
            LoopNodeKind::Trigger => "Trigger",
            LoopNodeKind::ContextPrime => "ContextPrime",
            LoopNodeKind::ActionStep => "Action",
            LoopNodeKind::SkillInvoke => "Skill",
            LoopNodeKind::AgentDelegate => "Subagent",
            LoopNodeKind::ScriptGate => "ScriptGate",
            LoopNodeKind::CriticGate => "CriticGate",
            LoopNodeKind::HumanGate => "HumanGate",
            LoopNodeKind::End => "Done",
        };
        s.push_str(&format!(
            "{}. **[{} · {}]** `{}`\n",
            idx + 1,
            kind_tag,
            node.id,
            node.label
        ));
        if let Some(ref target) = node.target_ref {
            match node.kind {
                LoopNodeKind::SkillInvoke => {
                    s.push_str(&format!("   - Invoke skill `{target}`.\n"));
                }
                LoopNodeKind::AgentDelegate | LoopNodeKind::CriticGate => {
                    s.push_str(&format!(
                        "   - Delegate to subagent `{target}` (read-only audit / isolated verification).\n"
                    ));
                }
                LoopNodeKind::ContextPrime => {
                    s.push_str(&format!("   - Load context `{target}`.\n"));
                }
                _ => {}
            }
        }
        if let Some(ref cmd) = node.command {
            s.push_str(&format!("   - Run command: `{cmd}`\n"));
        }
        if !node.body.trim().is_empty() {
            s.push_str(&format!("   - {}\n", node.body.trim().replace('\n', "\n     ")));
        }

        // このノードからの分岐エッジを明示
        let out_edges: Vec<_> = graph.edges.iter().filter(|e| e.from == node.id).collect();
        for edge in out_edges {
            if let Some(lbl) = &edge.label {
                let fb = if edge.is_feedback { " (loop back)" } else { "" };
                s.push_str(&format!("   - If `{lbl}` -> go to `{}`{fb}\n", edge.to));
            }
        }
        s.push('\n');
    }

    s
}

fn sanitize_slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "loop".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::builtin_templates;
    use tempfile::TempDir;

    #[test]
    fn compiles_loop_to_command_and_valid_gate_script() {
        let tmp = TempDir::new().unwrap();
        let tpl = builtin_templates().into_iter().next().unwrap();
        let plan = compile_loop_graph(
            tmp.path(),
            &tpl,
            &CompileOptions {
                save_workflow_md: true,
                emit_slash_command: true,
                emit_gate_script: true,
                wire_stop_hook: true,
            },
        )
        .unwrap();

        assert_eq!(plan.changes.len(), 4);
        assert!(plan.changes.iter().any(|c| c.rel_path == ".claude/commands/run-feature-tdd-loop.md"));
        assert!(plan.changes.iter().any(|c| c.rel_path == ".harness/scripts/run-feature-tdd-loop-gate.sh" && c.executable));
        assert!(plan.changes.iter().any(|c| c.rel_path == ".claude/settings.json"));
    }

    /// 1 つの ScriptGate からゲートスクリプトを生成して sh で実行し、終了コードと標準エラーを返す。
    fn run_gate(cmd: &str) -> (Option<i32>, String) {
        let tmp = TempDir::new().unwrap();
        let mut graph = builtin_templates().remove(0);
        for node in &mut graph.nodes {
            if node.kind == LoopNodeKind::ScriptGate {
                node.command = Some(cmd.into());
            }
        }
        let plan = compile_loop_graph(tmp.path(), &graph, &CompileOptions::default()).unwrap();
        let gate = plan.changes.iter().find(|c| c.rel_path.ends_with("-gate.sh")).unwrap();
        let script = tmp.path().join("gate.sh");
        fs::write(&script, &gate.new_content).unwrap();
        let out = std::process::Command::new("sh")
            .arg(&script)
            .current_dir(tmp.path())
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
    }

    #[test]
    fn gate_fails_when_any_chained_command_fails() {
        for (cmd, expected) in [
            ("true", 0),
            ("true && true", 0),
            ("true && false", 2),
            ("false && true", 2),
            ("false && false", 2),
            ("false || true", 0),
            ("true && false # 補足", 2),
        ] {
            assert_eq!(run_gate(cmd).0, Some(expected), "{cmd}");
        }
    }

    #[test]
    fn gate_messages_show_the_command_without_running_it() {
        let cmd = r#"test "$(echo x >> count)" = 'y'"#;
        let (code, stderr) = run_gate(&format!("{cmd} || test \"$(wc -l < count)\" -ne 1"));
        // メッセージの表示でも実行されると、count は 2 行以上になって合格してしまう
        assert_eq!(code, Some(2), "{stderr}");
        assert!(stderr.contains(cmd), "{stderr}");
    }
}
