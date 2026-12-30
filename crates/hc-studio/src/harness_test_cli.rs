//! `test` サブコマンド: `.harness/tests` のハーネステストを端末と CI で実行する。

use anyhow::{Result, bail};
use clap::Args;
use hc_core::harness_test::{CaseReport, CaseStatus, TEST_DIR, TestReport, build_report};
use hc_core::i18n::{Locale, tr, with_locale};
use hc_runtime::harness_test::execute;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct TestArgs {
    pub path: Option<PathBuf>,
    /// Hook のコマンドを起動せず、設定の照合だけを行う（未実行のテストは合格に数えない）
    #[arg(long)]
    pub no_exec: bool,
    /// JSON 形式で出力する
    #[arg(long)]
    pub json: bool,
}

pub fn run(repo: &Path, args: &TestArgs) -> Result<()> {
    // 出力の言語は Studio の設定に合わせる（未設定なら日本語）
    let locale = crate::settings::store_path()
        .and_then(|p| crate::settings::load_from(&p).locale)
        .map_or(Locale::Ja, |l| l.to_locale());
    let mut report = with_locale(locale, || build_report(repo))?;
    if report.cases.is_empty() && report.errors.is_empty() {
        bail!("{TEST_DIR}: {}", with_locale(locale, || tr("テストがありません", "no tests found")));
    }
    if !args.no_exec {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(execute(&mut report, None, None, locale));
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        with_locale(locale, || print_report(&report));
    }
    if !succeeded(&report, args.no_exec) {
        std::process::exit(1);
    }
    Ok(())
}

/// `--no-exec` では未実行が残るのは当然なので、失敗にはしない（合格にも数えない）。
fn succeeded(report: &TestReport, no_exec: bool) -> bool {
    report.errors.is_empty()
        && report.cases.iter().all(|c| {
            c.status == CaseStatus::Passed || (no_exec && c.status == CaseStatus::NotRun)
        })
}

fn status_label(s: CaseStatus) -> &'static str {
    match s {
        CaseStatus::Passed => tr("合格", "passed"),
        CaseStatus::Failed => tr("失敗", "failed"),
        CaseStatus::NotRun => tr("未実行", "not run"),
        CaseStatus::Undetermined => tr("判定不能", "undetermined"),
    }
}

fn print_report(report: &TestReport) {
    for c in &report.cases {
        print_case(c, report.settings_path);
    }
    for e in &report.errors {
        println!("✗ {}: {}\n    {}", tr("読み込み失敗", "unreadable"), e.path, e.message);
    }
    let mut counts: Vec<String> = [
        CaseStatus::Passed,
        CaseStatus::Failed,
        CaseStatus::Undetermined,
        CaseStatus::NotRun,
    ]
    .into_iter()
    .map(|s| format!("{} {}", status_label(s), report.count(s)))
    .collect();
    if !report.errors.is_empty() {
        counts.push(format!("{} {}", tr("読み込み失敗", "unreadable"), report.errors.len()));
    }
    println!("\n{}", counts.join(" / "));
    // Hook の結果だけを見て、操作全体の可否まで確かめたと思われないようにする
    println!(
        "{}",
        tr(
            "Hook だけの結果です。permissions による許可・拒否は含みません。",
            "Results cover hooks only, not permissions."
        )
    );
}

fn print_case(c: &CaseReport, settings_path: &str) {
    let mark = match c.status {
        CaseStatus::Passed => "✓",
        CaseStatus::Failed => "✗",
        CaseStatus::NotRun => "-",
        CaseStatus::Undetermined => "?",
    };
    println!("{mark} {}: {}", status_label(c.status), c.case.name);
    if c.status == CaseStatus::Passed {
        return;
    }
    println!("    {}: {}:{}", tr("テスト", "test"), c.path, c.line);
    let expected = c.case.expect.result.label();
    match c.actual {
        Some(a) => println!("    {}: {expected} / {}: {}", tr("期待", "expected"), tr("結果", "actual"), a.label()),
        None => println!("    {}: {expected}", tr("期待", "expected")),
    }
    println!("    {}: {}", tr("理由", "reason"), c.reason);
    if let Some(line) = c.matching.line {
        println!("    {}: {settings_path}:{line}", tr("設定", "settings"));
    }
}
