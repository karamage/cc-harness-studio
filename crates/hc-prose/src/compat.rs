//! 仕様変更の後方互換性チェック（rubicon `compat` 相当）。
//!
//! 比較元は「保存済みの内容」か「git の任意のリビジョン」。git は読み取り専用の
//! `git show <ref>:<path>` だけを、シェルを介さず引数配列で起動する。

use crate::analyze::{ProseOptions, run_rubicon};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// git のリビジョン指定として安全な文字だけを許す（オプション注入やパス指定を防ぐ）。
pub fn validate_git_ref(r: &str) -> Result<&str> {
    let r = r.trim();
    let ok = !r.is_empty()
        && r.len() <= 200
        && !r.starts_with('-')
        && !r.contains("..")
        && r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | '~' | '^' | '@'))
        && r != "@{";
    if !ok {
        bail!("invalid git revision: {r}");
    }
    Ok(r)
}

/// `git show <rev>:<path>` でリビジョン時点の仕様を読む。
pub fn read_at_revision(repo_root: &Path, rev: &str, rel: &str) -> Result<String> {
    let rev = validate_git_ref(rev)?;
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["show", "--no-textconv", &format!("{rev}:{rel}")])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("git を起動できません")?;
    if !out.status.success() {
        bail!("{rev}:{rel} を読めません: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    String::from_utf8(out.stdout).context("UTF-8 ではないファイルです")
}

/// 2 つの仕様テキストを比較し、`rubicon.compat/v1` の JSON レポートを返す。
pub fn compare(
    old_text: &str,
    old_label: &str,
    new_text: &str,
    path: Option<&str>,
    base_dir: &Path,
    opts: &ProseOptions,
) -> Value {
    let old = run_rubicon(old_text, Some(old_label), base_dir, opts);
    let new = run_rubicon(new_text, path, base_dir, opts);
    let report = rubicon::compat::compare(&old.spec, &new.spec, new.lang);
    rubicon::compat::render_json(&report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn リビジョン指定は安全な形だけ受け付ける() {
        for ok in ["HEAD", "main", "origin/main", "HEAD~1", "v0.1.1", "a1b2c3d", "HEAD^"] {
            assert!(validate_git_ref(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-p", "--output=/tmp/x", "HEAD..main", "a b", "$(rm)", "x;y"] {
            assert!(validate_git_ref(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn 判定表の振る舞い変更を破壊的変更として検出する() {
        let dir = tempfile::tempdir().unwrap();
        let old = include_str!("../templates/checkout-en.md");
        let new = old.replace("| Free | >= 1000 | → | 50 |", "| Free | >= 1000 | → | 100 |");
        assert_ne!(old, new, "template changed: update the test fixture");
        let r = compare(old, "HEAD:spec.md", &new, Some("spec.md"), dir.path(), &ProseOptions::default());
        assert_eq!(r["compatible"], false, "{r}");
        assert!(r["breaking"].as_u64().unwrap() >= 1);
    }
}
