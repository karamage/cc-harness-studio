//! 任意の `claude -p` 読み取り専用隔離深掘り分析。
//!
//! 既存の `hc_runtime::ai_runner::build_readonly_claude_args` と `LOCKDOWN_SETTINGS` を再利用し、
//! Write / Edit / Bash を完全に禁止した上で、収集済み PR レビューコメント群から
//! 文脈的なパターン統合とリポジトリ固有の機械化チェック案を構造化 JSON で抽出する。

use super::model::{
    AiDeepAnalysis, AiDeepFinding, Mechanizability, MechanismKind, PatternCategory,
    PrReviewWorkspaceState,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::Utc;
use hc_core::ir::ModelChoice;
use hc_runtime::ai_runner::build_readonly_claude_args;
use serde::Deserialize;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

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
) -> Result<AiDeepAnalysis> {
    if state.prs.is_empty() {
        bail!("先に PR 調査を実行してから AI 深掘り分析を行ってください。");
    }

    let prompt = build_prompt(state);
    let json_text = run_readonly_claude_json(
        repo_root,
        &prompt,
        AI_DEEP_SCHEMA,
        model,
        Duration::from_secs(180),
        "AI 深掘り分析",
    )
    .await?;
    let parsed: RawAiResponse =
        serde_json::from_str(&json_text).context("AI 応答の JSON 解析に失敗しました")?;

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

/// 読み取り専用の `claude -p`（Read / Grep / Glob のみ + `LOCKDOWN_SETTINGS`）を起動し、
/// `--json-schema` に従った最終応答の JSON 文字列を返す。
///
/// 作業ディレクトリは使い捨ての一時ディレクトリにし、対象リポジトリは `--add-dir` で読み取りのみ許可する。
pub(super) async fn run_readonly_claude_json(
    repo_root: &Path,
    prompt: &str,
    schema: &str,
    model: &ModelChoice,
    timeout: Duration,
    label: &str,
) -> Result<String> {
    let args = build_readonly_claude_args(prompt, schema, Some(repo_root), model);
    let sandbox_cwd = tempfile::tempdir()?;

    let mut child = Command::new("claude")
        .args(&args)
        .current_dir(sandbox_cwd.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // HTTP リクエストが中断されたら子プロセスも止める
        .kill_on_drop(true)
        .spawn()
        .context("`claude` CLI の起動に失敗しました（インストール・ログイン状態を確認してください）")?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("stdout の取得に失敗"))?;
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

    let stream_fut = async {
        while let Ok(Some(line)) = reader.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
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

    if tokio::time::timeout(timeout, stream_fut).await.is_err() {
        let _ = child.kill().await;
        bail!("{label}がタイムアウト（{}秒）しました", timeout.as_secs());
    }

    let status = child.wait().await?;
    let stderr_tail = match stderr_task {
        Some(task) => task.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() {
        let detail = if stderr_tail.trim().is_empty() {
            String::new()
        } else {
            format!(": {}", stderr_tail.trim())
        };
        bail!("`claude` CLI が異常終了しました (code: {:?}){detail}", status.code());
    }

    let raw = final_json_text.ok_or_else(|| anyhow!("AI からの構造化応答が空でした"))?;
    Ok(extract_json_object(&raw).unwrap_or(&raw).to_string())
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
                "- PR #{} [{}] ({}): {}\n",
                sig.pr_number,
                sig.file_path.as_deref().unwrap_or("PR全体"),
                sig.author,
                sig.excerpt
            ));
            count += 1;
        }
    }

    format!(
        r#"あなたはソフトウェア品質と CI / AI 開発ハーネス設計の専門家です。
対象リポジトリの直近 {} 日間の PR レビュー指摘を分析し、「同じ指摘や手確認を機械的チェック（Linter / CI / Claude Hook / 回帰テスト / 仕様決定表）に置き換えるための改善点」を日本語で提案してください。

既存チェック資産:
- 言語: {}
- CI ワークフロー: {}
- Linter: {}
- テストランナー: {}
- 既存ハーネスフック: {}

直近のレビュー指摘・確認事項抜粋:
{}

指示:
1. リポジトリ内の設定ファイル（`.github/workflows/*`, `package.json`, `Cargo.toml`, `.claude/settings.json` 等）を読み取り専用で確認し、既存チェックでなぜ防げていないかを具体的に把握すること。
2. 優先度の高い改善案を 3〜6 件に絞り、各案に「そのまま導入できる具体的な設定・コマンド・ルール案」を `suggested_check` に書くこと。
3. 必ず指定された JSON スキーマのみで回答すること。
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

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end >= start {
        Some(&s[start..=end])
    } else {
        None
    }
}
