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
    /// 開いているリポジトリ自体が切り替わった（UI 選択状態のリセット・ネイティブメニュー更新用）
    RepoChanged { repo_root: String },
    Trace(TraceEvent),
    RunFinished { run_id: String, status: String },
    /// `.meta` 仕様ファイルがディスク上で変更された（Spec Studio の外部変更検知用）
    SpecChanged { paths: Vec<String> },
    /// Markdown 仕様書がディスク上で変更された（Prose Studio の外部変更検知用）
    ProseChanged { paths: Vec<String> },
}

const MAX_RECENT: usize = 8;

/// 最近開いたフォルダの保存先（macOS: `~/Library/Application Support/CC Harness Studio/recent.json`）。
/// テストや一時利用では `HC_STUDIO_CONFIG_DIR` で上書きできる。
fn recent_store_path() -> Option<PathBuf> {
    let base = match std::env::var_os("HC_STUDIO_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()?.join("CC Harness Studio"),
    };
    Some(base.join("recent.json"))
}

/// 保存済みの「最近開いたフォルダ」を読み込む。存在しなくなったフォルダは除外する。
pub fn load_recent_repos() -> Vec<String> {
    let Some(path) = recent_store_path() else {
        return Vec::new();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    list.into_iter()
        .filter(|p| Path::new(p).is_dir())
        .take(MAX_RECENT)
        .collect()
}

/// 前回最後に開いていたフォルダ（存在するもののみ）。
pub fn last_opened_repo() -> Option<PathBuf> {
    load_recent_repos().into_iter().next().map(PathBuf::from)
}

fn save_recent_repos(list: &[String]) {
    let Some(path) = recent_store_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(list) {
        if let Err(e) = std::fs::write(&path, json) {
            tracing::warn!("最近開いたフォルダの保存に失敗: {e}");
        }
    }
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

        // 前回までの「最近開いたフォルダ」を復元し、初期リポジトリを先頭へ積む
        let mut recent = load_recent_repos();
        let initial_str = initial_repo.to_string_lossy().to_string();
        recent.retain(|x| x != &initial_str);
        recent.insert(0, initial_str);
        recent.truncate(MAX_RECENT);
        save_recent_repos(&recent);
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
            rec.truncate(MAX_RECENT);
            save_recent_repos(&rec);
        }
        let _ = self.attach_watcher(&canonical).await;
        let repo_root = canonical.to_string_lossy().to_string();
        let _ = self.ws_tx.send(WsEvent::RepoChanged {
            repo_root: repo_root.clone(),
        });
        let _ = self.ws_tx.send(WsEvent::GraphChanged { repo_root });
        Ok(canonical)
    }

    /// 「最近開いたフォルダ」を現在のフォルダだけに戻す。
    pub async fn clear_recent_repos(&self) {
        let current = self.repo_root.read().await.to_string_lossy().to_string();
        let mut rec = self.recent_repos.write().await;
        *rec = vec![current];
        save_recent_repos(&rec);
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
                let specs: Vec<String> = evt
                    .paths
                    .iter()
                    .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("meta"))
                    .filter_map(|p| {
                        p.strip_prefix(&repo_str)
                            .ok()
                            .map(|r| r.to_string_lossy().replace('\\', "/"))
                    })
                    .collect();
                if !specs.is_empty() {
                    let _ = ws_tx.send(WsEvent::SpecChanged { paths: specs });
                }
                let prose: Vec<String> = evt
                    .paths
                    .iter()
                    .filter_map(|p| {
                        p.strip_prefix(&repo_str)
                            .ok()
                            .map(|r| r.to_string_lossy().replace('\\', "/"))
                    })
                    .filter(|r| {
                        let lower = r.to_ascii_lowercase();
                        lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".feature")
                    })
                    .filter(|r| !r.starts_with(".git/") && !r.contains("node_modules/"))
                    .collect();
                if !prose.is_empty() {
                    let _ = ws_tx.send(WsEvent::ProseChanged { paths: prose });
                }
            }
        })?;
        watcher.watch(repo_path, RecursiveMode::Recursive)?;
        let mut lock = self.watcher.write().await;
        *lock = Some(watcher);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_repos_round_trip_and_skip_missing_dirs() {
        let cfg = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        // このテストだけが HC_STUDIO_CONFIG_DIR を触るため、環境変数の競合は起きない
        unsafe { std::env::set_var("HC_STUDIO_CONFIG_DIR", cfg.path()) };

        let existing = repo.path().to_string_lossy().to_string();
        save_recent_repos(&[existing.clone(), "/nonexistent/hc-studio-test".into()]);

        assert_eq!(load_recent_repos(), vec![existing.clone()]);
        assert_eq!(last_opened_repo(), Some(PathBuf::from(existing)));
    }
}
