//! 仕様をリポジトリに対して評価する機能群：静的 Quality Gate 実行、ファイル単位の編集契約、
//! 多ターゲットエクスポート（TLA+ / SMT-LIB2 / Markdown / エージェント向けプロンプト など）。
//!
//! 安全のため、Studio からの Gate 実行では外部プロセスを起動するチェック
//! （`run` / `cases` / `forall` / `bind` による適合性テスト）は常に除外する。

use crate::analyze::executes;
use anyhow::{Result, anyhow, bail};
use meta_lang::compile::compile_with_dir;
use meta_lang::diag::Source;
use meta_lang::emit::{Emit, emit};
use meta_lang::engine::{self, Options};
use meta_lang::intel::contract;
use meta_lang::ir::Gate;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

fn compile_gate(text: &str, spec_rel: &str, repo_root: &Path) -> Result<Gate> {
    let base = repo_root
        .join(spec_rel)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| repo_root.to_path_buf());
    let compiled = compile_with_dir(&Source::new(spec_rel, text.to_string()), Some(&base));
    match compiled.gate {
        Some(g) if !compiled.has_errors() => Ok(g),
        _ => {
            let n = compiled.diagnostics.iter().filter(|d| d.is_error()).count();
            bail!("仕様にエラーが {n} 件あるため実行できません（先に診断を解消してください）")
        }
    }
}

#[derive(Debug, Serialize)]
pub struct GateRun {
    /// meta-lang の Gate レポート（JSON 互換）
    pub report: Value,
    /// 安全のためスキップした実行系チェックのラベル
    pub skipped_exec: Vec<String>,
}

/// リポジトリに対して静的チェックのみで Quality Gate を評価する。
pub fn run_static_gate(text: &str, spec_rel: &str, repo_root: &Path) -> Result<GateRun> {
    let mut gate = compile_gate(text, spec_rel, repo_root)?;
    let mut skipped_exec = Vec::new();
    for r in &mut gate.requirements {
        let name = r.display_name();
        r.checks.retain(|c| {
            if executes(&c.kind) {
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
            spec_rel: spec_rel.to_string(),
            base: None,
            only: Vec::new(),
            fail_fast: false,
            allow_ruler_changes: true,
        },
    );
    Ok(GateRun { report: serde_json::to_value(&report)?, skipped_exec })
}

/// 指定ファイルを編集する前にエージェントへ渡す「編集契約」を計算する（`meta contract` 相当）。
pub fn file_contract(text: &str, spec_rel: &str, repo_root: &Path, file: &str) -> Result<Value> {
    let gate = compile_gate(text, spec_rel, repo_root)?;
    let c = contract::build(&gate, spec_rel, repo_root, file);
    Ok(serde_json::to_value(&c)?)
}

/// エクスポートターゲットの一覧（UI 表示用）。
pub const EXPORT_TARGETS: &[(&str, &str, &str)] = &[
    ("markdown", "Markdown", "md"),
    ("tla", "TLA+", "tla"),
    ("smt2", "SMT-LIB2", "smt2"),
    ("agent-prompt", "Agent Prompt", "md"),
    ("github-actions", "GitHub Actions", "yml"),
    ("dot", "Graphviz DOT", "dot"),
    ("scaffold-ts", "Scaffold (TypeScript)", "ts"),
    ("scaffold-py", "Scaffold (Python)", "py"),
    ("scaffold-rust", "Scaffold (Rust)", "rs"),
    ("scaffold-go", "Scaffold (Go)", "go"),
    ("json", "Gate IR (JSON)", "json"),
    ("html", "Interactive Explorer (HTML)", "html"),
];

/// 検証済み仕様を各ターゲットへ変換する（`meta compile --emit` 相当）。
pub fn export(text: &str, spec_rel: &str, repo_root: &Path, target: &str) -> Result<String> {
    let what = Emit::parse(target).ok_or_else(|| anyhow!("未知のエクスポート形式: {target}"))?;
    let gate = compile_gate(text, spec_rel, repo_root)?;
    Ok(emit(&gate, spec_rel, what))
}
