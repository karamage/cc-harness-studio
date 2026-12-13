//! Markdown 仕様から生成した meta-lang Quality Gate を、リポジトリに対して静的に評価する
//! （`rubicon gate --static` 相当）。
//!
//! 安全のため、外部プロセスを起動するチェック（`run` / `cases` / `forall` / `bind` による
//! 適合性テスト）は実行前にゲートから取り除き、さらにエンジンの `skip_exec` も有効にする。

use crate::analyze::{ProseOptions, run_rubicon};
use anyhow::{Result, bail};
use meta_lang::diag::Source;
use meta_lang::engine::{self, Options};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct GateRun {
    /// meta-lang の Gate レポート。要件・チェックには由来する Markdown 行 `md_line` を追記してある
    pub report: Value,
    /// 安全のためスキップした実行系チェック（要件名 · ラベル）
    pub skipped_exec: Vec<String>,
}

/// 生成ゲートの `.meta` パス（front matter の `gate:` があればそれ、なければ拡張子を置き換えたもの）。
pub fn gate_rel(spec_rel: &str, configured: Option<&str>) -> String {
    if let Some(g) = configured.map(str::trim).filter(|g| !g.is_empty()) {
        return g.trim_start_matches("./").to_string();
    }
    let stem = spec_rel
        .strip_suffix(".feature.md")
        .or_else(|| spec_rel.strip_suffix(".md"))
        .or_else(|| spec_rel.strip_suffix(".markdown"))
        .or_else(|| spec_rel.strip_suffix(".feature"))
        .unwrap_or(spec_rel);
    format!("{stem}.meta")
}

/// 仕様の生成ゲート（テキストとパス）を返す。仕様にエラーがあっても生成はできる。
pub fn generated_gate(text: &str, spec_rel: &str, repo_root: &Path, opts: &ProseOptions) -> (String, String) {
    let base = spec_base(repo_root, spec_rel);
    let a = run_rubicon(text, Some(spec_rel), &base, opts);
    (gate_rel(spec_rel, a.spec.meta.gate.as_deref()), a.generated.text)
}

fn spec_base(repo_root: &Path, spec_rel: &str) -> std::path::PathBuf {
    repo_root.join(spec_rel).parent().map(Path::to_path_buf).unwrap_or_else(|| repo_root.to_path_buf())
}

pub fn run_static_gate(text: &str, spec_rel: &str, repo_root: &Path, opts: &ProseOptions) -> Result<GateRun> {
    let base = spec_base(repo_root, spec_rel);
    let a = run_rubicon(text, Some(spec_rel), &base, opts);
    if a.errors() > 0 {
        bail!("仕様にエラーが {} 件あるためゲートを実行できません（先に診断を解消してください）", a.errors());
    }
    let meta_rel = gate_rel(spec_rel, a.spec.meta.gate.as_deref());
    let compiled = meta_lang::compile::compile_with_dir(&Source::new(&meta_rel, a.generated.text.clone()), Some(&base));
    if compiled.has_errors() {
        let n = compiled.diagnostics.iter().filter(|d| d.is_error()).count();
        bail!("生成ゲートのコンパイルに失敗しました（{n} 件のエラー）");
    }
    let Some(mut gate) = compiled.gate else {
        bail!("生成ゲートのコンパイルに失敗しました");
    };
    let mut skipped_exec = Vec::new();
    for r in &mut gate.requirements {
        let name = r.display_name();
        r.checks.retain(|c| {
            if c.is_exec() {
                skipped_exec.push(format!("{name} · {}", c.label));
                false
            } else {
                true
            }
        });
    }
    let report = engine::run(
        &gate,
        &Options {
            root: repo_root.to_path_buf(),
            spec_rel: meta_rel,
            base: None,
            only: Vec::new(),
            fail_fast: false,
            allow_ruler_changes: true,
            strict: false,
            only_new: false,
            skip_exec: true,
        },
    );
    let mut report = serde_json::to_value(&report)?;
    // ゲートの行番号（.meta）を、正本である Markdown の行へ写す
    let md_line = |meta_line: u64| -> u64 {
        a.generated.map.get((meta_line as usize).saturating_sub(1)).map(|l| l.md_line as u64).unwrap_or(0)
    };
    if let Some(reqs) = report.get_mut("requirements").and_then(Value::as_array_mut) {
        for r in reqs {
            if let Some(l) = r.get("line").and_then(Value::as_u64) {
                r["md_line"] = md_line(l).into();
            }
            if let Some(checks) = r.get_mut("checks").and_then(Value::as_array_mut) {
                for c in checks {
                    if let Some(l) = c.get("line").and_then(Value::as_u64) {
                        c["md_line"] = md_line(l).into();
                    }
                }
            }
        }
    }
    Ok(GateRun { report, skipped_exec })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ゲートの保存先を決める() {
        assert_eq!(gate_rel("spec.md", None), "spec.meta");
        assert_eq!(gate_rel("specs/a.feature.md", None), "specs/a.meta");
        assert_eq!(gate_rel("specs/a.md", Some("./gates/a.meta")), "gates/a.meta");
    }

    #[test]
    fn 静的ゲートをリポジトリに対して実行できる() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/payments")).unwrap();
        std::fs::write(dir.path().join("src/payments/fee.ts"), "export const fee = parseFloat('1.5');\n").unwrap();
        let text = include_str!("../templates/checkout-en.md");
        let run = run_static_gate(text, "spec.md", dir.path(), &ProseOptions::default()).unwrap();
        // PAY-001 の「parseFloat を使ってはならない」が実コードで破られている
        assert_eq!(run.report["passed"], false, "{}", run.report);
        let pay = run.report["requirements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "PAY-001")
            .expect("PAY-001");
        assert!(pay["md_line"].as_u64().unwrap() > 0);
    }

    #[test]
    fn エラーのある仕様ではゲートを実行しない() {
        let dir = tempfile::tempdir().unwrap();
        let r = run_static_gate(include_str!("../templates/broken-en.md"), "spec.md", dir.path(), &ProseOptions::default());
        assert!(r.is_err());
    }
}
