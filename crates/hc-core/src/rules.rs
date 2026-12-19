//! Soft-to-Hard Rule Extractor & Compiler。
//!
//! AGENTS.md / CLAUDE.md に自然言語で書かれた禁止事項・必須チェック（Soft Rule）を検出し、
//! 決定論的ガードレール（PreToolUse / Stop フック＋スクリプト、または permissions.deny）へ昇華させる。

use crate::ir::{
    ContextLayer, GuardrailHook, HookStage, PermissionPolicy, SoftRule, SoftRuleKind,
    TransactionPlan,
};
use crate::sandbox::{build_transaction_plan, merge_settings_json};
use anyhow::{Result, bail};
use regex::Regex;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

fn backtick_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"`([^`\n]+)`").unwrap())
}

/// コンテキスト層群から自然言語ルール（Soft Rule）を抽出し、
/// 既存のフック・権限ポリシーで強制されているかを照合する。
pub fn extract_soft_rules(
    repo_root: &Path,
    contexts: &[ContextLayer],
    hooks: &[GuardrailHook],
    permissions: &PermissionPolicy,
) -> Vec<SoftRule> {
    let mut rules = Vec::new();
    let mut counter = 0usize;

    for ctx in contexts {
        for (line_idx, raw_line) in ctx.content.lines().enumerate() {
            let trimmed = raw_line.trim();
            if !(trimmed.starts_with("- ") || trimmed.starts_with("* ")) {
                continue;
            }
            let text = trimmed[2..].trim();
            let lower = text.to_ascii_lowercase();

            let extracted = classify_soft_rule(text, &lower);
            if let Some((kind, target_pattern, suggested_stage)) = extracted {
                counter += 1;
                let enforced_by = find_enforcement(
                    repo_root,
                    kind,
                    target_pattern.as_deref(),
                    hooks,
                    permissions,
                );
                rules.push(SoftRule {
                    id: format!("soft-rule-{counter}"),
                    source_path: ctx.rel_path.clone(),
                    line_number: line_idx + 1,
                    text: text.to_string(),
                    kind,
                    target_pattern,
                    enforced: enforced_by.is_some(),
                    enforced_by,
                    suggested_stage,
                });
            }
        }
    }

    rules
}

fn classify_soft_rule(
    text: &str,
    lower: &str,
) -> Option<(SoftRuleKind, Option<String>, HookStage)> {
    let backticks: Vec<String> = backtick_re()
        .captures_iter(text)
        .map(|c| c[1].trim().to_string())
        .collect();

    // 1. 秘密ファイル・.env の読み取り／コミット禁止
    if (lower.contains(".env") || lower.contains("secret") || text.contains("秘密鍵") || text.contains("シークレット"))
        && (lower.contains("never")
            || lower.contains("do not")
            || lower.contains("don't")
            || text.contains("禁止")
            || text.contains("しない")
            || text.contains("触らない"))
    {
        let pat = backticks
            .iter()
            .find(|b| b.contains(".env") || b.contains("secret") || b.contains(".key"))
            .cloned()
            .unwrap_or_else(|| ".env".to_string());
        return Some((SoftRuleKind::ForbidReadSecret, Some(pat), HookStage::PreToolUse));
    }

    // 2. 特定ディレクトリ・生成ファイルの手編集禁止
    let is_forbid_edit = (lower.contains("never edit")
        || lower.contains("do not edit")
        || lower.contains("don't edit")
        || lower.contains("never modify")
        || text.contains("手編集")
        || text.contains("直接編集")
        || text.contains("編集禁止")
        || text.contains("書き換えない"))
        && !backticks.is_empty();
    if is_forbid_edit {
        let pat = backticks
            .iter()
            .find(|b| b.contains('/') || b.contains('*') || b.contains('.'))
            .or_else(|| backticks.first())
            .cloned();
        return Some((SoftRuleKind::ForbidEditPath, pat, HookStage::PreToolUse));
    }

    // 3. 完了前・コミット前のテスト／Lint 必須ルール
    let is_require_cmd = (lower.contains("must pass")
        || lower.contains("always run")
        || lower.contains("before commit")
        || lower.contains("before every commit")
        || lower.contains("before stopping")
        || text.contains("必ず")
        || text.contains("テストを通"))
        && (lower.contains("test")
            || lower.contains("lint")
            || lower.contains("check")
            || lower.contains("build")
            || !backticks.is_empty());
    if is_require_cmd {
        let cmd = backticks
            .iter()
            .find(|b| {
                b.starts_with("pnpm ")
                    || b.starts_with("npm ")
                    || b.starts_with("cargo ")
                    || b.starts_with("pytest")
                    || b.starts_with("go test")
            })
            .cloned()
            .or_else(|| {
                if lower.contains("pnpm test") {
                    Some("pnpm test".to_string())
                } else if lower.contains("cargo test") {
                    Some("cargo test".to_string())
                } else {
                    None
                }
            });
        return Some((SoftRuleKind::RequireCommandBeforeStop, cmd, HookStage::Stop));
    }

    None
}

fn find_enforcement(
    repo_root: &Path,
    kind: SoftRuleKind,
    target_pattern: Option<&str>,
    hooks: &[GuardrailHook],
    permissions: &PermissionPolicy,
) -> Option<String> {
    let target = target_pattern.unwrap_or("").trim_end_matches('/');

    let hook_matches_target = |h: &GuardrailHook, needle: &str| -> bool {
        if needle.is_empty() {
            return false;
        }
        if h.command.contains(needle) {
            return true;
        }
        if let Some(sp) = &h.script_path {
            if sp.contains(&slugify_pattern(needle)) {
                return true;
            }
            if let Ok(script_src) = fs::read_to_string(repo_root.join(sp)) {
                if script_src.contains(needle) {
                    return true;
                }
            }
        }
        false
    };

    match kind {
        SoftRuleKind::ForbidReadSecret => {
            if let Some(d) = permissions
                .deny
                .iter()
                .find(|d| d.contains(".env") || (!target.is_empty() && d.contains(target)))
            {
                return Some(format!("permissions.deny ({d})"));
            }
            if let Some(h) = hooks.iter().find(|h| {
                h.stage == HookStage::PreToolUse
                    && (hook_matches_target(h, ".env") || hook_matches_target(h, target))
            }) {
                return Some(format!(
                    "PreToolUse Hook ({})",
                    h.script_path.as_deref().unwrap_or(&h.command)
                ));
            }
            None
        }
        SoftRuleKind::ForbidEditPath => {
            if !target.is_empty() {
                if let Some(d) = permissions
                    .deny
                    .iter()
                    .find(|d| d.contains(target) && (d.contains("Edit") || d.contains("Write")))
                {
                    return Some(format!("permissions.deny ({d})"));
                }
                if let Some(h) = hooks
                    .iter()
                    .find(|h| h.stage == HookStage::PreToolUse && hook_matches_target(h, target))
                {
                    return Some(format!(
                        "PreToolUse Hook ({})",
                        h.script_path.as_deref().unwrap_or(&h.command)
                    ));
                }
            }
            None
        }
        SoftRuleKind::RequireCommandBeforeStop => {
            if let Some(h) = hooks.iter().find(|h| {
                h.stage == HookStage::Stop
                    && (target.is_empty()
                        || hook_matches_target(h, target)
                        || h.command.contains("test"))
            }) {
                return Some(format!("Stop Hook ({})", h.command));
            }
            None
        }
        SoftRuleKind::Convention => None,
    }
}

/// 未保護の Soft Rule を決定論的ガードレール（フックスクリプト＋`.claude/settings.json`）へコンパイルする。
pub fn compile_soft_rule_to_guardrail(
    repo_root: &Path,
    rule: &SoftRule,
) -> Result<TransactionPlan> {
    let settings_path = ".claude/settings.json";
    let existing_settings = fs::read_to_string(repo_root.join(settings_path)).ok();
    let root_val = existing_settings
        .as_deref()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    let mut writes = Vec::new();

    match rule.kind {
        SoftRuleKind::ForbidEditPath => {
            let pattern = rule
                .target_pattern
                .as_deref()
                .unwrap_or("generated/")
                .trim()
                .to_string();
            let slug = slugify_pattern(&pattern);
            let script_rel = format!(".harness/hooks/block-edit-{slug}.sh");
            let script_content = format!(
                r#"#!/usr/bin/env sh
# Soft-to-Hard Guardrail compiled by CC Harness Studio
# Source rule ({source}:{line}): {rule_text}
set -eu

PAYLOAD="$(cat)"
FILE_PATH="$(printf '%s' "$PAYLOAD" | python3 -c 'import json,sys; d=json.load(sys.stdin); ti=d.get("tool_input") or {{}}; print(ti.get("file_path") or ti.get("path") or "")' 2>/dev/null || true)"

case "$FILE_PATH" in
  *"{pattern}"*)
    echo "[guardrail] Blocked direct edit to '{pattern}' ($FILE_PATH). Follow the harness rule: {rule_text}" >&2
    exit 2
    ;;
esac

exit 0
"#,
                source = rule.source_path,
                line = rule.line_number,
                rule_text = rule.text.replace('"', "'"),
                pattern = pattern.replace('"', "")
            );
            writes.push((script_rel.clone(), script_content));

            let mut hooks_map = root_val
                .get("hooks")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let pre_arr = hooks_map
                .entry("PreToolUse".to_string())
                .or_insert_with(|| serde_json::json!([]));
            if let Some(arr) = pre_arr.as_array_mut() {
                arr.push(serde_json::json!({
                    "matcher": "Edit|Write|MultiEdit",
                    "hooks": [{
                        "type": "command",
                        "command": format!("sh {script_rel}")
                    }]
                }));
            }
            let merged = merge_settings_json(
                existing_settings.as_deref(),
                Some(serde_json::Value::Object(hooks_map)),
                None,
            )?;
            writes.push((settings_path.to_string(), merged));
        }
        SoftRuleKind::ForbidReadSecret => {
            let pattern = rule.target_pattern.as_deref().unwrap_or(".env");
            let mut perms_map = root_val
                .get("permissions")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let deny_arr = perms_map
                .entry("deny".to_string())
                .or_insert_with(|| serde_json::json!([]));
            if let Some(arr) = deny_arr.as_array_mut() {
                for rule_str in [
                    format!("Read(./{pattern})"),
                    format!("Read(./{pattern}.*)"),
                    format!("Edit(./{pattern})"),
                ] {
                    if !arr.iter().any(|v| v.as_str() == Some(rule_str.as_str())) {
                        arr.push(serde_json::Value::String(rule_str));
                    }
                }
            }
            let merged = merge_settings_json(
                existing_settings.as_deref(),
                None,
                Some(serde_json::Value::Object(perms_map)),
            )?;
            writes.push((settings_path.to_string(), merged));
        }
        SoftRuleKind::RequireCommandBeforeStop => {
            let cmd = rule
                .target_pattern
                .as_deref()
                .unwrap_or("pnpm test")
                .to_string();
            let slug = slugify_pattern(&cmd);
            let script_rel = format!(".harness/hooks/stop-verify-{slug}.sh");
            let script_content = format!(
                r#"#!/usr/bin/env sh
# Soft-to-Hard Stop Gate compiled by CC Harness Studio
# Source rule ({source}:{line}): {rule_text}
set -eu

if ! {cmd}; then
  echo "[guardrail] Stop blocked: '{cmd}' failed. Fix failures before stopping." >&2
  exit 2
fi
exit 0
"#,
                source = rule.source_path,
                line = rule.line_number,
                rule_text = rule.text.replace('"', "'"),
                cmd = cmd
            );
            writes.push((script_rel.clone(), script_content));

            let mut hooks_map = root_val
                .get("hooks")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let stop_arr = hooks_map
                .entry("Stop".to_string())
                .or_insert_with(|| serde_json::json!([]));
            if let Some(arr) = stop_arr.as_array_mut() {
                arr.push(serde_json::json!({
                    "hooks": [{
                        "type": "command",
                        "command": format!("sh {script_rel}")
                    }]
                }));
            }
            let merged = merge_settings_json(
                existing_settings.as_deref(),
                Some(serde_json::Value::Object(hooks_map)),
                None,
            )?;
            writes.push((settings_path.to_string(), merged));
        }
        SoftRuleKind::Convention => {
            bail!(
                "{}",
                crate::i18n::tr(
                    "このルール種別は自動フック化の対象外です",
                    "This rule kind cannot be automatically converted to a hook"
                )
            );
        }
    }

    let en = crate::i18n::current_locale().is_en();
    build_transaction_plan(
        repo_root,
        if en {
            format!(
                "Generate Soft-to-Hard hook: {}",
                rule.target_pattern.as_deref().unwrap_or("guardrail")
            )
        } else {
            format!(
                "Soft-to-Hard フック生成: {}",
                rule.target_pattern.as_deref().unwrap_or("guardrail")
            )
        },
        if en {
            format!(
                "Promote natural-language rule at {}:{} into a deterministic guardrail",
                rule.source_path, rule.line_number
            )
        } else {
            format!(
                "{}:{} の自然言語ルールを決定論的ガードレールへ昇華します",
                rule.source_path, rule.line_number
            )
        },
        writes,
    )
}

fn slugify_pattern(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "rule".to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::ContextScope;
    use tempfile::TempDir;

    #[test]
    fn extracts_and_compiles_forbid_edit_rule() {
        let ctx = ContextLayer {
            id: "ctx:AGENTS.md".into(),
            name: "AGENTS.md".into(),
            rel_path: "AGENTS.md".into(),
            scope: ContextScope::GlobalRoot,
            path_patterns: vec!["**/*".into()],
            own_tokens: 50,
            effective_tokens: 50,
            imports: vec![],
            referenced_docs: vec![],
            extracted_commands: vec![],
            soft_rule_count: 0,
            summary: String::new(),
            content: "## Rules\n- Never edit files under `packages/api/drizzle/` by hand.\n".into(),
        };
        let tmp = TempDir::new().unwrap();
        let rules = extract_soft_rules(tmp.path(), &[ctx], &[], &PermissionPolicy::default());
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].kind, SoftRuleKind::ForbidEditPath);
        assert!(!rules[0].enforced);

        let plan = compile_soft_rule_to_guardrail(tmp.path(), &rules[0]).unwrap();
        assert_eq!(plan.changes.len(), 2);
        assert!(plan.changes[0].rel_path.starts_with(".harness/hooks/block-edit-"));
        assert!(plan.changes[0].executable);
    }
}
