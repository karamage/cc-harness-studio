//! 構文木（AST）からエディタ用のアウトラインと、決定表グリッド編集用の構造化ビューを抽出する。
//! 構文エラーがあってもパーサは部分的な AST を返すため、アウトラインは常に表示できる。

use crate::offsets::{OffsetMap, Range};
use meta_lang::diag::Span;
use meta_lang::syntax::ast::*;
use serde::Serialize;

/// アウトライン（ドキュメントシンボル）ノード。
#[derive(Debug, Clone, Serialize)]
pub struct OutlineNode {
    pub kind: &'static str,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// ブロック全体の範囲
    pub range: Range,
    /// 名前部分の範囲（ジャンプ先・ハイライト用）
    pub selection: Range,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OutlineNode>,
}

/// 決定表 1 つ分のグリッド編集用ビュー。
#[derive(Debug, Clone, Serialize)]
pub struct DecisionTableView {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    /// (パラメータ名, 型のソース表記)
    pub params: Vec<(String, String)>,
    pub ret_ty: String,
    pub policy: &'static str,
    pub header: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_header: Option<String>,
    /// ヘッダ行の先頭から最終行の末尾までの範囲（グリッド編集時にこの範囲を置換する）
    pub table_range: Range,
    /// 決定表のヘッダ行のインデント
    pub indent: String,
    /// 各行のセル（入力セル群, 出力セル）と行範囲
    pub rows: Vec<DecisionRowView>,
    pub range: Range,
    pub bound: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecisionRowView {
    pub inputs: Vec<String>,
    pub output: String,
    pub range: Range,
    pub line: usize,
}

pub struct Extracted {
    pub outline: Vec<OutlineNode>,
    pub tables: Vec<DecisionTableView>,
}

pub fn extract(file: &File, text: &str, map: &OffsetMap) -> Extracted {
    let mut cx = Cx { text, map, tables: Vec::new() };
    let mut outline = Vec::new();
    for item in &file.items {
        match item {
            Item::Include(path, span) => {
                outline.push(cx.node("include", path.value.clone(), None, *span, path.span))
            }
            Item::Let(l) => outline.push(cx.let_node(l)),
            Item::Type(t) => outline.push(cx.type_node(t)),
            Item::Fn(f) => outline.push(cx.fn_node(f)),
            Item::Law(l) => outline.push(cx.law_node(l)),
            Item::Spec(s) => outline.push(cx.spec_node(s)),
        }
    }
    Extracted { outline, tables: cx.tables }
}

struct Cx<'a> {
    text: &'a str,
    map: &'a OffsetMap,
    tables: Vec<DecisionTableView>,
}

impl Cx<'_> {
    fn node(
        &self,
        kind: &'static str,
        name: String,
        detail: Option<String>,
        span: Span,
        sel: Span,
    ) -> OutlineNode {
        OutlineNode {
            kind,
            name,
            detail,
            range: self.map.range(span),
            selection: self.map.range(sel),
            children: Vec::new(),
        }
    }

    fn slice(&self, span: Span) -> &str {
        let s = span.start.min(self.text.len());
        let e = span.end.min(self.text.len()).max(s);
        self.text.get(s..e).unwrap_or("")
    }

    fn let_node(&self, l: &Let) -> OutlineNode {
        self.node("let", l.name.name.clone(), None, l.span, l.name.span)
    }

    fn type_node(&self, t: &TypeDecl) -> OutlineNode {
        // `type X = ...` の右辺をそのまま詳細として表示（長すぎる場合は省略）
        let src = self.slice(t.span);
        let detail = src.split_once('=').map(|(_, rhs)| compact(rhs, 60)).filter(|s| !s.is_empty());
        self.node("type", t.name.name.clone(), detail, t.span, t.name.span)
    }

    fn fn_node(&self, f: &FnDecl) -> OutlineNode {
        let params =
            f.params.iter().map(|p| compact(self.slice(p.span), 40)).collect::<Vec<_>>().join(", ");
        self.node("fn", f.name.name.clone(), Some(format!("({params})")), f.span, f.name.span)
    }

    fn law_node(&self, l: &LawDecl) -> OutlineNode {
        self.node(
            "law",
            l.name.name.clone(),
            l.title.as_ref().map(|t| t.value.clone()),
            l.span,
            l.name.span,
        )
    }

    fn spec_node(&mut self, s: &Spec) -> OutlineNode {
        let mut node = self.node("spec", s.name.clone(), None, s.span, s.name_span);
        for si in &s.items {
            let child = match si {
                SpecItem::Tier(id, span) => {
                    node.detail = Some(format!("tier {}", id.name));
                    let _ = span;
                    None
                }
                SpecItem::Base(_, _) | SpecItem::Protect(_, _) => None,
                SpecItem::Let(l) => Some(self.let_node(l)),
                SpecItem::Type(t) => Some(self.type_node(t)),
                SpecItem::Fn(f) => Some(self.fn_node(f)),
                SpecItem::Law(l) => Some(self.law_node(l)),
                SpecItem::Decision(d) => Some(self.decision_node(d, None)),
                SpecItem::Machine(m) => Some(self.machine_node(m)),
                SpecItem::Adr(a) => Some(self.node(
                    "adr",
                    a.id.name.clone(),
                    Some(a.title.value.clone()),
                    a.span,
                    a.id.span,
                )),
                SpecItem::Component(c) => Some(self.node(
                    "component",
                    c.id.name.clone(),
                    c.title.as_ref().map(|t| t.value.clone()),
                    c.span,
                    c.id.span,
                )),
                SpecItem::Waive(w) => Some(self.node(
                    "waive",
                    w.target.value.clone(),
                    Some(compact(&w.reason.value, 60)),
                    w.span,
                    w.target.span,
                )),
                SpecItem::Req(r) => Some(self.req_node(r)),
                SpecItem::Check(c) => {
                    Some(self.node("check", compact(self.slice(c.span), 48), None, c.span, c.span))
                }
            };
            if let Some(c) = child {
                node.children.push(c);
            }
        }
        node
    }

    fn req_node(&mut self, r: &Req) -> OutlineNode {
        let name =
            r.id.as_ref()
                .map(|i| i.name.clone())
                .or_else(|| r.title.as_ref().map(|t| t.value.clone()))
                .unwrap_or_else(|| "req".into());
        let sel = r.id.as_ref().map(|i| i.span).unwrap_or(r.span);
        let detail = if r.id.is_some() { r.title.as_ref().map(|t| t.value.clone()) } else { None };
        let mut node = self.node("req", name, detail, r.span, sel);
        let req_id = r.id.as_ref().map(|i| i.name.clone());
        for item in &r.items {
            match item {
                ReqItem::Law(l) => node.children.push(self.law_node(l)),
                ReqItem::Decision(d) => node.children.push(self.decision_node(d, req_id.clone())),
                ReqItem::Machine(m) => node.children.push(self.machine_node(m)),
                ReqItem::Check(c) => node.children.push(self.node(
                    "check",
                    compact(self.slice(c.span), 48),
                    None,
                    c.span,
                    c.span,
                )),
                ReqItem::Doc(_, _) | ReqItem::Trace(_, _) => {}
            }
        }
        node
    }

    fn machine_node(&self, m: &MachineDecl) -> OutlineNode {
        let mut node = self.node(
            "machine",
            m.name.name.clone(),
            Some(format!("{} fields · {} actions", m.state.len(), m.actions.len())),
            m.span,
            m.name.span,
        );
        for f in &m.state {
            node.children.push(self.node(
                "field",
                f.name.name.clone(),
                Some(compact(self.slice(f.span).split_once(':').map(|(_, t)| t).unwrap_or(""), 40)),
                f.span,
                f.name.span,
            ));
        }
        for i in &m.invariants {
            node.children.push(self.node(
                "invariant",
                i.name.name.clone(),
                None,
                i.span,
                i.name.span,
            ));
        }
        for p in &m.properties {
            node.children.push(self.node(
                "property",
                p.name.name.clone(),
                None,
                p.span,
                p.name.span,
            ));
        }
        for r in &m.reachables {
            node.children.push(self.node(
                "reachable",
                r.name.name.clone(),
                None,
                r.span,
                r.name.span,
            ));
        }
        for t in &m.transitions {
            node.children.push(self.node(
                "transition",
                t.name.name.clone(),
                None,
                t.span,
                t.name.span,
            ));
        }
        for a in &m.actions {
            let params =
                a.params.iter().map(|p| p.name.name.clone()).collect::<Vec<_>>().join(", ");
            node.children.push(self.node(
                "action",
                a.name.name.clone(),
                Some(format!("({params})")),
                a.span,
                a.name.span,
            ));
        }
        node
    }

    fn decision_node(&mut self, d: &DecisionDecl, req_id: Option<String>) -> OutlineNode {
        let params: Vec<(String, String)> = d
            .params
            .iter()
            .map(|p| {
                let src = self.slice(p.span);
                let ty = src.split_once(':').map(|(_, t)| compact(t, 80)).unwrap_or_default();
                (p.name.name.clone(), ty)
            })
            .collect();
        let ret_ty = {
            // `-> Ret {` の Ret 部分を宣言ヘッダから拾う
            let head = self.slice(d.span);
            let head = head.split('{').next().unwrap_or("");
            head.rsplit_once("->").map(|(_, r)| compact(r, 60)).unwrap_or_default()
        };
        let detail = format!(
            "({}) -> {} · {} rows",
            params.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "),
            ret_ty,
            d.rows.len()
        );
        let node = self.node("decision", d.name.name.clone(), Some(detail), d.span, d.name.span);

        // グリッド編集用：ヘッダ行〜最終行の範囲を行単位で確定させる
        if let Some(first) = d.header.first() {
            let header_line = self.map.line_index(first.span.start);
            let last_line = d
                .rows
                .last()
                .map(|r| self.map.line_index(r.span.end.saturating_sub(1).max(r.span.start)))
                .unwrap_or(header_line);
            let start = self.map.line_start(header_line);
            let end = self.map.line_end(last_line);
            let header_text = &self.text[start..self.map.line_end(header_line)];
            let indent: String =
                header_text.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let rows = d
                .rows
                .iter()
                .map(|r| {
                    let li = self.map.line_index(r.span.start);
                    let ls = self.map.line_start(li);
                    let le = self.map.line_end(li);
                    let (inputs, output) = split_row(&self.text[ls..le]);
                    DecisionRowView {
                        inputs,
                        output,
                        range: self.map.byte_range(ls, le),
                        line: li + 1,
                    }
                })
                .collect();
            self.tables.push(DecisionTableView {
                name: d.name.name.clone(),
                req_id,
                doc: d.doc.as_ref().map(|s| s.value.clone()),
                params,
                ret_ty,
                policy: match d.policy {
                    DecisionPolicy::Disjoint => "disjoint",
                    DecisionPolicy::FirstMatch => "first_match",
                },
                header: d.header.iter().map(|h| h.name.clone()).collect(),
                out_header: d.out_header.as_ref().map(|h| h.name.clone()),
                table_range: self.map.byte_range(start, end),
                indent,
                rows,
                range: self.map.range(d.span),
                bound: d.bind.is_some(),
            });
        }
        node
    }
}

/// 決定表の 1 行 `| a | b | -> | out |` を (入力セル群, 出力セル) に分割する。
/// 括弧・文字列・正規表現リテラル内の `|`（`(Free | Pro)` など）では分割しない。
pub fn split_row(line: &str) -> (Vec<String>, String) {
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut prev = '\0';
    let trimmed = line.trim();
    // 行末コメントを除去
    let body = strip_comment(trimmed);
    for ch in body.chars() {
        if in_str {
            cur.push(ch);
            if ch == '"' && prev != '\\' {
                in_str = false;
            }
        } else {
            match ch {
                '"' => {
                    in_str = true;
                    cur.push(ch);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(ch);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(ch);
                }
                '|' if depth <= 0 => {
                    cells.push(cur.trim().to_string());
                    cur.clear();
                }
                _ => cur.push(ch),
            }
        }
        prev = ch;
    }
    if !cur.trim().is_empty() {
        cells.push(cur.trim().to_string());
    }
    // 先頭の `|` 前の空セルを捨てる
    if cells.first().is_some_and(|c| c.is_empty()) {
        cells.remove(0);
    }
    match cells.iter().position(|c| c == "->") {
        Some(arrow) => {
            let inputs = cells[..arrow].to_vec();
            let output = cells[arrow + 1..].join(" | ");
            (inputs, output)
        }
        None => (cells, String::new()),
    }
}

fn strip_comment(s: &str) -> &str {
    let mut in_str = false;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_str = !in_str,
            b'/' if !in_str && bytes.get(i + 1) == Some(&b'/') => return s[..i].trim_end(),
            _ => {}
        }
        i += 1;
    }
    s
}

/// 改行・連続空白を詰めて、長すぎる場合は末尾を省略する。
pub fn compact(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let joined = joined.trim_end_matches('{').trim().to_string();
    if joined.chars().count() > max {
        let cut: String = joined.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 決定表の行を括弧内のパイプを無視して分割する() {
        let (inp, out) = split_row("  | (Free | Pro) | 0..=999 | -> | \"a|b\" |  // note");
        assert_eq!(inp, vec!["(Free | Pro)", "0..=999"]);
        assert_eq!(out, "\"a|b\"");
    }

    #[test]
    fn 圧縮表示は長い文字列を省略する() {
        assert_eq!(compact("  a\n   b  ", 10), "a b");
        assert_eq!(compact("abcdefghijkl", 5), "abcd…");
    }
}
