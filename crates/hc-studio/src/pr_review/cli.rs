//! `cc-harness-studio review` ヘッドレス CLI。
//!
//! 対象リポジトリの直近 N 日（デフォルト 30 日＝1 ヶ月）の PR を調査し、
//! 反復指摘・機械的チェック置換案・改善点リストをターミナルまたは JSON で出力する。

use super::model::Mechanizability;
use super::{ScanRequest, plan_gen, run_scan};
use anyhow::Result;
use clap::Args;
use std::path::PathBuf;

#[derive(Debug, Args)]
pub struct ReviewArgs {
    /// 対象リポジトリパス（省略時はカレントディレクトリ）
    pub path: Option<PathBuf>,

    /// 調査対象期間（日数・デフォルト 30 日 = 直近1ヶ月）
    #[arg(long, default_value_t = 30)]
    pub days: u32,

    /// GitHub リポジトリを明示指定（例: owner/repo）
    #[arg(long)]
    pub repo_slug: Option<String>,

    /// 取得する最大 PR 件数
    #[arg(long, default_value_t = 80)]
    pub max_prs: usize,

    /// Bot のレビューコメントも含める
    #[arg(long)]
    pub include_bots: bool,

    /// GitHub API を呼ばず内蔵デモデータで診断を実行する
    #[arg(long)]
    pub demo: bool,

    /// JSON 形式で出力する
    #[arg(long)]
    pub json: bool,

    /// Markdown レポート形式で出力する
    #[arg(long)]
    pub markdown: bool,
}

pub fn run(args: ReviewArgs, global_repo: Option<PathBuf>) -> Result<()> {
    let repo = args
        .path
        .or(global_repo)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let repo = repo.canonicalize().unwrap_or(repo);

    let state = run_scan(
        &repo,
        &ScanRequest {
            repo_slug: args.repo_slug,
            days: args.days,
            include_bots: args.include_bots,
            max_prs: args.max_prs,
            demo_mode: args.demo,
        },
    )?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&state)?);
        return Ok(());
    }
    if args.markdown {
        println!("{}", plan_gen::export_markdown_report(&state));
        return Ok(());
    }

    let slug = state.repo_slug.as_deref().unwrap_or(&state.repo_root);
    let s = &state.summary;
    println!(
        "PR Review Diagnosis — {slug} (直近 {} 日 / {} PRs / {} 指摘)",
        state.days, s.total_prs, s.total_signals
    );
    println!(
        "反復パターン: {} 件 (完全機械化: {} / 半自動化: {} / 人に残す: {} / 機械化可能率: {}%)",
        s.recurring_pattern_count,
        s.full_auto_patterns,
        s.semi_auto_patterns,
        s.human_only_patterns,
        s.mechanizable_ratio_pct
    );
    println!();

    if state.improvements.is_empty() {
        println!("反復しているレビュー指摘・確認事項は検出されませんでした。");
        return Ok(());
    }

    println!("=== 改善バックログ ({} 件) ===", state.improvements.len());
    for (idx, item) in state.improvements.iter().enumerate() {
        let mech = match item.mechanizability {
            Mechanizability::FullAuto => "完全機械化",
            Mechanizability::SemiAuto => "半自動化",
            Mechanizability::HumanOnly => "人に残す",
        };
        let prs = item
            .evidence_prs
            .iter()
            .map(|n| format!("#{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "{}. [{}][{}][{}] {}",
            idx + 1,
            item.priority.to_uppercase(),
            mech,
            item.mechanism.label_ja(),
            item.title
        );
        println!(
            "   発生PR: {} 件 ({prs}) | ギャップ: {}",
            item.latest_pr_count, item.existing_gap
        );
    }

    Ok(())
}
