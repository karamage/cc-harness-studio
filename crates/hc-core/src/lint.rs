//! Actionable Harness Diagnostics（静的構造検査＋Quick Fix 自動生成）。

use crate::i18n::{current_locale, tr};
use crate::ir::{
    Diagnostic, DiagnosticSeverity, HarnessGraph, HookStage, LoopNodeKind, TransactionPlan,
};
use crate::rules::compile_soft_rule_to_guardrail;
use crate::sandbox::{build_single_file_plan, build_transaction_plan, merge_settings_json};
use crate::simulator::build_consolidate_claude_md_plan;
use anyhow::{Result, bail};
use std::fs;
use std::path::Path;

/// ハーネスグラフ全体を静的に検証し、重要度順の診断リストを返す。
pub fn run_diagnostics(graph: &HarnessGraph) -> Vec<Diagnostic> {
    let en = current_locale().is_en();
    let mut diags = Vec::new();
    let mut seq = 0usize;
    let mut next_id = || {
        seq += 1;
        format!("diag-{seq}")
    };

    // 1. リンク切れの @import 参照（Blocker）
    for ctx in &graph.contexts {
        for imp in &ctx.imports {
            if !imp.exists {
                diags.push(Diagnostic {
                    id: next_id(),
                    broken_import: Some(imp.clone()),
                    code: "BROKEN_IMPORT".into(),
                    severity: DiagnosticSeverity::Blocker,
                    category: "Context".into(),
                    title: if en {
                        format!("Broken @import reference: {}", imp.raw_ref)
                    } else {
                        format!("リンク切れ参照: {}", imp.raw_ref)
                    },
                    detail: if en {
                        format!(
                            "{} imports `{}` via @import, but the target file does not exist.",
                            ctx.rel_path, imp.resolved_path
                        )
                    } else {
                        format!(
                            "{} が `{}` を @import していますが、該当ファイルが存在しません。",
                            ctx.rel_path, imp.resolved_path
                        )
                    },
                    target_node_id: Some(ctx.id.clone()),
                    file_path: Some(ctx.rel_path.clone()),
                    quick_fix_id: None,
                    quick_fix_label: None,
                });
            }
        }
    }

    // 2. フックの環境変数誤記・スクリプト不在・実行権限欠如（Blocker / Warning）
    for hook in &graph.hooks {
        if hook.command.contains("$CLAUDE_FILE_PATHS") || hook.command.contains("${CLAUDE_FILE_PATHS}") {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "BROKEN_HOOK_ENV_VAR".into(),
                severity: DiagnosticSeverity::Blocker,
                category: "Guardrails".into(),
                title: if en {
                    format!("Invalid hook env var: {}", hook.stage.as_str())
                } else {
                    format!("フックの環境変数誤記: {}", hook.stage.as_str())
                },
                detail: if en {
                    format!(
                        "Hook `{}` references undefined `$CLAUDE_FILE_PATHS`. Claude Code passes file paths via stdin JSON (`tool_input.file_path`).",
                        hook.command
                    )
                } else {
                    format!(
                        "フック `{}` が未定義変数 `$CLAUDE_FILE_PATHS` を参照しています。Claude Code のフックは対象ファイルパスを標準入力の JSON (`tool_input.file_path`) で受け取ります。",
                        hook.command
                    )
                },
                target_node_id: Some(hook.id.clone()),
                file_path: Some(hook.source_path.clone()),
                quick_fix_id: Some(format!("fix-hook-stdin:{}", hook.id)),
                quick_fix_label: Some(
                    tr("標準入力JSON解析スクリプトへ変換", "Convert to stdin JSON parser script")
                        .into(),
                ),
            });
        }
        if hook.script_exists == Some(false) {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "MISSING_HOOK_SCRIPT".into(),
                severity: DiagnosticSeverity::Blocker,
                category: "Guardrails".into(),
                title: if en {
                    format!(
                        "Missing hook script: {}",
                        hook.script_path.as_deref().unwrap_or("")
                    )
                } else {
                    format!(
                        "フックスクリプト不在: {}",
                        hook.script_path.as_deref().unwrap_or("")
                    )
                },
                detail: if en {
                    format!(
                        "The script referenced by the {} hook does not exist and will fail at runtime.",
                        hook.stage.as_str()
                    )
                } else {
                    format!(
                        "{} フックが参照するスクリプトが存在しません。実行時に必ず失敗します。",
                        hook.stage.as_str()
                    )
                },
                target_node_id: Some(hook.id.clone()),
                file_path: Some(hook.source_path.clone()),
                quick_fix_id: None,
                quick_fix_label: None,
            });
        }
        if hook.script_exists == Some(true) && hook.script_executable == Some(false) {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "SCRIPT_NOT_EXECUTABLE".into(),
                severity: DiagnosticSeverity::Warning,
                category: "Guardrails".into(),
                title: if en {
                    format!(
                        "Script not executable: {}",
                        hook.script_path.as_deref().unwrap_or("")
                    )
                } else {
                    format!(
                        "実行権限なし: {}",
                        hook.script_path.as_deref().unwrap_or("")
                    )
                },
                detail: tr(
                    "フックスクリプトに +x 実行権限が付与されていません。",
                    "The hook script does not have +x executable permission.",
                )
                .into(),
                target_node_id: Some(hook.id.clone()),
                file_path: hook.script_path.clone(),
                quick_fix_id: hook
                    .script_path
                    .as_ref()
                    .map(|p| format!("fix-chmod:{p}")),
                quick_fix_label: Some(
                    tr("実行権限 (+x) を付与", "Add executable permission (+x)").into(),
                ),
            });
        }
    }

    // 3. 全ツール無制限継承の危険なサブエージェント（Blocker / Warning）
    for agent in &graph.agents {
        if agent.permission_matrix.unrestricted {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "UNRESTRICTED_AGENT".into(),
                severity: DiagnosticSeverity::Warning,
                category: "Agents".into(),
                title: if en {
                    format!("Unrestricted tool agent: {}", agent.name)
                } else {
                    format!("ツール無制限エージェント: {}", agent.name)
                },
                detail: if en {
                    format!(
                        "{} omits `tools` in frontmatter and inherits all parent tools unrestricted. Explicitly declare least-privilege tools (e.g., Read, Grep, Glob).",
                        agent.rel_path
                    )
                } else {
                    format!(
                        "{} のフロントマターに `tools` 制限がなく、親セッションの全ツール権限を無制限に継承しています。最小権限（Read/Grep/Glob 等）を明示してください。",
                        agent.rel_path
                    )
                },
                target_node_id: Some(agent.id.clone()),
                file_path: Some(agent.rel_path.clone()),
                quick_fix_id: Some(format!("fix-agent-readonly:{}", agent.name)),
                quick_fix_label: Some(
                    tr(
                        "最小権限 (Read, Grep, Glob) に制限",
                        "Restrict to least privilege (Read, Grep, Glob)",
                    )
                    .into(),
                ),
            });
        }
    }

    // 4. 自然言語ルール（Soft Rule）がフックで保護されていない（Warning）
    for rule in &graph.soft_rules {
        if !rule.enforced && rule.kind != crate::ir::SoftRuleKind::Convention {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "UNENFORCED_SOFT_RULE".into(),
                severity: DiagnosticSeverity::Warning,
                category: "Guardrails".into(),
                title: if en {
                    format!(
                        "Unenforced natural-language rule: {}",
                        rule.target_pattern.as_deref().unwrap_or(&rule.source_path)
                    )
                } else {
                    format!(
                        "未保護の自然言語ルール: {}",
                        rule.target_pattern.as_deref().unwrap_or(&rule.source_path)
                    )
                },
                detail: if en {
                    format!(
                        "{}:{} \"{}\" is only written in prose and not enforced by a deterministic hook or permissions.deny.",
                        rule.source_path, rule.line_number, rule.text
                    )
                } else {
                    format!(
                        "{}:{} 「{}」は自然言語の記述のみで、決定論的フックまたは permissions.deny で強制されていません。",
                        rule.source_path, rule.line_number, rule.text
                    )
                },
                target_node_id: Some(format!("ctx:{}", rule.source_path)),
                file_path: Some(rule.source_path.clone()),
                quick_fix_id: Some(format!("fix-soft-rule:{}", rule.id)),
                quick_fix_label: Some(if en {
                    format!("Convert to {} hook", rule.suggested_stage.as_str())
                } else {
                    format!("{} フックへ自動変換", rule.suggested_stage.as_str())
                }),
            });
        }
    }

    // 5. AGENTS.md と CLAUDE.md の重複（Warning）
    if let Some(dup) = &graph.duplication {
        if !dup.already_imports_agents && dup.overlap_ratio >= 0.45 {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "DUPLICATE_ROOT_CONTEXT".into(),
                severity: DiagnosticSeverity::Warning,
                category: "Context".into(),
                title: if en {
                    format!(
                        "AGENTS.md and CLAUDE.md overlap by {:.0}%",
                        dup.overlap_ratio * 100.0
                    )
                } else {
                    format!(
                        "AGENTS.md と CLAUDE.md が {:.0}% 重複しています",
                        dup.overlap_ratio * 100.0
                    )
                },
                detail: tr(
                    "同じルールやコマンドが2ファイルに二重管理され、トークン消費とルール乖離の原因になっています。CLAUDE.md から `@AGENTS.md` を参照し差分のみに統合できます。",
                    "Duplicated rules across both files waste tokens and risk drift. Consolidate CLAUDE.md to import `@AGENTS.md` and keep only Claude-specific notes.",
                )
                .into(),
                target_node_id: Some("ctx:CLAUDE.md".into()),
                file_path: Some("CLAUDE.md".into()),
                quick_fix_id: Some("fix-consolidate-claude-md".into()),
                quick_fix_label: Some(
                    tr(
                        "CLAUDE.md を @AGENTS.md 参照へ統合",
                        "Consolidate CLAUDE.md to @AGENTS.md import",
                    )
                    .into(),
                ),
            });
        }
    }

    // 6. ワークフロー／自律ループの構造チェック
    for wf in &graph.workflows {
        let has_feedback = wf.edges.iter().any(|e| e.is_feedback);
        let has_gate = wf
            .nodes
            .iter()
            .any(|n| matches!(n.kind, LoopNodeKind::ScriptGate | LoopNodeKind::CriticGate));
        if has_feedback && wf.loop_frames.is_empty() {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "UNBOUNDED_LOOP".into(),
                severity: DiagnosticSeverity::Blocker,
                category: "Loops".into(),
                title: if en {
                    format!("Unbounded feedback loop: {}", wf.name)
                } else {
                    format!("反復上限未設定のループ: {}", wf.name)
                },
                detail: tr(
                    "フィードバックループに LoopFrame（最大反復回数・終了条件・エスカレーション先）が定義されていません。暴走リスクがあります。",
                    "This feedback loop has no LoopFrame (max iterations, exit condition, escalation target), risking runaway execution.",
                )
                .into(),
                target_node_id: Some(wf.id.clone()),
                file_path: Some(wf.rel_path.clone()),
                quick_fix_id: None,
                quick_fix_label: None,
            });
        }
        if !has_gate {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "WORKFLOW_WITHOUT_GATE".into(),
                severity: DiagnosticSeverity::Warning,
                category: "Loops".into(),
                title: if en {
                    format!("Workflow without verification gate: {}", wf.name)
                } else {
                    format!("検証ゲートなしのワークフロー: {}", wf.name)
                },
                detail: tr(
                    "ScriptGate または CriticGate が含まれていません。自律完了前に決定論的検証を挟んでください。",
                    "No ScriptGate or CriticGate is present. Add deterministic verification before autonomous completion.",
                )
                .into(),
                target_node_id: Some(wf.id.clone()),
                file_path: Some(wf.rel_path.clone()),
                quick_fix_id: None,
                quick_fix_label: None,
            });
        }
        if wf.compiled_command_path.is_none() {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "UNCOMPILED_WORKFLOW".into(),
                severity: DiagnosticSeverity::Optimization,
                category: "Loops".into(),
                title: if en {
                    format!("Uncompiled workflow: {}", wf.name)
                } else {
                    format!("未コンパイルのワークフロー: {}", wf.name)
                },
                detail: if en {
                    format!(
                        "Workflow `{}` has not been compiled into an executable slash command (`.claude/commands/run-{}.md`) or gate script yet.",
                        wf.name, wf.name
                    )
                } else {
                    format!(
                        "ワークフロー `{}` はまだ実行用スラッシュコマンド（`.claude/commands/run-{}.md`）や検証スクリプトへコンパイルされていません。",
                        wf.name, wf.name
                    )
                },
                target_node_id: Some(wf.id.clone()),
                file_path: Some(wf.rel_path.clone()),
                quick_fix_id: Some(format!("fix-compile-wf:{}", wf.name)),
                quick_fix_label: Some(
                    tr(
                        "コマンド＆ゲートスクリプトへコンパイル",
                        "Compile to command & gate script",
                    )
                    .into(),
                ),
            });
        }
    }

    // 7. 孤立スキル＆発火条件品質チェック（Optimization）
    for skill in &graph.skills {
        // 自動発火が有効なスキルは参照がなくても発動するため、孤立の対象から外す
        if skill.is_orphan() {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "ORPHAN_SKILL".into(),
                severity: DiagnosticSeverity::Optimization,
                category: "Bundles".into(),
                title: if en {
                    format!("Orphan skill: {}", skill.name)
                } else {
                    format!("孤立スキル: {}", skill.name)
                },
                detail: if en {
                    format!(
                        "Skill `{}` disables auto-invocation (`disable-model-invocation: true`) and is not referenced by any workflow, command, agent, or AGENTS.md, so it only runs when a user invokes it manually.",
                        skill.name
                    )
                } else {
                    format!(
                        "スキル `{}` は自動発火が無効（`disable-model-invocation: true`）で、ワークフロー・コマンド・エージェント・AGENTS.md のいずれからも参照されていないため、ユーザーが手動で呼び出したときしか実行されません。",
                        skill.name
                    )
                },
                target_node_id: Some(skill.id.clone()),
                file_path: Some(skill.skill_md_path.clone()),
                quick_fix_id: None,
                quick_fix_label: None,
            });
        }
        let desc_lower = skill.description.to_ascii_lowercase();
        // 自動発火が無効なスキルは description で発動しないため、発火条件の質を問わない
        if !skill.auto_invocation_disabled
            && (skill.description.trim().len() < 20
                || (!desc_lower.contains("use ")
                    && !skill.description.contains("とき")
                    && !skill.description.contains("場合")))
        {
            diags.push(Diagnostic {
                id: next_id(),
                broken_import: None,
                code: "WEAK_SKILL_TRIGGER".into(),
                severity: DiagnosticSeverity::Optimization,
                category: "Bundles".into(),
                title: if en {
                    format!("Weak skill trigger description: {}", skill.name)
                } else {
                    format!("スキル発火条件が曖昧: {}", skill.name)
                },
                detail: tr(
                    "フロントマターの `description` に「いつ発動すべきか（Use when ... / 〜するときに使用）」を明記すると自律発火精度が大幅に向上します。",
                    "Specify when the skill should activate (e.g., \"Use when ...\") in frontmatter `description` to improve autonomous trigger accuracy.",
                )
                .into(),
                target_node_id: Some(skill.id.clone()),
                file_path: Some(skill.skill_md_path.clone()),
                quick_fix_id: None,
                quick_fix_label: None,
            });
        }
        for script in &skill.scripts {
            if !script.executable && (script.rel_path.ends_with(".sh") || script.rel_path.ends_with(".py")) {
                diags.push(Diagnostic {
                    id: next_id(),
                    broken_import: None,
                    code: "SKILL_SCRIPT_NOT_EXECUTABLE".into(),
                    severity: DiagnosticSeverity::Warning,
                    category: "Bundles".into(),
                    title: if en {
                        format!("Skill script not executable: {}", script.name)
                    } else {
                        format!("スキルスクリプトに実行権限なし: {}", script.name)
                    },
                    detail: if en {
                        format!("`{}` does not have +x executable permission.", script.rel_path)
                    } else {
                        format!("`{}` に +x 実行権限が付与されていません。", script.rel_path)
                    },
                    target_node_id: Some(skill.id.clone()),
                    file_path: Some(script.rel_path.clone()),
                    quick_fix_id: Some(format!("fix-chmod:{}", script.rel_path)),
                    quick_fix_label: Some(
                        tr("実行権限 (+x) を付与", "Add executable permission (+x)").into(),
                    ),
                });
            }
        }
    }

    // 8. 常時コンテキスト予算超過チェック（Warning / Optimization）
    if graph.always_on_tokens > graph.token_budget {
        diags.push(Diagnostic {
            id: next_id(),
            broken_import: None,
            code: "CONTEXT_BUDGET_EXCEEDED".into(),
            severity: DiagnosticSeverity::Warning,
            category: "Context".into(),
            title: if en {
                format!(
                    "Always-on context budget exceeded ({} / {} tokens)",
                    graph.always_on_tokens, graph.token_budget
                )
            } else {
                format!(
                    "常時コンテキスト予算超過 ({} / {} tokens)",
                    graph.always_on_tokens, graph.token_budget
                )
            },
            detail: tr(
                "常時読込のコンテキストが肥大化しています。詳細手順は Skill の `references/` またはパス限定 `.claude/rules/` へ分離してください。",
                "Always-on context is too large. Move detailed procedures into Skill `references/` or path-scoped `.claude/rules/`.",
            )
            .into(),
            target_node_id: Some("ctx:AGENTS.md".into()),
            file_path: Some("AGENTS.md".into()),
            quick_fix_id: None,
            quick_fix_label: None,
        });
    }

    // 9. Stop 検証フックが未設定の場合の提案
    if !graph.hooks.iter().any(|h| h.stage == HookStage::Stop) && !graph.detected_scripts.is_empty() {
        diags.push(Diagnostic {
            id: next_id(),
            broken_import: None,
            code: "MISSING_STOP_HOOK".into(),
            severity: DiagnosticSeverity::Optimization,
            category: "Guardrails".into(),
            title: tr("Stop 検証フックが未設定です", "No Stop verification hook configured").into(),
            detail: tr(
                "エージェントが終了する前にテストや型検査を自動実行する Stop フックを配置すると、未検証のまま終了する失敗を防げます。",
                "Configure a Stop hook to automatically run tests or typechecks before the agent finishes, preventing unverified completions.",
            )
            .into(),
            target_node_id: None,
            file_path: Some(".claude/settings.json".into()),
            quick_fix_id: None,
            quick_fix_label: None,
        });
    }

    diags.sort_by_key(|d| d.severity);
    diags
}

/// 診断の `quick_fix_id` から即座に Diff プレビュー可能な `TransactionPlan` を生成する。
pub fn generate_quick_fix(
    repo_root: &Path,
    graph: &HarnessGraph,
    quick_fix_id: &str,
) -> Result<TransactionPlan> {
    if quick_fix_id == "fix-consolidate-claude-md" {
        return build_consolidate_claude_md_plan(repo_root, graph);
    }

    if let Some(rule_id) = quick_fix_id.strip_prefix("fix-soft-rule:") {
        let rule = graph
            .soft_rules
            .iter()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| anyhow::anyhow!("対象ルールが見つかりません: {rule_id}"))?;
        return compile_soft_rule_to_guardrail(repo_root, rule);
    }

    if let Some(wf_name) = quick_fix_id.strip_prefix("fix-compile-wf:") {
        let wf = graph
            .workflows
            .iter()
            .find(|w| w.name == wf_name)
            .ok_or_else(|| anyhow::anyhow!("ワークフローが見つかりません: {wf_name}"))?;
        return crate::compiler::compile_loop_graph(
            repo_root,
            wf,
            &crate::compiler::CompileOptions::default(),
        );
    }

    if let Some(agent_name) = quick_fix_id.strip_prefix("fix-agent-readonly:") {
        let agent = graph
            .agents
            .iter()
            .find(|a| a.name == agent_name)
            .ok_or_else(|| anyhow::anyhow!("エージェントが見つかりません: {agent_name}"))?;
        let mut parsed = crate::frontmatter::parse_frontmatter(&agent.raw_content);
        parsed.fields.insert(
            "tools".to_string(),
            serde_yaml::Value::String("Read, Grep, Glob".to_string()),
        );
        let updated = crate::frontmatter::render_frontmatter(&parsed.fields, &parsed.body);
        return build_single_file_plan(
            repo_root,
            &agent.rel_path,
            updated,
            if current_locale().is_en() {
                format!("Restrict agent '{}' to least privilege (Read, Grep, Glob)", agent.name)
            } else {
                format!("エージェント '{}' を最小権限 (Read, Grep, Glob) に制限", agent.name)
            },
        );
    }

    if let Some(hook_id) = quick_fix_id.strip_prefix("fix-hook-stdin:") {
        let hook = graph
            .hooks
            .iter()
            .find(|h| h.id == hook_id)
            .ok_or_else(|| anyhow::anyhow!("フックが見つかりません: {hook_id}"))?;
        let script_rel = ".harness/hooks/post-edit-lint.sh".to_string();
        let base_cmd = hook
            .command
            .replace("$CLAUDE_FILE_PATHS", "\"$FILE_PATH\"")
            .replace("${CLAUDE_FILE_PATHS}", "\"$FILE_PATH\"");
        let script_content = format!(
            r#"#!/usr/bin/env sh
# Fixed hook script by CC Harness Studio (reads file_path from stdin JSON)
set -eu

PAYLOAD="$(cat)"
FILE_PATH="$(printf '%s' "$PAYLOAD" | python3 -c 'import json,sys; d=json.load(sys.stdin); ti=d.get("tool_input") or {{}}; print(ti.get("file_path") or ti.get("path") or "")' 2>/dev/null || true)"

if [ -z "$FILE_PATH" ]; then
  exit 0
fi

{base_cmd}
"#
        );

        let settings_path = ".claude/settings.json";
        let existing = fs::read_to_string(repo_root.join(settings_path)).ok();
        let root_val = existing
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        let mut hooks_map = root_val
            .get("hooks")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        if let Some(stage_arr) = hooks_map
            .get_mut(hook.stage.as_str())
            .and_then(|v| v.as_array_mut())
        {
            for entry in stage_arr.iter_mut() {
                if let Some(inner_hooks) = entry.get_mut("hooks").and_then(|v| v.as_array_mut()) {
                    for h in inner_hooks.iter_mut() {
                        if h.get("command").and_then(|c| c.as_str()) == Some(hook.command.as_str()) {
                            h["command"] = serde_json::Value::String(format!("sh {script_rel}"));
                        }
                    }
                }
            }
        }
        let merged = merge_settings_json(
            existing.as_deref(),
            Some(serde_json::Value::Object(hooks_map)),
            None,
        )?;
        return build_transaction_plan(
            repo_root,
            tr(
                "フックの $CLAUDE_FILE_PATHS 誤記を stdin JSON 解析へ修正",
                "Fix $CLAUDE_FILE_PATHS hook to parse stdin JSON",
            ),
            tr(
                "Claude Code フック仕様に準拠するスクリプトを生成し settings.json を更新します",
                "Generates a Claude Code compliant hook script and updates settings.json",
            ),
            vec![(script_rel, script_content), (settings_path.into(), merged)],
        );
    }

    if let Some(rel_path) = quick_fix_id.strip_prefix("fix-chmod:") {
        let content = fs::read_to_string(repo_root.join(rel_path))?;
        let mut plan = build_single_file_plan(
            repo_root,
            rel_path,
            content,
            if current_locale().is_en() {
                format!("Add executable permission (+x): {rel_path}")
            } else {
                format!("実行権限 (+x) を付与: {rel_path}")
            },
        )?;
        for c in &mut plan.changes {
            c.executable = true;
        }
        return Ok(plan);
    }

    if current_locale().is_en() {
        bail!("Unknown Quick Fix ID: {quick_fix_id}")
    } else {
        bail!("未知の Quick Fix ID です: {quick_fix_id}")
    }
}
