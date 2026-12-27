//! スタジオの共有状態・ファイル監視・リアルタイム WebSocket ブロードキャスト管理。

use anyhow::{Result, bail};
use hc_core::i18n::tr;
use hc_core::ir::{ExecutionRun, HarnessGraph, TraceEvent};
use hc_doctor::DoctorReport;
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, RwLock, broadcast};

use crate::settings::{self, StudioSettings};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum WsEvent {
    GraphChanged { repo_root: String },
    /// 開いているリポジトリ自体が切り替わった（UI 選択状態のリセット・ネイティブメニュー更新用）
    RepoChanged { repo_root: String },
    Trace(TraceEvent),
    RunFinished { run_id: String, status: String },
    /// 完全Auto の実行状態・進捗・停止・完了通知
    AutoUpdated(crate::auto::AutoStatusResponse),
    /// `.meta` 仕様ファイルがディスク上で変更された（Spec Studio の外部変更検知用）
    SpecChanged { paths: Vec<String> },
    /// Markdown 仕様書がディスク上で変更された（Prose Studio の外部変更検知用）
    ProseChanged { paths: Vec<String> },
    /// ユーザー設定が保存された（UI の追従・ネイティブメニューの言語切替用）
    SettingsChanged { settings: StudioSettings },
}

const MAX_RECENT: usize = 8;
/// ファイル監視の変更を 1 回の `GraphChanged` にまとめる時間（連続書き込み時の再スキャン嵐を抑止する）。
const WATCHER_GRAPH_THROTTLE: Duration = Duration::from_millis(300);

/// アプリデータ保存先（macOS: `~/Library/Application Support/CC Harness Studio`）。
/// テストや一時利用では `HC_STUDIO_CONFIG_DIR` で上書きできる。
pub fn studio_data_dir() -> Option<PathBuf> {
    match std::env::var_os("HC_STUDIO_CONFIG_DIR") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => dirs::config_dir().map(|d| d.join("CC Harness Studio")),
    }
}

/// 最近開いたフォルダの保存先（macOS: `~/Library/Application Support/CC Harness Studio/recent.json`）。
fn recent_store_path() -> Option<PathBuf> {
    Some(studio_data_dir()?.join("recent.json"))
}

/// ルートディレクトリ・OS システムディレクトリ・ホームディレクトリ直下など、
/// 再帰スキャンや FSEvents 監視を行うと端末全体が重くなる危険なパスかどうかを判定する。
pub fn is_unsafe_repo_root(path: &Path) -> bool {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if resolved.parent().is_none() {
        return true;
    }
    if let Some(home) = dirs::home_dir() {
        let home_resolved = home.canonicalize().unwrap_or(home);
        if resolved == home_resolved {
            return true;
        }
    }
    const FORBIDDEN_TOP_LEVEL: &[&str] = &[
        "/System",
        "/Library",
        "/Applications",
        "/Users",
        "/Volumes",
        "/Network",
        "/Cores",
        "/private",
        "/private/var",
        "/private/tmp",
        "/private/etc",
        "/var",
        "/tmp",
        "/etc",
        "/usr",
        "/bin",
        "/sbin",
        "/opt",
        "/dev",
        "/proc",
        "/sys",
        "/home",
        "/root",
    ];
    FORBIDDEN_TOP_LEVEL
        .iter()
        .any(|p| resolved == Path::new(p))
}

/// 初期リポジトリ候補（カレントディレクトリ・履歴・サンプル）がすべて使えないときの
/// 安全な空ワークスペースディレクトリを返す。`/` やホーム直下へのフォールバックを防ぐ。
pub fn fallback_workspace_dir() -> PathBuf {
    let dir = studio_data_dir()
        .map(|d| d.join("workspace"))
        .unwrap_or_else(|| std::env::temp_dir().join("cc-harness-studio-workspace"));
    let _ = std::fs::create_dir_all(&dir);
    dir.canonicalize().unwrap_or(dir)
}

/// 保存済みの「最近開いたフォルダ」を読み込む。存在しないフォルダや `/`・ホーム直下は除外する。
pub fn load_recent_repos() -> Vec<String> {
    let Some(path) = recent_store_path() else {
        return Vec::new();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    list.into_iter()
        .filter(|p| {
            let path = Path::new(p);
            path.is_dir() && !is_unsafe_repo_root(path)
        })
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

#[derive(Debug, Clone)]
pub struct RecordedRun {
    pub repo_root: PathBuf,
    pub config_fingerprint: String,
    pub run: ExecutionRun,
}

#[derive(Clone)]
pub struct BaseScanCache {
    pub repo_root: PathBuf,
    pub repo_generation: u64,
    pub scan_generation: u64,
    pub graph: HarnessGraph,
    pub doctor: Option<DoctorReport>,
    pub doctor_error: Option<String>,
}

pub struct StudioState {
    pub repo_root: RwLock<PathBuf>,
    pub recent_repos: RwLock<Vec<String>>,
    pub runs: RwLock<Vec<RecordedRun>>,
    pub base_scan: RwLock<Option<BaseScanCache>>,
    pub auto: crate::auto::AutoManager,
    pub write_lock: Mutex<()>,
    /// `/api/overview` の多重並行スキャンを抑止し、世代遅れのリクエストを即座に間引くためのロック
    pub overview_scan_lock: Mutex<()>,
    pub ws_tx: broadcast::Sender<WsEvent>,
    pub trace_tx: broadcast::Sender<TraceEvent>,
    /// ユーザー設定の現在値
    pub settings: RwLock<StudioSettings>,
    /// 設定の保存先（`None` なら保存しない。テスト用）
    settings_path: Option<PathBuf>,
    /// 画面の状態（タブ・下書き・会話・配置）の保存先。`None` なら保存しない
    data_dir: RwLock<Option<PathBuf>>,
    /// 画面の状態の書き込みを直列にする
    pub ui_state_lock: Mutex<()>,
    persist_recent: bool,
    repo_generation: AtomicU64,
    scan_generation: AtomicU64,
    watcher: RwLock<Option<RecommendedWatcher>>,
}

impl StudioState {
    pub fn new(initial_repo: PathBuf) -> Arc<Self> {
        Self::new_inner(initial_repo, true, None)
    }

    #[cfg(test)]
    pub fn new_for_test(initial_repo: PathBuf) -> Arc<Self> {
        let isolated_dir = std::env::temp_dir()
            .join("hc-studio-test-auto")
            .join(uuid::Uuid::new_v4().to_string());
        Self::new_inner(initial_repo, false, Some(isolated_dir))
    }

    #[cfg(test)]
    pub fn new_for_test_with_auto_dir(initial_repo: PathBuf, auto_dir: PathBuf) -> Arc<Self> {
        Self::new_inner(initial_repo, false, Some(auto_dir))
    }

    fn new_inner(
        initial_repo: PathBuf,
        persist_recent: bool,
        auto_state_dir: Option<PathBuf>,
    ) -> Arc<Self> {
        let (ws_tx, _) = broadcast::channel(256);
        let (trace_tx, _) = broadcast::channel(256);

        // trace_tx へ流れたイベントを ws_tx へ自動転送するブリッジタスク
        let ws_tx_clone = ws_tx.clone();
        let mut trace_rx = trace_tx.subscribe();
        tokio::spawn(async move {
            loop {
                match trace_rx.recv().await {
                    Ok(evt) => {
                        let _ = ws_tx_clone.send(WsEvent::Trace(evt));
                    }
                    // 取りこぼしても転送自体は止めない
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        // 前回までの「最近開いたフォルダ」を復元し、安全な初期リポジトリなら先頭へ積む
        let mut recent = if persist_recent {
            load_recent_repos()
        } else {
            Vec::new()
        };
        if !is_unsafe_repo_root(&initial_repo) {
            let initial_str = initial_repo.to_string_lossy().to_string();
            recent.retain(|x| x != &initial_str);
            recent.insert(0, initial_str);
            recent.truncate(MAX_RECENT);
        }
        if persist_recent {
            save_recent_repos(&recent);
        }
        // テストではユーザーの実設定を読み書きしない
        let settings_path = if persist_recent {
            settings::store_path()
        } else {
            None
        };
        let initial_settings = settings_path
            .as_deref()
            .map(settings::load_from)
            .unwrap_or_default();
        let state = Arc::new(Self {
            repo_root: RwLock::new(initial_repo.clone()),
            recent_repos: RwLock::new(recent),
            runs: RwLock::new(Vec::new()),
            base_scan: RwLock::new(None),
            auto: crate::auto::AutoManager::new(auto_state_dir),
            write_lock: Mutex::new(()),
            overview_scan_lock: Mutex::new(()),
            ws_tx,
            trace_tx,
            settings: RwLock::new(initial_settings),
            settings_path,
            data_dir: RwLock::new(if persist_recent { studio_data_dir() } else { None }),
            ui_state_lock: Mutex::new(()),
            persist_recent,
            repo_generation: AtomicU64::new(1),
            scan_generation: AtomicU64::new(0),
            watcher: RwLock::new(None),
        });

        // 初期リポジトリの監視を開始し、異常終了した Auto の未検証記録があればリカバリする
        let st_clone = state.clone();
        tokio::spawn(async move {
            let _ = st_clone.attach_watcher(&initial_repo).await;
            let _ = st_clone.auto.status_for_repo(&initial_repo).await;
        });

        state
    }

    pub async fn data_dir(&self) -> Option<PathBuf> {
        self.data_dir.read().await.clone()
    }

    #[cfg(test)]
    pub async fn set_data_dir_for_test(&self, dir: PathBuf) {
        *self.data_dir.write().await = Some(dir);
    }

    pub fn repo_generation(&self) -> u64 {
        self.repo_generation.load(Ordering::SeqCst)
    }

    pub fn latest_scan_generation(&self) -> u64 {
        self.scan_generation.load(Ordering::SeqCst)
    }

    pub fn next_scan_generation(&self) -> u64 {
        self.scan_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub async fn invalidate_scan_cache(&self) {
        self.scan_generation.fetch_add(1, Ordering::SeqCst);
        let mut cache = self.base_scan.write().await;
        *cache = None;
    }

    pub async fn store_base_scan(&self, entry: BaseScanCache) {
        if self.repo_generation() != entry.repo_generation
            || self.latest_scan_generation() != entry.scan_generation
        {
            return;
        }
        let mut cache = self.base_scan.write().await;
        *cache = Some(entry);
    }

    pub async fn get_matching_base_scan(&self, scan_generation: u64) -> Option<BaseScanCache> {
        let current_repo = self.repo_root.read().await.clone();
        let current_repo_gen = self.repo_generation();
        let latest_scan_gen = self.latest_scan_generation();
        if latest_scan_gen != scan_generation {
            return None;
        }
        let cache = self.base_scan.read().await;
        cache
            .as_ref()
            .filter(|c| {
                c.scan_generation == scan_generation
                    && c.repo_generation == current_repo_gen
                    && c.repo_root == current_repo
            })
            .cloned()
    }

    pub async fn set_repo(&self, new_repo: PathBuf) -> Result<PathBuf> {
        let canonical = new_repo.canonicalize()?;
        if is_unsafe_repo_root(&canonical) {
            bail!(
                "{}",
                tr(
                    "ルートディレクトリやシステムディレクトリ、ホームディレクトリ直下はスキャン対象が広すぎるため開けません。個別のリポジトリフォルダを選択してください。",
                    "Cannot open the filesystem root, a system directory, or your home directory directly. Please select a project repository folder."
                )
            );
        }
        // 実行中の Auto があればリポジトリ切替による停止を通知する（書き込み済みの1件は旧リポジトリで検証/復元まで完了）
        self.auto.request_stop(true).await;
        self.repo_generation.fetch_add(1, Ordering::SeqCst);
        self.scan_generation.fetch_add(1, Ordering::SeqCst);
        {
            let mut lock = self.repo_root.write().await;
            *lock = canonical.clone();
        }
        {
            let mut cache = self.base_scan.write().await;
            *cache = None;
        }
        {
            let mut rec = self.recent_repos.write().await;
            let s = canonical.to_string_lossy().to_string();
            rec.retain(|x| x != &s);
            rec.insert(0, s);
            rec.truncate(MAX_RECENT);
            if self.persist_recent {
                save_recent_repos(&rec);
            }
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
        if self.persist_recent {
            save_recent_repos(&rec);
        }
    }

    /// 設定を保存し、WebSocket へ変更を配信する。保存に失敗した場合はメモリ上の値も変えない。
    pub async fn update_settings(&self, mut next: StudioSettings) -> Result<StudioSettings> {
        next.version = settings::SETTINGS_VERSION;
        {
            let mut cur = self.settings.write().await;
            if let Some(path) = self.settings_path.clone() {
                let to_save = next.clone();
                tokio::task::spawn_blocking(move || settings::save_to(&path, &to_save)).await??;
            }
            *cur = next.clone();
        }
        let _ = self.ws_tx.send(WsEvent::SettingsChanged {
            settings: next.clone(),
        });
        Ok(next)
    }

    pub async fn record_run(
        &self,
        repo_root: PathBuf,
        config_fingerprint: String,
        run: ExecutionRun,
    ) {
        let run_id = run.id.clone();
        let status = format!("{:?}", run.status);
        let matches_current = *self.repo_root.read().await == repo_root;
        {
            let mut lock = self.runs.write().await;
            lock.insert(
                0,
                RecordedRun {
                    repo_root,
                    config_fingerprint,
                    run,
                },
            );
            lock.truncate(60);
        }
        if matches_current {
            let _ = self.ws_tx.send(WsEvent::RunFinished { run_id, status });
        }
    }

    pub async fn runs_for_repo(&self, repo_root: &Path) -> Vec<RecordedRun> {
        self.runs
            .read()
            .await
            .iter()
            .filter(|r| r.repo_root == repo_root)
            .take(30)
            .cloned()
            .collect()
    }

    pub async fn current_runs(&self) -> Vec<ExecutionRun> {
        let repo = self.repo_root.read().await.clone();
        self.runs_for_repo(&repo)
            .await
            .into_iter()
            .map(|r| r.run)
            .collect()
    }

    async fn attach_watcher(&self, repo_path: &Path) -> Result<()> {
        if is_unsafe_repo_root(repo_path) {
            tracing::warn!(
                "広範囲ディレクトリ ({}) へのファイル監視はスキップしました",
                repo_path.display()
            );
            let mut lock = self.watcher.write().await;
            *lock = None;
            return Ok(());
        }
        let ws_tx = self.ws_tx.clone();
        let auto_running = self.auto.running_flag();
        let repo_str = repo_path.to_string_lossy().to_string();
        // 一定時間の変更を 1 回にまとめて通知する。最後の変更も必ず通知に含まれる
        let graph_pending = Arc::new(AtomicBool::new(false));
        let runtime = tokio::runtime::Handle::current();
        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(evt) = res {
                if !is_relevant_event_kind(&evt.kind) {
                    return;
                }
                let relevant = evt.paths.iter().any(|p| is_watched_path_relevant(p));
                // Auto 実行中の書き込み・復元による監視イベントの重複発火・再スキャン競合を防ぐ
                if relevant && !auto_running.load(Ordering::SeqCst) {
                    if !graph_pending.swap(true, Ordering::SeqCst) {
                        let pending = graph_pending.clone();
                        let ws_tx = ws_tx.clone();
                        let auto_running = auto_running.clone();
                        let repo_root = repo_str.clone();
                        runtime.spawn(async move {
                            tokio::time::sleep(WATCHER_GRAPH_THROTTLE).await;
                            pending.store(false, Ordering::SeqCst);
                            if !auto_running.load(Ordering::SeqCst) {
                                let _ = ws_tx.send(WsEvent::GraphChanged { repo_root });
                            }
                        });
                    }
                }
                let specs: Vec<String> = evt
                    .paths
                    .iter()
                    .filter(|p| is_watched_path_relevant(p))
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
                    .filter(|p| is_watched_path_relevant(p))
                    .filter_map(|p| {
                        p.strip_prefix(&repo_str)
                            .ok()
                            .map(|r| r.to_string_lossy().replace('\\', "/"))
                    })
                    .filter(|r| {
                        let lower = r.to_ascii_lowercase();
                        lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".feature")
                    })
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

/// 読み取り・メタデータ更新だけのイベントは無視し、実体の作成・変更・削除だけを再スキャン対象にする。
fn is_relevant_event_kind(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(_) | EventKind::Other => false,
        EventKind::Modify(ModifyKind::Metadata(_)) => false,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => true,
    }
}

/// ビルド成果物や依存キャッシュ配下の変更を監視対象から除外する。
fn is_watched_path_relevant(path: &Path) -> bool {
    !path.components().any(|c| match c {
        Component::Normal(name) => matches!(
            name.to_str(),
            Some(
                ".git"
                    | "node_modules"
                    | "target"
                    | "dist"
                    | ".next"
                    | ".turbo"
                    | ".venv"
                    | "__pycache__"
                    | ".snapshots"
                    | ".cache"
                    | "build"
                    | "out"
                    | "coverage"
                    | ".nuxt"
                    | ".svelte-kit"
                    | "Pods"
                    | "DerivedData"
                    | ".gradle"
            )
        ),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, DataChange, MetadataKind};

    #[test]
    fn recent_repos_round_trip_and_skip_missing_and_unsafe_dirs() {
        let cfg = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        // このテストだけが HC_STUDIO_CONFIG_DIR を触るため、環境変数の競合は起きない
        unsafe { std::env::set_var("HC_STUDIO_CONFIG_DIR", cfg.path()) };

        let existing = repo.path().to_string_lossy().to_string();
        let mut entries = vec![
            "/".to_string(),
            "/System".to_string(),
            existing.clone(),
            "/nonexistent/hc-studio-test".into(),
        ];
        if let Some(home) = dirs::home_dir() {
            entries.insert(1, home.to_string_lossy().to_string());
        }
        save_recent_repos(&entries);

        assert_eq!(load_recent_repos(), vec![existing.clone()]);
        assert_eq!(last_opened_repo(), Some(PathBuf::from(existing)));
    }

    #[test]
    fn unsafe_repo_root_blocks_root_system_and_home_but_allows_project_dirs() {
        assert!(is_unsafe_repo_root(Path::new("/")));
        assert!(is_unsafe_repo_root(Path::new("/System")));
        assert!(is_unsafe_repo_root(Path::new("/Users")));
        if let Some(home) = dirs::home_dir() {
            assert!(is_unsafe_repo_root(&home));
        }
        let repo = tempfile::tempdir().unwrap();
        assert!(!is_unsafe_repo_root(repo.path()));
    }

    /// 続けて書き込まれても、最後の変更より後に必ず 1 回は通知が届く。
    #[tokio::test]
    async fn watcher_notifies_after_the_last_change_of_a_burst() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path().canonicalize().unwrap();
        let state = StudioState::new_for_test(root.clone());
        let mut rx = state.ws_tx.subscribe();
        state.attach_watcher(&root).await.unwrap();
        // 監視が始まるまでの遅れ（macOS の FSEvents）を待つ
        tokio::time::sleep(Duration::from_millis(500)).await;
        for i in 0..8 {
            std::fs::write(root.join("AGENTS.md"), format!("v{i}")).unwrap();
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        while rx.try_recv().is_ok() {}
        std::fs::write(root.join("AGENTS.md"), "last").unwrap();
        let got = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(WsEvent::GraphChanged { .. }) = rx.recv().await {
                    break std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
                }
            }
        })
        .await
        .expect("最後の変更の通知が届かなかった");
        assert_eq!(got, "last");
    }

    #[tokio::test]
    async fn set_repo_rejects_root_and_home_directories() {
        let repo = tempfile::tempdir().unwrap();
        let state = StudioState::new_for_test(repo.path().canonicalize().unwrap());
        assert!(state.set_repo(PathBuf::from("/")).await.is_err());
        if let Some(home) = dirs::home_dir() {
            assert!(state.set_repo(home).await.is_err());
        }
    }

    #[test]
    fn watcher_filters_access_metadata_and_generated_dirs() {
        assert!(!is_relevant_event_kind(&EventKind::Access(AccessKind::Any)));
        assert!(!is_relevant_event_kind(&EventKind::Modify(ModifyKind::Metadata(
            MetadataKind::Any
        ))));
        assert!(is_relevant_event_kind(&EventKind::Modify(ModifyKind::Data(
            DataChange::Content
        ))));
        assert!(is_relevant_event_kind(&EventKind::Create(CreateKind::File)));

        assert!(!is_watched_path_relevant(Path::new("/repo/.git/HEAD")));
        assert!(!is_watched_path_relevant(Path::new("/repo/node_modules/a/index.js")));
        assert!(!is_watched_path_relevant(Path::new("/repo/dist/app.js")));
        assert!(!is_watched_path_relevant(Path::new("/repo/.next/cache/x")));
        assert!(is_watched_path_relevant(Path::new("/repo/AGENTS.md")));
        assert!(is_watched_path_relevant(Path::new("/repo/.claude/settings.json")));
    }
}
