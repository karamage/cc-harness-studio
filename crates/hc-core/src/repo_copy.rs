//! 変更案を試すための、リポジトリの一時的な写し。
//!
//! 必要なファイルだけを複製し、残り（`.git`・`node_modules`・除外されたファイルなど）は元の場所へのリンクにする。
//! 変更案は複製した側にだけ書くので、開いているリポジトリの内容は変わらない。

use crate::scan::repo_walker;
use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// これを超えるファイルは複製せずリンクにする。
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 50_000;
const COPY_THREADS: usize = 4;

pub struct RepoCopy {
    /// 破棄すると写しも消える
    _dir: TempDir,
    root: PathBuf,
}

impl RepoCopy {
    /// `keep` を満たすファイルと `must` のファイルを複製する。`must` は、まだ無いファイルでもよい。
    pub fn create(source: &Path, keep: impl Fn(&str) -> bool, must: &[String]) -> Result<Self> {
        let source = source.canonicalize()?;
        let dir = tempfile::Builder::new().prefix("hc-behavior-").tempdir()?;
        // 名前の付いたフォルダにして、フォルダ名を使う処理の結果を元と揃える
        let root = dir.path().canonicalize()?.join(source.file_name().unwrap_or("repo".as_ref()));

        let mut files = BTreeSet::new();
        let mut dirs = BTreeSet::from([PathBuf::new()]);
        for rel in must {
            let Some(rel) = real_location(&source, rel) else { continue };
            dirs.extend(rel.ancestors().skip(1).map(Path::to_path_buf));
            if source.join(&rel).is_file() {
                files.insert(rel);
            }
        }
        for entry in repo_walker(&source).flatten() {
            if files.len() >= MAX_FILES {
                break;
            }
            let Ok(rel) = entry.path().strip_prefix(&source) else { continue };
            let small = || entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE_BYTES);
            if entry.file_type().is_some_and(|t| t.is_file())
                && keep(&rel.to_string_lossy().replace('\\', "/"))
                && small()
            {
                dirs.extend(rel.ancestors().skip(1).map(Path::to_path_buf));
                files.insert(rel.to_path_buf());
            }
        }

        // 親が先に並ぶので、順に作れば足りる
        for rel in &dirs {
            fs::create_dir_all(root.join(rel))?;
            let Ok(entries) = fs::read_dir(source.join(rel)) else { continue };
            for entry in entries.flatten() {
                let child = rel.join(entry.file_name());
                if !files.contains(&child) && !dirs.contains(&child) {
                    link(&link_target(&source, &root, &entry.path()), &root.join(&child))?;
                }
            }
        }
        let files: Vec<PathBuf> = files.into_iter().collect();
        std::thread::scope(|s| {
            let workers: Vec<_> = files
                .chunks(files.len().div_ceil(COPY_THREADS).max(1))
                .map(|part| s.spawn(|| part.iter().try_for_each(|rel| copy_file(&source, &root, rel))))
                .collect();
            workers.into_iter().try_for_each(|w| w.join().expect("copy thread panicked"))
        })?;
        Ok(Self { _dir: dir, root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

fn copy_file(source: &Path, root: &Path, rel: &Path) -> Result<()> {
    fs::copy(source.join(rel), root.join(rel))
        .with_context(|| format!("{} の複製に失敗しました", rel.display()))?;
    Ok(())
}

/// 途中のフォルダがリンクなら、リポジトリ内の実際の場所に直す。リポジトリの外を指すなら `None`。
fn real_location(source: &Path, rel: &str) -> Option<PathBuf> {
    let full = source.join(rel);
    let mut existing = full.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent()?;
    }
    let rest = full.strip_prefix(existing).ok()?;
    let real = existing.canonicalize().ok()?;
    let real = if rest.as_os_str().is_empty() { real } else { real.join(rest) };
    real.strip_prefix(source).ok().map(Path::to_path_buf)
}

/// リポジトリ内を指すリンクは、写しの中の同じ場所を指すように付け替える。
fn link_target(source: &Path, root: &Path, path: &Path) -> PathBuf {
    let Ok(real) = path.canonicalize() else {
        return fs::read_link(path).unwrap_or_else(|_| path.to_path_buf());
    };
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    match real.strip_prefix(source) {
        Ok(rel) if is_link => root.join(rel),
        _ => real,
    }
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, at).with_context(|| format!("{}", at.display()))
}

#[cfg(not(unix))]
fn link(_target: &Path, _at: &Path) -> Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn 複製した側に書いても元は変わらない() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().canonicalize().unwrap();
        for p in ["AGENTS.md", "src/a.rs", "node_modules/x/index.js", "shared/skill/SKILL.md"] {
            fs::create_dir_all(src.join(p).parent().unwrap()).unwrap();
            fs::write(src.join(p), p).unwrap();
        }
        symlink("AGENTS.md", src.join("CLAUDE.md")).unwrap();
        symlink("shared", src.join("alias")).unwrap();
        symlink("nowhere", src.join("broken")).unwrap();

        let must = ["new/deep/file.sh".to_string(), "alias/skill/SKILL.md".into()];
        let copy = RepoCopy::create(&src, |p| p.ends_with(".md"), &must).unwrap();
        let at = |p: &str| copy.root().join(p);
        let linked = |p: &str| fs::symlink_metadata(at(p)).unwrap().file_type().is_symlink();
        assert!(!linked("AGENTS.md") && !linked("shared/skill/SKILL.md"));
        assert!(linked("src") && linked("node_modules") && linked("broken"));
        assert!(at("new/deep").is_dir());
        // 元のリンクは、写しの中のファイルを指す
        assert_eq!(at("CLAUDE.md").canonicalize().unwrap(), at("AGENTS.md"));

        fs::write(at("alias/skill/SKILL.md"), "changed").unwrap();
        assert_eq!(fs::read_to_string(at("shared/skill/SKILL.md")).unwrap(), "changed");
        assert_eq!(fs::read_to_string(src.join("shared/skill/SKILL.md")).unwrap(), "shared/skill/SKILL.md");

        let root = copy.root().to_path_buf();
        drop(copy);
        assert!(!root.exists() && src.join("node_modules/x/index.js").exists());
    }
}
