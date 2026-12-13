//! Markdown 仕様書 1 本を rubicon のパイプライン（Markdown → IR → meta-lang 証明 → lint → 指標）に通し、
//! エディタが必要とする全情報を 1 つの JSON にまとめる。

use crate::insight::{self, DecisionInsight, MachineInsight};
use crate::offsets::{LineMap, Range};
use rubicon::analyze::{Analysis, Options, analyze_source};
use rubicon::diag::{Diagnostic, Lang, Severity};
use rubicon::ir::{Spec, Verification};
use rubicon::lexicon::{Strength, find_modals};
use rubicon::source::SourceFile;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::Instant;

/// 解析オプション（UI から指定できるもの）。
#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct ProseOptions {
    /// メッセージの言語を固定する（`en` / `ja`）。未指定なら front matter・本文から自動判定。
    #[serde(default)]
    pub lang: Option<String>,
    /// meta-lang による証明を省略する（構造・言語ルールのみ）。
    #[serde(default)]
    pub no_formal: bool,
}

impl ProseOptions {
    fn to_rubicon(&self) -> Options {
        Options {
            lang: self.lang.as_deref().and_then(Lang::parse),
            no_formal: self.no_formal,
            min_coverage: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ProseAnalysis {
    /// エラーが 0 件か
    pub ok: bool,
    pub lang: &'static str,
    pub diagnostics: Vec<ProseDiagnostic>,
    pub counts: Counts,
    /// rubicon の構造化 IR（`rubicon.spec/v1`）
    pub spec: Value,
    pub outline: Vec<OutlineNode>,
    pub decisions: Vec<DecisionInsight>,
    pub machines: Vec<MachineInsight>,
    /// 規範語・要件 ID・参照のハイライト用トークン
    pub tokens: Vec<Token>,
    /// 要件ごとの診断件数（エラー・警告）
    pub requirement_issues: BTreeMap<String, (usize, usize)>,
    /// 抑制コメント・front matter の `disable` で隠した診断の数
    pub suppressed: usize,
    pub stats: Stats,
}

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub errors: usize,
    pub warnings: usize,
    pub notes: usize,
}

#[derive(Debug, Serialize)]
pub struct Stats {
    pub lines: usize,
    pub bytes: usize,
    pub elapsed_us: u64,
    pub rubicon_version: &'static str,
    /// 生成された meta-lang Quality Gate の行数
    pub gate_lines: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Related {
    pub line: usize,
    pub message: String,
    pub range: Range,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProseDiagnostic {
    pub code: &'static str,
    pub severity: &'static str,
    pub message: String,
    pub range: Range,
    /// ルール群（`RB05` など）
    pub family: String,
    /// ルール名（文書の言語）
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OutlineNode {
    /// `section` / `requirement` / `decision` / `machine` / `scenario` / `glossary` / `types`
    pub kind: &'static str,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub line: usize,
    pub end_line: usize,
    /// `proved` / `checked` / `traced` / `none`（要件）、`proved` / `failed` / `bounded` / `skipped`（モデル）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub errors: usize,
    pub warnings: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OutlineNode>,
}

#[derive(Debug, Serialize)]
pub struct Token {
    /// `modal` / `req` / `ref`
    pub kind: &'static str,
    pub from: usize,
    pub to: usize,
    /// modal: `must` / `must_not` / `should` / `should_not` / `may`、req/ref: 要件 ID
    pub value: String,
    /// ref: 参照先が存在するか、modal: RFC 2119 の大文字表記か
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub flag: bool,
}

/// 同梱している rubicon のバージョン。
pub const RUBICON_VERSION: &str = "0.1.1";

/// 表示用のパス（rubicon の診断ファイル名・IR の `source.path`）。
fn display_path(path: Option<&str>) -> String {
    path.filter(|p| !p.is_empty()).unwrap_or("spec.md").to_string()
}

/// rubicon の解析を実行する（他モジュールからも使う）。
pub fn run_rubicon(text: &str, path: Option<&str>, base_dir: &Path, opts: &ProseOptions) -> Analysis {
    analyze_source(SourceFile::new(display_path(path), text), base_dir, &opts.to_rubicon())
}

/// 仕様テキストを解析する。`base_dir` は埋め込み meta-lang の `include` 解決基準。
pub fn analyze(text: &str, path: Option<&str>, base_dir: &Path, opts: &ProseOptions) -> ProseAnalysis {
    let started = Instant::now();
    let a = run_rubicon(text, path, base_dir, opts);
    // rubicon は CRLF を LF に正規化するので、オフセット計算も正規化後のテキストで行う
    let map = LineMap::new(&a.src.text);
    let lang = a.lang;

    let diagnostics: Vec<ProseDiagnostic> = a.diags.iter().map(|d| convert_diag(d, &map, lang)).collect();
    let mut counts = Counts::default();
    let mut requirement_issues: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for d in &a.diags {
        match d.severity {
            Severity::Error => counts.errors += 1,
            Severity::Warning => counts.warnings += 1,
            Severity::Note => counts.notes += 1,
        }
        if let Some(r) = &d.requirement {
            let e = requirement_issues.entry(r.clone()).or_default();
            match d.severity {
                Severity::Error => e.0 += 1,
                Severity::Warning => e.1 += 1,
                Severity::Note => {}
            }
        }
    }

    let spec = &a.spec;
    let line_text = |l: usize| map.line_text(l).to_string();
    let decisions = spec
        .decisions
        .iter()
        .enumerate()
        .map(|(i, d)| insight::decision_insight(i, d, spec, line_text))
        .collect();
    let machines = spec.machines.iter().enumerate().map(|(i, m)| insight::machine_insight(i, m)).collect();
    let outline = build_outline(spec, &a.diags, map.line_count());
    let tokens = build_tokens(&a, &map);

    ProseAnalysis {
        ok: counts.errors == 0,
        lang: match lang {
            Lang::En => "en",
            Lang::Ja => "ja",
        },
        diagnostics,
        counts,
        spec: serde_json::to_value(spec).unwrap_or(Value::Null),
        outline,
        decisions,
        machines,
        tokens,
        requirement_issues,
        suppressed: a.suppressed,
        stats: Stats {
            lines: a.src.line_count(),
            bytes: a.src.text.len(),
            elapsed_us: started.elapsed().as_micros() as u64,
            rubicon_version: RUBICON_VERSION,
            gate_lines: a.generated.text.lines().count(),
        },
    }
}

fn severity_str(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

fn convert_diag(d: &Diagnostic, map: &LineMap, lang: Lang) -> ProseDiagnostic {
    let rule = rubicon::rules::find(d.code);
    ProseDiagnostic {
        code: d.code,
        severity: severity_str(d.severity),
        message: d.message.clone(),
        range: map.range(d.line, d.col, d.end_col),
        family: d.code.chars().take(4).collect(),
        title: rule.map(|r| r.title(lang).to_string()).unwrap_or_default(),
        label: d.label.clone(),
        help: d.help.clone(),
        notes: d.notes.clone(),
        related: d
            .related
            .iter()
            .map(|r| Related { line: r.line, message: r.message.clone(), range: map.range(r.line, 0, 0) })
            .collect(),
        requirement: d.requirement.clone(),
    }
}

fn verification_str(v: Verification) -> &'static str {
    match v {
        Verification::Proved => "proved",
        Verification::Checked => "checked",
        Verification::Traced => "traced",
        Verification::None => "none",
    }
}

fn verdict_str(v: &Option<rubicon::ir::Verdict>) -> Option<String> {
    v.as_ref().map(|v| {
        serde_json::to_value(&v.status).ok().and_then(|x| x.as_str().map(str::to_string)).unwrap_or_default()
    })
}

/// 見出しの木に、要件・判定表・状態機械・シナリオを行位置で吊るしたアウトラインを作る。
fn build_outline(spec: &Spec, diags: &[Diagnostic], total_lines: usize) -> Vec<OutlineNode> {
    let count = |from: usize, to: usize, req: Option<&str>| {
        let mut e = 0;
        let mut w = 0;
        for d in diags {
            let inside = d.line >= from && d.line <= to;
            let mine = req.is_some_and(|r| d.requirement.as_deref() == Some(r));
            if inside || mine {
                match d.severity {
                    Severity::Error => e += 1,
                    Severity::Warning => w += 1,
                    Severity::Note => {}
                }
            }
        }
        (e, w)
    };

    // 各セクションの終端行 = 同じかより浅いレベルの次の見出しの直前
    let secs = &spec.sections;
    let sec_end: Vec<usize> = (0..secs.len())
        .map(|i| {
            secs.iter()
                .skip(i + 1)
                .find(|s| s.level <= secs[i].level)
                .map(|s| s.line.saturating_sub(1))
                .unwrap_or(total_lines)
        })
        .collect();

    // セクションに属さない葉ノード（行番号付き）
    let mut leaves: Vec<OutlineNode> = Vec::new();
    for r in &spec.requirements {
        let (e, w) = count(r.line, r.end_line, Some(&r.id));
        leaves.push(OutlineNode {
            kind: "requirement",
            name: r.id.clone(),
            detail: Some(r.title.clone().unwrap_or_else(|| truncate(&r.text, 60))),
            line: r.line,
            end_line: r.end_line,
            status: Some(verification_str(r.verification).to_string()),
            errors: e,
            warnings: w,
            children: Vec::new(),
        });
    }
    for d in &spec.decisions {
        let end = d.rows.last().map(|r| r.line).unwrap_or(d.line);
        let (e, w) = count(d.line, end, None);
        leaves.push(OutlineNode {
            kind: "decision",
            name: d.name.clone(),
            detail: Some(format!("{} → {}", d.inputs.len(), d.outputs.len())),
            line: d.line,
            end_line: end,
            status: verdict_str(&d.verdict),
            errors: e,
            warnings: w,
            children: Vec::new(),
        });
    }
    for m in &spec.machines {
        let end = m.transitions.iter().map(|t| t.line).max().unwrap_or(m.line);
        let (e, w) = count(m.line, end, None);
        leaves.push(OutlineNode {
            kind: "machine",
            name: m.name.clone(),
            detail: Some(format!("{} states", m.states.len())),
            line: m.line,
            end_line: end,
            status: verdict_str(&m.verdict),
            errors: e,
            warnings: w,
            children: Vec::new(),
        });
    }
    for s in &spec.scenarios {
        let (e, w) = count(s.line, s.line, None);
        leaves.push(OutlineNode {
            kind: "scenario",
            name: s.name.clone().unwrap_or_else(|| "scenario".to_string()),
            detail: s.requirement.clone(),
            line: s.line,
            end_line: s.line,
            status: None,
            errors: e,
            warnings: w,
            children: Vec::new(),
        });
    }
    leaves.sort_by_key(|n| n.line);

    // 葉を最も深い所属セクションへ振り分ける
    let mut buckets: Vec<Vec<OutlineNode>> = (0..secs.len()).map(|_| Vec::new()).collect();
    let mut top: Vec<OutlineNode> = Vec::new();
    for leaf in leaves {
        let owner = (0..secs.len()).rev().find(|&i| secs[i].line <= leaf.line && leaf.line <= sec_end[i]);
        match owner {
            Some(i) => buckets[i].push(leaf),
            None => top.push(leaf),
        }
    }

    // セクションを木にする（子セクションを後ろから親へ移す）
    let mut nodes: Vec<Option<OutlineNode>> = secs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (e, w) = count(s.line, sec_end[i], None);
            Some(OutlineNode {
                kind: "section",
                name: s.title.clone(),
                detail: None,
                line: s.line,
                end_line: sec_end[i],
                status: None,
                errors: e,
                warnings: w,
                children: std::mem::take(&mut buckets[i]),
            })
        })
        .collect();
    for i in (0..secs.len()).rev() {
        if let Some(p) = secs[i].parent
            && p < i
            && let Some(child) = nodes[i].take()
            && let Some(parent) = nodes[p].as_mut()
        {
            parent.children.push(child);
            parent.children.sort_by_key(|n| n.line);
        }
    }
    top.extend(nodes.into_iter().flatten());
    top.sort_by_key(|n| n.line);
    top
}

fn truncate(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn strength_str(s: Strength) -> &'static str {
    match s {
        Strength::Must => "must",
        Strength::MustNot => "must_not",
        Strength::Should => "should",
        Strength::ShouldNot => "should_not",
        Strength::May => "may",
    }
}

/// 規範語・要件 ID 定義・要件参照のトークンを作る（コードブロックは対象外）。
fn build_tokens(a: &Analysis, map: &LineMap) -> Vec<Token> {
    let mut out = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let prose: Vec<usize> = rubicon::lint::prose_lines(&a.doc).into_iter().map(|(l, _)| l).collect();
    let mut prose_set: Vec<usize> = prose;
    prose_set.sort_unstable();
    prose_set.dedup();
    for &line in &prose_set {
        let text = map.line_text(line);
        for (off, sentence) in rubicon::text::sentences(text) {
            for m in find_modals(sentence) {
                let from = map.byte_in_line16(line, off + m.start);
                let to = map.byte_in_line16(line, off + m.end);
                if to > from && seen.insert((from, to)) {
                    out.push(Token {
                        kind: "modal",
                        from,
                        to,
                        value: strength_str(m.strength).to_string(),
                        flag: m.rfc_upper,
                    });
                }
            }
        }
    }
    for r in &a.spec.requirements {
        if let Some((c, e)) = a.src.find_on_line(r.line, &r.id, 1) {
            let rg = map.range(r.line, c, e);
            if seen.insert((rg.from, rg.to)) {
                out.push(Token { kind: "req", from: rg.from, to: rg.to, value: r.id.clone(), flag: false });
            }
        }
    }
    for rf in a.spec.references.iter().filter(|r| r.kind == "requirement") {
        let mut from_col = 1;
        // 同じ行に同じ ID が複数あるときはすべて拾う
        while let Some((c, e)) = a.src.find_on_line(rf.line, &rf.target, from_col) {
            let rg = map.range(rf.line, c, e);
            if seen.insert((rg.from, rg.to)) {
                out.push(Token { kind: "ref", from: rg.from, to: rg.to, value: rf.target.clone(), flag: rf.resolved });
            }
            from_col = e;
        }
    }
    out.sort_by_key(|t| (t.from, t.to));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> ProseAnalysis {
        let dir = tempfile::tempdir().unwrap();
        analyze(text, Some("spec.md"), dir.path(), &ProseOptions::default())
    }

    #[test]
    fn 正しい仕様はエラーなしで証明まで通る() {
        let a = run(include_str!("../templates/checkout-ja.md"));
        assert_eq!(a.counts.errors, 0, "{:?}", a.diagnostics);
        assert_eq!(a.lang, "ja");
        assert_eq!(a.spec["metrics"]["coverage"], 100);
        assert_eq!(a.decisions.len(), 1);
        assert!(a.decisions[0].missing.is_empty());
        assert_eq!(a.machines[0].unreachable.len(), 0);
        assert!(a.tokens.iter().any(|t| t.kind == "modal" && t.value == "must_not"));
        assert!(a.tokens.iter().any(|t| t.kind == "req" && t.value == "PAY-001"));
        // アウトラインは見出しの木に要件と判定表がぶら下がる
        let root = &a.outline[0];
        assert_eq!(root.kind, "section");
        assert!(root.children.iter().any(|s| s.children.iter().any(|n| n.kind == "decision")));
    }

    #[test]
    fn 壊れた仕様の論理エラーを位置付きで報告する() {
        let text = include_str!("../templates/broken-en.md");
        let a = run(text);
        let codes: Vec<&str> = a.diagnostics.iter().map(|d| d.code).collect();
        for c in ["RB0501", "RB0502", "RB0701", "RB0603", "RB0601", "RB0602", "RB0201", "RB0202"] {
            assert!(codes.contains(&c), "{c} not in {codes:?}");
        }
        // 範囲は UTF-16 オフセットで、該当行の中に収まる
        let d = a.diagnostics.iter().find(|d| d.code == "RB0202").unwrap();
        let line_start: usize = text.lines().take(d.range.line - 1).map(|l| l.encode_utf16().count() + 1).sum();
        assert!(d.range.from >= line_start && d.range.to > d.range.from);
        assert_eq!(&text[d.range.from..d.range.to], "BILL-009");
        assert!(a.requirement_issues.contains_key("SUB-001"));
    }

    #[test]
    fn 欠落ケースをすべて列挙し挿入できる行を作る() {
        let a = run(include_str!("../templates/broken-en.md"));
        let d = &a.decisions[0];
        // Team は全域が欠落、Pro と Free は網羅済み
        assert_eq!(d.missing, vec![vec!["Team".to_string(), "-".to_string()]]);
        assert_eq!(d.missing_rows_markdown, vec!["| Team | - | → | TBD |".to_string()]);
        // Pro × 12 は 2 行に当てはまり、出力が食い違う
        assert_eq!(d.ambiguous_total, 1);
        assert_eq!(d.ambiguous[0].inputs, vec!["Pro".to_string(), "12".to_string()]);
        let m = &a.machines[0];
        assert_eq!(m.unreachable, vec!["Dormant".to_string()]);
        assert!(m.dead_ends.contains(&"Suspended".to_string()));
        assert_eq!(m.nondeterministic, vec![("Active".to_string(), "cancel".to_string())]);
    }

    #[test]
    fn 整数区間の隙間を結合して報告する() {
        let text = "---\nspec: gap\n---\n\n# Gap\n\n## Types\n\n- amount: 0..=100\n\n## Fee\n\n- **FEE-001** The fee MUST follow this table.\n\nDecision table: fee\n\n| amount | → | fee |\n|---|---|---|\n| 0..=9 | → | 0 |\n| 20..=29 | → | 1 |\n| 50 | → | 2 |\n";
        let a = run(text);
        let d = &a.decisions[0];
        let got: Vec<String> = d.missing.iter().map(|r| r[0].clone()).collect();
        assert_eq!(got, vec!["10..=19", "30..=49", "51..=100"]);
        assert_eq!(d.row_coverage, vec![1, 1, 1]);
    }

    #[test]
    fn 日本語の欠落行にはプレースホルダ未定を入れる() {
        let text = include_str!("../templates/broken-ja.md");
        let a = run(text);
        let d = &a.decisions[0];
        assert!(!d.missing_rows_markdown.is_empty());
        assert!(d.missing_rows_markdown[0].ends_with("| 未定 |"), "{:?}", d.missing_rows_markdown);
    }
}
