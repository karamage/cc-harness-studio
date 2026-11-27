//! 提案をファイルに書く。ここが書き込みの安全境界で、AI は直接書かない。
//!
//! - 書けるのはハーネスの Markdown だけ（AGENTS.md、CLAUDE.md、.claude/ の下、.harness/ の下、SKILL.md）
//! - リポジトリの外、シンボリックリンクの先、隠しの設定（settings.json など）には書かない
//! - 書く前に元のファイルをバックアップし、まとめて元に戻せる
use std::path::{Component, Path, PathBuf};

#[derive(Debug, PartialEq)]
pub enum ApplyError {
    NotAllowed(String),
    Io(String),
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApplyError::NotAllowed(m) => write!(f, "書き込みを止めました: {m}"),
            ApplyError::Io(m) => write!(f, "書き込めませんでした: {m}"),
        }
    }
}

/// 書いてよいパスか。リポジトリからの相対パスで判定する。
pub fn allowed(rel: &str) -> Result<(), String> {
    let p = Path::new(rel);
    if rel.is_empty() || p.is_absolute() {
        return Err("絶対パスや空のパスには書けません".into());
    }
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err("`..` を含むパスには書けません".into());
    }
    if !rel.ends_with(".md") {
        return Err("Markdown（.md）以外には書けません".into());
    }
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if name == "CLAUDE.local.md" {
        return Err("個人用の CLAUDE.local.md には書きません".into());
    }
    let ok = matches!(name, "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" | "SKILL.md")
        || rel.starts_with(".claude/skills/")
        || rel.starts_with(".claude/agents/")
        || rel.starts_with(".claude/commands/")
        || rel.starts_with(".claude/rules/")
        || rel.starts_with(".claude/workflows/")
        || rel.starts_with(".harness/")
        || rel == ".github/copilot-instructions.md";
    if ok { Ok(()) } else { Err(format!("{rel} はハーネスのファイルではありません")) }
}

/// 1 つのファイルを書く。親のフォルダーがリポジトリの中にあるかを、実体のパスで確かめる。
pub fn write_file(repo: &Path, rel: &str, content: &str, backup_dir: Option<&Path>) -> Result<(), ApplyError> {
    allowed(rel).map_err(ApplyError::NotAllowed)?;
    let repo_real = repo.canonicalize().map_err(|e| ApplyError::Io(e.to_string()))?;
    let target = repo.join(rel);
    if target.is_symlink() {
        return Err(ApplyError::NotAllowed("シンボリックリンクには書けません".into()));
    }
    // 既存の祖先のフォルダーを実体で確かめる
    let mut ancestor = target.parent().map(Path::to_path_buf);
    while let Some(a) = &ancestor {
        if a.exists() {
            let real = a.canonicalize().map_err(|e| ApplyError::Io(e.to_string()))?;
            if !real.starts_with(&repo_real) {
                return Err(ApplyError::NotAllowed("リポジトリの外を指すフォルダーです".into()));
            }
            break;
        }
        ancestor = a.parent().map(Path::to_path_buf);
    }
    if let Some(dir) = backup_dir {
        backup(&target, rel, dir)?;
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ApplyError::Io(e.to_string()))?;
    }
    std::fs::write(&target, content).map_err(|e| ApplyError::Io(e.to_string()))
}

/// 元のファイルを `dir/<rel>` に写す。無かったファイルは `dir/<rel>.absent` で記録し、戻すときに消す。
fn backup(target: &Path, rel: &str, dir: &Path) -> Result<(), ApplyError> {
    let dest = dir.join(rel);
    let absent = dir.join(format!("{rel}.absent"));
    if dest.exists() || absent.exists() {
        // 同じ周の中で 2 回目の書き込み。最初の状態を残す
        return Ok(());
    }
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|e| ApplyError::Io(e.to_string()))?;
    }
    if target.exists() {
        std::fs::copy(target, &dest).map_err(|e| ApplyError::Io(e.to_string()))?;
    } else {
        std::fs::write(&absent, "").map_err(|e| ApplyError::Io(e.to_string()))?;
    }
    Ok(())
}

/// バックアップから元に戻す。戻したファイルの相対パスを返す。
pub fn restore(repo: &Path, dir: &Path) -> Result<Vec<String>, ApplyError> {
    let mut restored = Vec::new();
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = std::fs::read_dir(&d).map_err(|e| ApplyError::Io(e.to_string()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(rel) = path.strip_prefix(dir) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if let Some(orig) = rel.strip_suffix(".absent") {
                allowed(orig).map_err(ApplyError::NotAllowed)?;
                let _ = std::fs::remove_file(repo.join(orig));
                restored.push(orig.to_string());
            } else {
                allowed(&rel).map_err(ApplyError::NotAllowed)?;
                std::fs::copy(&path, repo.join(&rel)).map_err(|e| ApplyError::Io(e.to_string()))?;
                restored.push(rel);
            }
        }
    }
    restored.sort();
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_harness_markdown_is_allowed() {
        for ok in ["AGENTS.md", "pkg/CLAUDE.md", ".claude/skills/x/SKILL.md", ".claude/agents/a.md", ".harness/workflows/w.md", "tools/x/SKILL.md"] {
            assert!(allowed(ok).is_ok(), "{ok}");
        }
        for bad in ["README.md", "src/main.rs", ".claude/settings.json", "../AGENTS.md", "/etc/AGENTS.md", "a/../../CLAUDE.md", "CLAUDE.local.md", ".claude/skills/x/run.sh", ""] {
            assert!(allowed(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn writes_with_backup_and_restores() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("AGENTS.md"), "old").unwrap();
        let bk = dir.path().join("bk");
        write_file(&repo, "AGENTS.md", "new", Some(&bk)).unwrap();
        write_file(&repo, "AGENTS.md", "newer", Some(&bk)).unwrap();
        write_file(&repo, ".claude/skills/s/SKILL.md", "skill", Some(&bk)).unwrap();
        assert_eq!(std::fs::read_to_string(repo.join("AGENTS.md")).unwrap(), "newer");
        let restored = restore(&repo, &bk).unwrap();
        assert_eq!(restored, vec![".claude/skills/s/SKILL.md".to_string(), "AGENTS.md".to_string()]);
        assert_eq!(std::fs::read_to_string(repo.join("AGENTS.md")).unwrap(), "old");
        assert!(!repo.join(".claude/skills/s/SKILL.md").exists());
    }

    #[test]
    fn refuses_symlinked_dirs_that_escape_the_repo() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, repo.join(".harness")).unwrap();
        let r = write_file(&repo, ".harness/w.md", "x", None);
        assert!(matches!(r, Err(ApplyError::NotAllowed(_))));
        assert!(!outside.join("w.md").exists());
    }
}
