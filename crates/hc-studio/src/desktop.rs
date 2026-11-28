//! macOS ネイティブデスクトップウィンドウ（`tao` + `wry` WKWebView）とメニューバー（`muda`）。

use crate::server::find_sample_repo;
use crate::state::{StudioState, WsEvent};
use anyhow::Result;
use hc_core::i18n::{Locale, tr_loc};
use muda::accelerator::Accelerator;
use muda::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tokio::runtime::Handle;
use wry::WebViewBuilder;

const APP_NAME: &str = "CC Harness Studio";

const ID_OPEN_FOLDER: &str = "file.open_folder";
const ID_OPEN_SAMPLE: &str = "file.open_sample";
const ID_REVEAL: &str = "file.reveal_in_finder";
const ID_CLEAR_RECENT: &str = "file.clear_recent";
const ID_RELOAD: &str = "view.reload";
const RECENT_PREFIX: &str = "file.recent.";

/// イベントループへ届けるユーザーイベント。
enum UserEvent {
    Menu(MenuEvent),
    RepoChanged(String),
}

/// ローカル Axum スタジオサーバーの URL を表示するネイティブデスクトップウィンドウを起動する。
pub fn launch_desktop_window(url: &str, rt: Handle, state: Arc<StudioState>) -> Result<()> {
    let locale = system_locale();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();

    let initial_repo = rt.block_on(async { state.repo_root.read().await.clone() });
    let window = WindowBuilder::new()
        .with_title(window_title(&initial_repo))
        .with_inner_size(LogicalSize::new(1480.0, 940.0))
        .with_min_inner_size(LogicalSize::new(1080.0, 700.0))
        .build(&event_loop)?;

    // UI 側はネイティブメニューが ⌘O を処理することを知る必要がある（二重ダイアログ防止）
    let webview = WebViewBuilder::new()
        .with_url(url)
        .with_initialization_script("window.__HC_DESKTOP__ = true;")
        .with_devtools(cfg!(debug_assertions))
        .build(&window)?;

    // ── メニューバー構築 ──
    let menu = Menu::new();
    let app_menu = Submenu::with_items(
        APP_NAME,
        true,
        &[
            &PredefinedMenuItem::about(
                Some(&if locale.is_en() {
                    format!("About {APP_NAME}")
                } else {
                    format!("{APP_NAME} について")
                }),
                Some(AboutMetadata {
                    name: Some(APP_NAME.into()),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                    ..Default::default()
                }),
            ),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(None),
        ],
    )?;

    let recent_menu = Submenu::new(tr_loc(locale, "最近使ったフォルダ", "Open Recent"), true);
    let file_menu = Submenu::with_items(
        tr_loc(locale, "ファイル", "File"),
        true,
        &[
            &MenuItem::with_id(
                ID_OPEN_FOLDER,
                tr_loc(locale, "フォルダを開く…", "Open Folder…"),
                true,
                Some("CmdOrCtrl+O".parse::<Accelerator>()?),
            ),
            &recent_menu,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(
                ID_REVEAL,
                tr_loc(locale, "Finder で表示", "Reveal in Finder"),
                true,
                Some("CmdOrCtrl+Shift+R".parse::<Accelerator>()?),
            ),
            &MenuItem::with_id(
                ID_OPEN_SAMPLE,
                tr_loc(locale, "サンプルを開く", "Open Sample"),
                find_sample_repo().is_some(),
                None,
            ),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::close_window(None),
        ],
    )?;

    // Edit メニューがないと WKWebView 内で ⌘C / ⌘V / ⌘A が効かない
    let edit_menu = Submenu::with_items(
        tr_loc(locale, "編集", "Edit"),
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    )?;
    let view_menu = Submenu::with_items(
        tr_loc(locale, "表示", "View"),
        true,
        &[
            &MenuItem::with_id(
                ID_RELOAD,
                tr_loc(locale, "再読み込み", "Reload"),
                true,
                Some("CmdOrCtrl+R".parse::<Accelerator>()?),
            ),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::fullscreen(None),
        ],
    )?;
    let window_menu = Submenu::with_items(
        tr_loc(locale, "ウインドウ", "Window"),
        true,
        &[&PredefinedMenuItem::minimize(None)],
    )?;
    menu.append_items(&[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu])?;
    #[cfg(target_os = "macos")]
    {
        menu.init_for_nsapp();
        window_menu.set_as_windows_menu_for_nsapp();
    }

    // 「最近使ったフォルダ」の中身（メニュー ID のインデックス → パス）
    let mut recent_paths: Vec<String> = Vec::new();
    rebuild_recent_menu(&recent_menu, &mut recent_paths, &rt, &state, locale);

    // ── 外部イベントの橋渡し ──
    let proxy = Mutex::new(event_loop.create_proxy());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::Menu(e));
        }
    }));
    {
        // UI 側からフォルダを切り替えた場合もメニュー・タイトルを追従させる
        let proxy = event_loop.create_proxy();
        let mut rx = state.ws_tx.subscribe();
        rt.spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(WsEvent::RepoChanged { repo_root }) => {
                        if proxy.send_event(UserEvent::RepoChanged(repo_root)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::RepoChanged(repo_root)) => {
                window.set_title(&window_title(Path::new(&repo_root)));
                rebuild_recent_menu(&recent_menu, &mut recent_paths, &rt, &state, locale);
            }
            Event::UserEvent(UserEvent::Menu(e)) => {
                let id = e.id().as_ref();
                match id {
                    ID_OPEN_FOLDER => {
                        let picked = rfd::FileDialog::new()
                            .set_title(tr_loc(
                                locale,
                                "ハーネスを開くリポジトリフォルダを選択",
                                "Select a repository folder to open",
                            ))
                            .pick_folder();
                        if let Some(p) = picked {
                            open_repo(&rt, &state, p);
                        }
                    }
                    ID_OPEN_SAMPLE => {
                        if let Some(p) = find_sample_repo() {
                            open_repo(&rt, &state, p);
                        }
                    }
                    ID_REVEAL => {
                        let cur = rt.block_on(async { state.repo_root.read().await.clone() });
                        let _ = open::that(cur);
                    }
                    ID_CLEAR_RECENT => {
                        rt.block_on(state.clear_recent_repos());
                        rebuild_recent_menu(&recent_menu, &mut recent_paths, &rt, &state, locale);
                    }
                    ID_RELOAD => {
                        let _ = webview.reload();
                    }
                    other => {
                        if let Some(idx) = other
                            .strip_prefix(RECENT_PREFIX)
                            .and_then(|s| s.parse::<usize>().ok())
                        {
                            if let Some(p) = recent_paths.get(idx) {
                                open_repo(&rt, &state, PathBuf::from(p));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    });
}

/// サーバー側の状態でリポジトリを切り替える（UI へは WebSocket で通知される）。
fn open_repo(rt: &Handle, state: &Arc<StudioState>, path: PathBuf) {
    let st = state.clone();
    rt.spawn(async move {
        if let Err(e) = st.set_repo(path.clone()).await {
            tracing::warn!("フォルダを開けませんでした ({}): {e}", path.display());
        }
    });
}

fn rebuild_recent_menu(
    submenu: &Submenu,
    recent_paths: &mut Vec<String>,
    rt: &Handle,
    state: &Arc<StudioState>,
    locale: Locale,
) {
    for item in submenu.items() {
        if let Some(mi) = item.as_menuitem() {
            let _ = submenu.remove(mi);
        } else if let Some(pi) = item.as_predefined_menuitem() {
            let _ = submenu.remove(pi);
        }
    }
    *recent_paths = rt.block_on(async { state.recent_repos.read().await.clone() });
    for (idx, path) in recent_paths.iter().enumerate() {
        let label = display_path(path);
        let _ = submenu.append(&MenuItem::with_id(
            format!("{RECENT_PREFIX}{idx}"),
            label,
            true,
            None,
        ));
    }
    let _ = submenu.append(&PredefinedMenuItem::separator());
    let _ = submenu.append(&MenuItem::with_id(
        ID_CLEAR_RECENT,
        tr_loc(locale, "履歴を消去", "Clear Menu"),
        recent_paths.len() > 1,
        None,
    ));
}

/// メニュー表示用にホームディレクトリを `~` へ短縮する。
fn display_path(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rest) = Path::new(path).strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    path.to_string()
}

fn window_title(repo: &Path) -> String {
    match repo.file_name() {
        Some(name) => format!("{} — {APP_NAME}", name.to_string_lossy()),
        None => APP_NAME.to_string(),
    }
}

/// メニュー表示言語を OS 設定から推定する（.app 起動時は LANG が空なので AppleLanguages も見る）。
fn system_locale() -> Locale {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            if !v.is_empty() && v != "C" && v != "POSIX" {
                return Locale::from_tag(&v);
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(first) = text
            .split(|c: char| c == '"' || c.is_whitespace() || c == '(' || c == ',')
            .find(|s| !s.is_empty() && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
        {
            return Locale::from_tag(first);
        }
    }
    Locale::from_tag("ja")
}
