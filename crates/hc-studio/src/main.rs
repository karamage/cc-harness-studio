//! CC Harness Studio — ハイブリッドエントリポイント。
//!
//! 1. デフォルト / `desktop`: macOS ネイティブデスクトップアプリ（WKWebView + ローカルサーバー）
//! 2. `studio`: ローカル Web スタジオサーバー（`http://127.0.0.1:4173`）
//! 3. `review`: PRレビュー診断専用の独立ループバック静的サーバー（`http://127.0.0.1:4174`）
//! 4. `check`: ヘッドレス静的診断 CLI
//! 5. `compile`: ヘッドレス・ハーネスコンパイラ CLI
//! 6. `run`: ヘッドレス・ワークフロー検証ランナー CLI

mod auto;
mod desktop;
mod doctor_api;
mod improvements;
mod prose_api;
mod review_server;
mod server;
mod spec_api;
mod state;

use anyhow::{Result, bail};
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

    /// 開くリポジトリパス（省略時はカレントディレクトリまたはサンプルリポジトリ）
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
    /// リポジトリを開かず、PRレビュー診断画面だけをループバック配信する
    Review {
        #[arg(long, default_value_t = 4174)]
        port: u16,
        #[arg(long)]
        open: bool,
    },
    /// リポジトリのハーネス構成を静的診断
    Check {
        path: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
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

    match cli.command {
        Some(Commands::Doctor(opts)) => hc_doctor::cli::run(opts, cli.repo),
        Some(Commands::Mcp(opts)) => hc_mcp::run(opts, cli.repo),
        None => run_desktop(resolve_initial_repo(cli.repo, true)),
        Some(Commands::Desktop { path }) => run_desktop(resolve_initial_repo(path.or(cli.repo), true)),
        Some(Commands::Studio { path, port, open }) => {
            let repo = resolve_initial_repo(path.or(cli.repo), true);
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(run_studio_server(repo, port, open))
        }
        Some(Commands::Review { port, open }) => {
            if cli.repo.is_some() {
                bail!("review モードはリポジトリを開かないため --repo は指定できません");
            }
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(review_server::run_review_server(port, open))
        }
        Some(Commands::Check { path, json }) => {
            let repo = resolve_initial_repo(path.or(cli.repo), false);
            run_cli_check(repo, json)
        }
        Some(Commands::Compile {
            path,
            workflow,
            write,
        }) => {
            let repo = resolve_initial_repo(path.or(cli.repo), false);
            run_cli_compile(repo, workflow, write)
        }
        Some(Commands::Run {
            path,
            workflow,
            execute_gates,
        }) => {
            let repo = resolve_initial_repo(path.or(cli.repo), false);
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(run_cli_workflow(repo, workflow, execute_gates))
        }
    }
}

/// 初期リポジトリを決定する。
/// 優先順位: 明示パス → カレントディレクトリ（ハーネス資産あり）→ 前回開いていたフォルダ（GUI のみ）→ サンプル → カレントディレクトリ。
fn resolve_initial_repo(explicit: Option<PathBuf>, restore_last: bool) -> PathBuf {
    if let Some(p) = explicit {
        if p.is_dir() {
            return p.canonicalize().unwrap_or(p);
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if hc_core::mcp::Client::ALL.iter().any(|c| cwd.join(c.path()).is_file())
        || cwd.join("AGENTS.md").exists() || cwd.join(".claude").exists() || cwd.join(".harness").exists() {
        return cwd;
    }
    if restore_last {
        if let Some(last) = state::last_opened_repo() {
            return last;
        }
    }
    server::find_sample_repo().unwrap_or(cwd)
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
