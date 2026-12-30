//! Soft-to-Hard Rule Extractor & Compiler。
//!
//! AGENTS.md / CLAUDE.md に自然言語で書かれた禁止事項・必須チェック（Soft Rule）を検出し、
//! 決定論的ガードレール（PreToolUse / Stop フック＋スクリプト、または permissions.deny）へ昇華させる。

use crate::ir::{
    ContextLayer, GuardrailHook, HookStage, PermissionPolicy, SoftRule, SoftRuleKind,
    TransactionPlan,
};
use crate::sandbox::{build_transaction_plan, merge_settings_json};
use crate::shell::{path_glob_to_ere, sh_quote};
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

/// 節の区切りとみなす文字。
const CLAUSE_BOUNDARIES: [char; 5] = ['、', '。', '；', ';', '，'];

/// `pos` を含む節（区切り文字で挟まれた範囲）のバイト範囲を返す。
/// バッククォート内の区切り文字は無視する。
fn clause_bounds(text: &str, pos: usize, spans: &[(usize, usize)]) -> (usize, usize) {
    let in_code = |i: usize| spans.iter().any(|&(s, e)| s <= i && i < e);
    let mut start = 0;
    let mut end = text.len();
    for (i, ch) in text.char_indices() {
        if !CLAUSE_BOUNDARIES.contains(&ch) || in_code(i) {
            continue;
        }
        if i < pos {
            start = i + ch.len_utf8();
        } else {
            end = i;
            break;
        }
    }
    (start, end)
}

/// バッククォート内の文字列が、テスト・Lint・ビルドなどの検証コマンドに見えるか。
fn is_verification_command(code: &str) -> bool {
    const RUNNERS: &[&str] = &[
        "pnpm", "npm", "yarn", "bun", "npx", "deno", "cargo", "make", "just", "go", "pytest",
        "python", "python3", "uv", "poetry", "tox", "ruff", "mypy", "tsc", "eslint", "biome",
        "mvn", "gradle", "./gradlew", "bundle", "rake", "rspec", "mix", "dotnet", "swift",
        "xcodebuild", "flutter", "dart", "composer", "phpunit",
    ];
    const VERIFY_WORDS: &[&str] = &[
        "test", "lint", "check", "build", "typecheck", "type-check", "clippy", "fmt", "format",
        "vet", "verify", "pytest", "ruff", "mypy", "tsc", "eslint", "biome", "rspec", "phpunit",
    ];
    let lower = code.to_ascii_lowercase();
    let Some(first) = lower.split_whitespace().next() else {
        return false;
    };
    let runner_ok = RUNNERS.contains(&first) || first.starts_with("scripts/") || first.starts_with("./scripts/");
    runner_ok && VERIFY_WORDS.iter().any(|w| lower.contains(w))
}

/// 1 行の自然言語ルールを分類する。
///
/// 決定論的ガードレールへ変換できるだけの具体的な対象（ファイル・パス・検証コマンド）が
/// 本文から取れない場合は `None` を返す。対象を既定値で補うと、ルールと無関係なフックを
/// 生成してしまうため。
fn classify_soft_rule(
    text: &str,
    lower: &str,
) -> Option<(SoftRuleKind, Option<String>, HookStage)> {
    let codes: Vec<(usize, usize, String)> = backtick_re()
        .captures_iter(text)
        .map(|c| {
            let m = c.get(0).unwrap();
            (m.start(), m.end(), c[1].trim().to_string())
        })
        .collect();
    let spans: Vec<(usize, usize)> = codes.iter().map(|(s, e, _)| (*s, *e)).collect();
    let looks_like_path = |b: &str| b.contains('/') || b.contains('*') || b.contains('.');

    // 1. 秘密ファイル・.env の読み取り／コミット禁止
    //    読み取りを拒否する具体的なファイルが書かれている場合だけ対象にする
    let negated = lower.contains("never")
        || lower.contains("do not")
        || lower.contains("don't")
        || text.contains("禁止")
        || text.contains("しない")
        || text.contains("触らない");
    if negated {
        let secret_file = codes
            .iter()
            .map(|(_, _, b)| b)
            .find(|b| {
                let bl = b.to_ascii_lowercase();
                bl.contains(".env") || bl.contains("secret") || bl.ends_with(".key") || bl.ends_with(".pem")
            })
            .cloned()
            .or_else(|| lower.contains(".env").then(|| ".env".to_string()));
        if let Some(pat) = secret_file {
            return Some((SoftRuleKind::ForbidReadSecret, Some(pat), HookStage::PreToolUse));
        }
    }

    // 2. 特定ディレクトリ・生成ファイルの手編集禁止
    //    禁止語と同じ節にあるパスを対象にする（前の節の「〜を変更したら」の対象を拾わない）
    const EN_FORBID: [&str; 4] = ["never edit", "do not edit", "don't edit", "never modify"];
    const JA_FORBID: [&str; 4] = ["手編集", "直接編集", "編集禁止", "書き換えない"];
    const JA_NEGATION: [&str; 6] = ["しない", "禁止", "不可", "ないこと", "避け", "ないで"];
    let forbid_pos = EN_FORBID
        .iter()
        .filter_map(|k| lower.find(k))
        .chain(JA_FORBID.iter().filter_map(|k| text.find(k)))
        .min();
    if let Some(pos) = forbid_pos {
        let (cs, ce) = clause_bounds(text, pos, &spans);
        let clause = &text[cs..ce];
        let is_en = EN_FORBID.iter().any(|k| clause.to_ascii_lowercase().contains(k));
        let is_ja = JA_NEGATION.iter().any(|n| clause.contains(n));
        if is_en || is_ja {
            let in_clause: Vec<&str> = codes
                .iter()
                .filter(|(s, _, _)| cs <= *s && *s < ce)
                .map(|(_, _, b)| b.as_str())
                .collect();
            let pat = in_clause
                .iter()
                .find(|b| looks_like_path(b))
                .or_else(|| in_clause.iter().find(|b| !b.contains(char::is_whitespace)))
                .map(|b| b.to_string());
            if let Some(pat) = pat {
                return Some((SoftRuleKind::ForbidEditPath, Some(pat), HookStage::PreToolUse));
            }
        }
    }

    // 3. 完了前・コミット前の検証コマンド必須ルール
    //    本文に検証コマンドが書かれている場合だけ対象にし、書かれたコマンドをすべて実行する
    let is_require = lower.contains("must")
        || lower.contains("always")
        || lower.contains("before")
        || text.contains("必ず")
        || text.contains("前に")
        || text.contains("通す")
        || text.contains("通して")
        || text.contains("通過");
    if is_require {
        let mut cmds: Vec<String> = Vec::new();
        for (_, _, b) in &codes {
            if is_verification_command(b) && !cmds.contains(b) {
                cmds.push(b.clone());
            }
        }
        if cmds.is_empty() {
            // バッククォートなしで書かれた代表的なコマンド
            for plain in ["pnpm test", "npm test", "cargo test", "make test", "go test"] {
                if lower.contains(plain) {
                    cmds.push(plain.to_string());
                }
            }
        }
        if !cmds.is_empty() {
            return Some((
                SoftRuleKind::RequireCommandBeforeStop,
                Some(cmds.join(" && ")),
                HookStage::Stop,
            ));
        }
    }

    // 4. 義務・禁止の言い回しはあるが、フックで強制できる対象が本文にないルール。
    //    自動変換はせず、レビューや運用で守る手動ルールとして一覧に残す
    if is_obligation(text, lower) {
        return Some((SoftRuleKind::Convention, None, HookStage::PreToolUse));
    }

    None
}

/// 義務・禁止を表す言い回しを含むか。
fn is_obligation(text: &str, lower: &str) -> bool {
    const JA: &[&str] = &[
        "必ず", "禁止", "しない", "してはいけない", "てはならない", "ないこと", "べき", "厳守",
    ];
    const EN: &[&str] = &["never", "must", "always", "do not", "don't", "should not", "shouldn't"];
    JA.iter().any(|k| text.contains(k)) || EN.iter().any(|k| lower.contains(k))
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
                    .find(|h| {
                        h.stage == HookStage::PreToolUse
                            && hook_matches_target(h, target)
                            && !is_outdated_edit_guard(repo_root, h)
                    })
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
            // 複数コマンドのルールは、各コマンドがいずれかの Stop フックで実行されていれば保護済み
            let mut found: Vec<&str> = Vec::new();
            for part in target.split(" && ").map(str::trim) {
                let hook = hooks.iter().find(|h| {
                    h.stage == HookStage::Stop
                        && (part.is_empty()
                            || hook_matches_target(h, part)
                            || h.command.contains("test"))
                })?;
                if !found.contains(&hook.command.as_str()) {
                    found.push(&hook.command);
                }
            }
            Some(format!("Stop Hook ({})", found.join(", ")))
        }
        SoftRuleKind::Convention => None,
    }
}

/// 編集禁止ルールの対象に `path` が入るか。生成する Hook の条件（`edit_match_condition`）と同じ規則で調べる。
pub(crate) fn edit_pattern_matches(pattern: &str, path: &str) -> bool {
    if pattern.contains(['*', '?', '{']) {
        Regex::new(&path_glob_to_ere(pattern)).is_ok_and(|re| re.is_match(path))
    } else {
        path.contains(pattern)
    }
}

/// `enforced_by` が指している PreToolUse Hook。`permissions` で守られているルールなら `None`。
pub(crate) fn enforcing_hook<'a>(rule: &SoftRule, hooks: &'a [GuardrailHook]) -> Option<&'a GuardrailHook> {
    let by = rule.enforced_by.as_deref()?;
    hooks.iter().find(|h| {
        h.stage == HookStage::PreToolUse
            && by == format!("PreToolUse Hook ({})", h.script_path.as_deref().unwrap_or(&h.command))
    })
}

/// `$FILE_PATH` が編集禁止の対象かを調べるシェルの条件式を作る。
fn edit_match_condition(pattern: &str) -> String {
    if pattern.contains(['*', '?', '{']) {
        format!(
            "printf '%s\\n' \"$FILE_PATH\" | grep -Eq {}",
            sh_quote(&path_glob_to_ere(pattern))
        )
    } else {
        // パターン文字がない指定は、これまでどおり部分一致で調べる
        format!(
            "case \"$FILE_PATH\" in *{}*) true ;; *) false ;; esac",
            sh_quote(pattern)
        )
    }
}

/// v0.6.4 以前に生成した編集禁止フックか。
/// `**` などの指定が効かず、ルール文のバッククォート内を実行してしまうので、作り直しの対象にする。
fn is_outdated_edit_guard(repo_root: &Path, hook: &GuardrailHook) -> bool {
    hook.script_path
        .as_ref()
        .and_then(|sp| fs::read_to_string(repo_root.join(sp)).ok())
        .is_some_and(|src| src.contains("echo \"[guardrail] Blocked direct edit to '"))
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
            let pattern = required_target(rule)?.to_string();
            let slug = slugify_pattern(&pattern);
            let script_rel = format!(".harness/hooks/block-edit-{slug}.sh");
            let script_content = format!(
                r#"#!/usr/bin/env sh
# Soft-to-Hard Guardrail compiled by CC Harness Studio
# Source rule ({source}:{line}): {rule_text}
set -eu

PAYLOAD="$(cat)"
FILE_PATH="$(printf '%s' "$PAYLOAD" | python3 -c 'import json,sys; d=json.load(sys.stdin); ti=d.get("tool_input") or {{}}; print(ti.get("file_path") or ti.get("path") or "")' 2>/dev/null || true)"

if {condition}; then
  printf '%s\n' {message}"($FILE_PATH)" >&2
  exit 2
fi

exit 0
"#,
                source = rule.source_path,
                line = rule.line_number,
                rule_text = rule.text,
                condition = edit_match_condition(&pattern),
                // ルール文のバッククォートや `$()` がコマンドとして実行されないようにする
                message = sh_quote(&format!(
                    "[guardrail] Blocked direct edit to '{pattern}'. Follow the harness rule: {} ",
                    rule.text
                )),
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
                // 旧版のスクリプトを作り直すときは、すでにある登録をそのまま使う
                if !arr.iter().any(|entry| entry.to_string().contains(&script_rel)) {
                    arr.push(serde_json::json!({
                        "matcher": "Edit|Write|MultiEdit",
                        "hooks": [{
                            "type": "command",
                            "command": format!("sh {script_rel}")
                        }]
                    }));
                }
            }
            let merged = merge_settings_json(
                existing_settings.as_deref(),
                Some(serde_json::Value::Object(hooks_map)),
                None,
            )?;
            writes.push((settings_path.to_string(), merged));
        }
        SoftRuleKind::ForbidReadSecret => {
            let pattern = required_target(rule)?;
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
            let cmd = required_target(rule)?.to_string();
            let slug = slugify_pattern(&cmd);
            let script_rel = format!(".harness/hooks/stop-verify-{slug}.sh");
            let script_content = format!(
                r#"#!/usr/bin/env sh
# Soft-to-Hard Stop Gate compiled by CC Harness Studio
# Source rule ({source}:{line}): {rule_text}
set -eu

PAYLOAD="$(cat || true)"

# 標準出力はフックの JSON 出力に使うため、コマンドの出力は標準エラーへ回す
if ( {cmd} ) >&2; then
  exit 0
fi

# Stop フックで継続中（stop_hook_active=true）なら、終了を止め続けて無限ループにならないよう許可し、
# 失敗したことはユーザーへ警告として伝える
if printf '%s' "$PAYLOAD" | grep -Eq '"stop_hook_active"[[:space:]]*:[[:space:]]*true'; then
  printf '%s\n' '{{"systemMessage": "[guardrail] {cmd_json} still fails. Stop was allowed to avoid a stop-hook loop; please check it manually."}}'
  exit 0
fi

printf '%s\n' {blocked} >&2
exit 2
"#,
                source = rule.source_path,
                line = rule.line_number,
                rule_text = rule.text.replace('"', "'"),
                cmd = cmd,
                blocked = sh_quote(&format!(
                    "[guardrail] Stop blocked: '{cmd}' failed. Fix failures before stopping."
                )),
                // シングルクォート内の JSON 文字列に埋め込むため、壊す文字を除く
                cmd_json = cmd.replace(['\'', '"', '\\'], "")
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

/// ガードレールの対象（パス・ファイル・コマンド）を取り出す。
/// 取れないルールに既定値を補うと無関係なフックになるため、エラーにする。
fn required_target(rule: &SoftRule) -> Result<&str> {
    match rule.target_pattern.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Ok(t),
        _ => bail!(
            "{}",
            crate::i18n::tr(
                "ルール本文から対象のパス・ファイル・コマンドを特定できないため、フックを生成できません",
                "Cannot generate a hook: no target path, file, or command could be identified in the rule text"
            )
        ),
    }
}

pub(crate) fn slugify_pattern(s: &str) -> String {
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

    fn classify(text: &str) -> Option<(SoftRuleKind, Option<String>)> {
        classify_soft_rule(text, &text.to_ascii_lowercase()).map(|(k, p, _)| (k, p))
    }

    #[test]
    fn rule_without_hookable_target_is_manual_convention() {
        // 「必ず」とバッククォートがあるだけでは検証コマンド必須ルールにせず、手動運用ルールとして残す
        for text in [
            "このファイルと `docs/` を、作業中に得た知見で直接書き換えること。変更は必ず PR にする",
            "`main` ブランチには必ず PR 経由でマージする",
            "必ず `docs/architecture.md` を読んでから作業する",
            "コミットメッセージは必ず `feat:` などの prefix をつける",
            "テストは必ず `tests/` 配下に置く",
            "`schema.prisma` を変更したら必ず `pnpm prisma generate` を実行する",
            "シークレットをログに出力しない",
            "API キーなどの secret をコードに直書きしない",
            "`schema.prisma` を変更したら `pnpm prisma generate` を実行し、生成物は直接編集しない",
            "Keep money as integer minor units (`amountMinor`), never floats.",
        ] {
            assert_eq!(classify(text), Some((SoftRuleKind::Convention, None)), "{text}");
        }
        // 義務・禁止の語がない記述はルールとして扱わない
        assert_eq!(classify("`docs/` は直接編集してよい"), None);
        assert_eq!(classify("Use the `/ship` command to open a PR when work is done."), None);
    }

    #[test]
    fn extracts_every_verification_command() {
        assert_eq!(
            classify("PR前に必ず `pnpm lint` と `pnpm test` を通す"),
            Some((
                SoftRuleKind::RequireCommandBeforeStop,
                Some("pnpm lint && pnpm test".into())
            ))
        );
        assert_eq!(
            classify("Run `make check` before commit"),
            Some((SoftRuleKind::RequireCommandBeforeStop, Some("make check".into())))
        );
        assert_eq!(
            classify("Always run `cargo test` before stopping"),
            Some((SoftRuleKind::RequireCommandBeforeStop, Some("cargo test".into())))
        );
    }

    #[test]
    fn secret_rule_needs_a_concrete_file() {
        // 読み取り対象のファイルが書かれていなければ、.env の Read 拒否は生成しない
        assert_eq!(
            classify("Never commit `.env.local`"),
            Some((SoftRuleKind::ForbidReadSecret, Some(".env.local".into())))
        );
    }

    #[test]
    fn forbid_edit_targets_the_path_in_the_same_clause() {
        // 「変更したら」の対象ではなく、「編集しない」と同じ節にあるパスを選ぶ
        assert_eq!(
            classify("依存の追加は `pnpm add` を使い、`package.json` を手編集しない"),
            Some((SoftRuleKind::ForbidEditPath, Some("package.json".into())))
        );
        assert_eq!(
            classify("`generated/` 配下は手編集しない"),
            Some((SoftRuleKind::ForbidEditPath, Some("generated/".into())))
        );
    }

    #[test]
    fn compile_refuses_rule_without_target() {
        // 対象が取れていないルールに既定値を補って、無関係なフックを生成しない
        let rule = SoftRule {
            id: "soft-rule-1".into(),
            source_path: "AGENTS.md".into(),
            line_number: 1,
            text: "必ず PR にする".into(),
            kind: SoftRuleKind::RequireCommandBeforeStop,
            target_pattern: None,
            enforced: false,
            enforced_by: None,
            suggested_stage: HookStage::Stop,
        };
        let tmp = TempDir::new().unwrap();
        assert!(compile_soft_rule_to_guardrail(tmp.path(), &rule).is_err());
    }

    #[test]
    fn stop_gate_runs_all_commands() {
        let rule = SoftRule {
            id: "soft-rule-1".into(),
            source_path: "AGENTS.md".into(),
            line_number: 1,
            text: "PR前に必ず `pnpm lint` と `pnpm test` を通す".into(),
            kind: SoftRuleKind::RequireCommandBeforeStop,
            target_pattern: Some("pnpm lint && pnpm test".into()),
            enforced: false,
            enforced_by: None,
            suggested_stage: HookStage::Stop,
        };
        let tmp = TempDir::new().unwrap();
        let plan = compile_soft_rule_to_guardrail(tmp.path(), &rule).unwrap();
        let script = &plan.changes[0].new_content;
        assert!(script.contains("if ( pnpm lint && pnpm test ) >&2; then"), "{script}");
    }

    /// 生成した Stop ゲートを実際に sh で実行し、終了コードと標準出力を返す。
    fn run_stop_gate(cmd: &str, payload: &str) -> (i32, String) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let rule = SoftRule {
            id: "soft-rule-1".into(),
            source_path: "AGENTS.md".into(),
            line_number: 1,
            text: "必ず検証する".into(),
            kind: SoftRuleKind::RequireCommandBeforeStop,
            target_pattern: Some(cmd.into()),
            enforced: false,
            enforced_by: None,
            suggested_stage: HookStage::Stop,
        };
        let tmp = TempDir::new().unwrap();
        let plan = compile_soft_rule_to_guardrail(tmp.path(), &rule).unwrap();
        let script = tmp.path().join("gate.sh");
        fs::write(&script, &plan.changes[0].new_content).unwrap();
        let mut child = Command::new("sh")
            .arg(&script)
            .current_dir(tmp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
    }

    #[test]
    fn stop_gate_blocks_first_failure_only() {
        // 1回目の失敗は終了をブロックする
        let (code, _) = run_stop_gate("false", r#"{"hook_event_name":"Stop","stop_hook_active":false}"#);
        assert_eq!(code, 2);
        // Stop フックによる継続中（stop_hook_active=true）は無限ループを避けて終了を許し、ユーザーへ警告を出す
        let (code, stdout) =
            run_stop_gate("echo noisy-test-log && false", r#"{"hook_event_name":"Stop", "stop_hook_active": true}"#);
        assert_eq!(code, 0);
        let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert!(v["systemMessage"].as_str().unwrap().contains("false"));
        // 成功していれば常に終了を許す
        let (code, stdout) = run_stop_gate("true", r#"{"stop_hook_active":false}"#);
        assert_eq!((code, stdout.as_str()), (0, ""));
    }

    fn forbid_edit_rule(text: &str) -> SoftRule {
        let (kind, target_pattern) = classify(text).unwrap();
        assert_eq!(kind, SoftRuleKind::ForbidEditPath, "{text}");
        SoftRule {
            id: "soft-rule-1".into(),
            source_path: "AGENTS.md".into(),
            line_number: 1,
            text: text.into(),
            kind,
            target_pattern,
            enforced: false,
            enforced_by: None,
            suggested_stage: HookStage::PreToolUse,
        }
    }

    /// 生成した編集禁止フックを `dir` で実行し、終了コードと標準エラーを返す。
    fn run_edit_guard(dir: &Path, text: &str, file_path: &str) -> (Option<i32>, String) {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let plan = compile_soft_rule_to_guardrail(dir, &forbid_edit_rule(text)).unwrap();
        let script = dir.join("guard.sh");
        fs::write(&script, &plan.changes[0].new_content).unwrap();
        let mut child = Command::new("sh")
            .arg(&script)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = serde_json::json!({"tool_input": {"file_path": file_path}}).to_string();
        child.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
    }

    #[test]
    fn edit_guard_blocks_only_paths_that_match_the_pattern() {
        let tmp = TempDir::new().unwrap();
        for (pattern, path, blocked) in [
            ("src/generated/**", "src/generated/a.ts", true),
            ("src/generated/**", "/repo/src/generated/deep/a.ts", true),
            ("src/generated/**", "src/app.ts", false),
            ("src/generated/**", "mysrc/generated/a.ts", false),
            ("**/*.gen.ts", "a.gen.ts", true),
            ("**/*.gen.ts", "/repo/src/a.gen.ts", true),
            ("**/*.gen.ts", "src/aXgen.ts", false),
            ("src/*.ts", "src/a.ts", true),
            ("src/*.ts", "src/sub/a.ts", false),
            ("src/*.ts", "src/a.tsx", false),
            ("src/*.{js,ts}", "src/a.js", true),
            ("src/*.{js,ts}", "src/a.rs", false),
            ("app/[id]/*.ts", "app/[id]/page.ts", true),
            ("app/[id]/*.ts", "app/i/page.ts", false),
            ("dist/", "/repo/dist/a.js", true),
            ("dist/", "src/a.js", false),
        ] {
            let (code, stderr) = run_edit_guard(tmp.path(), &format!("Never edit `{pattern}`"), path);
            assert_eq!(code, Some(if blocked { 2 } else { 0 }), "{pattern} {path}: {stderr}");
        }
    }

    #[test]
    fn edit_guard_shows_the_rule_text_without_running_it() {
        let tmp = TempDir::new().unwrap();
        let text = "Never edit `dist/`; run `touch ran` or $(touch ran), don't touch \"it\"";
        let (code, stderr) = run_edit_guard(tmp.path(), text, "dist/a.js");
        assert_eq!(code, Some(2));
        assert!(stderr.contains(text), "{stderr}");
        assert!(stderr.contains("(dist/a.js)"), "{stderr}");
        assert!(!tmp.path().join("ran").exists());
    }

    #[test]
    fn edit_guard_from_older_versions_is_regenerated_without_duplicate_registration() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        fs::write(root.join("AGENTS.md"), "- Never edit `src/generated/**`\n").unwrap();
        let write = |plan: &TransactionPlan| {
            for c in &plan.changes {
                let full = root.join(&c.rel_path);
                fs::create_dir_all(full.parent().unwrap()).unwrap();
                fs::write(full, &c.new_content).unwrap();
            }
        };
        let rule = || crate::scan::scan_repository(root).unwrap().soft_rules.remove(0);
        let plan = compile_soft_rule_to_guardrail(root, &rule()).unwrap();
        write(&plan);
        assert!(rule().enforced);

        let old = "case \"$FILE_PATH\" in\n  *\"src/generated/**\"*)\n    echo \"[guardrail] Blocked direct edit to 'src/generated/**'\" >&2\n    exit 2\n    ;;\nesac\n";
        fs::write(root.join(&plan.changes[0].rel_path), old).unwrap();
        assert!(!rule().enforced);

        write(&compile_soft_rule_to_guardrail(root, &rule()).unwrap());
        assert!(rule().enforced);
        let settings = fs::read_to_string(root.join(".claude/settings.json")).unwrap();
        assert_eq!(settings.matches("block-edit-").count(), 1);
    }
}
