//! 改善アイテムから安全な `TransactionPlan`（Diff プレビュー）および
//! チーム共有用 Markdown レポート／GitHub Issue テンプレートを生成するモジュール。
//!
//! すべてのリポジトリ変更案は `hc_core::sandbox::build_transaction_plan` を経由し、
//! Allowlist（`.claude/rules/**`, `.harness/**`, `.claude/settings.json`, `specs/*.spec.md` 等）
//! の範囲内でのみ Diff を構築する。

use super::model::{
    ImprovementActionItem, ImprovementStatus, Mechanizability, PatternCategory,
    PrReviewWorkspaceState, RecurringPattern,
};
use anyhow::Result;
use hc_core::ir::TransactionPlan;
use hc_core::sandbox::build_transaction_plan;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// ハーネスへの反映方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyTargetKind {
    /// `.claude/rules/pr-review-<slug>.md` にエージェント向け強制ルールを作成。
    HarnessRule,
    /// `.harness/hooks/pr-check-<slug>.sh` + `.claude/settings.json` (Stop Hook) を配線。
    StopHook,
    /// `specs/pr-review-<slug>.spec.md` に Prose Studio (rubicon) 互換の決定表・仕様書を作成。
    ProseSpec,
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "check".to_string()
    } else {
        trimmed.chars().take(36).collect()
    }
}

/// 改善アイテムから `TransactionPlan`（Diff プレビュー）を構築する。
pub fn build_improvement_plan(
    repo_root: &Path,
    item: &ImprovementActionItem,
    pattern: Option<&RecurringPattern>,
    target: ApplyTargetKind,
) -> Result<TransactionPlan> {
    let slug = format!(
        "{}-{}",
        item.category.as_slug(),
        slugify(item.id.strip_prefix("imp-").unwrap_or(&item.id))
    );
    let pr_refs = if item.evidence_prs.is_empty() {
        "なし".to_string()
    } else {
        item.evidence_prs
            .iter()
            .map(|n| format!("#{n}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let path_refs = if item.affected_paths.is_empty() {
        "リポジトリ全体".to_string()
    } else {
        item.affected_paths.join(", ")
    };

    match target {
        ApplyTargetKind::HarnessRule => {
            let rel_path = format!(".claude/rules/pr-review-{slug}.md");
            let globs_header = if !item.affected_paths.is_empty() {
                let dir_globs: Vec<String> = item
                    .affected_paths
                    .iter()
                    .filter_map(|p| {
                        Path::new(p)
                            .parent()
                            .and_then(|d| d.to_str())
                            .filter(|d| !d.is_empty())
                            .map(|d| format!("\"{d}/**\""))
                    })
                    .take(4)
                    .collect();
                if dir_globs.is_empty() {
                    String::new()
                } else {
                    format!("---\npaths:\n{}\n---\n\n", dir_globs.iter().map(|g| format!("  - {g}")).collect::<Vec<_>>().join("\n"))
                }
            } else {
                String::new()
            };

            let evidence_lines = pattern
                .map(|p| {
                    p.signals
                        .iter()
                        .take(5)
                        .map(|s| format!("- PR #{} ({}): {}", s.pr_number, s.author, s.excerpt))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_else(|| format!("- 根拠 PR: {pr_refs}"));

            let content = format!(
                "{globs_header}# PRレビュー再発防止ルール: {title}\n\n\
                > CC Harness Studio の PR レビュー診断から生成（カテゴリ: {cat} / 根拠 PR: {pr_refs}）\n\n\
                ## 背景・既存チェックとのギャップ\n\n\
                {desc}\n\n\
                - **既存ギャップ**: {gap}\n\
                - **主な対象パス**: `{paths}`\n\n\
                ## 必須チェックルール（PR 作成前に必ず満たすこと）\n\n\
                - 対象領域を変更したら、以下の機械チェックまたは同等検証を必ず実行してパスさせること。\n\
                - レビュアーに同じ確認を手作業でさせないよう、テスト・静的解析の証拠を PR に残すこと。\n\n\
                ```\n{snippet}\n```\n\n\
                ## 過去の繰り返し指摘（根拠）\n\n\
                {evidence_lines}\n",
                title = item.title,
                cat = item.category.label_ja(),
                desc = item.description,
                gap = item.existing_gap,
                paths = path_refs,
                snippet = item.suggested_check_snippet.trim(),
            );

            build_transaction_plan(
                repo_root,
                format!("PRレビュー再発防止ルールを追加: {}", item.title),
                format!("根拠 PR ({pr_refs}) で繰り返された指摘を `.claude/rules/` に明文化します。"),
                vec![(rel_path, content)],
            )
        }
        ApplyTargetKind::StopHook => {
            let script_rel = format!(".harness/hooks/pr-check-{slug}.sh");
            let script_body = build_check_script(item);
            let settings_rel = ".claude/settings.json".to_string();
            let existing_settings = fs::read_to_string(repo_root.join(&settings_rel)).ok();
            let merged_settings =
                merge_stop_hook_into_settings(existing_settings.as_deref(), &script_rel)?;

            build_transaction_plan(
                repo_root,
                format!("機械的チェックスクリプト＋Stop Hook を配線: {}", item.title),
                format!(
                    "PR ({pr_refs}) の繰り返し指摘を自動検出するスクリプト `{script_rel}` を作成し、`.claude/settings.json` の Stop Hook に登録します。"
                ),
                vec![(script_rel, script_body), (settings_rel, merged_settings)],
            )
        }
        ApplyTargetKind::ProseSpec => {
            let rel_path = format!("specs/pr-review-{slug}.spec.md");
            let content = format!(
                "# {title}\n\n\
                > CC Harness Studio PR レビュー診断（根拠 PR: {pr_refs}）から作成した仕様・例外境界ドキュメント。\n\n\
                ## 背景\n\n\
                {desc}\n\n\
                ## 機械チェックと人手判断の境界（決定表）\n\n\
                | ケース区分 | 対象パス | 期待結果 | 検証担当 |\n\
                | --- | --- | --- | --- |\n\
                | 確定仕様（回帰ケース） | `{paths}` | 自動テスト・CI で一致を確認 | 機械チェック (CI) |\n\
                | 未合意の例外ケース | `{paths}` | 仕様確定まで人手確認を残す | 仕様オーナー |\n\n\
                ## 導入予定の機械的チェック\n\n\
                ```\n{snippet}\n```\n\n\
                ## 検証完了条件（手作業をやめる基準）\n\n\
                - 不具合再現入力で意図した不一致を検出し、修正版で期待値と一致すること。\n\
                - 直近の同種 PR で同じレビュー指摘が 0 件になること。\n",
                title = item.title,
                desc = item.description,
                paths = path_refs,
                snippet = item.suggested_check_snippet.trim(),
            );

            build_transaction_plan(
                repo_root,
                format!("仕様・例外境界ドキュメントを追加: {}", item.title),
                format!("PR ({pr_refs}) の繰り返し確認を機械チェックと人手判断に切り分けます。"),
                vec![(rel_path, content)],
            )
        }
    }
}

fn build_check_script(item: &ImprovementActionItem) -> String {
    let check_logic = match item.category {
        PatternCategory::TypeSafety => {
            r#"DIFF_ADDED="$(git diff --unified=0 -- '*.ts' '*.tsx' 2>/dev/null | grep -E '^\+[^+]' || true)"
if printf '%s\n' "$DIFF_ADDED" | grep -qE '(:[[:space:]]*any\b|\bas[[:space:]]+any\b)'; then
  echo "[pr-review-check] 新規差分に any / as any が含まれています。明示的な型定義に置き換えてください。" >&2
  exit 2
fi"#
        }
        PatternCategory::ErrorHandling => {
            r#"DIFF_ADDED="$(git diff --unified=0 -- '*.ts' '*.tsx' '*.js' '*.rs' 2>/dev/null | grep -E '^\+[^+]' || true)"
if printf '%s\n' "$DIFF_ADDED" | grep -qE 'catch[[:space:]]*(\([^)]*\))?[[:space:]]*\{[[:space:]]*\}'; then
  echo "[pr-review-check] 空の catch ブロック（エラー握りつぶし）が検出されました。構造化ログ出力または再送出を行ってください。" >&2
  exit 2
fi"#
        }
        PatternCategory::SchemaMigration => {
            r#"DIFF_SQL="$(git diff --unified=0 -- '*.sql' 2>/dev/null | grep -E '^\+[^+]' || true)"
if printf '%s\n' "$DIFF_SQL" | grep -iE 'ADD[[:space:]]+COLUMN.*NOT[[:space:]]+NULL' | grep -ivq 'DEFAULT'; then
  echo "[pr-review-check] DEFAULT なしの NOT NULL カラム追加が検出されました。後方互換性のため段階的マイグレーションを検討してください。" >&2
  exit 2
fi"#
        }
        PatternCategory::FormattingStyle => {
            r#"if [ -f Cargo.toml ]; then
  cargo fmt --all -- --check || { echo "[pr-review-check] cargo fmt に差分があります" >&2; exit 2; }
elif [ -f biome.json ] || [ -f biome.jsonc ]; then
  npx --no-install biome check . || { echo "[pr-review-check] biome check に違反があります" >&2; exit 2; }
fi"#
        }
        _ => {
            r#"CHANGED="$(git diff --name-only 2>/dev/null || true)"
if [ -n "$CHANGED" ]; then
  echo "[pr-review-check] 変更ファイル確認済み。対応するテスト・静的チェックが実行済みであることを確認してください。"
fi"#
        }
    };

    format!(
        "#!/usr/bin/env sh\n\
        # PR Review Mechanical Check generated by CC Harness Studio\n\
        # Target: {title}\n\
        # Category: {cat}\n\
        set -eu\n\n\
        {check_logic}\n\n\
        exit 0\n",
        title = item.title.replace('\n', " "),
        cat = item.category.label_ja(),
    )
}

pub(super) fn merge_stop_hook_into_settings(existing_raw: Option<&str>, script_rel: &str) -> Result<String> {
    let mut root: serde_json::Value = existing_raw
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    if !root.is_object() {
        root = serde_json::json!({});
    }
    let command_str = format!("sh {script_rel}");
    let hooks_obj = root
        .as_object_mut()
        .unwrap()
        .entry("hooks")
        .or_insert_with(|| serde_json::json!({}));
    if !hooks_obj.is_object() {
        *hooks_obj = serde_json::json!({});
    }
    let stop_arr = hooks_obj
        .as_object_mut()
        .unwrap()
        .entry("Stop")
        .or_insert_with(|| serde_json::json!([]));
    if !stop_arr.is_array() {
        *stop_arr = serde_json::json!([]);
    }

    let already_exists = stop_arr
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry.to_string().contains(&command_str));
    if !already_exists {
        stop_arr.as_array_mut().unwrap().push(serde_json::json!({
            "matcher": "*",
            "hooks": [{
                "type": "command",
                "command": command_str
            }]
        }));
    }

    let mut formatted = serde_json::to_string_pretty(&root)?;
    formatted.push('\n');
    Ok(formatted)
}

/// チーム共有・ふりかえり MTG 用の Markdown 診断レポートを生成する。
pub fn export_markdown_report(state: &PrReviewWorkspaceState) -> String {
    let repo = state.repo_slug.as_deref().unwrap_or(&state.repo_root);
    let scanned = state.last_scanned_at.as_deref().unwrap_or("未実行");
    let s = &state.summary;

    let mut md = String::new();
    md.push_str(&format!("# PRレビュー診断＆機械化改善レポート — `{repo}`\n\n"));
    md.push_str(&format!(
        "- **最終調査日時**: {scanned}\n\
        - **調査対象期間**: 直近 {} 日間\n\
        - **調査PR数**: {} 件（指摘・確認あり: {} 件）\n\
        - **抽出された反復パターン**: {} 件（機械化可能率: {}%）\n\
        - **改善進捗**: 未着手 {} / 対応中 {} / 導入済み {} / 検証済み {} / 再発アラート {}\n\n",
        state.days,
        s.total_prs,
        s.prs_with_signals,
        s.recurring_pattern_count,
        s.mechanizable_ratio_pct,
        s.open_count,
        s.in_progress_count,
        s.implemented_count,
        s.verified_count,
        s.recurrence_alert_count,
    ));

    md.push_str("## 1. 改善バックログ一覧\n\n");
    md.push_str("| ステータス | 優先度 | 機械化 | 推奨手段 | 改善タイトル | 発生PR推移 | 担当 |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
    for item in &state.improvements {
        let st = match item.status {
            ImprovementStatus::Open => "未着手",
            ImprovementStatus::InProgress => "対応中",
            ImprovementStatus::Implemented => {
                if item.recurrence_alert {
                    "導入済 (再発!)"
                } else if item.ready_to_verify {
                    "導入済 (検証可)"
                } else {
                    "導入済"
                }
            }
            ImprovementStatus::Verified => {
                if item.recurrence_alert {
                    "検証済 (再発!)"
                } else {
                    "検証済"
                }
            }
            ImprovementStatus::WontFix => "人手維持",
        };
        let mech = match item.mechanizability {
            Mechanizability::FullAuto => "完全機械化",
            Mechanizability::SemiAuto => "半自動化",
            Mechanizability::HumanOnly => "人に残す",
        };
        let owner = if item.owner.trim().is_empty() {
            "-"
        } else {
            item.owner.trim()
        };
        md.push_str(&format!(
            "| {st} | {} | {mech} | {} | {} | {} -> {} PRs | {owner} |\n",
            item.priority.to_uppercase(),
            item.mechanism.label_ja(),
            item.title.replace('|', "\\|"),
            item.baseline_pr_count,
            item.latest_pr_count,
        ));
    }

    md.push_str("\n## 2. 検出された反復パターン詳細\n\n");
    for pat in &state.patterns {
        let prs = pat
            .pr_numbers
            .iter()
            .map(|n| format!("#{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        md.push_str(&format!(
            "### {} ({} PRs / {} 件)\n\n\
            - **カテゴリ**: {}\n\
            - **推奨手段**: {}\n\
            - **既存ギャップ**: {}\n\
            - **機械化の根拠**: {}\n\
            - **該当PR**: {prs}\n\n\
            ```\n{}\n```\n\n",
            pat.title,
            pat.pr_count,
            pat.occurrence_count,
            pat.category.label_ja(),
            pat.recommended_mechanism.label_ja(),
            pat.existing_gap,
            pat.rationale,
            pat.suggested_check_snippet.trim(),
        ));
    }

    md
}
