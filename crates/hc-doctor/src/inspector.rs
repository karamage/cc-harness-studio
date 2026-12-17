//! 診断根拠（Evidence）ファイルの安全な読み取りインスペクタ。
//!
//! - シンボリックリンク脱出・親ディレクトリ参照 (`..`)・絶対パスを完全に遮断する。
//! - 秘密情報ファイル（`.env*`, `*.pem`, `*.key`, `*secret*`, `*credential*`, `.git/**`, `CLAUDE.local.md` 等）の読み取りを拒否する。
//! - 1 MiB 上限と UTF-8 チェックを守り、バイナリや巨大ファイルを開かない。
//! - 編集可否（`writable`）は `hc_core::sandbox::is_allowed_path` で厳格に判定する。

use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::fs;
use std::path::{Component, Path};

/// IDE インスペクタで読み取れる最大ファイルサイズ（harness-doctor と同じ 1 MiB）。
const MAX_READ_BYTES: u64 = 1024 * 1024;

/// 証拠ファイルの中身とメタデータ。
#[derive(Debug, Clone, Serialize)]
pub struct EvidenceFileView {
    pub path: String,
    pub content: String,
    pub writable: bool,
    pub language: String,
    pub line_count: usize,
    pub size_bytes: usize,
    pub exists: bool,
    /// `field` 指定時に本文から解決できた 1-based 行番号（行番号がない JSON/YAML 根拠でも行ジャンプ可能にする）
    pub resolved_line: Option<usize>,
}

/// 秘密ファイル・内部管理ディレクトリのハード拒否判定。
pub fn is_secret_or_forbidden_read(norm: &str) -> bool {
    let path = Path::new(norm);
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let lower = file_name.to_ascii_lowercase();
    lower == "claude.local.md"
        || lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || lower.contains("secret")
        || lower.contains("credential")
        || norm == ".git"
        || norm.starts_with(".git/")
        || norm.starts_with(".ssh/")
        || norm.starts_with(".aws/")
}

/// 相対パスを正規化し、トラバーサルや異常セグメントを拒否する。
pub fn normalize_rel_path(raw: &str) -> Result<String> {
    let norm = raw.replace('\\', "/");
    let norm = norm.trim().trim_start_matches("./");
    if norm.is_empty() || norm.starts_with('/') {
        bail!("リポジトリ相対パスを指定してください");
    }
    for comp in Path::new(norm).components() {
        match comp {
            Component::Normal(_) => {}
            _ => bail!("不正なパスセグメントが含まれています: {raw}"),
        }
    }
    Ok(norm.to_string())
}

/// 拡張子・ファイル名から CodeMirror 6 向けの言語識別子を推定する。
pub fn detect_language(rel_path: &str) -> &'static str {
    let lower = rel_path.to_ascii_lowercase();
    if lower.ends_with(".json") || lower.ends_with(".jsonc") {
        "json"
    } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        "yaml"
    } else if lower.ends_with(".sh") || lower.ends_with(".bash") || lower.ends_with(".zsh") {
        "shell"
    } else if lower.ends_with(".py") {
        "python"
    } else if lower.ends_with(".toml") {
        "toml"
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdc") {
        "markdown"
    } else {
        "text"
    }
}

/// リポジトリ内の証拠ファイルを安全に読み取る。
pub fn read_evidence_file(repo_root: &Path, rel_path: &str) -> Result<EvidenceFileView> {
    read_evidence_file_with_field(repo_root, rel_path, None)
}

/// リポジトリ内の証拠ファイルを安全に読み取り、必要なら構造化 `field` の該当行番号も解決する。
pub fn read_evidence_file_with_field(
    repo_root: &Path,
    rel_path: &str,
    field: Option<&str>,
) -> Result<EvidenceFileView> {
    let norm = normalize_rel_path(rel_path)?;
    if is_secret_or_forbidden_read(&norm) {
        bail!("セキュリティ保護のため '{norm}' のプレビューはブロックされています");
    }

    let canonical_root = repo_root
        .canonicalize()
        .with_context(|| format!("リポジトリルートを開けません: {}", repo_root.display()))?;

    let writable = hc_core::sandbox::is_allowed_path(&norm);
    let language = detect_language(&norm).to_string();

    // 各パス要素にシンボリックリンクが含まれていないか検証する（harness-doctor と同じくリンクを追わない）
    let mut cur = canonical_root.clone();
    for comp in Path::new(&norm).components() {
        if let Component::Normal(seg) = comp {
            cur.push(seg);
            match fs::symlink_metadata(&cur) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        bail!("シンボリックリンク経由の読み取りは許可されていません: {norm}");
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(EvidenceFileView {
                        path: norm,
                        content: String::new(),
                        writable,
                        language,
                        line_count: 0,
                        size_bytes: 0,
                        exists: false,
                        resolved_line: None,
                    });
                }
                Err(e) => return Err(e).with_context(|| format!("{norm} のメタデータ取得に失敗")),
            }
        }
    }

    let meta = fs::symlink_metadata(&cur)?;
    if !meta.is_file() {
        bail!("通常ファイルではありません: {norm}");
    }
    if meta.len() > MAX_READ_BYTES {
        bail!("ファイルサイズが 1 MiB を超えているためプレビューできません: {norm}");
    }

    let bytes = fs::read(&cur).with_context(|| format!("{norm} の読み込みに失敗"))?;
    if bytes.contains(&0) {
        bail!("バイナリファイルはプレビューできません: {norm}");
    }
    let content =
        String::from_utf8(bytes).with_context(|| format!("{norm} は有効な UTF-8 ではありません"))?;
    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };
    let size_bytes = content.len();
    let resolved_line = field.and_then(|f| resolve_field_line(&content, &language, f));

    Ok(EvidenceFileView {
        path: norm,
        content,
        writable,
        language,
        line_count,
        size_bytes,
        exists: true,
        resolved_line,
    })
}

/// JSON / YAML / TOML の構造化フィールドパス（例: `permissions.allow[0]`, `mcpServers.postgres.args[1]`, `jobs.test.steps[0].run`）
/// から、おおよその 1-based 行番号を前方探索で解決する。
pub fn resolve_field_line(content: &str, language: &str, field: &str) -> Option<usize> {
    let segments: Vec<&str> = field
        .split('.')
        .map(|s| s.split('[').next().unwrap_or(s).trim())
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        return None;
    }

    let lines: Vec<&str> = content.lines().collect();
    let mut cursor = 0usize;
    let mut best: Option<usize> = None;

    for seg in segments {
        let found = (cursor..lines.len()).find(|&idx| {
            let line = lines[idx];
            match language {
                "json" => line.contains(&format!("\"{seg}\"")),
                "yaml" => {
                    let trimmed = line.trim_start().trim_start_matches("- ");
                    trimmed.starts_with(&format!("{seg}:"))
                        || trimmed.starts_with(&format!("\"{seg}\":"))
                }
                "toml" => {
                    let trimmed = line.trim_start();
                    trimmed.starts_with(&format!("{seg} "))
                        || trimmed.starts_with(&format!("{seg}="))
                        || trimmed.starts_with(&format!("[{seg}]"))
                        || trimmed.contains(&format!(".{seg}]"))
                }
                _ => line.contains(seg),
            }
        });
        if let Some(idx) = found {
            cursor = idx;
            best = Some(idx + 1);
        }
    }
    best
}
