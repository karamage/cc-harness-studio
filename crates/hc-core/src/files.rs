//! エディタ用のハーネスファイル一覧・横断検索・ファイル操作計画。
//!
//! ハーネスを構成するファイルを「役割」ごとに分類し、それ以外のファイルは
//! `@参照` の補完と読み取り専用で開くためにパスだけを返す。秘密ファイルは一覧にも出さない。

use crate::diff::unified_diff;
use crate::ir::{FileOperation, PlannedFileChange, TransactionPlan};
use crate::sandbox::{
    build_transaction_plan, is_agent_definition_path, is_allowed_path, is_command_or_prompt_path,
    is_context_instruction_path, is_context_rule_path, is_markdown_spec_path, validate_file_content,
};
use crate::scan::repo_walker;
use crate::tokens::estimate_tokens;
use anyhow::{Context, Result, bail};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use uuid::Uuid;

/// ハーネス以外のファイルとして返すパスの上限。
const MAX_OTHER_FILES: usize = 4_000;
/// 1 ファイルとして扱う最大サイズ（読み取り側の上限と同じ 1 MiB）。
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SEARCH_HITS: usize = 500;

/// ハーネスの中での役割。エクスプローラの表示順と一致させる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessRole {
    Instruction,
    Rule,
    Skill,
    Agent,
    Command,
    Hook,
    Mcp,
    Workflow,
    Spec,
    Harness,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessFile {
    pub path: String,
    pub role: HarnessRole,
    pub tokens: usize,
    /// `hc_core::sandbox` の許可スコープ内で編集できるか
    pub writable: bool,
    /// スキルに同梱されたファイルなら、そのスキルのディレクトリ
    pub bundle: Option<String>,
    /// リポジトリ内を指すシンボリックリンクなら実体のパス（編集時は実体を開く）
    pub link_to: Option<String>,
    /// `git status` の状態（M / A / U / D / R / C）。変更がなければ `None`
    pub git: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileListing {
    pub files: Vec<HarnessFile>,
    /// ハーネス以外のリポジトリ内ファイル（`@参照` の補完と読み取り専用の表示用）
    pub others: Vec<String>,
    pub others_truncated: bool,
}

/// パスからハーネス内の役割を判定する。ハーネスに関係しなければ `None`。
pub fn classify(rel: &str) -> Option<HarnessRole> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let role = if matches!(rel, ".mcp.json" | ".codex/config.toml" | ".gemini/settings.json") {
        HarnessRole::Mcp
    } else if skill_bundle_dir(rel).is_some() {
        HarnessRole::Skill
    } else if is_context_instruction_path(rel) {
        HarnessRole::Instruction
    } else if is_context_rule_path(rel) {
        HarnessRole::Rule
    } else if is_agent_definition_path(rel) {
        HarnessRole::Agent
    } else if is_command_or_prompt_path(rel) {
        HarnessRole::Command
    } else if rel == ".claude/settings.json"
        || rel == ".claude/settings.local.json"
        || rel.starts_with(".claude/hooks/")
        || rel.starts_with(".harness/hooks/")
    {
        HarnessRole::Hook
    } else if rel.starts_with(".harness/workflows/") || rel.starts_with(".harness/loops/") {
        HarnessRole::Workflow
    } else if is_markdown_spec_path(rel) || (name.ends_with(".meta") && name.len() > 5) {
        HarnessRole::Spec
    } else if rel.starts_with(".harness/") {
        HarnessRole::Harness
    } else {
        return None;
    };
    Some(role)
}

/// `SKILL.md` 自身、または `skills/<name>/` 配下のファイルならスキルのディレクトリを返す。
pub(crate) fn skill_bundle_dir(rel: &str) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    if let Some(i) = parts.iter().position(|p| *p == "skills") {
        if i + 2 < parts.len() {
            return Some(parts[..i + 2].join("/"));
        }
    }
    rel.strip_suffix("/SKILL.md").map(String::from)
}

fn is_secret_name(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
    name == "claude.local.md"
        || name == ".env"
        || name.starts_with(".env.")
        || name == ".npmrc"
        || name == ".netrc"
        || [".pem", ".key", ".p12", ".pfx"].iter().any(|s| name.ends_with(s))
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.contains("secret")
        || name.contains("credential")
}

/// リポジトリを走査し、ハーネスファイルの一覧とそれ以外のパスを返す。
pub fn list_files(repo_root: &Path) -> Result<FileListing> {
    let root = repo_root
        .canonicalize()
        .with_context(|| format!("リポジトリが開けません: {}", repo_root.display()))?;
    let git = git_status(&root);
    let mut out = FileListing::default();
    for entry in repo_walker(&root).flatten() {
        let Some(ft) = entry.file_type() else { continue };
        let Ok(rel) = entry.path().strip_prefix(&root) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if rel.is_empty() || is_secret_name(&rel) || rel.starts_with(".harness/.snapshots/") {
            continue;
        }
        let link_to = if ft.is_symlink() {
            // リポジトリの外を指すリンクは一覧に出さない
            let Some(target) = entry
                .path()
                .canonicalize()
                .ok()
                .filter(|p| p.is_file())
                .and_then(|p| p.strip_prefix(&root).ok().map(|r| r.to_string_lossy().replace('\\', "/")))
                .filter(|t| !is_secret_name(t))
            else {
                continue;
            };
            Some(target)
        } else if ft.is_file() {
            None
        } else {
            continue;
        };
        let Some(role) = classify(&rel) else {
            if out.others.len() < MAX_OTHER_FILES {
                out.others.push(rel);
            } else {
                out.others_truncated = true;
            }
            continue;
        };
        let small = fs::metadata(entry.path()).is_ok_and(|m| m.len() <= MAX_FILE_BYTES);
        let tokens = if small {
            fs::read_to_string(entry.path()).map(|s| estimate_tokens(&s)).unwrap_or(0)
        } else {
            0
        };
        out.files.push(HarnessFile {
            writable: is_allowed_path(&rel) && link_to.is_none(),
            bundle: skill_bundle_dir(&rel),
            git: git.get(&rel).cloned(),
            path: rel,
            role,
            tokens,
            link_to,
        });
    }
    out.files.sort_by(|a, b| (a.role, &a.path).cmp(&(b.role, &b.path)));
    out.others.sort();
    Ok(out)
}

/// `git status` を読み、リポジトリルートからの相対パスごとの状態を返す。Git 管理外なら空。
fn git_status(root: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    // サブディレクトリを開いている場合に備え、porcelain のパスに付く接頭辞を取り除く
    let prefix = Command::new("git")
        .args(["rev-parse", "--show-prefix"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let Some(prefix) = prefix else { return map };
    let Ok(out) = Command::new("git")
        // 一覧表示のためだけに index のロックを取らない
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."])
        .current_dir(root)
        .output()
    else {
        return map;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parts = text.split('\0');
    while let Some(rec) = parts.next() {
        if rec.len() < 4 || !rec.is_char_boundary(3) {
            continue;
        }
        let (code, path) = (&rec[..2], &rec[3..]);
        if code.contains('R') || code.contains('C') {
            // 直後のレコードは移動元のパス
            parts.next();
        }
        let label = if code == "??" {
            "U".to_string()
        } else {
            code.trim().chars().next().unwrap_or('M').to_string()
        };
        map.insert(path.strip_prefix(prefix.as_str()).unwrap_or(path).to_string(), label);
    }
    map
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchOptions {
    pub query: String,
    #[serde(default)]
    pub regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub path: String,
    pub line: usize,
    pub text: String,
    /// `text` 内の一致範囲（UTF-16 単位。UI の文字列操作と合わせる）
    pub ranges: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    pub truncated: bool,
}

/// ハーネスファイルだけを対象に全文検索する。
pub fn search_files(repo_root: &Path, opts: &SearchOptions) -> Result<SearchResult> {
    let mut out = SearchResult::default();
    if opts.query.is_empty() {
        return Ok(out);
    }
    let pattern = if opts.regex { opts.query.clone() } else { regex::escape(&opts.query) };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .size_limit(1 << 20)
        .build()
        .context("検索パターンが正しくありません / Invalid search pattern")?;
    let root = repo_root.canonicalize()?;
    for file in list_files(&root)?.files {
        if file.link_to.is_some() {
            continue;
        }
        let full = root.join(&file.path);
        if !fs::metadata(&full).is_ok_and(|m| m.len() <= MAX_FILE_BYTES) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else { continue };
        for (i, line) in text.lines().enumerate() {
            let ranges: Vec<(usize, usize)> = re
                .find_iter(line)
                .filter(|m| !m.is_empty())
                .map(|m| {
                    let start = line[..m.start()].encode_utf16().count();
                    (start, start + m.as_str().encode_utf16().count())
                })
                .collect();
            if ranges.is_empty() {
                continue;
            }
            if out.hits.len() >= MAX_SEARCH_HITS {
                out.truncated = true;
                return Ok(out);
            }
            out.hits.push(SearchHit {
                path: file.path.clone(),
                line: i + 1,
                text: line.to_string(),
                ranges,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileWrite {
    pub path: String,
    pub content: String,
    /// 編集を始めた時点の内容。指定した場合、ディスク上の内容が違えば計画を作らない。
    /// 新規作成のつもりなら `Some(None)` を渡す。
    #[serde(default, deserialize_with = "double_option")]
    pub base: Option<Option<String>>,
}

/// JSON の「キーなし」と「null」を区別して受け取る。
fn double_option<'de, D>(de: D) -> std::result::Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(de).map(Some)
}

/// 複数ファイルの作成・更新・削除を 1 つの `TransactionPlan` にまとめる。
/// 名前の変更は「新しいパスの作成 + 元のパスの削除」として渡す。
pub fn build_file_ops_plan(
    repo_root: &Path,
    title: &str,
    description: &str,
    writes: &[FileWrite],
    deletes: &[String],
) -> Result<TransactionPlan> {
    let mut seen = HashSet::new();
    for path in writes.iter().map(|w| &w.path).chain(deletes) {
        if !seen.insert(path) {
            bail!("同じファイルが複数回指定されています: {path}");
        }
    }
    for w in writes {
        let full = repo_root.join(&w.path);
        if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
            bail!("{}: シンボリックリンクは直接編集できません。リンク先のファイルを開いてください", w.path);
        }
        if let Some(base) = &w.base {
            let disk = if full.exists() { Some(fs::read_to_string(&full)?) } else { None };
            if disk != *base {
                bail!(
                    "{}: {}",
                    w.path,
                    crate::i18n::tr(
                        "編集中にディスク上のファイルが変わりました。内容を確認してからやり直してください",
                        "The file changed on disk while you were editing. Review it and try again"
                    )
                );
            }
        }
    }
    let mut changes = if writes.is_empty() {
        Vec::new()
    } else {
        let list = writes.iter().map(|w| (w.path.clone(), w.content.clone())).collect();
        build_transaction_plan(repo_root, title, description, list)?.changes
    };
    for path in deletes {
        if !is_allowed_path(path) {
            bail!("安全境界エラー: '{path}' はハーネス書き込み許可スコープ外です");
        }
        let old = fs::read_to_string(repo_root.join(path))
            .with_context(|| format!("{path} の読み込み失敗"))?;
        changes.push(PlannedFileChange {
            rel_path: path.clone(),
            operation: FileOperation::Delete,
            new_content: String::new(),
            unified_diff: unified_diff(path, Some(&old), ""),
            old_content: Some(old),
            executable: false,
            validation_warnings: Vec::new(),
        });
    }
    if changes.is_empty() {
        bail!("変更がありません");
    }
    Ok(TransactionPlan {
        id: Uuid::new_v4().to_string(),
        title: title.to_string(),
        description: description.to_string(),
        changes,
    })
}

/// 適用前の内容検証だけを行う（AI の提案に構文エラーがあれば提案カードに出すため）。
pub fn check_content(path: &str, content: &str) -> Option<String> {
    if !is_allowed_path(path) {
        return Some(format!("'{path}' は書き込み許可スコープ外です"));
    }
    validate_file_content(path, content).err().map(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{RollbackResult, apply_transaction, rollback_snapshot_checked};

    fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for (p, c) in [
            ("AGENTS.md", "# 規約\n\n`pnpm test` を通す\n"),
            (".claude/rules/api.md", "API のルール\n"),
            (".claude/skills/ship/SKILL.md", "---\nname: ship\n---\n"),
            (".claude/skills/ship/scripts/run.sh", "echo ok\n"),
            (".claude/skills/ship/LICENSE.txt", "MIT\n"),
            (".claude/agents/reviewer.md", "---\nname: reviewer\n---\n"),
            (".claude/settings.json", "{}\n"),
            (".mcp.json", "{\"mcpServers\":{}}\n"),
            (".harness/workflows/loop.md", "# loop\n"),
            ("specs/pay.md", "# pay\n"),
            ("src/main.rs", "fn main() {}\n"),
            (".env", "TOKEN=x\n"),
        ] {
            let full = root.join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, c).unwrap();
        }
        (dir, root)
    }

    #[test]
    fn 役割ごとに分類し秘密ファイルは出さない() {
        let (_d, root) = repo();
        let list = list_files(&root).unwrap();
        let role = |p: &str| list.files.iter().find(|f| f.path == p).map(|f| f.role);
        assert_eq!(role("AGENTS.md"), Some(HarnessRole::Instruction));
        assert_eq!(role(".claude/rules/api.md"), Some(HarnessRole::Rule));
        assert_eq!(role(".claude/skills/ship/scripts/run.sh"), Some(HarnessRole::Skill));
        assert_eq!(role(".claude/agents/reviewer.md"), Some(HarnessRole::Agent));
        assert_eq!(role(".claude/settings.json"), Some(HarnessRole::Hook));
        assert_eq!(role(".mcp.json"), Some(HarnessRole::Mcp));
        assert_eq!(role(".harness/workflows/loop.md"), Some(HarnessRole::Workflow));
        assert_eq!(role("specs/pay.md"), Some(HarnessRole::Spec));
        assert_eq!(list.others, vec!["src/main.rs"]);
        // スキル同梱でも許可スコープ外のファイルは読み取り専用
        let license = list.files.iter().find(|f| f.path.ends_with("LICENSE.txt")).unwrap();
        assert!(!license.writable);
        assert_eq!(license.bundle.as_deref(), Some(".claude/skills/ship"));
    }

    #[cfg(unix)]
    #[test]
    fn シンボリックリンクは実体を示し直接は編集させない() {
        let (_d, root) = repo();
        std::os::unix::fs::symlink("AGENTS.md", root.join("CLAUDE.md")).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", root.join("GEMINI.md")).unwrap();
        let list = list_files(&root).unwrap();
        let link = list.files.iter().find(|f| f.path == "CLAUDE.md").unwrap();
        assert_eq!(link.link_to.as_deref(), Some("AGENTS.md"));
        assert!(!link.writable);
        assert!(!list.files.iter().any(|f| f.path == "GEMINI.md"));
        let w = FileWrite { path: "CLAUDE.md".into(), content: "x".into(), base: None };
        assert!(build_file_ops_plan(&root, "t", "", &[w], &[]).is_err());
    }

    #[test]
    fn 検索は_utf16_の範囲を返す() {
        let (_d, root) = repo();
        let hit = |q: &str, regex| {
            search_files(&root, &SearchOptions { query: q.into(), regex, case_sensitive: false })
        };
        let r = hit("ルール", false).unwrap();
        assert_eq!(r.hits.len(), 1);
        assert_eq!((r.hits[0].path.as_str(), r.hits[0].line), (".claude/rules/api.md", 1));
        assert_eq!(r.hits[0].ranges, vec![(5, 8)]);
        assert_eq!(hit("PNPM\\s+t", true).unwrap().hits.len(), 1);
        assert!(hit("(", true).is_err());
        assert!(hit("TOKEN", false).unwrap().hits.is_empty());
    }

    #[test]
    fn 名前変更は作成と削除の計画になり復元できる() {
        let (_d, root) = repo();
        let from = ".claude/agents/reviewer.md";
        let to = ".claude/agents/critic.md";
        let body = fs::read_to_string(root.join(from)).unwrap();
        let w = FileWrite { path: to.into(), content: body.clone(), base: Some(None) };
        let plan = build_file_ops_plan(&root, "rename", "", &[w], &[from.into()]).unwrap();
        let snap = apply_transaction(&root, &plan, None).unwrap();
        assert!(!root.join(from).exists());
        assert_eq!(fs::read_to_string(root.join(to)).unwrap(), body);
        let res = rollback_snapshot_checked(&root, &snap.id).unwrap();
        assert!(matches!(res, RollbackResult::Restored { .. }));
        assert!(root.join(from).exists());
        assert!(!root.join(to).exists());
    }

    #[test]
    fn 編集中にディスクが変わったら計画を作らない() {
        let (_d, root) = repo();
        let w = |base| FileWrite { path: "AGENTS.md".into(), content: "new\n".into(), base };
        assert!(build_file_ops_plan(&root, "t", "", &[w(Some(Some("old\n".into())))], &[]).is_err());
        assert!(build_file_ops_plan(&root, "t", "", &[w(Some(None))], &[]).is_err());
        assert!(build_file_ops_plan(&root, "t", "", &[w(None)], &[]).is_ok());
        assert!(build_file_ops_plan(&root, "t", "", &[], &["src/main.rs".into()]).is_err());
    }

    #[test]
    fn base_の_null_とキーなしを区別する() {
        let none: FileWrite = serde_json::from_str(r#"{"path":"a","content":""}"#).unwrap();
        let null: FileWrite = serde_json::from_str(r#"{"path":"a","content":"","base":null}"#).unwrap();
        assert_eq!(none.base, None);
        assert_eq!(null.base, Some(None));
    }
}
