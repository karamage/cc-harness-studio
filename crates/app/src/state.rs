//! アプリ全体の状態。
use hc_ai::preflight::{login_shell_path, preflight};
use hc_ai::runner::ClaudeConfig;
use hc_core::model::{RepoEntry, Settings, now_secs};
use hc_core::store::Store;
use gpui::{App, Global};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum ClaudeStatus {
    Checking,
    Ready,
    Problem(String),
}

pub struct AppState {
    pub store: Arc<Store>,
    pub settings: Settings,
    pub claude: ClaudeConfig,
    pub claude_status: ClaudeStatus,
    pub reduce_motion: bool,
    pub demo: Option<String>,
}

impl Global for AppState {}

impl AppState {
    pub fn update_settings(cx: &mut App, f: impl FnOnce(&mut Settings)) {
        let state = cx.global_mut::<AppState>();
        f(&mut state.settings);
        if let Err(e) = state.store.save_settings(&state.settings) {
            eprintln!("設定を保存できませんでした: {e}");
        }
    }

    pub fn register(cx: &mut App, path: PathBuf) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        Self::update_settings(cx, |s| {
            if let Some(r) = s.repos.iter_mut().find(|r| r.path == path) {
                r.last_opened = now_secs();
            } else {
                s.repos.insert(0, RepoEntry { path, name, last_opened: now_secs() });
            }
        });
    }

    pub fn touch(cx: &mut App, path: &Path) {
        Self::update_settings(cx, |s| {
            if let Some(r) = s.repos.iter_mut().find(|r| r.path == path) {
                r.last_opened = now_secs();
            }
        });
    }

    pub fn unregister(cx: &mut App, path: &Path) {
        Self::update_settings(cx, |s| s.repos.retain(|r| r.path != path));
    }

    pub fn demo(cx: &App) -> Option<String> {
        cx.global::<AppState>().demo.clone()
    }
}

/// claude の確認はシェルの起動を伴い遅いので、起動処理の後ろで行う。
pub fn check_claude(cx: &mut App) {
    let task = cx.background_executor().spawn(async {
        let cfg = ClaudeConfig { bin: "claude".into(), path_env: login_shell_path() };
        let status = match preflight(&cfg) {
            Ok(()) => ClaudeStatus::Ready,
            Err(e) => ClaudeStatus::Problem(e.to_string()),
        };
        (cfg, status)
    });
    cx.spawn(async move |cx| {
        let (cfg, status) = task.await;
        let _ = cx.update(|cx| {
            let state = cx.global_mut::<AppState>();
            state.claude = cfg;
            state.claude_status = status;
            cx.refresh_windows();
        });
    })
    .detach();
}

/// 「視差効果を減らす」の設定を読む。
pub fn read_reduce_motion() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output()
        .ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
}
