//! スタジオの共有状態・ファイル監視・リアルタイム WebSocket ブロードキャスト管理。

use anyhow::Result;
use hc_core::ir::{ExecutionRun, TraceEvent};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum WsEvent {
    GraphChanged { repo_root: String },
    Trace(TraceEvent),
    RunFinished { run_id: String, status: String },
}

pub struct StudioState {
    pub repo_root: RwLock<PathBuf>,
    pub recent_repos: RwLock<Vec<String>>,
    pub runs: RwLock<Vec<ExecutionRun>>,
    pub ws_tx: broadcast::Sender<WsEvent>,
    pub trace_tx: broadcast::Sender<TraceEvent>,
    watcher: RwLock<Option<RecommendedWatcher>>,
}

impl StudioState {
    pub fn new(initial_repo: PathBuf) -> Arc<Self> {
        let (ws_tx, _) = broadcast::channel(256);
        let (trace_tx, _) = broadcast::channel(256);

        // trace_tx へ流れたイベントを ws_tx へ自動転送するブリッジタスク
        let ws_tx_clone = ws_tx.clone();
        let mut trace_rx = trace_tx.subscribe();
        tokio::spawn(async move {
            while let Ok(evt) = trace_rx.recv().await {
                let _ = ws_tx_clone.send(WsEvent::Trace(evt));
            }
        });

        let recent = vec![initial_repo.to_string_lossy().to_string()];
        let state = Arc::new(Self {
            repo_root: RwLock::new(initial_repo.clone()),
            recent_repos: RwLock::new(recent),
            runs: RwLock::new(Vec::new()),
            ws_tx,
            trace_tx,
            watcher: RwLock::new(None),
        });

        // 初期リポジトリの監視を開始
        let st_clone = state.clone();
        tokio::spawn(async move {
            let _ = st_clone.attach_watcher(&initial_repo).await;
        });

        state
    }

    pub async fn set_repo(&self, new_repo: PathBuf) -> Result<PathBuf> {
        let canonical = new_repo.canonicalize()?;
        {
            let mut lock = self.repo_root.write().await;
            *lock = canonical.clone();
        }
        {
            let mut rec = self.recent_repos.write().await;
            let s = canonical.to_string_lossy().to_string();
            rec.retain(|x| x != &s);
            rec.insert(0, s);
            rec.truncate(8);
        }
        let _ = self.attach_watcher(&canonical).await;
        let _ = self.ws_tx.send(WsEvent::GraphChanged {
            repo_root: canonical.to_string_lossy().to_string(),
        });
        Ok(canonical)
    }

    pub async fn record_run(&self, run: ExecutionRun) {
        let run_id = run.id.clone();
        let status = format!("{:?}", run.status);
        {
            let mut lock = self.runs.write().await;
            lock.insert(0, run);
            lock.truncate(30);
        }
        let _ = self.ws_tx.send(WsEvent::RunFinished { run_id, status });
    }

    async fn attach_watcher(&self, repo_path: &Path) -> Result<()> {
        let ws_tx = self.ws_tx.clone();
        let repo_str = repo_path.to_string_lossy().to_string();
        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(evt) = res {
                let relevant = evt.paths.iter().any(|p| {
                    let s = p.to_string_lossy();
                    !s.contains("/.git/")
                        && !s.contains("/node_modules/")
                        && !s.contains("/target/")
                        && !s.contains("/.harness/.snapshots/")
                });
                if relevant {
                    let _ = ws_tx.send(WsEvent::GraphChanged {
                        repo_root: repo_str.clone(),
                    });
                }
            }
        })?;
        watcher.watch(repo_path, RecursiveMode::Recursive)?;
        let mut lock = self.watcher.write().await;
        *lock = Some(watcher);
        Ok(())
    }
}
