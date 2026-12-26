//! 任意の `claude -p` 読み取り専用隔離深掘り分析。
//!
//! 既存の `hc_runtime::ai_runner::build_readonly_claude_args` と `LOCKDOWN_SETTINGS` を再利用し、
//! Write / Edit / Bash を完全に禁止した上で、収集済み PR レビューコメント群から
//! 文脈的なパターン統合とリポジトリ固有の機械化チェック案を構造化 JSON で抽出する。

use super::model::{
    AiDeepAnalysis, AiDeepFinding, Mechanizability, MechanismKind, PatternCategory,
    PrReviewWorkspaceState,
};
use anyhow::{Context, Result, bail};
use chrono::Utc;
use hc_core::i18n::{Locale, tr, tr_loc, with_locale};
use hc_core::ir::ModelChoice;
use hc_runtime::ai_runner::run_readonly_claude_json;
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

const AI_DEEP_SCHEMA: &str = r#"{
  "type": "object",
  "required": ["executive_summary", "findings"],
  "properties": {
    "executive_summary": { "type": "string" },
    "findings": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["title", "category", "mechanizability", "mechanism", "rationale", "suggested_check", "related_prs"],
        "properties": {
          "title": { "type": "string" },
          "category": {
            "type": "string",
            "enum": ["formatting_style","type_safety","test_coverage","security","error_handling","architecture_boundary","schema_migration","docs_pr_hygiene","performance","business_logic"]
          },
          "mechanizability": {
            "type": "string",
            "enum": ["full_auto","semi_auto","human_only"]
          },
          "mechanism": {
            "type": "string",
            "enum": ["linter_rule","ci_check","claude_hook","harness_rule","regression_test","spec_gate","pr_guard"]
          },
          "rationale": { "type": "string" },
          "suggested_check": { "type": "string" },
          "related_prs": {
            "type": "array",
            "items": { "type": "integer" }
          }
        }
      }
    }
  }
}"#;

#[derive(Debug, Deserialize)]
struct RawAiResponse {
    executive_summary: String,
    #[serde(default)]
    findings: Vec<RawAiFinding>,
}

#[derive(Debug, Deserialize)]
struct RawAiFinding {
    title: String,
    category: PatternCategory,
    mechanizability: Mechanizability,
    mechanism: MechanismKind,
    rationale: String,
    suggested_check: String,
    #[serde(default)]
    related_prs: Vec<u64>,
}

pub async fn run_ai_deep_analysis(
    repo_root: &Path,
    state: &PrReviewWorkspaceState,
    model: &ModelChoice,
    locale: Locale,
) -> Result<AiDeepAnalysis> {
    if state.prs.is_empty() {
        bail!(
            "{}",
            tr_loc(
                locale,
                "先に PR 調査を実行してから AI 深掘り分析を行ってください。",
                "Scan PRs before running the AI deep analysis.",
            )
        );
    }

    let prompt = with_locale(locale, || build_prompt(state));
    let json_text = run_readonly_claude_json(
        repo_root,
        &prompt,
        AI_DEEP_SCHEMA,
        model,
        Duration::from_secs(180),
        tr_loc(locale, "AI 深掘り分析", "AI deep analysis"),
        locale,
    )
    .await?;
    let parsed: RawAiResponse =
        serde_json::from_str(&json_text).with_context(|| {
            tr_loc(
                locale,
                "AI 応答の JSON 解析に失敗しました",
                "Failed to parse the AI response as JSON",
            )
        })?;

    Ok(AiDeepAnalysis {
        generated_at: Utc::now().to_rfc3339(),
        model: model.as_str().to_string(),
        executive_summary: parsed.executive_summary,
        findings: parsed
            .findings
            .into_iter()
            .map(|f| AiDeepFinding {
                title: f.title,
                category: f.category,
                mechanizability: f.mechanizability,
                mechanism: f.mechanism,
                rationale: f.rationale,
                suggested_check: f.suggested_check,
                related_prs: f.related_prs,
            })
            .collect(),
    })
}

fn build_prompt(state: &PrReviewWorkspaceState) -> String {
    let mut comments_digest = String::new();
    let mut count = 0usize;
    for pat in &state.patterns {
        for sig in &pat.signals {
            if count >= 45 {
                break;
            }
            comments_digest.push_str(&format!(
                "- [{}] PR #{} [{}] ({}): {}\n",
                sig.source.label(),
                sig.pr_number,
                sig.file_path.as_deref().unwrap_or(tr("PR全体", "whole PR")),
                sig.author,
                sig.excerpt
            ));
            count += 1;
        }
    }

    trf!(
        r#"あなたはソフトウェア品質と CI / AI 開発ハーネス設計の専門家です。
対象リポジトリの直近 {} 日間の PR レビュー指摘と、障害・バグの修正 PR を分析し、「同じ指摘や手確認、過去に起きた障害・バグの原因を機械的チェック（Linter / CI / Claude Hook / 回帰テスト / 仕様決定表）に置き換えるための改善点」を日本語で提案してください。

既存チェック資産:
- 言語: {}
- CI ワークフロー: {}
- Linter: {}
- テストランナー: {}
- 既存ハーネスフック: {}

直近のレビュー指摘・確認事項、障害対応 PR・バグ修正 PR の抜粋:
{}

指示:
1. リポジトリ内の設定ファイル（`.github/workflows/*`, `package.json`, `Cargo.toml`, `.claude/settings.json` 等）を読み取り専用で確認し、既存チェックでなぜ防げていないかを具体的に把握すること。
2. 優先度の高い改善案を 3〜6 件に絞り、各案に「そのまま導入できる具体的な設定・コマンド・ルール案」を `suggested_check` に書くこと。
3. 「障害対応 PR」「バグ修正 PR」がある場合は、同じ原因のコードを実行せずに検出できる静的チェックを優先して提案すること。静的に検出できないものは、その理由を `rationale` に書くこと。
4. 必ず指定された JSON スキーマのみで回答すること。
"#,
        r#"You are an expert in software quality and in CI / AI development harness design.
Analyze the PR review feedback and the incident and bug fix PRs of the target repository from the last {} days, and propose, in English, improvements that replace repeated feedback, manual checks, and the causes of past incidents and bugs with automated checks (linter / CI / Claude Hook / regression test / spec decision table).

Existing checks:
- Languages: {}
- CI workflows: {}
- Linters: {}
- Test runners: {}
- Existing harness hooks: {}

Excerpts of recent review feedback and checks, incident fix PRs and bug fix PRs:
{}

Instructions:
1. Read the configuration files in the repository (`.github/workflows/*`, `package.json`, `Cargo.toml`, `.claude/settings.json` and so on) in read-only mode, and find out specifically why existing checks do not prevent these problems.
2. Narrow the proposals down to the 3 to 6 with the highest priority, and write a concrete setting, command or rule that can be introduced as it is in `suggested_check` for each.
3. If there are "Incident fix PR" or "Bug fix PR" entries, prefer static checks that detect code with the same cause without running it. If something cannot be detected statically, write the reason in `rationale`.
4. Write all text in English, and answer only with the specified JSON schema.
"#,
        state.days,
        state.inventory.languages.join(", "),
        state.inventory.ci_workflows.join(", "),
        state.inventory.linters.join(", "),
        state.inventory.test_runners.join(", "),
        state.inventory.harness_hooks.join(", "),
        comments_digest,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr_review::{analyzer, collector, localize};

    #[test]
    fn english_prompt_has_no_japanese() {
        with_locale(Locale::En, || {
            let raw = collector::build_demo_dataset("acme/billing-api");
            let mut state = PrReviewWorkspaceState::empty("/tmp/repo", None, Default::default());
            state.patterns = analyzer::analyze_pull_requests(&raw, &state.inventory, false).patterns;
            let prompt = build_prompt(&localize::localize_state(state));
            assert!(!localize::contains_japanese(&prompt), "{prompt}");
        });
    }
}
