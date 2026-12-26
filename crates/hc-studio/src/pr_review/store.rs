//! リポジトリ単位の PR レビュー診断結果・改善バックログ・スナップショット履歴の永続ストア。
//!
//! リポジトリの作業ツリーを汚さないよう、Studio ローカル設定ディレクトリ配下
//! (`<config_dir>/CC Harness Studio/pr-review/<repo-hash>.json`) に保存する。
//! テスト環境では `HC_STUDIO_CONFIG_DIR` 環境変数で隔離できる。

use super::model::PrReviewWorkspaceState;
use anyhow::{Context, Result};
use hc_core::i18n::tr;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
std::thread_local! {
    static TEST_STORE_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn set_test_store_dir(dir: Option<PathBuf>) {
    TEST_STORE_DIR.with(|slot| {
        *slot.borrow_mut() = dir;
    });
}

fn store_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_STORE_DIR.with(|slot| slot.borrow().clone()) {
        return Some(dir);
    }

    let base = match std::env::var_os("HC_STUDIO_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()?.join("CC Harness Studio"),
    };
    Some(base.join("pr-review"))
}

fn repo_key(repo_root: &Path) -> String {
    let canonical = repo_root
        .canonicalize()
        .unwrap_or_else(|_| repo_root.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    let digest = format!("{:x}", hasher.finalize());
    digest[..16].to_string()
}

pub fn state_file_path(repo_root: &Path) -> Option<PathBuf> {
    Some(store_dir()?.join(format!("{}.json", repo_key(repo_root))))
}

pub fn load_state(repo_root: &Path) -> Option<PrReviewWorkspaceState> {
    let path = state_file_path(repo_root)?;
    let raw = fs::read_to_string(&path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_state(repo_root: &Path, state: &PrReviewWorkspaceState) -> Result<()> {
    let Some(path) = state_file_path(repo_root) else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context(tr("PR レビュー診断ストアディレクトリの作成に失敗", "Failed to create the PR review diagnosis store directory"))?;
    }
    let json = serde_json::to_string_pretty(state)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).context(tr("PR レビュー診断状態の一時書き込みに失敗", "Failed to write the temporary PR review diagnosis state"))?;
    fs::rename(&tmp, &path).context(tr("PR レビュー診断状態の保存に失敗", "Failed to save the PR review diagnosis state"))?;
    Ok(())
}

pub fn clear_state(repo_root: &Path) -> Result<()> {
    if let Some(path) = state_file_path(repo_root) {
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
