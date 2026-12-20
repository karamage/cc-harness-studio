//! Scoped Harness Sandbox（安全書き込み境界・多層バリデーション・トランザクション・スナップショット復元）。

use crate::diff::unified_diff;
use crate::i18n::tr;
use crate::ir::{FileOperation, PlannedFileChange, SnapshotMeta, TransactionPlan};
use anyhow::{Context, Result, anyhow, bail};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

/// 復元前照合で外部編集などを検知し、上書きを保留したファイルの情報。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackConflict {
    pub rel_path: String,
    pub reason: String,
    pub unified_diff: String,
}

/// スナップショット復元の結果（全件復元または外部編集検知による復元保留）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RollbackResult {
    Restored { files: Vec<String> },
    Deferred { conflicts: Vec<RollbackConflict> },
}

/// バイト列の SHA-256 ダイジェストを小文字 16 進文字列で返す。
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// 書き込み許可スコープ（Allowlist）の厳密な判定。
/// PLAN.md §7.1 に基づき、アプリ本体コードや秘密ファイルへの書き込みを完全に拒否する。
pub fn is_allowed_path(rel: &str) -> bool {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./");
    if norm.is_empty() || norm.starts_with('/') {
        return false;
    }

    let path = Path::new(norm);
    // パストラバーサルや異常セグメントを拒否
    for comp in path.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return false,
        }
    }

    // ハード拒否リスト（秘密情報・ローカル設定・Git内部）
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let lower_name = file_name.to_ascii_lowercase();
    if lower_name == "claude.local.md"
        || lower_name == ".env"
        || lower_name.starts_with(".env.")
        || lower_name.ends_with(".pem")
        || lower_name.ends_with(".key")
        || lower_name.ends_with(".p12")
        || lower_name.starts_with("id_rsa")
        || lower_name.starts_with("id_ed25519")
        || lower_name.contains("secret")
        || lower_name.contains("credential")
        || norm == ".git"
        || norm.starts_with(".git/")
        || norm.starts_with(".ssh/")
        || norm.starts_with(".aws/")
    {
        return false;
    }

    // 1. 文脈・ルール（任意階層の AGENTS.md / AGENTS.override.md / CLAUDE.md / GEMINI.md および各ツール規約）
    if is_context_instruction_path(norm) || is_context_rule_path(norm) {
        return true;
    }

    // 2. エージェント・コマンド・プロンプト・スキル（SKILL.md および同梱 scripts/ references/ examples/）
    if is_agent_definition_path(norm) || is_command_or_prompt_path(norm) {
        return true;
    }
    if file_name == "SKILL.md" {
        return true;
    }
    if is_inside_skill_bundle(norm) {
        return true;
    }

    // 3. ワークフロー・ハーネス専用資産（.harness/**）
    if norm.starts_with(".harness/") && !norm.starts_with(".harness/.snapshots/") {
        return true;
    }

    // 4. ハーネス設定 JSON
    if norm == ".claude/settings.json" || norm == ".mcp.json" {
        return true;
    }

    // 5. meta-lang 仕様ファイル（任意階層の `*.meta`）。改ざん防止台帳 `meta.lock` は対象外。
    if lower_name.ends_with(".meta") && lower_name.len() > ".meta".len() {
        return true;
    }

    // 6. 自然言語 Markdown 仕様書（rubicon の規約: spec.md / SPEC.md / *.spec.md / specs/** / *.feature）
    if is_markdown_spec_path(norm) {
        return true;
    }

    false
}

/// ルート／ディレクトリ階層ごとの基本指示ファイルか判定する。
pub(crate) fn is_context_instruction_path(norm: &str) -> bool {
    let file_name = Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    matches!(
        file_name,
        "AGENTS.md" | "AGENTS.override.md" | "CLAUDE.md" | "GEMINI.md"
    ) || norm == ".github/copilot-instructions.md"
        || norm.ends_with("/.github/copilot-instructions.md")
}

/// パスまたはディレクトリ規約に一致するツール用ルール／インストラクションファイルか判定する。
pub(crate) fn is_context_rule_path(norm: &str) -> bool {
    let file_name = Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let lower_name = file_name.to_ascii_lowercase();
    let is_md = lower_name.ends_with(".md");
    let is_md_or_mdc = is_md || lower_name.ends_with(".mdc");

    // GitHub Copilot カスタム指示ファイル（任意階層の *.instructions.md または .github/instructions/**/*.md）
    if lower_name.ends_with(".instructions.md") && lower_name.len() > ".instructions.md".len() {
        return true;
    }
    if is_md && path_has_dir_prefix(norm, ".github/instructions/") {
        return true;
    }

    // Claude Code / Cursor / Windsurf / Cline / Roo / Kiro / Codex / Gemini / Agents ルール群
    if is_md && path_has_dir_prefix(norm, ".claude/rules/") {
        return true;
    }
    if is_md_or_mdc && path_has_dir_prefix(norm, ".cursor/rules/") {
        return true;
    }
    if is_md
        && (path_has_dir_prefix(norm, ".windsurf/rules/")
            || path_has_dir_prefix(norm, ".clinerules/")
            || path_has_dir_prefix(norm, ".roo/rules/")
            || path_has_roo_mode_rules(norm)
            || path_has_dir_prefix(norm, ".kiro/steering/")
            || path_has_dir_prefix(norm, ".codex/rules/")
            || path_has_dir_prefix(norm, ".gemini/rules/")
            || path_has_dir_prefix(norm, ".agents/rules/"))
    {
        return true;
    }

    false
}

/// サブエージェント／カスタムエージェント／チャットモード定義ファイルか判定する。
pub(crate) fn is_agent_definition_path(norm: &str) -> bool {
    let file_name = Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let lower_name = file_name.to_ascii_lowercase();
    if (lower_name.ends_with(".agent.md") && lower_name.len() > ".agent.md".len())
        || (lower_name.ends_with(".chatmode.md") && lower_name.len() > ".chatmode.md".len())
    {
        return true;
    }
    lower_name.ends_with(".md")
        && (path_has_dir_prefix(norm, ".claude/agents/")
            || path_has_dir_prefix(norm, ".github/agents/")
            || path_has_dir_prefix(norm, ".github/chatmodes/")
            || path_has_dir_prefix(norm, ".cursor/agents/")
            || path_has_dir_prefix(norm, ".codex/agents/")
            || path_has_dir_prefix(norm, ".agents/agents/"))
}

/// スラッシュコマンド／再利用可能プロンプト定義ファイルか判定する。
pub(crate) fn is_command_or_prompt_path(norm: &str) -> bool {
    let file_name = Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let lower_name = file_name.to_ascii_lowercase();
    if lower_name.ends_with(".prompt.md") && lower_name.len() > ".prompt.md".len() {
        return true;
    }
    lower_name.ends_with(".md")
        && (path_has_dir_prefix(norm, ".claude/commands/")
            || path_has_dir_prefix(norm, ".github/prompts/")
            || path_has_dir_prefix(norm, ".cursor/commands/")
            || path_has_dir_prefix(norm, ".codex/prompts/")
            || path_has_dir_prefix(norm, ".gemini/commands/")
            || path_has_dir_prefix(norm, ".agents/commands/"))
}

/// ルート直下またはモノレポ配下のサブディレクトリに指定プレフィックスを持つか判定する。
pub(crate) fn path_has_dir_prefix(norm: &str, dir_prefix: &str) -> bool {
    norm.starts_with(dir_prefix) || norm.contains(&format!("/{dir_prefix}"))
}

fn path_has_roo_mode_rules(norm: &str) -> bool {
    let parts: Vec<&str> = norm.split('/').collect();
    parts.windows(2).any(|w| w[0] == ".roo" && w[1].starts_with("rules-"))
}

/// rubicon が仕様書として扱う Markdown / Gherkin ファイルのパス規約か判定する。
///
/// - 任意階層の `spec.md` / `SPEC.md`
/// - `*.spec.md` / `*.feature.md` / `*.feature`
/// - `specs/` ディレクトリ（`docs/specs/` など任意の深さ）配下の `*.md`
///
/// 正規化済み（`./` なし・`/` 区切り）のリポジトリ相対パスを受け取る。
/// `README.md` は仕様ディレクトリ内でも解説文書であることが多いため除外する。
pub fn is_markdown_spec_path(norm: &str) -> bool {
    let path = Path::new(norm);
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let lower = file_name.to_ascii_lowercase();
    if norm.starts_with(".git/") || lower == "claude.local.md" {
        return false;
    }
    if lower == "spec.md" {
        return true;
    }
    let stem_ok = |suffix: &str| lower.ends_with(suffix) && lower.len() > suffix.len();
    if stem_ok(".spec.md") || stem_ok(".feature.md") || stem_ok(".feature") {
        return true;
    }
    if (lower.ends_with(".md") || lower.ends_with(".markdown")) && lower != "readme.md" {
        let parent_has_specs = path
            .parent()
            .map(|p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("specs")))
            .unwrap_or(false);
        return parent_has_specs;
    }
    false
}

/// スキルディレクトリ（`.claude/skills/<name>/` や `skills/<name>/`）配下の
/// `scripts/**`, `references/**`, `examples/**` かどうかを判定する。
fn is_inside_skill_bundle(norm: &str) -> bool {
    let parts: Vec<&str> = norm.split('/').collect();
    for (idx, seg) in parts.iter().enumerate() {
        if *seg == "skills" && idx + 3 < parts.len() {
            let sub = parts[idx + 2];
            if matches!(sub, "scripts" | "references" | "examples") {
                return true;
            }
        }
    }
    false
}

/// ファイル内容の多層バリデーションを実行し、エラーまたは警告を返す。
pub fn validate_file_content(rel_path: &str, content: &str) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    if rel_path.ends_with(".json") {
        let parsed: serde_json::Value = serde_json::from_str(content)
            .with_context(|| format!("{rel_path}: JSON 構文エラー"))?;
        if rel_path == ".claude/settings.json" && !parsed.is_object() {
            bail!(".claude/settings.json は JSON オブジェクトである必要があります");
        }
        if rel_path == ".mcp.json" {
            if !parsed.is_object() {
                bail!(".mcp.json は JSON オブジェクトである必要があります");
            }
            if parsed.get("mcpServers").is_none() {
                warnings.push("mcpServers キーが見つかりません".to_string());
            }
        }
    } else if rel_path.ends_with(".sh") {
        // `sh -n` による構文チェック
        let tmp = tempfile::NamedTempFile::new()?;
        fs::write(tmp.path(), content)?;
        let out = Command::new("sh").arg("-n").arg(tmp.path()).output();
        match out {
            Ok(o) if !o.status.success() => {
                let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
                bail!("{rel_path}: シェル構文エラー (sh -n): {stderr}");
            }
            Ok(_) => {}
            Err(e) => warnings.push(format!("sh -n チェックを実行できませんでした: {e}")),
        }
    }
    Ok(warnings)
}

/// `.claude/settings.json` の `hooks` と `permissions` のみを安全に構造化マージし、
/// 未知のキー（モデル設定や他ツールの設定）を一切破壊しない。
pub fn merge_settings_json(
    existing_raw: Option<&str>,
    new_hooks: Option<serde_json::Value>,
    new_permissions: Option<serde_json::Value>,
) -> Result<String> {
    let mut root = match existing_raw {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<serde_json::Value>(raw)
            .context("既存の .claude/settings.json の解析に失敗しました")?,
        _ => serde_json::json!({}),
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| anyhow!(".claude/settings.json のルートはオブジェクトである必要があります"))?;

    if let Some(hooks) = new_hooks {
        obj.insert("hooks".to_string(), hooks);
    }
    if let Some(perms) = new_permissions {
        obj.insert("permissions".to_string(), perms);
    }

    let formatted = serde_json::to_string_pretty(&root)?;
    Ok(format!("{formatted}\n"))
}

/// スクリプト系ファイルに実行権限（`chmod +x`）を自動付与すべきか判定する。
pub fn should_be_executable(rel_path: &str) -> bool {
    let is_script_dir = rel_path.starts_with(".harness/hooks/")
        || rel_path.starts_with(".harness/scripts/")
        || rel_path.contains("/scripts/");
    is_script_dir && (rel_path.ends_with(".sh") || rel_path.ends_with(".py"))
}

/// 変更予定のファイル群から `TransactionPlan`（統一Diff・事前バリデーション済み）を構築する。
pub fn build_transaction_plan(
    repo_root: &Path,
    title: impl Into<String>,
    description: impl Into<String>,
    writes: Vec<(String, String)>,
) -> Result<TransactionPlan> {
    let mut changes = Vec::new();
    for (rel_path, new_content) in writes {
        let norm = rel_path.replace('\\', "/").trim_start_matches("./").to_string();
        if !is_allowed_path(&norm) {
            bail!("安全境界エラー: '{norm}' はハーネス書き込み許可スコープ外です");
        }
        let warnings = validate_file_content(&norm, &new_content)?;
        let full = repo_root.join(&norm);
        let old_content = if full.exists() {
            Some(fs::read_to_string(&full).with_context(|| format!("{norm} の読み込み失敗"))?)
        } else {
            None
        };
        let operation = if old_content.is_some() {
            FileOperation::Update
        } else {
            FileOperation::Create
        };
        let udiff = unified_diff(&norm, old_content.as_deref(), &new_content);
        changes.push(PlannedFileChange {
            executable: should_be_executable(&norm),
            rel_path: norm,
            operation,
            new_content,
            old_content,
            unified_diff: udiff,
            validation_warnings: warnings,
        });
    }

    Ok(TransactionPlan {
        id: Uuid::new_v4().to_string(),
        title: title.into(),
        description: description.into(),
        changes,
    })
}

/// 単一ファイル変更用の `TransactionPlan` を生成するショートカット。
pub fn build_single_file_plan(
    repo_root: &Path,
    rel_path: &str,
    new_content: String,
    title: impl Into<String>,
) -> Result<TransactionPlan> {
    build_transaction_plan(
        repo_root,
        title,
        format!("{rel_path} の更新"),
        vec![(rel_path.to_string(), new_content)],
    )
}

/// トランザクションを適用し、適用前の状態をスナップショットとして保存する。
/// `selected_paths` が指定された場合は、そのパスのみ適用する（ファイル単位採否）。
pub fn apply_transaction(
    repo_root: &Path,
    plan: &TransactionPlan,
    selected_paths: Option<&[String]>,
) -> Result<SnapshotMeta> {
    if plan.id.starts_with("mcp-") {
        bail!("MCP sync requires the original selection");
    }
    apply_scoped(repo_root, plan, selected_paths, false)
}

/// MCP 専用の追加先。汎用のファイル編集 API には公開しない。
fn is_mcp_path(rel: &str) -> bool {
    crate::mcp::Client::ALL.iter().any(|client| client.path() == rel)
}

pub(crate) fn check_mcp_path(root: &Path, rel: &str) -> Result<()> {
    if !is_mcp_path(rel) {
        bail!("Invalid MCP path");
    }
    let mut path = root.to_path_buf();
    for part in Path::new(rel).components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.is_symlink() {
                    bail!("{rel}: symlink");
                }
                #[cfg(unix)]
                if meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) > 1 {
                    bail!("{rel}: hard link");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub(crate) fn apply_scoped(
    repo_root: &Path,
    plan: &TransactionPlan,
    selected_paths: Option<&[String]>,
    mcp_only: bool,
) -> Result<SnapshotMeta> {
    let canonical_root = repo_root
        .canonicalize()
        .with_context(|| format!("リポジトリルートが見つかりません: {}", repo_root.display()))?;

    let active_changes: Vec<&PlannedFileChange> = plan
        .changes
        .iter()
        .filter(|c| match selected_paths {
            Some(sel) => sel.iter().any(|p| p == &c.rel_path),
            None => true,
        })
        .collect();

    if active_changes.is_empty() {
        bail!("適用対象のファイルが選択されていません");
    }

    // 事前全件検証（1件でも違反・外部変更があれば一切書き込まない）
    for change in &active_changes {
        if mcp_only || change.rel_path == ".mcp.json" {
            check_mcp_path(&canonical_root, &change.rel_path)?;
            let path = canonical_root.join(&change.rel_path);
            if path.try_exists()? != change.old_content.is_some()
                || (path.exists() && Some(fs::read_to_string(&path)?) != change.old_content)
            {
                bail!("MCP configuration changed");
            }
        } else {
            if !is_allowed_path(&change.rel_path) {
                bail!("安全境界エラー: '{}' は書き込み禁止です", change.rel_path);
            }
            ensure_no_symlink_escape(&canonical_root, &change.rel_path)?;
            verify_expected_before_apply(&canonical_root, change)?;
        }
        ensure_no_symlink_escape(&canonical_root, &change.rel_path)?;
        if change.operation != FileOperation::Delete {
            validate_file_content(&change.rel_path, &change.new_content)?;
        }
    }

    // スナップショット作成
    let snapshot_id = format!(
        "{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S"),
        &Uuid::new_v4().to_string()[..6]
    );
    let snap_dir = snapshot_root_dir(&canonical_root).join(&snapshot_id);
    fs::create_dir_all(snap_dir.join("files"))?;
    fs::create_dir_all(snap_dir.join("after"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&snap_dir, fs::Permissions::from_mode(0o700))?;
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct SnapshotRecord {
        id: String,
        created_at: String,
        title: String,
        entries: Vec<SnapshotEntry>,
    }
    #[derive(serde::Serialize, serde::Deserialize)]
    struct SnapshotEntry {
        rel_path: String,
        existed: bool,
        #[serde(default)]
        after_existed: Option<bool>,
        #[serde(default)]
        after_sha256: Option<String>,
    }

    let mut entries = Vec::new();
    let mut recorded_files = Vec::new();
    for change in &active_changes {
        let target = canonical_root.join(&change.rel_path);
        let existed = target.exists();
        if existed {
            let backup_path = snap_dir.join("files").join(&change.rel_path);
            if let Some(parent) = backup_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&target, &backup_path)?;
        }
        let (after_existed, after_sha256) = match change.operation {
            FileOperation::Delete => (Some(false), None),
            FileOperation::Create | FileOperation::Update => {
                let after_path = snap_dir.join("after").join(&change.rel_path);
                if let Some(parent) = after_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&after_path, &change.new_content)?;
                (Some(true), Some(sha256_hex(change.new_content.as_bytes())))
            }
        };
        entries.push(SnapshotEntry {
            rel_path: change.rel_path.clone(),
            existed,
            after_existed,
            after_sha256,
        });
        recorded_files.push(change.rel_path.clone());
    }

    let created_at = Utc::now().to_rfc3339();
    let record = SnapshotRecord {
        id: snapshot_id.clone(),
        created_at: created_at.clone(),
        title: plan.title.clone(),
        entries,
    };
    fs::write(
        snap_dir.join("meta.json"),
        serde_json::to_string_pretty(&record)?,
    )?;

    // MCP は全ファイルを同一ディレクトリに準備してから、ファイル単位で置き換える。
    if mcp_only {
        let mut staged = Vec::new();
        for change in &active_changes {
            let target = canonical_root.join(&change.rel_path);
            let parent = target.parent().unwrap();
            fs::create_dir_all(parent)?;
            let tmp = tempfile::NamedTempFile::new_in(parent)?;
            fs::write(tmp.path(), &change.new_content)?;
            if change.old_content.is_some() {
                let perms = fs::metadata(&target)?.permissions();
                if perms.readonly() {
                    bail!("{}: read-only", change.rel_path);
                }
                fs::set_permissions(tmp.path(), perms)?;
            }
            staged.push((tmp, target, change));
        }
        for (tmp, target, change) in staged {
            check_mcp_path(&canonical_root, &change.rel_path)?;
            if let Some(old) = &change.old_content {
                if &fs::read_to_string(&target)? != old {
                    bail!("MCP configuration changed");
                }
                tmp.persist(target)?;
            } else {
                tmp.persist_noclobber(target)?;
            }
        }
    } else {
        // 通常ファイルも直前再照合＋一時ファイル経由で原子的に適用する
        for change in &active_changes {
            ensure_no_symlink_escape(&canonical_root, &change.rel_path)?;
            verify_expected_before_apply(&canonical_root, change)?;
            write_planned_change(&canonical_root, change)?;
        }
    }

    Ok(SnapshotMeta {
        id: snapshot_id,
        created_at,
        title: plan.title.clone(),
        files: recorded_files,
    })
}

/// 通常ファイルの適用前に、計画生成時とディスク上の状態が一致するか照合する。
/// 計画の 1 ファイルを一時ファイル経由で原子的に書き込む（削除も扱う）。
/// 呼び出し側で許可スコープ・シンボリックリンク脱出・適用前照合を済ませておくこと。
fn write_planned_change(canonical_root: &Path, change: &PlannedFileChange) -> Result<()> {
    let target = canonical_root.join(&change.rel_path);
    match change.operation {
        FileOperation::Delete => {
            if target.exists() {
                fs::remove_file(&target)?;
            }
        }
        FileOperation::Create | FileOperation::Update => {
            let parent = target
                .parent()
                .ok_or_else(|| anyhow!("無効なターゲットパス: {}", change.rel_path))?;
            fs::create_dir_all(parent)?;
            let tmp = tempfile::NamedTempFile::new_in(parent)?;
            fs::write(tmp.path(), &change.new_content)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if target.exists() {
                    let mut perms = fs::metadata(&target)?.permissions();
                    if change.executable || should_be_executable(&change.rel_path) {
                        perms.set_mode(perms.mode() | 0o111);
                    }
                    fs::set_permissions(tmp.path(), perms)?;
                } else if change.executable || should_be_executable(&change.rel_path) {
                    let mut perms = fs::metadata(tmp.path())?.permissions();
                    perms.set_mode(perms.mode() | 0o111);
                    fs::set_permissions(tmp.path(), perms)?;
                }
            }
            if change.old_content.is_some() {
                tmp.persist(&target)?;
            } else {
                tmp.persist_noclobber(&target)
                    .map_err(|e| anyhow!("{}: {}", change.rel_path, e.error))?;
            }
        }
    }
    Ok(())
}

/// PR 作成用の一時チェックアウト（git worktree）へ計画を書き込む。
///
/// 開いているリポジトリには触れないため、スナップショットは作らない。
/// 許可スコープ・シンボリックリンク脱出・内容検証は通常の適用と同じ基準で行い、
/// チェックアウト側のファイル内容が Diff の元（`old_content`）と一致しない場合は
/// 1 件も書き込まずに中止する。書き込んだファイルの相対パスを返す。
pub fn write_plan_into_checkout(
    checkout_root: &Path,
    plan: &TransactionPlan,
    selected_paths: Option<&[String]>,
) -> Result<Vec<String>> {
    if plan.id.starts_with("mcp-") {
        bail!("MCP Sync の変更案は PR 作成の対象外です");
    }
    let canonical_root = checkout_root
        .canonicalize()
        .with_context(|| format!("チェックアウトが見つかりません: {}", checkout_root.display()))?;

    let active_changes: Vec<&PlannedFileChange> = plan
        .changes
        .iter()
        .filter(|c| match selected_paths {
            Some(sel) => sel.iter().any(|p| p == &c.rel_path),
            None => true,
        })
        .collect();
    if active_changes.is_empty() {
        bail!("適用対象のファイルが選択されていません");
    }

    // 事前全件検証（1 件でも問題があれば一切書き込まない）
    let mut mismatched = Vec::new();
    for change in &active_changes {
        if !is_allowed_path(&change.rel_path) {
            bail!("安全境界エラー: '{}' は書き込み禁止です", change.rel_path);
        }
        ensure_no_symlink_escape(&canonical_root, &change.rel_path)?;
        if change.operation != FileOperation::Delete {
            validate_file_content(&change.rel_path, &change.new_content)?;
        }
        let target = canonical_root.join(&change.rel_path);
        let actual = if target.try_exists()? {
            Some(
                fs::read_to_string(&target)
                    .with_context(|| format!("{} の読み込み失敗", change.rel_path))?,
            )
        } else {
            None
        };
        if actual != change.old_content {
            mismatched.push(change.rel_path.clone());
        }
    }
    if !mismatched.is_empty() {
        bail!(
            "PR のベースブランチ上の内容が Diff の元と異なるため中止しました: {}。\
             ローカルの未コミット変更か、ベースブランチ側の更新が原因です。\
             ローカルの変更を先にコミット・push するか、Diff を作り直してください。",
            mismatched.join(", ")
        );
    }

    let mut written = Vec::new();
    for change in &active_changes {
        write_planned_change(&canonical_root, change)?;
        written.push(change.rel_path.clone());
    }
    Ok(written)
}

fn verify_expected_before_apply(canonical_root: &Path, change: &PlannedFileChange) -> Result<()> {
    let target = canonical_root.join(&change.rel_path);
    match &change.old_content {
        Some(expected_old) => {
            if !target.try_exists()? {
                bail!(
                    "{}: {}",
                    change.rel_path,
                    tr(
                        "適用前照合に失敗しました（計画生成後にファイルが削除されています）",
                        "Pre-apply content check failed (file was deleted after plan generation)"
                    )
                );
            }
            let actual = fs::read_to_string(&target)
                .with_context(|| format!("{} の読み込み失敗", change.rel_path))?;
            if &actual != expected_old {
                bail!(
                    "{}: {}",
                    change.rel_path,
                    tr(
                        "適用前照合に失敗しました（計画生成後に外部で編集されています）",
                        "Pre-apply content check failed (file was modified externally after plan generation)"
                    )
                );
            }
        }
        None => {
            if target.try_exists()? {
                bail!(
                    "{}: {}",
                    change.rel_path,
                    tr(
                        "適用前照合に失敗しました（新規作成対象ファイルが既に存在します）",
                        "Pre-apply content check failed (target file to create already exists)"
                    )
                );
            }
        }
    }
    Ok(())
}

/// 対象リポジトリのスナップショット一覧（新しい順）を取得する。
pub fn list_snapshots(repo_root: &Path) -> Result<Vec<SnapshotMeta>> {
    let canonical_root = repo_root.canonicalize().unwrap_or_else(|_| repo_root.to_path_buf());
    let root = snapshot_root_dir(&canonical_root);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let meta_path = entry.path().join("meta.json");
        if meta_path.is_file() {
            if let Ok(raw) = fs::read_to_string(&meta_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let id = val["id"].as_str().unwrap_or("").to_string();
                    let created_at = val["created_at"].as_str().unwrap_or("").to_string();
                    let title = val["title"].as_str().unwrap_or("スナップショット").to_string();
                    let files = val["entries"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|e| e["rel_path"].as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(SnapshotMeta {
                        id,
                        created_at,
                        title,
                        files,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// 適用直後の内容と照合したうえでスナップショットを復元する。
/// 外部編集が検出された場合は 1 ファイルも上書きせず `RollbackResult::Deferred` と差分を返す。
pub fn rollback_snapshot_checked(repo_root: &Path, snapshot_id: &str) -> Result<RollbackResult> {
    let canonical_root = repo_root.canonicalize()?;
    if snapshot_id.is_empty() || !snapshot_id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        bail!("Invalid snapshot ID");
    }
    let snap_dir = snapshot_root_dir(&canonical_root).join(snapshot_id);
    let meta_path = snap_dir.join("meta.json");
    if !meta_path.is_file() {
        bail!("スナップショット '{snapshot_id}' が見つかりません");
    }
    let raw = fs::read_to_string(&meta_path)?;
    let val: serde_json::Value = serde_json::from_str(&raw)?;
    let entries = val["entries"]
        .as_array()
        .ok_or_else(|| anyhow!("スナップショットメタデータが不正です"))?;

    struct ParsedEntry {
        rel: String,
        existed: bool,
        after_existed: Option<bool>,
        after_sha256: Option<String>,
    }

    let mut parsed = Vec::with_capacity(entries.len());
    for entry in entries {
        let rel = entry["rel_path"]
            .as_str()
            .ok_or_else(|| anyhow!("rel_path が欠損しています"))?
            .to_string();
        let existed = entry["existed"].as_bool().unwrap_or(false);
        let after_existed = entry["after_existed"].as_bool();
        let after_sha256 = entry["after_sha256"].as_str().map(String::from);
        if is_mcp_path(&rel) {
            check_mcp_path(&canonical_root, &rel)?;
        } else if !is_allowed_path(&rel) {
            bail!("安全境界エラー: 復元対象 '{rel}' は許可されていません");
        }
        ensure_no_symlink_escape(&canonical_root, &rel)?;
        parsed.push(ParsedEntry {
            rel,
            existed,
            after_existed,
            after_sha256,
        });
    }

    // 復元前の全件内容照合（1件でも外部編集があれば上書きしない）
    let mut conflicts = Vec::new();
    for entry in &parsed {
        let target = canonical_root.join(&entry.rel);
        let current_exists = target.try_exists()?;
        if let Some(expected_after_exists) = entry.after_existed {
            if expected_after_exists && !current_exists {
                let applied = fs::read_to_string(snap_dir.join("after").join(&entry.rel)).ok();
                conflicts.push(RollbackConflict {
                    rel_path: entry.rel.clone(),
                    reason: tr(
                        "適用後に外部で削除されたため、上書きせずに復元を保留しました",
                        "File was deleted externally after apply; rollback deferred to avoid overwriting",
                    )
                    .into(),
                    unified_diff: unified_diff(&entry.rel, applied.as_deref(), ""),
                });
                continue;
            }
            if !expected_after_exists && current_exists {
                let current = fs::read_to_string(&target).unwrap_or_default();
                conflicts.push(RollbackConflict {
                    rel_path: entry.rel.clone(),
                    reason: tr(
                        "適用後に外部で再作成されたため、上書きせずに復元を保留しました",
                        "File was recreated externally after apply; rollback deferred to avoid overwriting",
                    )
                    .into(),
                    unified_diff: unified_diff(&entry.rel, None, &current),
                });
                continue;
            }
            if expected_after_exists && current_exists {
                if let Some(expected_hash) = &entry.after_sha256 {
                    let actual_bytes = fs::read(&target)?;
                    if sha256_hex(&actual_bytes) != *expected_hash {
                        let applied = fs::read_to_string(snap_dir.join("after").join(&entry.rel))
                            .ok()
                            .or_else(|| {
                                fs::read_to_string(snap_dir.join("files").join(&entry.rel)).ok()
                            });
                        let current = String::from_utf8_lossy(&actual_bytes).to_string();
                        conflicts.push(RollbackConflict {
                            rel_path: entry.rel.clone(),
                            reason: tr(
                                "適用後に外部編集されたため、上書きせずに復元を保留しました",
                                "File was edited externally after apply; rollback deferred to avoid overwriting",
                            )
                            .into(),
                            unified_diff: unified_diff(&entry.rel, applied.as_deref(), &current),
                        });
                    }
                }
            }
        }
    }

    if !conflicts.is_empty() {
        return Ok(RollbackResult::Deferred { conflicts });
    }

    let mut restored = Vec::new();
    for entry in &parsed {
        let target = canonical_root.join(&entry.rel);
        if entry.existed {
            let backup = snap_dir.join("files").join(&entry.rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&backup, &target)?;
        } else if target.exists() {
            fs::remove_file(&target)?;
        }
        restored.push(entry.rel.clone());
    }
    Ok(RollbackResult::Restored { files: restored })
}

/// 指定スナップショットの状態へ 1 クリック復元する。
pub fn rollback_snapshot(repo_root: &Path, snapshot_id: &str) -> Result<Vec<String>> {
    match rollback_snapshot_checked(repo_root, snapshot_id)? {
        RollbackResult::Restored { files } => Ok(files),
        RollbackResult::Deferred { conflicts } => {
            let summary = conflicts
                .iter()
                .map(|c| format!("{}: {}", c.rel_path, c.reason))
                .collect::<Vec<_>>()
                .join("; ");
            bail!("{summary}")
        }
    }
}

/// シンボリックリンクによるリポジトリ外脱出を検査して遮断する。
fn ensure_no_symlink_escape(canonical_root: &Path, rel: &str) -> Result<()> {
    let mut current = canonical_root.to_path_buf();
    for comp in Path::new(rel).components() {
        if let Component::Normal(seg) = comp {
            current.push(seg);
            if current.exists() {
                let meta = fs::symlink_metadata(&current)?;
                if meta.file_type().is_symlink() {
                    let resolved = current.canonicalize()?;
                    if !resolved.starts_with(canonical_root) {
                        bail!("安全境界エラー: シンボリックリンク脱出を検出しました ({rel})");
                    }
                }
            }
        }
    }
    Ok(())
}

fn snapshot_root_dir(canonical_root: &Path) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(canonical_root.to_string_lossy().as_bytes());
    let hash = format!("{:x}", hasher.finalize());
    let suffix = PathBuf::from("cc-harness-studio")
        .join("snapshots")
        .join(&hash[..16]);

    if let Ok(override_dir) = std::env::var("HC_SNAPSHOT_DIR") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir).join(&hash[..16]);
        }
    }

    if let Some(local) = dirs::data_local_dir() {
        let candidate = local.join(&suffix);
        if fs::create_dir_all(&candidate).is_ok() {
            return candidate;
        }
    }

    std::env::temp_dir().join(suffix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn allowlist_and_denylist_work_strictly() {
        // 許可されるハーネス資産
        assert!(is_allowed_path("AGENTS.md"));
        assert!(is_allowed_path("CLAUDE.md"));
        assert!(is_allowed_path("packages/api/AGENTS.md"));
        assert!(is_allowed_path(".claude/rules/security.md"));
        assert!(is_allowed_path(".github/copilot-instructions.md"));
        assert!(is_allowed_path(".github/instructions/i18n-rules.instructions.md"));
        assert!(is_allowed_path(".github/prompts/review.prompt.md"));
        assert!(is_allowed_path(".github/agents/frontend-reviewer.agent.md"));
        assert!(is_allowed_path(".github/chatmodes/architect.chatmode.md"));
        assert!(is_allowed_path(".cursor/rules/react.mdc"));
        assert!(is_allowed_path(".cursor/commands/refactor.md"));
        assert!(is_allowed_path(".windsurf/rules/style.md"));
        assert!(is_allowed_path("apps/web/.claude/rules/i18n.md"));
        assert!(is_allowed_path("packages/ui/AGENTS.override.md"));
        assert!(is_allowed_path(".claude/agents/reviewer.md"));
        assert!(is_allowed_path(".claude/commands/run-feature.md"));
        assert!(is_allowed_path(".claude/skills/db-migration/SKILL.md"));
        assert!(is_allowed_path(".claude/skills/db-migration/scripts/check.sh"));
        assert!(is_allowed_path(".claude/skills/db-migration/references/guide.md"));
        assert!(is_allowed_path(".claude/settings.json"));
        assert!(is_allowed_path(".mcp.json"));
        assert!(is_allowed_path(".harness/workflows/feature-loop.md"));
        assert!(is_allowed_path(".harness/hooks/block-drizzle.sh"));

        // 拒否されるべきアプリ本体・秘密情報・トラバーサル・CIワークフロー
        assert!(!is_allowed_path(".github/workflows/ci.yml"));
        assert!(!is_allowed_path(".instructions.md"));
        assert!(!is_allowed_path(".github/instructions/secret-keys.instructions.md"));
        assert!(is_allowed_path("gate.meta"));
        assert!(is_allowed_path("specs/payments/escrow.meta"));
        assert!(!is_allowed_path("meta.lock"));
        assert!(!is_allowed_path(".meta"));
        assert!(!is_allowed_path("secrets.meta"));
        assert!(!is_allowed_path("src/main.rs"));
        assert!(!is_allowed_path("packages/api/src/index.ts"));
        assert!(!is_allowed_path(".env"));
        assert!(!is_allowed_path(".env.local"));
        assert!(!is_allowed_path("CLAUDE.local.md"));
        assert!(!is_allowed_path("../AGENTS.md"));
        assert!(!is_allowed_path(".git/config"));
        assert!(!is_allowed_path("secrets.json"));
    }

    #[test]
    fn markdown_specs_follow_rubicon_conventions() {
        assert!(is_allowed_path("spec.md"));
        assert!(is_allowed_path("SPEC.md"));
        assert!(is_allowed_path("services/billing/spec.md"));
        assert!(is_allowed_path("specs/checkout.md"));
        assert!(is_allowed_path("docs/specs/payments/refund.md"));
        assert!(is_allowed_path("docs/checkout.spec.md"));
        assert!(is_allowed_path("features/login.feature"));
        assert!(is_allowed_path("features/login.feature.md"));
        // 規約外の Markdown・コード・秘密情報は拒否
        assert!(!is_allowed_path("README.md"));
        assert!(!is_allowed_path("specs/README.md"));
        assert!(!is_allowed_path("docs/design.md"));
        assert!(!is_allowed_path("specs/checker.rs"));
        assert!(!is_allowed_path(".spec.md"));
        assert!(!is_allowed_path("specs/secret-plan.md"));
        assert!(!is_allowed_path("../specs/a.md"));
        assert!(!is_allowed_path(".git/specs/a.md"));
    }

    #[test]
    fn validates_json_and_shell_scripts() {
        assert!(validate_file_content(".claude/settings.json", r#"{"hooks":{}}"#).is_ok());
        assert!(validate_file_content(".claude/settings.json", "{broken").is_err());
        assert!(validate_file_content(".harness/hooks/ok.sh", "#!/bin/sh\necho ok\n").is_ok());
        assert!(validate_file_content(".harness/hooks/bad.sh", "#!/bin/sh\nif [ true; then\n").is_err());
    }

    #[test]
    fn merges_settings_json_preserving_unknown_keys() {
        let existing = r#"{"customFlag": true, "model": "sonnet", "hooks": {}}"#;
        let merged = merge_settings_json(
            Some(existing),
            Some(serde_json::json!({"Stop": []})),
            Some(serde_json::json!({"deny": ["Read(./.env)"]})),
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(v["customFlag"], true);
        assert_eq!(v["model"], "sonnet");
        assert!(v["hooks"]["Stop"].is_array());
        assert_eq!(v["permissions"]["deny"][0], "Read(./.env)");
    }

    #[test]
    fn transaction_apply_and_rollback() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "# Old\n").unwrap();

        let plan = build_transaction_plan(
            tmp.path(),
            "テスト更新",
            "AGENTS.md更新とフックスクリプト追加",
            vec![
                ("AGENTS.md".into(), "# New\n".into()),
                (
                    ".harness/hooks/check.sh".into(),
                    "#!/bin/sh\nexit 0\n".into(),
                ),
            ],
        )
        .unwrap();

        let snap = apply_transaction(tmp.path(), &plan, None).unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join("AGENTS.md")).unwrap(), "# New\n");
        assert!(tmp.path().join(".harness/hooks/check.sh").exists());

        rollback_snapshot(tmp.path(), &snap.id).unwrap();
        assert_eq!(fs::read_to_string(tmp.path().join("AGENTS.md")).unwrap(), "# Old\n");
        assert!(!tmp.path().join(".harness/hooks/check.sh").exists());
    }

    #[test]
    fn regular_file_apply_rejects_external_modification_without_partial_writes() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "# Original\n").unwrap();

        let plan = build_transaction_plan(
            tmp.path(),
            "2ファイル更新",
            "事前照合テスト",
            vec![
                ("CLAUDE.md".into(), "# Created\n".into()),
                ("AGENTS.md".into(), "# Planned\n".into()),
            ],
        )
        .unwrap();

        // 計画生成後に外部で編集された場合、全ファイル未適用のまま拒否する
        fs::write(tmp.path().join("AGENTS.md"), "# Externally Edited\n").unwrap();
        let err = apply_transaction(tmp.path(), &plan, None).unwrap_err();
        assert!(err.to_string().contains("AGENTS.md"));
        assert_eq!(
            fs::read_to_string(tmp.path().join("AGENTS.md")).unwrap(),
            "# Externally Edited\n"
        );
        assert!(!tmp.path().join("CLAUDE.md").exists());
    }

    #[test]
    fn regular_file_rollback_defers_with_diff_when_externally_edited() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("AGENTS.md"), "# Old\n").unwrap();

        let plan = build_single_file_plan(
            tmp.path(),
            "AGENTS.md",
            "# Applied\n".into(),
            "AGENTS更新",
        )
        .unwrap();
        let snap = apply_transaction(tmp.path(), &plan, None).unwrap();

        // 適用後に外部編集が入ったら上書きせず復元保留＋差分を返す
        fs::write(tmp.path().join("AGENTS.md"), "# Applied\n# Human Edit\n").unwrap();
        let outcome = rollback_snapshot_checked(tmp.path(), &snap.id).unwrap();
        match outcome {
            RollbackResult::Deferred { conflicts } => {
                assert_eq!(conflicts.len(), 1);
                assert_eq!(conflicts[0].rel_path, "AGENTS.md");
                assert!(conflicts[0].unified_diff.contains("+# Human Edit"));
            }
            RollbackResult::Restored { .. } => panic!("expected deferred rollback"),
        }
        // 外部編集が破壊されていないこと
        assert_eq!(
            fs::read_to_string(tmp.path().join("AGENTS.md")).unwrap(),
            "# Applied\n# Human Edit\n"
        );
        // rollback_snapshot もエラーで上書きを防ぐこと
        assert!(rollback_snapshot(tmp.path(), &snap.id).is_err());
    }

    #[test]
    fn write_plan_into_checkout_writes_files_without_snapshot() {
        let repo = TempDir::new().unwrap();
        let checkout = TempDir::new().unwrap();
        fs::write(repo.path().join("CLAUDE.md"), "# 旧\n").unwrap();
        fs::write(checkout.path().join("CLAUDE.md"), "# 旧\n").unwrap();
        let plan = build_transaction_plan(
            repo.path(),
            "t",
            "d",
            vec![
                ("CLAUDE.md".into(), "# 新\n".into()),
                (".harness/hooks/check.sh".into(), "#!/bin/sh\nexit 0\n".into()),
            ],
        )
        .unwrap();
        let written = write_plan_into_checkout(checkout.path(), &plan, None).unwrap();
        assert_eq!(written.len(), 2);
        assert_eq!(fs::read_to_string(checkout.path().join("CLAUDE.md")).unwrap(), "# 新\n");
        // 開いているリポジトリ側は変わらない
        assert_eq!(fs::read_to_string(repo.path().join("CLAUDE.md")).unwrap(), "# 旧\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(checkout.path().join(".harness/hooks/check.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert!(mode & 0o111 != 0);
        }
    }

    #[test]
    fn write_plan_into_checkout_rejects_base_mismatch() {
        let repo = TempDir::new().unwrap();
        let checkout = TempDir::new().unwrap();
        // ローカルに未コミットの変更がある状態を再現する
        fs::write(repo.path().join("CLAUDE.md"), "# ローカル編集\n").unwrap();
        fs::write(checkout.path().join("CLAUDE.md"), "# ベース\n").unwrap();
        let plan = build_transaction_plan(
            repo.path(),
            "t",
            "d",
            vec![
                ("CLAUDE.md".into(), "# 新\n".into()),
                (".claude/rules/a.md".into(), "# a\n".into()),
            ],
        )
        .unwrap();
        let err = write_plan_into_checkout(checkout.path(), &plan, None).unwrap_err();
        assert!(err.to_string().contains("CLAUDE.md"));
        // 1 件も書き込まない
        assert!(!checkout.path().join(".claude/rules/a.md").exists());
        assert_eq!(fs::read_to_string(checkout.path().join("CLAUDE.md")).unwrap(), "# ベース\n");
    }
}
