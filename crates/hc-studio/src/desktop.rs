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
use wry::{NewWindowResponse, WebViewBuilder};

const APP_NAME: &str = "CC Harness Studio";

const ID_OPEN_FOLDER: &str = "file.open_folder";
const ID_OPEN_SAMPLE: &str = "file.open_sample";
const ID_REVEAL: &str = "file.reveal_in_finder";
const ID_CLEAR_RECENT: &str = "file.clear_recent";
const ID_RELOAD: &str = "view.reload";
const ID_SETTINGS: &str = "app.settings";
const ID_CLOSE_TAB: &str = "file.close_tab";
const RECENT_PREFIX: &str = "file.recent.";

/// イベントループへ届けるユーザーイベント。
enum UserEvent {
    Menu(MenuEvent),
    RepoChanged(String),
    /// 設定画面で表示言語が保存された（`None` は OS 言語に戻す）
    LocaleChanged(Option<Locale>),
    /// 閉じるタブがなかったので、ウィンドウを閉じる
    CloseWindow,
}

/// ローカル Axum スタジオサーバーの URL を表示するネイティブデスクトップウィンドウを起動する。
pub fn launch_desktop_window(url: &str, rt: Handle, state: Arc<StudioState>) -> Result<()> {
    // 保存済みの言語設定を優先し、未設定なら OS の言語に従う
    let saved_locale = rt.block_on(async { state.settings.read().await.locale });
    let mut locale = saved_locale.map(|l| l.to_locale()).unwrap_or_else(system_locale);
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();

    let initial_repo = rt.block_on(async { state.repo_root.read().await.clone() });
    let window = WindowBuilder::new()
        .with_title(window_title(&initial_repo))
        .with_inner_size(LogicalSize::new(1480.0, 940.0))
        .with_min_inner_size(LogicalSize::new(1080.0, 700.0))
        .build(&event_loop)?;

    // UI 側はネイティブメニューが ⌘O を処理することを知る必要がある（二重ダイアログ防止）
    let studio_origin = origin_of(url).unwrap_or_default();
    let webview = WebViewBuilder::new()
        .with_url(url)
        .with_initialization_script("window.__HC_DESKTOP__ = true;")
        // WKWebView は target="_blank" / window.open をハンドラなしでは黙って捨てるため、
        // 外部 URL は既定ブラウザで開き、アプリ内には新しいウィンドウを作らない
        .with_new_window_req_handler(|target, _features| {
            if is_external_web_url(&target) {
                open_in_browser(&target);
            }
            NewWindowResponse::Deny
        })
        // 同じウィンドウ内で外部サイトへ遷移するとスタジオ画面に戻れなくなるので、ブラウザへ回す
        .with_navigation_handler(move |target| {
            if is_external_web_url(&target) && !is_same_origin(&target, &studio_origin) {
                open_in_browser(&target);
                return false;
            }
            true
        })
        .with_devtools(cfg!(debug_assertions))
        .build(&window)?;

    // ── メニューバー構築 ──
    let mut menu_parts = build_menu(locale)?;

    // 「最近使ったフォルダ」の中身（メニュー ID のインデックス → パス）
    let mut recent_paths: Vec<String> = Vec::new();
    rebuild_recent_menu(&menu_parts.recent_menu, &mut recent_paths, &rt, &state, locale);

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
                    Ok(WsEvent::SettingsChanged { settings }) => {
                        let next = settings.locale.map(|l| l.to_locale());
                        if proxy.send_event(UserEvent::LocaleChanged(next)).is_err() {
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

    let close_proxy = event_loop.create_proxy();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(UserEvent::CloseWindow) => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::RepoChanged(repo_root)) => {
                window.set_title(&window_title(Path::new(&repo_root)));
                rebuild_recent_menu(&menu_parts.recent_menu, &mut recent_paths, &rt, &state, locale);
            }
            Event::UserEvent(UserEvent::LocaleChanged(next)) => {
                let next = next.unwrap_or_else(system_locale);
                if next != locale {
                    match build_menu(next) {
                        Ok(parts) => {
                            locale = next;
                            menu_parts = parts;
                            rebuild_recent_menu(
                                &menu_parts.recent_menu,
                                &mut recent_paths,
                                &rt,
                                &state,
                                locale,
                            );
                        }
                        Err(e) => tracing::warn!("メニューの再構築に失敗しました: {e}"),
                    }
                }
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
                        rebuild_recent_menu(&menu_parts.recent_menu, &mut recent_paths, &rt, &state, locale);
                    }
                    ID_RELOAD => {
                        let _ = webview.reload();
                    }
                    ID_SETTINGS => {
                        // ⌘, はネイティブメニューが先に受け取るため、UI へイベントで知らせて設定モーダルを開かせる
                        let _ = webview.evaluate_script(
                            "window.dispatchEvent(new CustomEvent('hc:open-settings'))",
                        );
                    }
                    ID_CLOSE_TAB => {
                        // UI がタブを閉じたら preventDefault する。閉じるタブがなければウィンドウを閉じる
                        let proxy = close_proxy.clone();
                        let _ = webview.evaluate_script_with_callback(
                            "window.dispatchEvent(new CustomEvent('hc:close-tab', { cancelable: true }))",
                            move |unhandled| {
                                if unhandled == "true" {
                                    let _ = proxy.send_event(UserEvent::CloseWindow);
                                }
                            },
                        );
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

/// 作成したメニューのうち、後から操作するもの。
struct MenuParts {
    /// ドロップされるとメニューが消えるため保持しておく
    _menu: Menu,
    recent_menu: Submenu,
}

/// 指定言語でメニューバーを作り、アプリへ設定する（言語変更時は作り直す）。
fn build_menu(locale: Locale) -> Result<MenuParts> {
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
            &MenuItem::with_id(
                ID_SETTINGS,
                tr_loc(locale, "設定…", "Settings…"),
                true,
                Some("CmdOrCtrl+Comma".parse::<Accelerator>()?),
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
            &MenuItem::with_id(
                ID_CLOSE_TAB,
                tr_loc(locale, "タブまたはウィンドウを閉じる", "Close Tab or Window"),
                true,
                Some("CmdOrCtrl+W".parse::<Accelerator>()?),
            ),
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
    Ok(MenuParts {
        _menu: menu,
        recent_menu,
    })

}

/// `http(s)://host[:port]` の形をした URL かどうか。
fn is_external_web_url(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// URL からオリジン（`scheme://host[:port]`）を取り出す。
fn origin_of(target: &str) -> Option<String> {
    let (scheme, rest) = target.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return None;
    }
    Some(format!("{}://{}", scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

/// 遷移先がローカルスタジオサーバーと同じオリジンかどうか。
fn is_same_origin(target: &str, studio_origin: &str) -> bool {
    !studio_origin.is_empty() && origin_of(target).as_deref() == Some(studio_origin)
}

/// 既定ブラウザで URL を開く。失敗はログに残すだけにする。
fn open_in_browser(target: &str) {
    if let Err(e) = open::that_detached(target) {
        tracing::warn!("ブラウザで URL を開けませんでした ({target}): {e}");
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 外部_url_の判定() {
        assert!(is_external_web_url("https://github.com/o/r/pull/1"));
        assert!(is_external_web_url("HTTP://example.com"));
        assert!(!is_external_web_url("about:blank"));
        assert!(!is_external_web_url("blob:http://127.0.0.1:4173/x"));
    }

    #[test]
    fn オリジンの抽出と比較() {
        assert_eq!(
            origin_of("http://127.0.0.1:4173/?mode=review#x").as_deref(),
            Some("http://127.0.0.1:4173")
        );
        assert_eq!(origin_of("about:blank"), None);
        let studio = origin_of("http://127.0.0.1:4173").unwrap();
        assert!(is_same_origin("http://127.0.0.1:4173/api/state", &studio));
        assert!(!is_same_origin("https://github.com/o/r/pull/1", &studio));
        assert!(!is_same_origin("http://127.0.0.1:4173/", ""));
    }
}
