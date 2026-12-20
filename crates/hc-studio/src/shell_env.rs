//! GUI 起動時の PATH 補完。
//!
//! Finder / Dock / `open` から起動した macOS アプリは launchd 既定の
//! `PATH=/usr/bin:/bin:/usr/sbin:/sbin` しか持たない。そのままだと
//! `/usr/local/bin` や `/opt/homebrew/bin` にある `gh` / `claude` などの CLI を起動できないため、
//! ログインシェルの PATH と代表的なインストール先を現在の PATH に統合する。

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// シェル出力から PATH だけを切り出すための目印（rc ファイルの echo などを除外する）
const MARKER: &str = "__HC_STUDIO_PATH__";
/// ログインシェルの起動待ち上限。重い rc ファイルで起動が止まらないようにする
const SHELL_TIMEOUT: Duration = Duration::from_secs(3);
/// rc ファイルの大量出力によるメモリ肥大を防ぐ読み取り上限
const MAX_SHELL_OUTPUT_BYTES: usize = 256 * 1024;

/// PATH をログインシェルの値と代表的なインストール先で補完する。
///
/// 安全のため、他スレッドが起動する前（`main` 冒頭）に呼ぶこと。
pub fn augment_path_for_gui() {
    let current = std::env::var_os("PATH").unwrap_or_default();
    let shell_path = login_shell_path();
    let merged = merge_paths(shell_path.as_deref(), &current, &fallback_dirs());
    if merged != current {
        tracing::info!("PATH をログインシェル設定で補完しました");
        // SAFETY: main 冒頭の単一スレッド状態でのみ呼ばれる
        unsafe { std::env::set_var("PATH", &merged) };
    }
}

/// ログインシェル（対話モード）を起動して PATH を取得する。失敗時は `None`。
fn login_shell_path() -> Option<String> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/zsh".to_string());
    let script = format!("printf '{MARKER}%s{MARKER}' \"$PATH\"");
    let mut cmd = Command::new(&shell);
    cmd.args(["-ilc", &script]);
    read_marked_path_with_timeout(&mut cmd, SHELL_TIMEOUT)
}

/// コマンドを実行し、stdout を並行に読み取りながら終端マーカーが届いた時点で即座に PATH を返す。
///
/// rc ファイル内で起動された常駐子プロセス（例: powerlevel10k の gitstatusd や ssh-agent）が
/// stdout の FD を継承したまま残っていても EOF 待ちでハングせず、大量出力によるパイプ詰まりも防ぐ。
fn read_marked_path_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;

    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => {
                    let out = String::from_utf8_lossy(&buf);
                    let _ = tx.send(extract_marked(&out));
                    return;
                }
                Ok(n) => {
                    let remain = MAX_SHELL_OUTPUT_BYTES.saturating_sub(buf.len());
                    if remain == 0 {
                        let _ = tx.send(None);
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n.min(remain)]);
                    let out = String::from_utf8_lossy(&buf);
                    if let Some(path) = extract_marked(&out) {
                        let _ = tx.send(Some(path));
                        return;
                    }
                }
                Err(_) => {
                    let _ = tx.send(None);
                    return;
                }
            }
        }
    });

    let (result, reader_done) = match rx.recv_timeout(timeout) {
        Ok(val) => (val, true),
        Err(_) => {
            tracing::warn!("ログインシェルから PATH を取得できませんでした（タイムアウト）");
            (None, false)
        }
    };

    // シェル本体がまだ残っていれば終了させて回収する（孫プロセスが残っていても waitpid は直接の子だけで完了する）
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
    if reader_done {
        let _ = reader.join();
    }

    result
}

/// 目印で囲まれた PATH 文字列を取り出す
fn extract_marked(out: &str) -> Option<String> {
    let start = out.find(MARKER)? + MARKER.len();
    let len = out[start..].find(MARKER)?;
    let path = out[start..start + len].trim();
    (!path.is_empty()).then(|| path.to_string())
}

/// ログインシェルが取れなかった場合にも探す代表的なインストール先
fn fallback_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/opt/homebrew/sbin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/local/sbin"),
    ];
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".local/bin",
            ".claude/local",
            ".npm-global/bin",
            ".cargo/bin",
            ".volta/bin",
            ".bun/bin",
            ".asdf/shims",
            ".mise/shims",
            ".local/share/mise/shims",
        ] {
            dirs.push(home.join(rel));
        }
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// ログインシェルの PATH → 現在の PATH → 補完候補の順に、重複を除いて連結する
fn merge_paths(shell_path: Option<&str>, current: &OsString, extra: &[PathBuf]) -> OsString {
    let mut entries: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !p.as_os_str().is_empty() && !entries.contains(&p) {
            entries.push(p);
        }
    };
    if let Some(sp) = shell_path {
        std::env::split_paths(sp).for_each(&mut push);
    }
    std::env::split_paths(current).for_each(&mut push);
    extra.iter().cloned().for_each(&mut push);
    std::env::join_paths(entries).unwrap_or_else(|_| current.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_path_between_markers_ignoring_rc_noise() {
        let out = format!("welcome!\n{MARKER}/usr/local/bin:/usr/bin{MARKER}\n");
        assert_eq!(extract_marked(&out).as_deref(), Some("/usr/local/bin:/usr/bin"));
        assert_eq!(extract_marked("no marker"), None);
    }

    #[test]
    fn merges_shell_path_first_without_duplicates() {
        let current = OsString::from("/usr/bin:/bin");
        let merged = merge_paths(
            Some("/usr/local/bin:/usr/bin"),
            &current,
            &[PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/bin")],
        );
        assert_eq!(merged, OsString::from("/usr/local/bin:/usr/bin:/bin:/opt/homebrew/bin"));
    }

    #[test]
    fn keeps_current_path_when_shell_unavailable() {
        let current = OsString::from("/usr/bin:/bin");
        assert_eq!(merge_paths(None, &current, &[]), current);
    }

    #[test]
    fn returns_immediately_after_marker_even_if_grandchild_holds_stdout() {
        let started = std::time::Instant::now();
        let mut cmd = Command::new("/bin/sh");
        // 孫プロセスが stdout を保持したまま 5 秒残っても、終端マーカー到着で即返却する
        cmd.args([
            "-c",
            &format!("(sleep 5 &) && printf 'noise\\n{MARKER}/custom/bin:/usr/bin{MARKER}\\n'"),
        ]);
        let got = read_marked_path_with_timeout(&mut cmd, Duration::from_secs(2));
        assert_eq!(got.as_deref(), Some("/custom/bin:/usr/bin"));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "took too long: {:?}",
            started.elapsed()
        );
    }
}
