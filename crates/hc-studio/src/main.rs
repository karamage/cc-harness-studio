//! CC Harness Studio — ハイブリッドエントリポイント。
//!
//! 1. デフォルト / `desktop`: macOS ネイティブデスクトップアプリ（WKWebView + ローカルサーバー）
//! 2. `studio`: ローカル Web スタジオサーバー（`http://127.0.0.1:4173`）
//! 3. `review`: 対象リポジトリの直近1ヶ月の PR を調査し、反復指摘の機械化・改善リストを生成する CLI
//! 4. `check`: ヘッドレス静的診断 CLI
//! 5. `compile`: ヘッドレス・ハーネスコンパイラ CLI
//! 6. `run`: ヘッドレス・ワークフロー検証ランナー CLI
//! 7. `test`: ハーネスの単体テスト（`.harness/tests`）CLI

mod auto;
mod desktop;
mod doctor_ai;
mod doctor_api;
mod editor_api;
mod harness_test_api;
mod harness_test_cli;
mod improvements;
mod keep_alive;
mod pr_create;
mod pr_review;
mod prose_api;
mod server;
mod settings;
mod settings_api;
mod shell_env;
mod skill_lab_api;
mod spec_api;
mod state;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use hc_core::compiler::{CompileOptions, compile_loop_graph};
use hc_core::ir::DiagnosticSeverity;
use hc_core::sandbox::apply_transaction;
use hc_core::scan::scan_repository;
use hc_runtime::loop_runner::{WorkflowRunOptions, run_workflow_verification};
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(
    name = "cc-harness-studio",
    version,
    about = "AIを自律的に動かすための統合ハーネス設計・配線・検証スタジオ"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// 対象リポジトリのパス（省略時はカレントディレクトリ。desktop / studio は前回のフォルダやサンプルを開く場合あり）
    #[arg(global = true, long)]
    repo: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = "Run static 7-area / 43-rule harness readiness checks via harness-doctor")]
    Doctor(hc_doctor::cli::DoctorArgs),
    #[command(about = "Compare and sync project MCP servers across Claude Code, Codex and Gemini CLI")]
    Mcp(hc_mcp::Options),
    /// ネイティブデスクトップウィンドウを起動（デフォルト）
    Desktop {
        path: Option<PathBuf>,
    },
    /// ローカル Web スタジオサーバーを起動
    Studio {
        path: Option<PathBuf>,
        #[arg(long, default_value_t = 4173)]
        port: u16,
        #[arg(long)]
        open: bool,
    },
    /// 対象リポジトリの直近1ヶ月のPRレビューを調査し、機械的チェック置換・改善リストを生成
    Review(pr_review::cli::ReviewArgs),
    /// リポジトリのハーネス構成を静的診断
    Check {
        path: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// `.harness/tests` に保存したハーネスの単体テストを実行（合格以外があれば終了コード 1）
    Test(harness_test_cli::TestArgs),
    /// ワークフローグラフを実行可能なコマンド・検証スクリプトへコンパイル
    Compile {
        path: Option<PathBuf>,
        #[arg(long)]
        workflow: Option<String>,
        #[arg(long)]
        write: bool,
    },
    /// ワークフローの検証・ドライランを実行
    Run {
        path: Option<PathBuf>,
        #[arg(long)]
        workflow: String,
        #[arg(long)]
        execute_gates: bool,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,wry=warn,tao=warn".into()),
        )
        .init();

    let cli = Cli::parse();

    // Finder から起動したアプリは PATH が最小構成なので、gh / claude を見つけられるよう補完する
    if matches!(cli.command, None | Some(Commands::Desktop { .. })) {
        shell_env::augment_path_for_gui();
    }

    match cli.command {
        Some(Commands::Doctor(opts)) => hc_doctor::cli::run(opts, cli.repo),
        Some(Commands::Mcp(opts)) => hc_mcp::run(opts, cli.repo),
        None => run_desktop(resolve_initial_repo(cli.repo)),
        Some(Commands::Desktop { path }) => run_desktop(resolve_initial_repo(path.or(cli.repo))),
        Some(Commands::Studio { path, port, open }) => {
            let repo = resolve_initial_repo(path.or(cli.repo));
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(run_studio_server(repo, port, open))
        }
        Some(Commands::Review(opts)) => pr_review::cli::run(opts, cli.repo),
        Some(Commands::Check { path, json }) => {
            let repo = resolve_cli_repo(path.or(cli.repo))?;
            run_cli_check(repo, json)
        }
        Some(Commands::Test(args)) => {
            let repo = resolve_cli_repo(args.path.clone().or(cli.repo))?;
            harness_test_cli::run(&repo, &args)
        }
        Some(Commands::Compile {
            path,
            workflow,
            write,
        }) => {
            let repo = resolve_cli_repo(path.or(cli.repo))?;
            run_cli_compile(repo, workflow, write)
        }
        Some(Commands::Run {
            path,
            workflow,
            execute_gates,
        }) => {
            let repo = resolve_cli_repo(path.or(cli.repo))?;
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(run_cli_workflow(repo, workflow, execute_gates))
        }
    }
}

/// ヘッドレス CLI の対象リポジトリを決定する。
/// 別のリポジトリを黙って診断・変更しないよう、明示パスかカレントディレクトリ以外は使わず、無効なら失敗させる。
fn resolve_cli_repo(explicit: Option<PathBuf>) -> Result<PathBuf> {
    let path = explicit.unwrap_or_else(|| PathBuf::from("."));
    let repo = path
        .canonicalize()
        .with_context(|| format!("リポジトリを開けません: {}", path.display()))?;
    if !repo.is_dir() {
        bail!("リポジトリのパスがディレクトリではありません: {}", path.display());
    }
    if state::is_unsafe_repo_root(&repo) {
        bail!("対象の範囲が広すぎます。リポジトリを指定してください: {}", repo.display());
    }
    Ok(repo)
}

/// GUI（デスクトップ・Web スタジオ）の初期リポジトリを決定する。
/// 優先順位: 明示パス → カレントディレクトリ（安全かつハーネス資産あり）→ 前回開いていたフォルダ → サンプル → 安全なカレントディレクトリ → 空ワークスペース。
/// Finder から起動した `.app` ではカレントディレクトリが `/` になるため、`/` やホーム直下を誤って開かないよう遮断する。
fn resolve_initial_repo(explicit: Option<PathBuf>) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    resolve_initial_repo_with(
        explicit,
        &cwd,
        || state::last_opened_repo(),
        || server::find_sample_repo(),
        || state::fallback_workspace_dir(),
    )
}

fn resolve_initial_repo_with<FLast, FSample, FFallback>(
    explicit: Option<PathBuf>,
    cwd: &std::path::Path,
    last_opened: FLast,
    sample_repo: FSample,
    fallback_workspace: FFallback,
) -> PathBuf
where
    FLast: FnOnce() -> Option<PathBuf>,
    FSample: FnOnce() -> Option<PathBuf>,
    FFallback: FnOnce() -> PathBuf,
{
    if let Some(p) = explicit {
        if p.is_dir() {
            let canon = p.canonicalize().unwrap_or(p);
            if !state::is_unsafe_repo_root(&canon) {
                return canon;
            }
            tracing::warn!(
                "指定されたパス ({}) は広範囲すぎるため初期リポジトリとして使用しません",
                canon.display()
            );
        }
    }
    let cwd_safe = !state::is_unsafe_repo_root(cwd);
    if cwd_safe
        && (hc_core::mcp::Client::ALL.iter().any(|c| cwd.join(c.path()).is_file())
            || cwd.join("AGENTS.md").exists()
            || cwd.join("CLAUDE.md").exists()
            || cwd.join(".claude").exists()
            || cwd.join(".harness").exists())
    {
        return cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    }
    if let Some(last) = last_opened() {
        if !state::is_unsafe_repo_root(&last) {
            return last;
        }
    }
    if let Some(sample) = sample_repo() {
        return sample;
    }
    if cwd_safe {
        cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf())
    } else {
        fallback_workspace()
    }
}

fn run_desktop(repo: PathBuf) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            let state = state::StudioState::new(repo);
            let app = server::build_router(state.clone());
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            let url = format!("http://127.0.0.1:{}", addr.port());
            // ネイティブメニューから状態を操作できるよう、ランタイムハンドルと状態も渡す
            let _ = tx.send((url, tokio::runtime::Handle::current(), state));
            let _ = axum::serve(listener, app).await;
        });
    });

    let (url, handle, state) = rx.recv()?;
    desktop::launch_desktop_window(&url, handle, state)
}

async fn run_studio_server(repo: PathBuf, port: u16, open_browser: bool) -> Result<()> {
    let state = state::StudioState::new(repo.clone());
    let app = server::build_router(state);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr).await?;
    let url = format!("http://127.0.0.1:{port}");
    println!("CC Harness Studio running at {url}");
    println!("Active repository: {}", repo.display());
    if open_browser {
        let _ = open::that(&url);
    }
    axum::serve(listener, app).await?;
    Ok(())
}

fn run_cli_check(repo: PathBuf, json_out: bool) -> Result<()> {
    let graph = scan_repository(&repo)?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&graph.diagnostics)?);
    } else {
        println!(
            "CC Harness Studio Check — {} (Always-On: {} / {} tokens)",
            graph.repo_name, graph.always_on_tokens, graph.token_budget
        );
        for d in &graph.diagnostics {
            println!("  [{:?}] [{}] {} — {}", d.severity, d.code, d.title, d.detail);
        }
        if graph.diagnostics.is_empty() {
            println!("  All harness checks passed.");
        }
    }
    if graph
        .diagnostics
        .iter()
        .any(|d| d.severity == DiagnosticSeverity::Blocker)
    {
        std::process::exit(2);
    }
    Ok(())
}

fn run_cli_compile(repo: PathBuf, workflow_name: Option<String>, write: bool) -> Result<()> {
    let graph = scan_repository(&repo)?;
    let targets: Vec<_> = graph
        .workflows
        .iter()
        .filter(|w| match &workflow_name {
            Some(name) => &w.name == name,
            None => true,
        })
        .collect();
    if targets.is_empty() {
        bail!("コンパイル対象のワークフローが見つかりません");
    }
    for wf in targets {
        let plan = compile_loop_graph(&repo, wf, &CompileOptions::default())?;
        println!("=== {} ===", plan.title);
        for ch in &plan.changes {
            println!("  [{:?}] {}", ch.operation, ch.rel_path);
        }
        if write {
            let snap = apply_transaction(&repo, &plan, None)?;
            println!("  -> 適用完了 (snapshot: {})", snap.id);
        } else {
            println!("  (ドライラン: --write を指定すると実際に書き込みます)");
        }
    }
    Ok(())
}

async fn run_cli_workflow(repo: PathBuf, workflow_name: String, execute_gates: bool) -> Result<()> {
    let graph = scan_repository(&repo)?;
    let wf = graph
        .workflows
        .iter()
        .find(|w| w.name == workflow_name)
        .ok_or_else(|| anyhow::anyhow!("ワークフロー '{workflow_name}' が見つかりません"))?;
    let run = run_workflow_verification(
        &repo,
        wf,
        &WorkflowRunOptions {
            execute_script_gates: execute_gates,
            task_input: String::new(),
        },
        None,
    )
    .await?;
    println!("Run {} — {:?} ({} ms)", run.title, run.status, run.duration_ms);
    for evt in &run.events {
        println!("  [{}] {}: {}", evt.phase, evt.title, evt.detail);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_initial_repo_never_opens_root_or_home() {
        let fallback = tempfile::tempdir().unwrap();
        let sample = tempfile::tempdir().unwrap();

        // Finder 起動時は cwd = "/"。履歴もサンプルも無い場合、"/" ではなく安全なワークスペースへフォールバックする
        let resolved = resolve_initial_repo_with(
            None,
            std::path::Path::new("/"),
            || None,
            || None,
            || fallback.path().to_path_buf(),
        );
        assert_eq!(resolved, fallback.path());

        // サンプルが同梱されていれば "/" ではなくサンプルを開く
        let with_sample = resolve_initial_repo_with(
            None,
            std::path::Path::new("/"),
            || None,
            || Some(sample.path().to_path_buf()),
            || fallback.path().to_path_buf(),
        );
        assert_eq!(with_sample, sample.path());

        // ホームディレクトリ直下（~/.claude が存在しても）は自動で開かない
        if let Some(home) = dirs::home_dir() {
            let from_home = resolve_initial_repo_with(
                None,
                &home,
                || None,
                || Some(sample.path().to_path_buf()),
                || fallback.path().to_path_buf(),
            );
            assert_eq!(from_home, sample.path());
        }

        // ハーネス資産がある通常のプロジェクトディレクトリならそのまま開く
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("AGENTS.md"), "# Demo\n").unwrap();
        let from_project = resolve_initial_repo_with(
            None,
            project.path(),
            || None,
            || Some(sample.path().to_path_buf()),
            || fallback.path().to_path_buf(),
        );
        assert_eq!(from_project, project.path().canonicalize().unwrap());

        // CLAUDE.md だけのプロジェクトも、前回のフォルダやサンプルより優先する
        let claude_only = tempfile::tempdir().unwrap();
        std::fs::write(claude_only.path().join("CLAUDE.md"), "# Demo\n").unwrap();
        let from_claude_only = resolve_initial_repo_with(
            None,
            claude_only.path(),
            || Some(project.path().to_path_buf()),
            || Some(sample.path().to_path_buf()),
            || fallback.path().to_path_buf(),
        );
        assert_eq!(from_claude_only, claude_only.path().canonicalize().unwrap());
    }
}
