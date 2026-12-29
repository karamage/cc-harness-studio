//! `claude` CLI の探索とバージョン確認。
//!
//! 読み取り専用の隔離に使う `--restricted` は 2.1.248 で追加された。古い CLI は
//! `--version` には応答するのに実行時は `unknown option` で終了するため、起動前に見分ける。
//! 隔離を弱めないよう、古い CLI に対してフラグを外して実行することはしない。

use anyhow::{Result, anyhow};
use hc_core::i18n::{Locale, tr_loc};
use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `--restricted` に対応した最初のバージョン。
pub const MIN_CLAUDE_VERSION: [u32; 3] = [2, 1, 248];

/// 利用できる `claude` CLI。
#[derive(Debug, Clone)]
pub struct ClaudeCli {
    pub path: PathBuf,
    /// `claude --version` の出力
    pub version: String,
}

/// PATH から、必要なバージョンを満たす最初の `claude` を探す。
///
/// Homebrew・npm・ネイティブ版が併存し、古いものが先に見つかる環境でも新しい方を使う。
pub fn find_claude(locale: Locale) -> Result<ClaudeCli> {
    find_claude_in(&std::env::var_os("PATH").unwrap_or_default(), locale)
}

/// 非同期処理から使う `find_claude`。
pub async fn resolve_claude(locale: Locale) -> Result<ClaudeCli> {
    tokio::task::spawn_blocking(move || find_claude(locale)).await?
}

fn find_claude_in(path_var: &OsStr, locale: Locale) -> Result<ClaudeCli> {
    let mut outdated: Option<ClaudeCli> = None;
    let mut broken: Option<(PathBuf, String)> = None;
    // 実行時は作業ディレクトリを変えるため、相対パスの項目は使わない
    for dir in std::env::split_paths(path_var).filter(|d| d.is_absolute()) {
        let path = dir.join("claude");
        if !is_executable(&path) {
            continue;
        }
        match read_version(&path) {
            Ok(version) => {
                let cli = ClaudeCli { path, version };
                // 独自ラッパーなどで番号を読み取れない場合は、使えるものとして扱う
                if parse_version(&cli.version).is_none_or(|v| v >= MIN_CLAUDE_VERSION) {
                    return Ok(cli);
                }
                outdated.get_or_insert(cli);
            }
            Err(reason) => {
                broken.get_or_insert((path, reason));
            }
        }
    }

    let en = locale.is_en();
    if let Some(cli) = outdated {
        let [a, b, c] = MIN_CLAUDE_VERSION;
        let (path, version) = (cli.path.display(), &cli.version);
        return Err(if en {
            anyhow!(
                "The `claude` CLI is too old for AI features ({path}: {version}; {a}.{b}.{c} or later is required). Run `claude update` in a terminal, or `brew upgrade` if you installed it with Homebrew."
            )
        } else {
            anyhow!(
                "`claude` CLI が古いため AI 機能を使えません（{path}: {version}、必要: {a}.{b}.{c} 以降）。ターミナルで `claude update` を実行してください。Homebrew で入れた場合は `brew upgrade` で更新してください。"
            )
        });
    }
    if let Some((path, reason)) = broken {
        let path = path.display();
        return Err(if en {
            anyhow!("The `claude` CLI could not be run ({path}): {reason}")
        } else {
            anyhow!("`claude` CLI を実行できませんでした（{path}）: {reason}")
        });
    }
    Err(anyhow!(
        "{}",
        tr_loc(
            locale,
            "`claude` CLI が見つかりません。Claude Code をインストールし、ターミナルでログインしてください。",
            "The `claude` CLI was not found. Install Claude Code and log in from a terminal.",
        )
    ))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// `--version` の出力を返す。失敗時は理由を返す。
fn read_version(path: &Path) -> std::result::Result<String, String> {
    let out = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(format!("{} {}", out.status, stderr.trim()).trim().to_string())
}

/// `2.1.248 (Claude Code)` の先頭からバージョン番号を読み取る。
fn parse_version(raw: &str) -> Option<[u32; 3]> {
    let core = raw.split_whitespace().next()?.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_claude(body: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    fn find(dirs: &[&tempfile::TempDir], locale: Locale) -> Result<ClaudeCli> {
        let path = std::env::join_paths(dirs.iter().map(|d| d.path())).unwrap();
        find_claude_in(&path, locale)
    }

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("2.1.248 (Claude Code)"), Some([2, 1, 248]));
        assert_eq!(parse_version("2.2.0-beta.1"), Some([2, 2, 0]));
        assert_eq!(parse_version("custom wrapper"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn skips_outdated_cli_when_a_newer_one_is_on_path() {
        let old = fake_claude("echo '2.1.247 (Claude Code)'");
        let new = fake_claude("echo '2.1.248 (Claude Code)'");
        let cli = find(&[&old, &new], Locale::Ja).unwrap();
        assert_eq!(cli.path, new.path().join("claude"));
        assert_eq!(cli.version, "2.1.248 (Claude Code)");
    }

    #[test]
    fn outdated_cli_error_names_both_versions_and_the_fix() {
        let old = fake_claude("echo '2.1.247 (Claude Code)'");
        for locale in [Locale::Ja, Locale::En] {
            let msg = find(&[&old], locale).unwrap_err().to_string();
            for part in ["2.1.247", "2.1.248", "claude update"] {
                assert!(msg.contains(part), "{part}: {msg}");
            }
        }
    }

    #[test]
    fn broken_cli_reports_the_reason_and_missing_cli_is_distinct() {
        let broken = fake_claude("echo 'bad CPU type' >&2; exit 3");
        let msg = find(&[&broken], Locale::Ja).unwrap_err().to_string();
        assert!(msg.contains("bad CPU type"), "{msg}");

        let empty = tempfile::tempdir().unwrap();
        let msg = find(&[&empty], Locale::Ja).unwrap_err().to_string();
        assert!(msg.contains("見つかりません"), "{msg}");
    }

    #[test]
    fn unknown_version_format_is_accepted() {
        let wrapper = fake_claude("echo 'company wrapper'");
        assert!(find(&[&wrapper], Locale::Ja).is_ok());
    }
}
