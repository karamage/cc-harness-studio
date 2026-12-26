//! ダイレクト・ワイヤリング（Topology ノード間配線）、クイック作成、構造化フォーム更新エンジン。

use crate::frontmatter::{parse_frontmatter, render_frontmatter};
use crate::i18n::{current_locale, tr};
use crate::ir::{HarnessGraph, HookStage, PermissionPolicy, ToolPermissionMatrix, TransactionPlan};
use crate::sandbox::{build_single_file_plan, build_transaction_plan, merge_settings_json};
use crate::workflow::builtin_templates;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Topology Canvas 上で source ノードから target ノードへ線を引いたときの自動結線処理。
pub fn wire_topology_nodes(
    repo_root: &Path,
    graph: &HarnessGraph,
    source_id: &str,
    target_id: &str,
) -> Result<TransactionPlan> {
    let en = current_locale().is_en();
    if source_id == target_id {
        bail!("{}", tr("同じノード同士は接続できません", "Cannot connect a node to itself"));
    }

    // 1. Context -> Context: `@path` インポートを挿入
    if source_id.starts_with("ctx:") && target_id.starts_with("ctx:") {
        let src = graph
            .contexts
            .iter()
            .find(|c| c.id == source_id)
            .ok_or_else(|| anyhow!("{}", tr("接続元コンテキストが見つかりません", "Source context not found")))?;
        let dst = graph
            .contexts
            .iter()
            .find(|c| c.id == target_id)
            .ok_or_else(|| anyhow!("{}", tr("接続先コンテキストが見つかりません", "Target context not found")))?;
        let import_line = format!("@{}", dst.rel_path);
        if src.content.contains(&import_line) {
            if en {
                bail!("{} already imports {}", src.rel_path, import_line);
            } else {
                bail!("{} は既に {} をインポートしています", src.rel_path, import_line);
            }
        }
        let updated = format!("{}\n\nSee also {import_line}.\n", src.content.trim_end());
        return build_single_file_plan(
            repo_root,
            &src.rel_path,
            updated,
            if en {
                format!("Wire: {} -> {} (add @import)", src.name, dst.name)
            } else {
                format!("配線: {} -> {} (@import 追加)", src.name, dst.name)
            },
        );
    }

    // 2. Agent -> Skill: エージェント本文へスキル呼び出し指示を追加
    if source_id.starts_with("agent:") && target_id.starts_with("skill:") {
        let agent = graph
            .agents
            .iter()
            .find(|a| a.id == source_id)
            .ok_or_else(|| anyhow!("{}", tr("エージェントが見つかりません", "Agent not found")))?;
        let skill = graph
            .skills
            .iter()
            .find(|s| s.id == target_id)
            .ok_or_else(|| anyhow!("{}", tr("スキルが見つかりません", "Skill not found")))?;
        let updated = format!(
            "{}\n\n- When relevant, invoke the `{}` skill (`{}`).\n",
            agent.raw_content.trim_end(),
            skill.name,
            skill.skill_md_path
        );
        return build_single_file_plan(
            repo_root,
            &agent.rel_path,
            updated,
            if en {
                format!("Wire: Agent '{}' -> Skill '{}'", agent.name, skill.name)
            } else {
                format!("配線: Agent '{}' -> Skill '{}'", agent.name, skill.name)
            },
        );
    }

    // 3. Agent -> MCP: エージェントの tools に `mcp__<name>__*` を追加
    if source_id.starts_with("agent:") && target_id.starts_with("mcp:") {
        let agent = graph
            .agents
            .iter()
            .find(|a| a.id == source_id)
            .ok_or_else(|| anyhow!("{}", tr("エージェントが見つかりません", "Agent not found")))?;
        let mcp = graph
            .mcps
            .iter()
            .find(|m| m.id == target_id)
            .ok_or_else(|| anyhow!("{}", tr("MCP サーバーが見つかりません", "MCP server not found")))?;
        let mut parsed = parse_frontmatter(&agent.raw_content);
        let mut tools = parsed.get_string_list("tools");
        let mcp_glob = format!("mcp__{}__*", mcp.name);
        if !tools.contains(&mcp_glob) {
            tools.push(mcp_glob.clone());
        }
        parsed.fields.insert(
            "tools".to_string(),
            serde_yaml::Value::String(tools.join(", ")),
        );
        let updated = render_frontmatter(&parsed.fields, &parsed.body);
        return build_single_file_plan(
            repo_root,
            &agent.rel_path,
            updated,
            if en {
                format!("Wire: Agent '{}' -> MCP '{}'", agent.name, mcp.name)
            } else {
                format!("配線: Agent '{}' -> MCP '{}'", agent.name, mcp.name)
            },
        );
    }

    // 4. Command -> Skill / Agent / Workflow: コマンド本文に参照を追記
    if source_id.starts_with("cmd:") {
        let cmd = graph
            .commands
            .iter()
            .find(|c| c.id == source_id)
            .ok_or_else(|| anyhow!("{}", tr("コマンドが見つかりません", "Command not found")))?;
        let addition = if let Some(skill) = graph.skills.iter().find(|s| s.id == target_id) {
            format!("- Invoke the `{}` skill.", skill.name)
        } else if let Some(agent) = graph.agents.iter().find(|a| a.id == target_id) {
            format!("- Delegate verification to the `{}` subagent.", agent.name)
        } else if let Some(wf) = graph.workflows.iter().find(|w| w.id == target_id) {
            format!("- Follow the `{}` workflow (`{}`).", wf.name, wf.rel_path)
        } else if en {
            bail!("Auto-wiring is not supported for {source_id} -> {target_id}");
        } else {
            bail!("このノード間の自動配線は未サポートです: {source_id} -> {target_id}");
        };
        let updated = format!("{}\n\n{addition}\n", cmd.raw_content.trim_end());
        return build_single_file_plan(
            repo_root,
            &cmd.rel_path,
            updated,
            if en {
                format!("Wire: {} -> {}", cmd.slash, target_id)
            } else {
                format!("配線: {} -> {}", cmd.slash, target_id)
            },
        );
    }

    // 5. Context -> Skill / Command: コンテキストにガイド参照を追記
    if source_id.starts_with("ctx:") && target_id.starts_with("skill:") {
        let ctx = graph
            .contexts
            .iter()
            .find(|c| c.id == source_id)
            .ok_or_else(|| anyhow!("{}", tr("コンテキストが見つかりません", "Context not found")))?;
        let skill = graph
            .skills
            .iter()
            .find(|s| s.id == target_id)
            .ok_or_else(|| anyhow!("{}", tr("スキルが見つかりません", "Skill not found")))?;
        let updated = format!(
            "{}\n\n- Use the `{}` skill when {}.",
            ctx.content.trim_end(),
            skill.name,
            if skill.description.is_empty() {
                "applicable"
            } else {
                &skill.description
            }
        );
        return build_single_file_plan(
            repo_root,
            &ctx.rel_path,
            format!("{updated}\n"),
            if en {
                format!("Wire: {} -> Skill '{}'", ctx.name, skill.name)
            } else {
                format!("配線: {} -> Skill '{}'", ctx.name, skill.name)
            },
        );
    }

    if en {
        bail!("No auto-wiring rule defined for {source_id} -> {target_id}")
    } else {
        bail!("この組み合わせ（{source_id} -> {target_id}）の自動配線ルールは定義されていません")
    }
}

/// 新規ハーネス資産のクイック作成リクエスト。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CreateAssetRequest {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub target_dir: Option<String>,
}

/// テンプレート付きで新規 Agent / Skill Bundle / Loop / Hook / Context / MCP / Command を生成する。
pub fn build_create_asset_plan(
    repo_root: &Path,
    req: &CreateAssetRequest,
) -> Result<TransactionPlan> {
    let en = current_locale().is_en();
    let slug = sanitize_name(&req.name);
    if slug.is_empty() {
        bail!("{}", tr("名前を指定してください", "Please specify a name"));
    }
    let desc = if req.description.trim().is_empty() {
        format!("{slug} harness asset")
    } else {
        req.description.trim().to_string()
    };

    match req.kind.as_str() {
        "skill" => {
            let dir = format!(".claude/skills/{slug}");
            let skill_md = format!(
                r#"---
name: {slug}
description: Use when {desc}. Trigger automatically when the task requires {slug}.
allowed-tools: Read, Grep, Glob, Bash
---

# {slug}

## When to use

- {desc}

## Procedure

1. Inspect the target scope and read `references/checklist.md`.
2. Execute the deterministic helper script:
   ```sh
   sh {dir}/scripts/run.sh
   ```
3. Verify the output and report concrete file/line findings.
"#
            );
            let script_sh = format!(
                r#"#!/usr/bin/env sh
# Bundled deterministic script for skill: {slug}
set -eu

echo "[skill:{slug}] Running verification helper..."
# TODO: Replace with project-specific command
exit 0
"#
            );
            let ref_md = format!(
                "# {slug} Reference Checklist\n\n- Confirm inputs before mutating state.\n- Record verification evidence.\n"
            );
            build_transaction_plan(
                repo_root,
                if en {
                    format!("Create Skill Bundle: {slug}")
                } else {
                    format!("新規 Skill Bundle 作成: {slug}")
                },
                tr(
                    "SKILL.md + scripts/run.sh + references/checklist.md のバンドルを生成します",
                    "Generates SKILL.md + scripts/run.sh + references/checklist.md bundle",
                ),
                vec![
                    (format!("{dir}/SKILL.md"), skill_md),
                    (format!("{dir}/scripts/run.sh"), script_sh),
                    (format!("{dir}/references/checklist.md"), ref_md),
                ],
            )
        }
        "agent" => {
            let path = format!(".claude/agents/{slug}.md");
            let content = format!(
                r#"---
name: {slug}
description: {desc}
model: sonnet
tools: Read, Grep, Glob
---

# Agent Role: {slug}

## Mission

{desc}

## Handoff Schema

Return findings in this structured format:
- **Status**: `PASS` | `CHANGES_REQUESTED`
- **Findings**: file, line, severity, concrete fix
- **Next Action**: exact step for the caller
"#
            );
            build_single_file_plan(
                repo_root,
                &path,
                content,
                if en {
                    format!("Create Subagent: {slug}")
                } else {
                    format!("新規 Subagent 作成: {slug}")
                },
            )
        }
        "command" => {
            let path = format!(".claude/commands/{slug}.md");
            let content = format!(
                r#"---
description: {desc}
argument-hint: "<scope or task>"
---

# /{slug}

Task: `$ARGUMENTS`

1. Read `AGENTS.md` and identify impacted files.
2. Execute the scoped changes with verification.
3. Report summary and verification command results.
"#
            );
            build_single_file_plan(
                repo_root,
                &path,
                content,
                if en {
                    format!("Create Command: /{slug}")
                } else {
                    format!("新規 Command 作成: /{slug}")
                },
            )
        }
        "context" => {
            let path = if let Some(dir) = &req.target_dir {
                let clean = dir.trim().trim_matches('/');
                if clean.is_empty() {
                    format!(".claude/rules/{slug}.md")
                } else {
                    format!("{clean}/AGENTS.md")
                }
            } else {
                format!(".claude/rules/{slug}.md")
            };
            let content = if path.starts_with(".claude/rules/") {
                format!(
                    r#"---
paths:
  - "**/*"
---

# Rule: {slug}

{desc}

## Guidelines

- Keep changes minimal and verifiable.
"#
                )
            } else {
                format!(
                    "# {slug} Context\n\n{desc}\n\n## Local Commands\n\n```sh\n# Add package-specific verification commands\n```\n"
                )
            };
            build_single_file_plan(
                repo_root,
                &path,
                content,
                if en {
                    format!("Create Context: {path}")
                } else {
                    format!("新規 Context 作成: {path}")
                },
            )
        }
        "hook" => {
            let stage_str = req.stage.as_deref().unwrap_or("PreToolUse");
            let stage = HookStage::from_str(stage_str)
                .ok_or_else(|| anyhow!("不正なフックステージ: {stage_str}"))?;
            let script_rel = format!(".harness/hooks/{slug}.sh");
            let script_body = if let Some(cmd) = &req.command {
                if !cmd.trim().is_empty() {
                    format!(
                        "#!/usr/bin/env sh\n# {desc}\nset -eu\n{cmd}\n"
                    )
                } else {
                    default_hook_script(&slug, &desc, stage)
                }
            } else {
                default_hook_script(&slug, &desc, stage)
            };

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
            let stage_arr = hooks_map
                .entry(stage.as_str().to_string())
                .or_insert_with(|| serde_json::json!([]));
            if let Some(arr) = stage_arr.as_array_mut() {
                let mut entry = serde_json::json!({
                    "hooks": [{
                        "type": "command",
                        "command": format!("sh {script_rel}")
                    }]
                });
                if let Some(m) = &req.matcher {
                    if !m.trim().is_empty() {
                        entry["matcher"] = serde_json::Value::String(m.trim().to_string());
                    }
                } else if matches!(stage, HookStage::PreToolUse | HookStage::PostToolUse) {
                    entry["matcher"] = serde_json::Value::String("Edit|Write".to_string());
                }
                arr.push(entry);
            }
            let merged = merge_settings_json(
                existing.as_deref(),
                Some(serde_json::Value::Object(hooks_map)),
                None,
            )?;
            build_transaction_plan(
                repo_root,
                if en {
                    format!("Create Guardrail Hook: {} ({})", slug, stage.as_str())
                } else {
                    format!("新規 Guardrail Hook 作成: {} ({})", slug, stage.as_str())
                },
                tr(
                    "フックスクリプトと .claude/settings.json エントリを作成します",
                    "Creates the hook script and registers it in .claude/settings.json",
                ),
                vec![(script_rel, script_body), (settings_path.into(), merged)],
            )
        }
        "workflow" => {
            let tpl_id = req.template_id.as_deref().unwrap_or("feature-tdd-loop");
            let mut wf = builtin_templates()
                .into_iter()
                .find(|t| t.name == tpl_id)
                .unwrap_or_else(|| builtin_templates().remove(0));
            wf.name = slug.clone();
            wf.id = format!("wf:{slug}");
            wf.rel_path = format!(".harness/workflows/{slug}.md");
            if !req.description.trim().is_empty() {
                wf.description = req.description.trim().to_string();
            }
            let content = crate::workflow::serialize_workflow_md(&wf);
            build_single_file_plan(
                repo_root,
                &wf.rel_path,
                content,
                if en {
                    format!("Create Autonomous Loop: {slug}")
                } else {
                    format!("新規自律ループ作成: {slug}")
                },
            )
        }
        "mcp" => {
            let mcp_path = ".mcp.json";
            let existing = crate::mcp::claude_config(repo_root)?;
            let mut root = match existing {
                Some(text) => serde_json::from_str::<serde_json::Value>(&text)?,
                None => serde_json::json!({}),
            };
            if root.get("mcpServers").is_none() {
                root["mcpServers"] = serde_json::json!({});
            }
            if root["mcpServers"].get(&slug).is_some() {
                bail!("{}", tr("同名の MCP サーバーが既に存在します", "An MCP server with this name already exists"));
            }
            let cmd = req
                .command
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("npx");
            root["mcpServers"][&slug] = serde_json::json!({
                "command": cmd,
                "args": ["-y", format!("@modelcontextprotocol/server-{slug}")]
            });
            let content = format!("{}\n", serde_json::to_string_pretty(&root)?);
            build_single_file_plan(
                repo_root,
                mcp_path,
                content,
                if en {
                    format!("Add MCP Server: {slug}")
                } else {
                    format!("新規 MCP サーバー追加: {slug}")
                },
            )
        }
        other => {
            if en {
                bail!("Unknown asset kind: {other}")
            } else {
                bail!("未知のアセット種別です: {other}")
            }
        }
    }
}

fn default_hook_script(slug: &str, desc: &str, stage: HookStage) -> String {
    match stage {
        HookStage::PreToolUse | HookStage::PostToolUse => format!(
            r#"#!/usr/bin/env sh
# Guardrail hook: {slug} ({desc})
# Exit 0 = allow, Exit 2 = block and send stderr back to AI
set -eu

PAYLOAD="$(cat)"
FILE_PATH="$(printf '%s' "$PAYLOAD" | python3 -c 'import json,sys; d=json.load(sys.stdin); ti=d.get("tool_input") or {{}}; print(ti.get("file_path") or ti.get("path") or "")' 2>/dev/null || true)"

echo "[hook:{slug}] Checked target: $FILE_PATH"
exit 0
"#
        ),
        _ => format!(
            r#"#!/usr/bin/env sh
# Lifecycle hook: {slug} ({desc})
# Exit 0 = pass, Exit 2 = block completion and feed stderr back to AI
set -eu

echo "[hook:{slug}] Verification passed"
exit 0
"#
        ),
    }
}

/// サブエージェントのモデル・権限マトリクス構造化更新。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UpdateAgentMatrixRequest {
    pub agent_name: String,
    pub model: String,
    pub description: String,
    pub matrix: ToolPermissionMatrix,
    pub body: Option<String>,
}

pub fn build_update_agent_plan(
    repo_root: &Path,
    graph: &HarnessGraph,
    req: &UpdateAgentMatrixRequest,
) -> Result<TransactionPlan> {
    let agent = graph
        .agents
        .iter()
        .find(|a| a.name == req.agent_name)
        .ok_or_else(|| anyhow!("エージェントが見つかりません: {}", req.agent_name))?;
    let mut parsed = parse_frontmatter(&agent.raw_content);
    parsed.fields.insert(
        "name".to_string(),
        serde_yaml::Value::String(agent.name.clone()),
    );
    parsed.fields.insert(
        "description".to_string(),
        serde_yaml::Value::String(req.description.clone()),
    );
    if req.model.trim().is_empty() || req.model == "inherit" {
        parsed.fields.remove("model");
    } else {
        parsed.fields.insert(
            "model".to_string(),
            serde_yaml::Value::String(req.model.clone()),
        );
    }

    if req.matrix.unrestricted {
        parsed.fields.remove("tools");
    } else {
        let mut tools = Vec::new();
        if req.matrix.read {
            tools.push("Read".to_string());
        }
        if req.matrix.grep {
            tools.push("Grep".to_string());
        }
        if req.matrix.glob {
            tools.push("Glob".to_string());
        }
        if req.matrix.edit {
            tools.push("Edit".to_string());
        }
        if req.matrix.write {
            tools.push("Write".to_string());
        }
        if req.matrix.bash {
            if let Some(scope) = &req.matrix.bash_scope {
                if !scope.trim().is_empty() {
                    tools.push(format!("Bash({})", scope.trim()));
                } else {
                    tools.push("Bash".to_string());
                }
            } else {
                tools.push("Bash".to_string());
            }
        }
        for mcp_tool in &req.matrix.mcp_tools {
            if !mcp_tool.trim().is_empty() {
                tools.push(mcp_tool.trim().to_string());
            }
        }
        parsed.fields.insert(
            "tools".to_string(),
            serde_yaml::Value::String(tools.join(", ")),
        );
    }

    let body = req.body.as_deref().unwrap_or(&parsed.body);
    let rendered = render_frontmatter(&parsed.fields, body);
    build_single_file_plan(
        repo_root,
        &agent.rel_path,
        rendered,
        if current_locale().is_en() {
            format!("Update Subagent permissions: {}", agent.name)
        } else {
            format!("Subagent 権限更新: {}", agent.name)
        },
    )
}

/// Hooks ＆ Permissions 構造化保存リクエスト。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SaveGuardrailsRequest {
    pub hooks: Vec<HookEditorEntry>,
    pub permissions: PermissionPolicy,
    /// 編集を始めた時点のフック一覧。画面で消されたフックと、画面が知らないフックを区別する
    #[serde(default)]
    pub base_hooks: Vec<BaseHook>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HookEditorEntry {
    /// 既存のフックなら、スキャン結果の ID（`hook:<ステージ>:<番号>`）
    #[serde(default)]
    pub id: Option<String>,
    pub stage: HookStage,
    pub matcher: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct BaseHook {
    pub id: String,
    pub command: String,
}

/// 画面で編集した項目だけを既存の `.claude/settings.json` に反映する。
/// 画面で扱わないイベント・フックの種類・`timeout`・`defaultMode` などは元のまま残す。
pub fn build_save_guardrails_plan(
    repo_root: &Path,
    req: &SaveGuardrailsRequest,
) -> Result<TransactionPlan> {
    let settings_path = ".claude/settings.json";
    let existing = fs::read_to_string(repo_root.join(settings_path)).ok();
    let mut root: Value = match existing.as_deref() {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw).context(tr(
            ".claude/settings.json が正しい JSON ではないため保存できません",
            "Cannot save because .claude/settings.json is not valid JSON",
        ))?,
        _ => json!({}),
    };
    let obj = root.as_object_mut().ok_or_else(|| {
        anyhow!("{}", tr(
            ".claude/settings.json のルートはオブジェクトである必要があります",
            "The root of .claude/settings.json must be an object",
        ))
    })?;
    merge_hooks(object_entry(obj, "hooks")?, req)?;
    merge_permissions(object_entry(obj, "permissions")?, &req.permissions);
    for key in ["hooks", "permissions"] {
        if obj[key].as_object().is_some_and(Map::is_empty) {
            obj.shift_remove(key);
        }
    }

    build_single_file_plan(
        repo_root,
        settings_path,
        format!("{}\n", serde_json::to_string_pretty(&root)?),
        tr(
            "Guardrails (Hooks & Permissions) 設定を更新",
            "Update Guardrails (Hooks & Permissions)",
        ),
    )
}

/// `obj[key]` のオブジェクトを返す。なければ作り、別の型なら上書きせずエラーにする。
fn object_entry<'a>(obj: &'a mut Map<String, Value>, key: &str) -> Result<&'a mut Map<String, Value>> {
    obj.entry(key).or_insert_with(|| json!({})).as_object_mut().ok_or_else(|| {
        if current_locale().is_en() {
            anyhow!("`{key}` in .claude/settings.json must be an object")
        } else {
            anyhow!(".claude/settings.json の `{key}` はオブジェクトである必要があります")
        }
    })
}

fn merge_permissions(perms: &mut Map<String, Value>, policy: &PermissionPolicy) {
    for (key, rules) in [
        ("allow", &policy.allow),
        ("deny", &policy.deny),
        ("ask", &policy.ask),
    ] {
        if rules.is_empty() {
            perms.shift_remove(key);
        } else {
            perms.insert(key.into(), json!(rules));
        }
    }
}

/// 画面では matcher の省略と `*` を区別しない。
fn normalize_matcher(raw: &str) -> &str {
    let m = raw.trim();
    if m == "*" { "" } else { m }
}

fn set_matcher(entry: &mut Value, matcher: &str) {
    let Some(obj) = entry.as_object_mut() else {
        return;
    };
    match normalize_matcher(matcher) {
        "" => {
            obj.shift_remove("matcher");
        }
        m => {
            obj.insert("matcher".into(), json!(m));
        }
    }
}

fn merge_hooks(hooks: &mut Map<String, Value>, req: &SaveGuardrailsRequest) -> Result<()> {
    let edited: HashMap<&str, &HookEditorEntry> = req
        .hooks
        .iter()
        .filter_map(|h| Some((h.id.as_deref()?, h)))
        .collect();
    let mut found: Vec<BaseHook> = Vec::new();
    // 別のステージへ移すフックと、新しく追加するフック
    let mut appended: Vec<(HookStage, Value)> = Vec::new();

    for (stage_name, entries) in hooks.iter_mut() {
        // 番号の付け方は `scan::parse_settings_json` に合わせる
        let (Some(stage), Some(entries)) = (HookStage::from_str(stage_name), entries.as_array_mut())
        else {
            continue;
        };
        let mut idx = 0usize;
        let mut next_entries = Vec::new();
        for mut entry in std::mem::take(entries) {
            let matcher = entry.get("matcher").and_then(Value::as_str).unwrap_or("").to_string();
            let inner = match entry.get_mut("hooks").and_then(Value::as_array_mut) {
                Some(inner) if !inner.is_empty() => std::mem::take(inner),
                _ => {
                    next_entries.push(entry);
                    continue;
                }
            };
            let mut same = Vec::new();
            let mut split = Vec::new();
            for mut hook in inner {
                let id = format!("hook:{}:{idx}", stage.as_str());
                idx += 1;
                let key = if hook.get("command").is_some() { "command" } else { "prompt" };
                let command = hook.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                let edit = edited.get(id.as_str());
                found.push(BaseHook { id, command: command.clone() });
                let Some(edit) = edit else {
                    continue;
                };
                if edit.command != command {
                    hook[key] = json!(edit.command);
                }
                if edit.stage == stage
                    && normalize_matcher(&edit.matcher) == normalize_matcher(&matcher)
                {
                    same.push(hook);
                    continue;
                }
                // 同じ登録にある他のフックへ影響しないよう、別の登録に分ける
                let mut moved = entry.clone();
                moved["hooks"] = json!([hook]);
                set_matcher(&mut moved, &edit.matcher);
                if edit.stage == stage {
                    split.push(moved);
                } else {
                    appended.push((edit.stage, moved));
                }
            }
            if !same.is_empty() {
                entry["hooks"] = Value::Array(same);
                next_entries.push(entry);
            }
            next_entries.extend(split);
        }
        *entries = next_entries;
    }

    let sorted = |mut v: Vec<BaseHook>| {
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    };
    if sorted(found) != sorted(req.base_hooks.clone()) {
        bail!("{}", tr(
            "画面を開いたあとに .claude/settings.json のフックが変更されたため、保存を中止しました。再読み込みしてからやり直してください。",
            "Save cancelled because the hooks in .claude/settings.json changed after this screen was loaded. Reload and try again.",
        ));
    }

    for h in req.hooks.iter().filter(|h| h.id.is_none()) {
        let mut entry = json!({"hooks": [{"type": "command", "command": h.command}]});
        set_matcher(&mut entry, &h.matcher);
        appended.push((h.stage, entry));
    }
    for (stage, entry) in appended {
        hooks
            .entry(stage.as_str())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| {
                if current_locale().is_en() {
                    anyhow!("`hooks.{}` must be an array", stage.as_str())
                } else {
                    anyhow!("`hooks.{}` は配列である必要があります", stage.as_str())
                }
            })?
            .push(entry);
    }
    hooks.retain(|name, v| {
        HookStage::from_str(name).is_none() || !v.as_array().is_some_and(Vec::is_empty)
    });
    Ok(())
}

fn sanitize_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{apply_transaction, rollback_snapshot};
    use crate::scan::scan_repository;
    use tempfile::TempDir;

    #[test]
    fn quick_create_and_direct_wiring_end_to_end() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "# Root Guide\n").unwrap();

        // 1. Skill Bundle クイック作成（SKILL.md + scripts/run.sh + references/checklist.md）
        let skill_plan = build_create_asset_plan(
            tmp.path(),
            &CreateAssetRequest {
                kind: "skill".into(),
                name: "api-audit".into(),
                description: "auditing API routes".into(),
                template_id: None,
                stage: None,
                matcher: None,
                command: None,
                target_dir: None,
            },
        )
        .unwrap();
        assert_eq!(skill_plan.changes.len(), 3);
        let snap1 = apply_transaction(tmp.path(), &skill_plan, None).unwrap();

        // 2. Subagent + MCP クイック作成
        let agent_plan = build_create_asset_plan(
            tmp.path(),
            &CreateAssetRequest {
                kind: "agent".into(),
                name: "sec-critic".into(),
                description: "Security reviewer".into(),
                template_id: None,
                stage: None,
                matcher: None,
                command: None,
                target_dir: None,
            },
        )
        .unwrap();
        apply_transaction(tmp.path(), &agent_plan, None).unwrap();

        let mcp_plan = build_create_asset_plan(
            tmp.path(),
            &CreateAssetRequest {
                kind: "mcp".into(),
                name: "postgres".into(),
                description: "DB".into(),
                template_id: None,
                stage: None,
                matcher: None,
                command: Some("npx".into()),
                target_dir: None,
            },
        )
        .unwrap();
        apply_transaction(tmp.path(), &mcp_plan, None).unwrap();

        // 3. スキャンしてダイレクト配線（Agent -> Skill, Agent -> MCP）
        let graph = scan_repository(tmp.path()).unwrap();
        assert_eq!(graph.skills.len(), 1);
        assert_eq!(graph.skills[0].scripts.len(), 1);
        assert_eq!(graph.agents.len(), 1);
        assert_eq!(graph.mcps.len(), 1);

        let wire_mcp = wire_topology_nodes(tmp.path(), &graph, "agent:sec-critic", "mcp:postgres").unwrap();
        apply_transaction(tmp.path(), &wire_mcp, None).unwrap();

        let graph2 = scan_repository(tmp.path()).unwrap();
        assert!(graph2.agents[0]
            .permission_matrix
            .mcp_tools
            .contains(&"mcp__postgres__*".to_string()));
        assert!(graph2
            .topology_edges
            .iter()
            .any(|e| e.source == "agent:sec-critic" && e.target == "mcp:postgres"));

        // 4. スナップショット復元が効くことを確認
        rollback_snapshot(tmp.path(), &snap1.id).unwrap();
        assert!(!tmp.path().join(".claude/skills/api-audit/SKILL.md").exists());
    }

    const SETTINGS: &str = r#"{
      "model": "opus",
      "permissions": {
        "defaultMode": "plan",
        "allow": ["Read"],
        "disableBypassPermissionsMode": "disable",
        "additionalDirectories": ["../docs"]
      },
      "hooks": {
        "Notification": [{"hooks": [{"type": "command", "command": "notify"}]}],
        "PreToolUse": [{"matcher": "Edit", "hooks": [
          {"type": "command", "command": "a", "timeout": 5},
          {"type": "command", "command": "b", "async": true}
        ]}],
        "Stop": [{"matcher": "*", "hooks": [{"type": "prompt", "prompt": "check", "timeout": 30}]}]
      }
    }"#;

    /// 画面を開いた直後と同じ内容の保存リクエストを作る。
    fn guardrails_request(root: &Path) -> SaveGuardrailsRequest {
        let g = scan_repository(root).unwrap();
        SaveGuardrailsRequest {
            hooks: g
                .hooks
                .iter()
                .map(|h| HookEditorEntry {
                    id: Some(h.id.clone()),
                    stage: h.stage,
                    matcher: normalize_matcher(&h.matcher).into(),
                    command: h.command.clone(),
                })
                .collect(),
            base_hooks: g
                .hooks
                .iter()
                .map(|h| BaseHook { id: h.id.clone(), command: h.command.clone() })
                .collect(),
            permissions: g.permissions,
        }
    }

    fn settings_repo(raw: &str) -> TempDir {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".claude")).unwrap();
        fs::write(tmp.path().join(".claude/settings.json"), raw).unwrap();
        tmp
    }

    fn saved(root: &Path, req: &SaveGuardrailsRequest) -> Value {
        let plan = build_save_guardrails_plan(root, req).unwrap();
        serde_json::from_str(&plan.changes[0].new_content).unwrap()
    }

    #[test]
    fn saving_guardrails_without_edits_changes_nothing() {
        let tmp = settings_repo(SETTINGS);
        let original: Value = serde_json::from_str(SETTINGS).unwrap();
        assert_eq!(saved(tmp.path(), &guardrails_request(tmp.path())), original);
    }

    #[test]
    fn saving_guardrails_changes_only_edited_items() {
        let tmp = settings_repo(SETTINGS);
        let mut req = guardrails_request(tmp.path());
        let edit = |req: &mut SaveGuardrailsRequest, id: &str, f: &dyn Fn(&mut HookEditorEntry)| {
            f(req.hooks.iter_mut().find(|h| h.id.as_deref() == Some(id)).unwrap())
        };
        edit(&mut req, "hook:PreToolUse:1", &|h| h.matcher = "Write".into());
        edit(&mut req, "hook:Stop:0", &|h| h.command = "check again".into());
        req.hooks.push(HookEditorEntry {
            id: None,
            stage: HookStage::PostToolUse,
            matcher: "Edit".into(),
            command: "new".into(),
        });
        req.permissions.allow.clear();
        req.permissions.deny.push("Read(./.env)".into());

        let mut expected: Value = serde_json::from_str(SETTINGS).unwrap();
        expected["hooks"]["PreToolUse"] = json!([
            {"matcher": "Edit", "hooks": [{"type": "command", "command": "a", "timeout": 5}]},
            {"matcher": "Write", "hooks": [{"type": "command", "command": "b", "async": true}]}
        ]);
        expected["hooks"]["Stop"][0]["hooks"][0]["prompt"] = json!("check again");
        expected["hooks"]["PostToolUse"] =
            json!([{"matcher": "Edit", "hooks": [{"type": "command", "command": "new"}]}]);
        expected["permissions"]["deny"] = json!(["Read(./.env)"]);
        expected["permissions"].as_object_mut().unwrap().shift_remove("allow");
        assert_eq!(saved(tmp.path(), &req), expected);
    }

    #[test]
    fn removed_hooks_are_deleted_but_externally_added_hooks_stop_the_save() {
        let tmp = settings_repo(SETTINGS);
        let mut req = guardrails_request(tmp.path());
        req.hooks.retain(|h| h.stage != HookStage::Stop);
        assert!(saved(tmp.path(), &req)["hooks"].get("Stop").is_none());

        let mut changed: Value = serde_json::from_str(SETTINGS).unwrap();
        changed["hooks"]["Stop"][0]["hooks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "command", "command": "added elsewhere"}));
        fs::write(tmp.path().join(".claude/settings.json"), changed.to_string()).unwrap();
        assert!(build_save_guardrails_plan(tmp.path(), &req).is_err());
    }
}
