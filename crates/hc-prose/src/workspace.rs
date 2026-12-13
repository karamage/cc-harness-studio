//! リポジトリ内の Markdown 仕様書の列挙・安全な読み込み、テンプレート、
//! リポジトリ全体の健全性サマリ、Claude Code フック（Stop 時に `rubicon check`）の設定マージ。

use crate::analyze::{ProseOptions, run_rubicon};
use anyhow::{Context, Result, bail};
use hc_core::sandbox::is_markdown_spec_path;
use ignore::WalkBuilder;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Component, Path};

const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct ProseFile {
    pub path: String,
    pub bytes: u64,
    /// サンドボックス経由で保存できるか（規約外のパスは読み取り専用で開く）
    pub writable: bool,
}

fn is_markdown_like(lower: &str) -> bool {
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".feature")
}

/// 先頭の front matter に `spec:` キーがあるか（規約外の場所にある rubicon 仕様を見つける）。
fn has_spec_front_matter(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 2048];
    let n = f.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    let mut lines = head.lines();
    if lines.next().map(str::trim) != Some("---") {
        return false;
    }
    for l in lines {
        let t = l.trim();
        if t == "---" {
            return false;
        }
        if t.starts_with("spec:") {
            return true;
        }
    }
    false
}

/// `.gitignore` を尊重して、仕様書の規約に合う Markdown と、front matter に `spec:` を持つ Markdown を列挙する。
pub fn list_files(repo_root: &Path) -> Vec<ProseFile> {
    let mut out = Vec::new();
    let walker = WalkBuilder::new(repo_root)
        .hidden(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "node_modules" | "target" | "dist" | ".harness-snapshots")
        })
        .build();
    for entry in walker.flatten() {
        let p = entry.path();
        // シンボリックリンクはリポジトリ外を指しうるので列挙しない
        if entry.path_is_symlink() || !p.is_file() {
            continue;
        }
        let Ok(rel) = p.strip_prefix(repo_root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let lower = rel.to_ascii_lowercase();
        if !is_markdown_like(&lower) {
            continue;
        }
        let writable = is_markdown_spec_path(&rel) && hc_core::sandbox::is_allowed_path(&rel);
        if !writable && !has_spec_front_matter(p) {
            continue;
        }
        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(ProseFile { path: rel, bytes, writable });
        if out.len() >= MAX_FILES {
            break;
        }
    }
    // ルートの spec.md / SPEC.md を先頭に、残りは浅い順・パス順
    out.sort_by(|a, b| {
        let key = |f: &ProseFile| {
            let root_spec = f.path.eq_ignore_ascii_case("spec.md");
            (!root_spec, f.path.matches('/').count(), f.path.clone())
        };
        key(a).cmp(&key(b))
    });
    out
}

/// リポジトリ相対パスを検証する（`..`・絶対パス・Markdown / Gherkin 以外を拒否）。
pub fn validate_rel(rel: &str) -> Result<String> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_start_matches("./").to_string();
    if norm.is_empty() || norm.starts_with('/') || norm.starts_with(".git/") {
        bail!("不正なパスです: {rel}");
    }
    for comp in Path::new(&norm).components() {
        if !matches!(comp, Component::Normal(_)) {
            bail!("不正なパスです: {rel}");
        }
    }
    if !is_markdown_like(&norm.to_ascii_lowercase()) {
        bail!("仕様書は .md / .markdown / .feature である必要があります: {rel}");
    }
    Ok(norm)
}

/// 仕様書を読み込む。シンボリックリンクによるリポジトリ外への脱出を拒否する。
pub fn read_file(repo_root: &Path, rel: &str) -> Result<String> {
    let rel = validate_rel(rel)?;
    let root = repo_root.canonicalize().context("リポジトリルートを解決できません")?;
    let canon = root.join(&rel).canonicalize().with_context(|| format!("ファイルが見つかりません: {rel}"))?;
    if !canon.starts_with(&root) {
        bail!("リポジトリ外のファイルは開けません: {rel}");
    }
    if std::fs::metadata(&canon)?.len() > MAX_BYTES {
        bail!("ファイルが大きすぎます（2 MiB 超）: {rel}");
    }
    Ok(std::fs::read_to_string(&canon)?)
}

#[derive(Debug, Serialize)]
pub struct ProseTemplate {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub lang: &'static str,
    pub file_name: &'static str,
    pub text: &'static str,
}

/// 組み込みテンプレート（rubicon 公式サンプルを同梱）。
pub fn templates() -> Vec<ProseTemplate> {
    vec![
        ProseTemplate {
            id: "checkout-ja",
            title: "決済仕様（日本語）",
            description: "要件 ID・判定表・遷移表・数値制約・受け入れ条件 — 全構文入り",
            lang: "ja",
            file_name: "specs/checkout.md",
            text: include_str!("../templates/checkout-ja.md"),
        },
        ProseTemplate {
            id: "checkout-en",
            title: "Checkout (English)",
            description: "ids · decision table · state machine · constraints · acceptance",
            lang: "en",
            file_name: "specs/checkout.md",
            text: include_str!("../templates/checkout-en.md"),
        },
        ProseTemplate {
            id: "contract-bdd",
            title: "Contract + BDD",
            description: "Markdown with Gherkin · Scenario Outline · Examples validated against tables",
            lang: "en",
            file_name: "specs/billing.feature.md",
            text: include_str!("../templates/contract-bdd.md"),
        },
        ProseTemplate {
            id: "broken-ja",
            title: "壊れた仕様（日本語デモ）",
            description: "曖昧語・矛盾・欠落・行き止まり — rubicon が何を見つけるかを体験",
            lang: "ja",
            file_name: "specs/broken.md",
            text: include_str!("../templates/broken-ja.md"),
        },
        ProseTemplate {
            id: "broken-en",
            title: "Broken spec (demo)",
            description: "vague words · contradictions · missing cases · dead ends",
            lang: "en",
            file_name: "specs/broken.md",
            text: include_str!("../templates/broken-en.md"),
        },
    ]
}

#[derive(Debug, Serialize)]
pub struct FileHealth {
    pub path: String,
    pub errors: usize,
    pub warnings: usize,
    pub coverage: u32,
    pub requirements: usize,
    pub lang: &'static str,
}

/// リポジトリ内の全仕様書を解析し、ファイルごとの健全性を返す（ファイル一覧のバッジ用）。
pub fn health(repo_root: &Path) -> Vec<FileHealth> {
    list_files(repo_root)
        .into_iter()
        .filter_map(|f| {
            let text = read_file(repo_root, &f.path).ok()?;
            let base = repo_root.join(&f.path).parent().map(Path::to_path_buf).unwrap_or_else(|| repo_root.to_path_buf());
            let a = run_rubicon(&text, Some(&f.path), &base, &ProseOptions::default());
            Some(FileHealth {
                errors: a.errors(),
                warnings: a.warnings(),
                coverage: a.spec.metrics.coverage,
                requirements: a.spec.requirements.len(),
                lang: match a.lang {
                    rubicon::diag::Lang::En => "en",
                    rubicon::diag::Lang::Ja => "ja",
                },
                path: f.path,
            })
        })
        .collect()
}

/// `.claude/settings.json` に「停止前に仕様書を rubicon で検査する」Stop フックをマージした結果を返す。
/// 既に導入済みなら `None`。仕様にエラーがあれば exit 2 でエージェントに修正を促す。
pub fn merge_claude_hooks(existing: Option<&str>, spec_rel: &str) -> Result<Option<String>> {
    let mut root: Value = match existing {
        Some(t) if !t.trim().is_empty() => {
            serde_json::from_str(t).context(".claude/settings.json が正しい JSON ではありません")?
        }
        _ => json!({}),
    };
    let obj = root.as_object_mut().context(".claude/settings.json はオブジェクトである必要があります")?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("`hooks` はオブジェクトである必要があります")?;
    let quoted = spec_rel.replace('"', "");
    let marker = format!("rubicon check --format agent \"$CLAUDE_PROJECT_DIR/{quoted}\"");
    let arr = hooks
        .entry("Stop")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("`hooks.Stop` は配列である必要があります")?;
    if arr.iter().any(|e| e.to_string().contains(&marker.replace('"', "\\\""))) {
        return Ok(None);
    }
    arr.push(json!({
        "hooks": [{
            "type": "command",
            "command": format!("{marker} 1>&2 || exit 2"),
            "timeout": 120
        }]
    }));
    Ok(Some(serde_json::to_string_pretty(&root)? + "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn パス検証はトラバーサルと拡張子違いを拒否する() {
        assert!(validate_rel("spec.md").is_ok());
        assert!(validate_rel("./specs/a.md").is_ok());
        assert!(validate_rel("features/a.feature").is_ok());
        assert!(validate_rel("../spec.md").is_err());
        assert!(validate_rel("/etc/spec.md").is_err());
        assert!(validate_rel("src/main.rs").is_err());
        assert!(validate_rel(".git/spec.md").is_err());
    }

    #[test]
    fn 規約とfront_matterで仕様書を列挙する() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir_all(p.join("docs/specs")).unwrap();
        std::fs::create_dir_all(p.join("docs/design")).unwrap();
        std::fs::write(p.join("spec.md"), "# a\n").unwrap();
        std::fs::write(p.join("docs/specs/pay.md"), "# b\n").unwrap();
        std::fs::write(p.join("docs/design/fee.md"), "---\nspec: fee\n---\n# c\n").unwrap();
        std::fs::write(p.join("docs/design/notes.md"), "# not a spec\n").unwrap();
        std::fs::write(p.join("README.md"), "# readme\n").unwrap();
        let files = list_files(p);
        let got: Vec<(&str, bool)> = files.iter().map(|f| (f.path.as_str(), f.writable)).collect();
        assert_eq!(got, vec![("spec.md", true), ("docs/design/fee.md", false), ("docs/specs/pay.md", true)]);
        assert_eq!(read_file(p, "docs/specs/pay.md").unwrap(), "# b\n");
        let h = health(p);
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn フックのマージは冪等で既存設定を保持する() {
        let existing = r#"{"permissions":{"allow":["Read"]}}"#;
        let merged = merge_claude_hooks(Some(existing), "specs/checkout.md").unwrap().unwrap();
        assert!(merged.contains("rubicon check --format agent"));
        assert!(merged.contains("specs/checkout.md"));
        assert!(merged.contains("\"Read\""));
        assert!(merge_claude_hooks(Some(&merged), "specs/checkout.md").unwrap().is_none());
        // 別の仕様は追加で配線できる
        assert!(merge_claude_hooks(Some(&merged), "specs/other.md").unwrap().is_some());
    }

    #[test]
    fn 全テンプレートが規約に合うパスを持ち解析できる() {
        let dir = tempfile::tempdir().unwrap();
        for t in templates() {
            assert!(is_markdown_spec_path(t.file_name), "{}", t.file_name);
            let a = run_rubicon(t.text, Some(t.file_name), dir.path(), &ProseOptions::default());
            let broken = t.id.starts_with("broken");
            assert_eq!(a.errors() > 0, broken, "template {}: {} errors", t.id, a.errors());
        }
    }
}
