//! `cc-harness-studio doctor` ヘッドレス CLI サブコマンド。
//!
//! `harness-doctor` と互換の出力形式（human / json / markdown / sarif / github / prompt）・
//! スコープ指定・ルール除外・ベースライン比較・終了コード規約を提供する。

use anyhow::{Context, Result, bail};
use clap::{Args, ValueEnum};
use harness_doctor::render::{self, HumanOptions};
use harness_doctor::report::Category;
use harness_doctor::{Baseline, FailOn, Options};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, ValueEnum, Default)]
pub enum CliFormat {
    #[default]
    Human,
    Json,
    Markdown,
    Sarif,
    Github,
    Prompt,
}

#[derive(Debug, Clone, Copy, ValueEnum, Default)]
pub enum CliFailOn {
    #[default]
    Critical,
    Warning,
    Never,
}

impl From<CliFailOn> for FailOn {
    fn from(v: CliFailOn) -> Self {
        match v {
            CliFailOn::Critical => FailOn::Critical,
            CliFailOn::Warning => FailOn::Warning,
            CliFailOn::Never => FailOn::Never,
        }
    }
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// 診断対象のリポジトリパス（省略時はカレントディレクトリ）
    pub path: Option<PathBuf>,

    /// 出力形式（human / json / markdown / sarif / github / prompt）
    #[arg(long, value_enum, default_value_t = CliFormat::Human)]
    pub format: CliFormat,

    /// 診断する領域をカンマ区切りまたは複数指定（context,environment,specification,verification,guardrails,loop,observability）
    #[arg(long, value_delimiter = ',')]
    pub scope: Vec<String>,

    /// 診断から除外するルール ID（例: --skip ENV-002,OBS-003）
    #[arg(long, value_delimiter = ',')]
    pub skip: Vec<String>,

    /// 既知の指摘を受け入れるベースライン JSON（harness-doctor/v1）のパス
    #[arg(long)]
    pub baseline: Option<PathBuf>,

    /// 終了コード 1 を返す失敗の重要度
    #[arg(long, value_enum, default_value_t = CliFailOn::Critical)]
    pub fail_on: CliFailOn,

    /// unknown が 1 件でもあれば終了コード 1 にする
    #[arg(long)]
    pub require_complete: bool,

    /// human 出力で pass / na も含めて全件表示する
    #[arg(long)]
    pub verbose: bool,

    /// 指定ルール ID のオフライン詳細解説を表示して終了する（例: --explain VER-004）
    #[arg(long)]
    pub explain: Option<String>,

    /// 全 43 ルール一覧を表示して終了する
    #[arg(long)]
    pub list_rules: bool,
}

/// CLI サブコマンドを実行する。終了コードが 0 以外の場合はプロセスをそのコードで終了する。
pub fn run(args: DoctorArgs, fallback_repo: Option<PathBuf>) -> Result<()> {
    if let Some(id) = args.explain {
        let upper = id.trim().to_ascii_uppercase();
        match harness_doctor::explain::explain(&upper) {
            Some(doc) => {
                print!("{doc}");
                return Ok(());
            }
            None => bail!("未知のルール ID です: {id}"),
        }
    }

    if args.list_rules {
        match args.format {
            CliFormat::Json => print!("{}", harness_doctor::explain::list_json()),
            _ => print!("{}", harness_doctor::explain::list()),
        }
        return Ok(());
    }

    let repo = args
        .path
        .or(fallback_repo)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let scope = parse_scopes(&args.scope)?;
    let skip: Vec<String> = args
        .skip
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let baseline = match &args.baseline {
        Some(path) => {
            let raw = fs::read_to_string(path)
                .with_context(|| format!("ベースラインファイルを読み込めません: {}", path.display()))?;
            Some(Baseline::parse(&raw).map_err(|e| anyhow::anyhow!("{e}"))?)
        }
        None => None,
    };

    let options = Options {
        scope,
        skip,
        ..Options::default()
    };

    let report = match harness_doctor::diagnose(&repo, &options) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };

    let rendered = render_report(&repo, &report, args.format, args.verbose, baseline.as_ref());
    print!("{rendered}");

    let code = harness_doctor::exit_code_with_baseline(
        &report,
        args.fail_on.into(),
        args.require_complete,
        baseline.as_ref(),
    );
    if code != 0 {
        std::process::exit(code);
    }
    Ok(())
}

fn parse_scopes(raw: &[String]) -> Result<Vec<Category>> {
    let mut out = Vec::new();
    for item in raw {
        let key = item.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        match Category::parse(&key) {
            Some(cat) => out.push(cat),
            None => bail!(
                "未知の診断領域です: '{item}'（有効値: context, environment, specification, verification, guardrails, loop, observability）"
            ),
        }
    }
    Ok(out)
}

fn render_report(
    _repo: &Path,
    report: &harness_doctor::Report,
    format: CliFormat,
    verbose: bool,
    baseline: Option<&Baseline>,
) -> String {
    match format {
        CliFormat::Human => render::human(report, HumanOptions { verbose, color: false }),
        CliFormat::Json => render::json(report),
        CliFormat::Markdown => render::markdown(report, baseline),
        CliFormat::Sarif => render::sarif(report, baseline),
        CliFormat::Github => render::github(report, baseline),
        CliFormat::Prompt => render::prompt(report, baseline),
    }
}
