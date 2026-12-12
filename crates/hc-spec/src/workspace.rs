//! リポジトリ内の `.meta` 仕様ファイルの列挙・安全な読み込み、スターター/テンプレートの提供、
//! Claude Code フック（`meta hook claude-guard` / `claude-stop`）の設定マージ。

use anyhow::{Context, Result, bail};
use ignore::WalkBuilder;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Component, Path};

const MAX_SPEC_FILES: usize = 500;
const MAX_SPEC_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct SpecFile {
    pub path: String,
    pub bytes: u64,
}

/// `.gitignore` を尊重してリポジトリ内の `.meta` ファイルを列挙する。
pub fn list_spec_files(repo_root: &Path) -> Vec<SpecFile> {
    let mut out = Vec::new();
    let walker = WalkBuilder::new(repo_root)
        .hidden(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(
                name.as_ref(),
                ".git" | "node_modules" | "target" | "dist" | ".harness-snapshots"
            )
        })
        .build();
    for entry in walker.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("meta") || !p.is_file() {
            continue;
        }
        // シンボリックリンクはリポジトリ外を指しうるので列挙しない
        if entry.path_is_symlink() {
            continue;
        }
        let Ok(rel) = p.strip_prefix(repo_root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(SpecFile { path: rel, bytes });
        if out.len() >= MAX_SPEC_FILES {
            break;
        }
    }
    // ルートの gate.meta を先頭に、残りはパス順
    out.sort_by(|a, b| {
        let ka = (a.path != "gate.meta", a.path.matches('/').count(), a.path.clone());
        let kb = (b.path != "gate.meta", b.path.matches('/').count(), b.path.clone());
        ka.cmp(&kb)
    });
    out
}

/// リポジトリ相対パスを検証する（`..` や絶対パス、`.meta` 以外を拒否）。
pub fn validate_spec_rel(rel: &str) -> Result<String> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./").to_string();
    if norm.is_empty() || norm.starts_with('/') {
        bail!("不正なパスです: {rel}");
    }
    for comp in Path::new(&norm).components() {
        if !matches!(comp, Component::Normal(_)) {
            bail!("不正なパスです: {rel}");
        }
    }
    if !norm.ends_with(".meta") {
        bail!("仕様ファイルは拡張子 .meta である必要があります: {rel}");
    }
    if norm.starts_with(".git/") {
        bail!("不正なパスです: {rel}");
    }
    Ok(norm)
}

/// 仕様ファイルを読み込む。シンボリックリンクによるリポジトリ外への脱出を拒否する。
pub fn read_spec(repo_root: &Path, rel: &str) -> Result<String> {
    let rel = validate_spec_rel(rel)?;
    let root = repo_root.canonicalize().context("リポジトリルートを解決できません")?;
    let path = root.join(&rel);
    let canon =
        path.canonicalize().with_context(|| format!("仕様ファイルが見つかりません: {rel}"))?;
    if !canon.starts_with(&root) {
        bail!("リポジトリ外のファイルは開けません: {rel}");
    }
    let meta = std::fs::metadata(&canon)?;
    if meta.len() > MAX_SPEC_BYTES {
        bail!("仕様ファイルが大きすぎます（2 MiB 超）: {rel}");
    }
    Ok(std::fs::read_to_string(&canon)?)
}

#[derive(Debug, Serialize)]
pub struct SpecTemplate {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub file_name: &'static str,
    pub text: String,
}

/// 組み込みテンプレート（meta-lang 公式サンプルを同梱）と、リポジトリ種別に合わせたスターター。
pub fn templates(repo_root: &Path) -> Vec<SpecTemplate> {
    let project = meta_lang::init::detect(repo_root);
    let starter = meta_lang::init::template(repo_root, project);
    vec![
        SpecTemplate {
            id: "starter",
            title: "Project starter",
            description: project.name(),
            file_name: "gate.meta",
            text: starter,
        },
        SpecTemplate {
            id: "escrow",
            title: "Escrow state machine",
            description: "state machine · invariants · decision table · conformance",
            file_name: "specs/escrow.meta",
            text: include_str!("../templates/escrow.meta").to_string(),
        },
        SpecTemplate {
            id: "architecture",
            title: "Architecture + ADR",
            description: "components · ADR · forbidden imports · symbol locks · LTL",
            file_name: "specs/architecture.meta",
            text: include_str!("../templates/architecture.meta").to_string(),
        },
        SpecTemplate {
            id: "concurrency",
            title: "Concurrent transfers",
            description: "multi-step actions · races · deadlocks · fairness",
            file_name: "specs/transfers.meta",
            text: include_str!("../templates/transfers.meta").to_string(),
        },
        SpecTemplate {
            id: "sla",
            title: "Markov SLA",
            description: "weights · costs · p95/p99 latency · probability",
            file_name: "specs/payment_sla.meta",
            text: include_str!("../templates/payment_sla.meta").to_string(),
        },
        SpecTemplate {
            id: "distributed",
            title: "Crash recovery",
            description: "ephemeral state · crashes · liveness",
            file_name: "specs/cache_recovery.meta",
            text: include_str!("../templates/cache_recovery.meta").to_string(),
        },
    ]
}

/// `.claude/settings.json` に meta-lang のフック（PreToolUse ガード / Stop ゲート）をマージした結果を返す。
/// 既に導入済みなら `None`。
pub fn merge_claude_hooks(existing: Option<&str>, spec_rel: &str) -> Result<Option<String>> {
    let mut root: Value = match existing {
        Some(t) if !t.trim().is_empty() => {
            serde_json::from_str(t).context(".claude/settings.json が正しい JSON ではありません")?
        }
        _ => json!({}),
    };
    let obj =
        root.as_object_mut().context(".claude/settings.json はオブジェクトである必要があります")?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("`hooks` はオブジェクトである必要があります")?;
    let spec_arg = format!("\"$CLAUDE_PROJECT_DIR/{spec_rel}\"");
    let wanted = [
        (
            "PreToolUse",
            json!({
                "matcher": "Edit|MultiEdit|Write|NotebookEdit|Bash",
                "hooks": [{ "type": "command", "command": format!("meta hook claude-guard --spec {spec_arg}") }]
            }),
            "meta hook claude-guard",
        ),
        (
            "Stop",
            json!({
                "hooks": [{ "type": "command", "command": format!("meta hook claude-stop --spec {spec_arg}"), "timeout": 1800 }]
            }),
            "meta hook claude-stop",
        ),
    ];
    let mut changed = false;
    for (event, entry, marker) in wanted {
        let arr = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .with_context(|| format!("`hooks.{event}` は配列である必要があります"))?;
        if !arr.iter().any(|e| e.to_string().contains(marker)) {
            arr.push(entry);
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string_pretty(&root)? + "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn パス検証はトラバーサルと拡張子違いを拒否する() {
        assert!(validate_spec_rel("gate.meta").is_ok());
        assert!(validate_spec_rel("./specs/a.meta").is_ok());
        assert!(validate_spec_rel("../x.meta").is_err());
        assert!(validate_spec_rel("/etc/x.meta").is_err());
        assert!(validate_spec_rel("src/main.rs").is_err());
        assert!(validate_spec_rel(".git/a.meta").is_err());
    }

    #[test]
    fn フックのマージは冪等で既存設定を保持する() {
        let existing = r#"{"permissions":{"allow":["Read"]}}"#;
        let merged = merge_claude_hooks(Some(existing), "gate.meta").unwrap().unwrap();
        assert!(merged.contains("meta hook claude-guard"));
        assert!(merged.contains("meta hook claude-stop"));
        assert!(merged.contains("\"Read\""));
        assert!(merge_claude_hooks(Some(&merged), "gate.meta").unwrap().is_none());
    }

    #[test]
    fn 仕様ファイルを列挙して読み込める() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("specs")).unwrap();
        std::fs::write(dir.path().join("gate.meta"), "spec a {}\n").unwrap();
        std::fs::write(dir.path().join("specs/b.meta"), "spec b {}\n").unwrap();
        std::fs::write(dir.path().join("README.md"), "x").unwrap();
        let files = list_spec_files(dir.path());
        let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["gate.meta", "specs/b.meta"]);
        assert_eq!(read_spec(dir.path(), "specs/b.meta").unwrap(), "spec b {}\n");
        assert!(read_spec(dir.path(), "../b.meta").is_err());
    }

    #[test]
    fn 全テンプレートがエラーなしでコンパイルできる() {
        let dir = tempfile::tempdir().unwrap();
        for t in templates(dir.path()) {
            let a = crate::analyze::analyze(&t.text, Some(dir.path()));
            let errs: Vec<_> = a
                .diagnostics
                .iter()
                .filter(|d| d.severity == "error")
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect();
            assert!(errs.is_empty(), "template {} has errors: {errs:?}", t.id);
        }
    }
}
