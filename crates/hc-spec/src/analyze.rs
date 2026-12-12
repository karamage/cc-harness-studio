//! 仕様テキスト 1 本を「構文解析 → 型・篩型検査 → 形式検証 → Gate への下位変換」まで通し、
//! エディタが必要とする全情報（診断・アウトライン・証明証明書・アーキテクチャ）を 1 つの JSON にまとめる。

use crate::offsets::{OffsetMap, Range};
use crate::outline::{self, DecisionTableView, OutlineNode};
use meta_lang::compile::compile_with_dir;
use meta_lang::diag::{Diagnostic, Severity, Source};
use meta_lang::ir::Gate;
use meta_lang::syntax::parse;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

/// 解析結果の全体。
#[derive(Debug, Serialize)]
pub struct SpecAnalysis {
    /// エラーなしでコンパイル・形式検証まで通ったか
    pub ok: bool,
    pub diagnostics: Vec<SpecDiagnostic>,
    pub counts: DiagCounts,
    pub outline: Vec<OutlineNode>,
    pub tables: Vec<DecisionTableView>,
    /// コンパイルに成功したときのみ存在する
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proof: Option<ProofView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub architecture: Option<ArchitectureView>,
    /// 補完候補（型・列挙子・関数・決定表・コンポーネントなど）
    pub symbols: Vec<SymbolInfo>,
    pub stats: AnalysisStats,
}

#[derive(Debug, Default, Serialize)]
pub struct DiagCounts {
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Debug, Serialize)]
pub struct AnalysisStats {
    pub lines: usize,
    pub bytes: usize,
    pub elapsed_us: u64,
    pub meta_lang_version: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpecDiagnostic {
    pub severity: &'static str,
    pub code: &'static str,
    pub message: String,
    pub range: Range,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary: Option<(Range, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// エラーコードのドキュメントへのリンク
    pub doc_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SymbolInfo {
    pub name: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 証明証明書（ProofCertificate）のエディタ向けビュー。
#[derive(Debug, Serialize)]
pub struct ProofView {
    pub summary: String,
    pub types_checked: usize,
    pub functions_checked: usize,
    pub duration_us: u64,
    pub laws: Vec<Value>,
    pub decisions: Vec<DecisionProof>,
    pub machines: Vec<MachineProof>,
}

#[derive(Debug, Serialize)]
pub struct DecisionProof {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    pub params: Vec<(String, String)>,
    pub ret_ty: String,
    pub row_count: usize,
    pub combinations_proved: usize,
    pub policy: &'static str,
    pub verdict: String,
    pub vectors: Vec<Value>,
    pub range: Range,
}

#[derive(Debug, Serialize)]
pub struct MachineProof {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    pub verdict: String,
    pub reachable_states: usize,
    pub transitions_explored: usize,
    pub max_depth_reached: usize,
    pub exhaustive: bool,
    pub bounds: Vec<String>,
    pub invariants: Vec<String>,
    pub liveness: Vec<String>,
    pub transitions: Vec<String>,
    pub reachables: Vec<Value>,
    pub actions_reachable: Vec<String>,
    /// 宣言されている全アクション（到達不能アクションの特定用）
    pub actions_declared: Vec<String>,
    pub deadlocks_checked: bool,
    pub threads: Option<usize>,
    pub crashes: bool,
    pub symmetry_reduced: bool,
    pub state_fields: Vec<(String, String)>,
    pub init_state: Value,
    /// 状態数が描画上限以下のときのみ存在する
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph: Option<StateGraphView>,
    pub diagram: Value,
    pub traces: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markov: Option<Value>,
    pub range: Range,
}

#[derive(Debug, Serialize)]
pub struct StateGraphView {
    pub states: Vec<StateNodeView>,
    pub edges: Vec<StateEdgeView>,
}

#[derive(Debug, Serialize)]
pub struct StateNodeView {
    pub id: usize,
    pub label: String,
    pub depth: usize,
    pub terminal: bool,
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct StateEdgeView {
    pub from: usize,
    pub to: usize,
    pub label: String,
}

/// アーキテクチャ（コンポーネント・ADR・要件・レイヤ）のビュー。
#[derive(Debug, Serialize)]
pub struct ArchitectureView {
    pub gate: String,
    pub tier: Value,
    pub protected: Vec<String>,
    pub components: Value,
    pub adrs: Value,
    pub waivers: Value,
    pub requirements: Vec<RequirementView>,
}

#[derive(Debug, Serialize)]
pub struct RequirementView {
    pub id: Option<String>,
    pub title: Option<String>,
    pub doc: Option<String>,
    pub line: usize,
    pub synthetic: bool,
    pub adrs: Vec<String>,
    pub checks: Vec<CheckView>,
}

#[derive(Debug, Serialize)]
pub struct CheckView {
    pub label: String,
    pub kind: &'static str,
    pub advisory: bool,
    /// 外部プロセスを実行するチェックか（Studio の静的 Gate 実行ではスキップされる）
    pub executes: bool,
}

/// 仕様テキストを解析する。`base_dir` は `include` の解決基準（通常は仕様ファイルのあるディレクトリ）。
pub fn analyze(text: &str, base_dir: Option<&Path>) -> SpecAnalysis {
    let started = Instant::now();
    let map = OffsetMap::new(text);
    let src = Source::new("spec.meta", text.to_string());

    // アウトラインは構文エラーがあっても部分 AST から作る
    let parsed = parse(text);
    let extracted = outline::extract(&parsed.file, text, &map);

    let compiled = compile_with_dir(&src, base_dir);
    let diagnostics: Vec<SpecDiagnostic> =
        compiled.diagnostics.iter().map(|d| convert_diag(d, &map)).collect();
    let counts = DiagCounts {
        errors: diagnostics.iter().filter(|d| d.severity == "error").count(),
        warnings: diagnostics.iter().filter(|d| d.severity == "warning").count(),
    };

    let (proof, architecture, symbols) = match &compiled.gate {
        Some(gate) => {
            (Some(proof_view(gate, &map)), Some(architecture_view(gate)), symbols_of(gate))
        }
        None => (None, None, symbols_from_outline(&extracted.outline)),
    };

    SpecAnalysis {
        ok: compiled.gate.is_some() && counts.errors == 0,
        diagnostics,
        counts,
        outline: extracted.outline,
        tables: extracted.tables,
        proof,
        architecture,
        symbols,
        stats: AnalysisStats {
            lines: text.lines().count(),
            bytes: text.len(),
            elapsed_us: started.elapsed().as_micros() as u64,
            meta_lang_version: crate::META_LANG_VERSION,
        },
    }
}

fn convert_diag(d: &Diagnostic, map: &OffsetMap) -> SpecDiagnostic {
    SpecDiagnostic {
        severity: match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        },
        code: d.code,
        message: d.message.clone(),
        range: map.range(d.span),
        label: d.label.clone(),
        secondary: d.secondary.as_ref().map(|(span, label)| (map.range(*span), label.clone())),
        help: d.help.clone(),
        notes: d.notes.clone(),
        doc_url: format!(
            "https://github.com/karamage/meta-lang/blob/main/docs/diagnostics.md#{}",
            d.code.to_ascii_lowercase()
        ),
    }
}

fn proof_view(gate: &Gate, map: &OffsetMap) -> ProofView {
    let p = &gate.proof;
    ProofView {
        summary: p.summary_line(),
        types_checked: p.types_checked,
        functions_checked: p.functions_checked,
        duration_us: p.duration_us,
        laws: p.laws.iter().map(|l| serde_json::to_value(l).unwrap_or(Value::Null)).collect(),
        decisions: p
            .decisions
            .iter()
            .map(|d| DecisionProof {
                name: d.name.clone(),
                req_id: d.req_id.clone(),
                doc: d.doc.clone(),
                params: d.params.iter().map(|(n, t)| (n.clone(), t.display())).collect(),
                ret_ty: d.ret_ty.display(),
                row_count: d.row_count,
                combinations_proved: d.combinations_proved,
                policy: d.policy,
                verdict: d.verdict(),
                vectors: d
                    .vectors
                    .iter()
                    .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
                    .collect(),
                range: map.range(d.decl.span),
            })
            .collect(),
        machines: p
            .machines
            .iter()
            .map(|m| MachineProof {
                name: m.name.clone(),
                req_id: m.req_id.clone(),
                doc: m.doc.clone(),
                verdict: m.verdict(),
                reachable_states: m.reachable_states,
                transitions_explored: m.transitions_explored,
                max_depth_reached: m.max_depth_reached,
                exhaustive: m.exhaustive,
                bounds: m.bounds.clone(),
                invariants: m.invariants_proved.clone(),
                liveness: m.liveness_proved.clone(),
                transitions: m.transitions_proved.clone(),
                reachables: m
                    .reachable_witnesses
                    .iter()
                    .map(|w| serde_json::to_value(w).unwrap_or(Value::Null))
                    .collect(),
                actions_reachable: m.actions_reachable.clone(),
                actions_declared: m.decl.actions.iter().map(|a| a.name.name.clone()).collect(),
                deadlocks_checked: m.deadlocks_checked,
                threads: m.threads,
                crashes: m.crashes,
                symmetry_reduced: m.symmetry_reduced,
                state_fields: m
                    .state_fields
                    .iter()
                    .map(|(n, t)| (n.clone(), t.display()))
                    .collect(),
                init_state: serde_json::to_value(&m.init_state).unwrap_or(Value::Null),
                graph: m.graph.as_ref().map(|g| StateGraphView {
                    states: g
                        .states
                        .iter()
                        .enumerate()
                        .map(|(id, label)| StateNodeView {
                            id,
                            label: label.clone(),
                            depth: g.depths.get(id).copied().unwrap_or(0),
                            terminal: g.terminal.contains(&id),
                            fields: g.fields.get(id).cloned().unwrap_or_default(),
                        })
                        .collect(),
                    edges: g
                        .edges
                        .iter()
                        .map(|(from, to, label)| StateEdgeView {
                            from: *from,
                            to: *to,
                            label: label.clone(),
                        })
                        .collect(),
                }),
                diagram: serde_json::json!({
                    "initial": m.diagram_initial,
                    "terminals": m.diagram_terminals,
                    "edges": m.diagram_edges,
                }),
                traces: serde_json::to_value(&m.traces).unwrap_or(Value::Null),
                markov: m.markov.as_ref().map(|mk| serde_json::to_value(mk).unwrap_or(Value::Null)),
                range: map.range(m.decl.span),
            })
            .collect(),
    }
}

/// 外部プロセスを起動するチェック種別か。
pub fn executes(kind: &meta_lang::ir::CheckKind) -> bool {
    use meta_lang::ir::CheckKind::*;
    matches!(kind, Run(_) | Cases(_) | Forall(_) | DecisionConform(_) | MachineConform(_))
}

fn architecture_view(gate: &Gate) -> ArchitectureView {
    ArchitectureView {
        gate: gate.name.clone(),
        tier: serde_json::to_value(gate.tier).unwrap_or(Value::Null),
        protected: gate.protect.include.clone(),
        components: serde_json::to_value(&gate.components).unwrap_or(Value::Null),
        adrs: serde_json::to_value(&gate.adrs).unwrap_or(Value::Null),
        waivers: serde_json::to_value(&gate.waivers).unwrap_or(Value::Null),
        requirements: gate
            .requirements
            .iter()
            .map(|r| RequirementView {
                id: r.id.clone(),
                title: r.title.clone(),
                doc: r.doc.clone(),
                line: r.line,
                synthetic: r.synthetic,
                adrs: r.adrs.clone(),
                checks: r
                    .checks
                    .iter()
                    .map(|c| CheckView {
                        label: c.label.clone(),
                        kind: c.kind.name(),
                        advisory: c.advisory,
                        executes: executes(&c.kind),
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn symbols_of(gate: &Gate) -> Vec<SymbolInfo> {
    let m = &gate.model;
    let mut out = Vec::new();
    for (name, e) in &m.enums {
        out.push(SymbolInfo {
            name: name.clone(),
            kind: "type",
            detail: Some(e.variants.join(" | ")),
        });
        for v in &e.variants {
            out.push(SymbolInfo { name: v.clone(), kind: "variant", detail: Some(name.clone()) });
        }
    }
    for (name, ty) in &m.aliases {
        out.push(SymbolInfo { name: name.clone(), kind: "type", detail: Some(ty.display()) });
    }
    for name in m.records.keys() {
        out.push(SymbolInfo { name: name.clone(), kind: "type", detail: Some("record".into()) });
    }
    for (name, sig) in &m.fns {
        let ps = sig
            .params
            .iter()
            .map(|(n, t)| format!("{n}: {}", t.display()))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(SymbolInfo {
            name: name.clone(),
            kind: "function",
            detail: Some(format!("({ps}) -> {}", sig.ret_ty.display())),
        });
    }
    for c in &gate.components {
        out.push(SymbolInfo { name: c.id.clone(), kind: "component", detail: c.title.clone() });
    }
    for a in &gate.adrs {
        out.push(SymbolInfo { name: a.id.clone(), kind: "adr", detail: Some(a.title.clone()) });
    }
    for r in &gate.requirements {
        if let (Some(id), false) = (&r.id, r.synthetic) {
            out.push(SymbolInfo { name: id.clone(), kind: "req", detail: r.title.clone() });
        }
    }
    for mc in &gate.proof.machines {
        out.push(SymbolInfo { name: mc.name.clone(), kind: "machine", detail: Some(mc.verdict()) });
        for (f, t) in &mc.state_fields {
            out.push(SymbolInfo {
                name: f.clone(),
                kind: "field",
                detail: Some(format!("{}: {}", mc.name, t.display())),
            });
        }
    }
    dedup(out)
}

/// コンパイルに失敗したときはアウトラインから補完候補を作る（編集中も補完が途切れないように）。
fn symbols_from_outline(nodes: &[OutlineNode]) -> Vec<SymbolInfo> {
    fn walk(nodes: &[OutlineNode], out: &mut Vec<SymbolInfo>) {
        for n in nodes {
            let kind = match n.kind {
                "type" => Some("type"),
                "fn" | "decision" => Some("function"),
                "machine" => Some("machine"),
                "component" => Some("component"),
                "adr" => Some("adr"),
                "req" => Some("req"),
                "field" => Some("field"),
                _ => None,
            };
            if let Some(kind) = kind {
                out.push(SymbolInfo { name: n.name.clone(), kind, detail: n.detail.clone() });
            }
            if n.kind == "type" {
                // `A | B | C` の列挙子も拾う
                if let Some(d) = &n.detail
                    && d.contains('|') && !d.contains("where") {
                        for v in d.split('|') {
                            let v = v.trim();
                            if !v.is_empty() && v.chars().all(|c| c.is_alphanumeric() || c == '_') {
                                out.push(SymbolInfo {
                                    name: v.to_string(),
                                    kind: "variant",
                                    detail: Some(n.name.clone()),
                                });
                            }
                        }
                    }
            }
            walk(&n.children, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    dedup(out)
}

fn dedup(mut v: Vec<SymbolInfo>) -> Vec<SymbolInfo> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|s| seen.insert((s.name.clone(), s.kind)));
    v
}

/// 正規フォーマッタ（`meta fmt`）で整形する。構文エラー時は診断を返す。
pub fn format(text: &str) -> Result<String, Vec<SpecDiagnostic>> {
    let map = OffsetMap::new(text);
    meta_lang::fmt::format(text).map_err(|ds| ds.iter().map(|d| convert_diag(d, &map)).collect())
}
