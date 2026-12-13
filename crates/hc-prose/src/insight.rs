//! rubicon の IR から、エディタが直接使える「洞察」を計算する。
//!
//! - 判定表: 入力空間を「どの行の境界でも振る舞いが変わらない最小区間」に分割し、
//!   全分割を評価して **欠けている入力の区間をすべて** 列挙する（rubicon の診断は反例を 1 つだけ示す）。
//!   欠落区間は隣接区間を結合し、そのまま Markdown の行として挿入できるセル文字列にする。
//! - 状態機械: 到達可能性・行き止まり・非決定的遷移を状態単位で求め、図の色分けに使う。

use rubicon::contract::{Domain, Value, resolve_domain};
use rubicon::diag::Lang;
use rubicon::ir::{Decision, Machine, Pattern, Spec};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// 全分割の評価をあきらめる組み合わせ数の上限（ブラウザ入力ごとの解析を数ミリ秒に保つ）
const MAX_PARTITIONS: usize = 50_000;
/// UI に返す欠落行・曖昧ケースの上限
const MAX_REPORTED: usize = 24;

#[derive(Debug, Serialize)]
pub struct DomainView {
    /// `enum` / `int` / `bool` / `str`
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AmbiguousCase {
    /// 入力列ごとの代表値（表示用）
    pub inputs: Vec<String>,
    /// 同時に当てはまる行の行番号
    pub rows: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct DecisionInsight {
    pub index: usize,
    pub name: String,
    /// 表の最初と最後のデータ行（行がなければ見出し行）
    pub first_row_line: usize,
    pub last_row_line: usize,
    /// バッククォート式など、静的に評価できないセルを含まないか
    pub evaluable: bool,
    pub domains: Vec<DomainView>,
    /// 評価した入力分割の数
    pub partitions: usize,
    /// 組み合わせが多すぎて全分割評価を省略したか
    pub truncated: bool,
    /// 欠けている入力（入力列ごとのセル文字列。隣接区間は結合済み）
    pub missing: Vec<Vec<String>>,
    pub missing_total: usize,
    /// 欠落を埋める Markdown の行（表の構造を再現できたときのみ）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_rows_markdown: Vec<String>,
    pub ambiguous: Vec<AmbiguousCase>,
    pub ambiguous_total: usize,
    /// 各行が単独で担当する分割の数（0 なら他の行に完全に隠れている）
    pub row_coverage: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct MachineInsight {
    pub index: usize,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial: Option<String>,
    /// 初期状態から到達できる状態（ident）
    pub reachable: Vec<String>,
    pub unreachable: Vec<String>,
    /// 終了状態でないのに出ていく遷移がない状態
    pub dead_ends: Vec<String>,
    /// 同じ状態・同じイベントで行き先が分かれる組（ガードなし）
    pub nondeterministic: Vec<(String, String)>,
    /// 初期状態からの最短距離（到達可能な状態のみ）
    pub depth: BTreeMap<String, usize>,
}

// ---------------------------------------------------------------------------
// 判定表
// ---------------------------------------------------------------------------

/// 1 列分の分割（代表値とセル表記の素材）。
#[derive(Debug, Clone)]
enum Part {
    Enum { label: String, ident: String },
    Bool(bool),
    Str(String),
    /// 両端を含む整数区間（`None` は無限）
    Int { lo: Option<i64>, hi: Option<i64> },
}

impl Part {
    fn value(&self) -> Value {
        match self {
            Part::Enum { label, ident } => Value::Enum { label: label.clone(), ident: ident.clone() },
            Part::Bool(b) => Value::Bool(*b),
            Part::Str(s) => Value::Str(s.clone()),
            Part::Int { lo, hi } => Value::Int(lo.or(*hi).unwrap_or(0)),
        }
    }

    fn label(&self) -> String {
        match self {
            Part::Enum { label, .. } => label.clone(),
            Part::Bool(b) => b.to_string(),
            Part::Str(s) => s.clone(),
            Part::Int { lo, hi } => interval_text(*lo, *hi),
        }
    }
}

fn interval_text(lo: Option<i64>, hi: Option<i64>) -> String {
    match (lo, hi) {
        (Some(a), Some(b)) if a == b => a.to_string(),
        (Some(a), Some(b)) => format!("{a}..={b}"),
        (Some(a), None) => format!(">= {a}"),
        (None, Some(b)) => format!("<= {b}"),
        (None, None) => "-".to_string(),
    }
}

/// 列の整数境界（`v` と `v+1` の切れ目）を集める。
fn collect_cuts(p: &Pattern, cuts: &mut BTreeSet<i64>, negative: &mut bool) {
    match p {
        Pattern::Int { value } => {
            cuts.insert(*value);
            cuts.insert(value.saturating_add(1));
            *negative |= *value < 0;
        }
        Pattern::Range { min, max } => {
            if let Some(a) = min {
                cuts.insert(*a);
                *negative |= *a < 0;
            }
            if let Some(b) = max {
                cuts.insert(b.saturating_add(1));
                *negative |= *b < 0;
            }
        }
        Pattern::Alt { of } => of.iter().for_each(|q| collect_cuts(q, cuts, negative)),
        _ => {}
    }
}

fn has_expr(p: &Pattern) -> bool {
    match p {
        Pattern::Expr { .. } => true,
        Pattern::Alt { of } => of.iter().any(has_expr),
        _ => false,
    }
}

fn collect_strs(p: &Pattern, out: &mut Vec<String>) {
    match p {
        Pattern::Str { value } if !out.contains(value) => out.push(value.clone()),
        Pattern::Alt { of } => of.iter().for_each(|q| collect_strs(q, out)),
        _ => {}
    }
}

/// 列の分割と、その列の定義域ビューを作る。
fn column_parts(d: &Decision, col: usize, spec: &Spec) -> (Vec<Part>, DomainView) {
    let ty = &d.inputs[col].ty;
    let domain = resolve_domain(ty, &spec.types);
    let cells = d.rows.iter().filter_map(|r| r.inputs.get(col)).map(|c| &c.pattern);
    match domain {
        Domain::Enum(vs) => (
            vs.iter().map(|v| Part::Enum { label: v.label.clone(), ident: v.ident.clone() }).collect(),
            DomainView { kind: "enum", values: vs.iter().map(|v| v.label.clone()).collect(), min: None, max: None },
        ),
        Domain::Bool => (
            vec![Part::Bool(true), Part::Bool(false)],
            DomainView { kind: "bool", values: vec!["true".into(), "false".into()], min: None, max: None },
        ),
        Domain::Str => {
            let mut vals = Vec::new();
            for p in cells {
                collect_strs(p, &mut vals);
            }
            (
                vals.iter().map(|s| Part::Str(s.clone())).collect(),
                DomainView { kind: "str", values: vals, min: None, max: None },
            )
        }
        Domain::Int { min, max } => {
            let mut cuts = BTreeSet::new();
            let mut negative = false;
            for p in cells {
                collect_cuts(p, &mut cuts, &mut negative);
            }
            // rubicon と同じく、定義域が宣言されておらず負の値も現れないなら 0 以上とみなす
            let lo = min.or(if negative { None } else { Some(0) });
            let hi = max;
            let mut parts = Vec::new();
            let mut start = lo;
            for c in cuts {
                if start.is_some_and(|s| c <= s) || hi.is_some_and(|h| c > h) {
                    continue;
                }
                parts.push(Part::Int { lo: start, hi: Some(c - 1) });
                start = Some(c);
            }
            parts.push(Part::Int { lo: start, hi });
            (parts, DomainView { kind: "int", values: Vec::new(), min: lo, max: hi })
        }
    }
}

/// 欠落タプルの 1 列分（単一分割・連続区間・全域）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Slot {
    One(usize),
    Run(usize, usize),
    All,
}

impl Slot {
    fn bounds(&self, n: usize) -> (usize, usize) {
        match self {
            Slot::One(i) => (*i, *i),
            Slot::Run(a, b) => (*a, *b),
            Slot::All => (0, n.saturating_sub(1)),
        }
    }
}

/// 列 `c` について、他の列が等しいタプル同士の隣接分割を結合する。
fn merge_column(tuples: Vec<Vec<Slot>>, c: usize, parts: &[Part]) -> Vec<Vec<Slot>> {
    let n = parts.len();
    let is_int = matches!(parts.first(), Some(Part::Int { .. }));
    let mut groups: BTreeMap<Vec<Slot>, Vec<(usize, usize)>> = BTreeMap::new();
    for t in tuples {
        let mut key = t.clone();
        key[c] = Slot::All;
        groups.entry(key).or_default().push(t[c].bounds(n));
    }
    let mut out = Vec::new();
    for (key, mut spans) in groups {
        spans.sort();
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (a, b) in spans {
            match merged.last_mut() {
                // 整数区間は隣接していれば結合、列挙値は全域を覆うときだけ `-` にまとめる
                Some(last) if is_int && a <= last.1 + 1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let covers_all = merged.len() == n || (merged.len() == 1 && merged[0] == (0, n - 1));
        if covers_all && n > 1 {
            let mut t = key.clone();
            t[c] = Slot::All;
            out.push(t);
            continue;
        }
        for (a, b) in merged {
            let mut t = key.clone();
            t[c] = if a == b { Slot::One(a) } else { Slot::Run(a, b) };
            out.push(t);
        }
    }
    out
}

fn slot_text(slot: &Slot, parts: &[Part]) -> String {
    match slot {
        Slot::All => "-".to_string(),
        Slot::One(i) => parts[*i].label(),
        Slot::Run(a, b) => match (&parts[*a], &parts[*b]) {
            (Part::Int { lo, .. }, Part::Int { hi, .. }) => interval_text(*lo, *hi),
            _ => (*a..=*b).map(|i| parts[i].label()).collect::<Vec<_>>().join(" | "),
        },
    }
}

fn placeholder(lang: Lang) -> &'static str {
    lang.t("TBD", "未定")
}

/// 表の最終行の構造（入力 → 矢印 → 出力）をなぞって、欠落ケースの Markdown 行を作る。
fn rows_markdown(source_line: &str, d: &Decision, missing: &[Vec<String>], lang: Lang) -> Vec<String> {
    let trimmed = source_line.trim();
    if !trimmed.starts_with('|') {
        return Vec::new();
    }
    let inner = trimmed.trim_start_matches('|').trim_end_matches('|');
    let cells: Vec<&str> = inner.split('|').map(str::trim).collect();
    let arrow = cells.iter().position(|c| matches!(*c, "→" | "->" | "=>" | "⇒"));
    let expected = d.inputs.len() + d.outputs.len() + usize::from(arrow.is_some());
    if cells.len() != expected || arrow.is_some_and(|a| a != d.inputs.len()) {
        return Vec::new();
    }
    let indent: String = source_line.chars().take_while(|c| c.is_whitespace()).collect();
    missing
        .iter()
        .map(|inputs| {
            let mut row: Vec<String> = inputs.clone();
            if let Some(a) = arrow {
                row.push(cells[a].to_string());
            }
            row.extend(std::iter::repeat_n(placeholder(lang).to_string(), d.outputs.len()));
            format!("{indent}| {} |", row.join(" | "))
        })
        .collect()
}

fn row_matches(values: &[Value], row: &rubicon::ir::DecisionRow) -> bool {
    row.inputs.len() == values.len()
        && values.iter().zip(&row.inputs).all(|(v, c)| v.matches_pattern(&c.pattern))
}

pub fn decision_insight(index: usize, d: &Decision, spec: &Spec, line_text: impl Fn(usize) -> String) -> DecisionInsight {
    let first_row_line = d.rows.first().map(|r| r.line).unwrap_or(d.line);
    let last_row_line = d.rows.last().map(|r| r.line).unwrap_or(d.line);
    let evaluable = !d.inputs.is_empty()
        && d.rows.iter().all(|r| r.inputs.iter().all(|c| !has_expr(&c.pattern)));
    let mut cols: Vec<(Vec<Part>, DomainView)> = (0..d.inputs.len()).map(|c| column_parts(d, c, spec)).collect();
    let domains: Vec<DomainView> = cols.iter_mut().map(|(_, v)| std::mem::replace(v, DomainView { kind: "", values: vec![], min: None, max: None })).collect();
    let parts: Vec<Vec<Part>> = cols.into_iter().map(|(p, _)| p).collect();

    let total = parts.iter().try_fold(1usize, |acc, p| acc.checked_mul(p.len().max(1))).unwrap_or(usize::MAX);
    let mut out = DecisionInsight {
        index,
        name: d.name.clone(),
        first_row_line,
        last_row_line,
        evaluable,
        domains,
        partitions: 0,
        truncated: false,
        missing: Vec::new(),
        missing_total: 0,
        missing_rows_markdown: Vec::new(),
        ambiguous: Vec::new(),
        ambiguous_total: 0,
        row_coverage: vec![0; d.rows.len()],
    };
    if !evaluable || parts.iter().any(Vec::is_empty) {
        return out;
    }
    if total > MAX_PARTITIONS {
        out.truncated = true;
        return out;
    }
    out.partitions = total;

    let first_match = d.policy == "first_match";
    let mut missing_tuples: Vec<Vec<Slot>> = Vec::new();
    let mut idx = vec![0usize; parts.len()];
    'odometer: loop {
        let values: Vec<Value> = idx.iter().enumerate().map(|(c, &i)| parts[c][i].value()).collect();
        let hits: Vec<usize> = d.rows.iter().enumerate().filter(|(_, r)| row_matches(&values, r)).map(|(i, _)| i).collect();
        match hits.as_slice() {
            [] => missing_tuples.push(idx.iter().map(|&i| Slot::One(i)).collect()),
            [only] => out.row_coverage[*only] += 1,
            [first, ..] if first_match => out.row_coverage[*first] += 1,
            many => {
                // 出力が同じ行どうしの重なりは無害（rubicon も矛盾として扱わない）
                let outs: Vec<Vec<&str>> = many.iter().map(|&i| d.rows[i].outputs.iter().map(|c| c.raw.trim()).collect()).collect();
                if outs.iter().all(|o| *o == outs[0]) {
                    out.row_coverage[many[0]] += 1;
                } else {
                    out.ambiguous_total += 1;
                    if out.ambiguous.len() < MAX_REPORTED {
                        out.ambiguous.push(AmbiguousCase {
                            inputs: values.iter().map(Value::display_label).collect(),
                            rows: many.iter().map(|&i| d.rows[i].line).collect(),
                        });
                    }
                }
            }
        }
        // 次の組み合わせへ（最後の列から繰り上げる）
        let mut c = parts.len();
        loop {
            if c == 0 {
                break 'odometer;
            }
            c -= 1;
            idx[c] += 1;
            if idx[c] < parts[c].len() {
                break;
            }
            idx[c] = 0;
        }
    }

    // 隣接区間・全域を結合して、人が書く行に近い形にする（2 周で十分に収束する）
    let mut merged = missing_tuples;
    for _ in 0..2 {
        for (c, col) in parts.iter().enumerate() {
            merged = merge_column(merged, c, col);
        }
    }
    merged.sort();
    merged.dedup();
    out.missing_total = merged.len();
    out.missing = merged
        .iter()
        .take(MAX_REPORTED)
        .map(|t| t.iter().enumerate().map(|(c, s)| slot_text(s, &parts[c])).collect())
        .collect();
    out.missing_rows_markdown = rows_markdown(&line_text(last_row_line), d, &out.missing, spec.meta.lang);
    out
}

// ---------------------------------------------------------------------------
// 状態機械
// ---------------------------------------------------------------------------

pub fn machine_insight(index: usize, m: &Machine) -> MachineInsight {
    let terminal: BTreeSet<&str> = m.terminal.iter().map(String::as_str).collect();
    let mut out_edges: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut by_event: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for t in &m.transitions {
        out_edges.entry(t.from.as_str()).or_default().push(t.to.as_str());
        if t.guard.is_none() {
            by_event.entry((t.from.as_str(), t.event_ident.as_str())).or_default().insert(t.to.as_str());
        }
    }
    let mut depth: BTreeMap<String, usize> = BTreeMap::new();
    if let Some(init) = &m.initial {
        let mut q = VecDeque::from([(init.as_str(), 0usize)]);
        depth.insert(init.clone(), 0);
        while let Some((s, d)) = q.pop_front() {
            for &n in out_edges.get(s).map(Vec::as_slice).unwrap_or(&[]) {
                if !depth.contains_key(n) {
                    depth.insert(n.to_string(), d + 1);
                    q.push_back((n, d + 1));
                }
            }
        }
    }
    let states: Vec<&str> = m.states.iter().map(|v| v.ident.as_str()).collect();
    let reachable: Vec<String> = states.iter().filter(|s| depth.contains_key(**s)).map(|s| s.to_string()).collect();
    let unreachable: Vec<String> = if m.initial.is_some() {
        states.iter().filter(|s| !depth.contains_key(**s)).map(|s| s.to_string()).collect()
    } else {
        Vec::new()
    };
    let dead_ends: Vec<String> = states
        .iter()
        .filter(|s| !terminal.contains(**s) && out_edges.get(**s).is_none_or(Vec::is_empty))
        .map(|s| s.to_string())
        .collect();
    let nondeterministic = by_event
        .into_iter()
        .filter(|(_, tos)| tos.len() > 1)
        .map(|((f, e), _)| (f.to_string(), e.to_string()))
        .collect();
    MachineInsight {
        index,
        name: m.name.clone(),
        initial: m.initial.clone(),
        reachable,
        unreachable,
        dead_ends,
        nondeterministic,
        depth,
    }
}
