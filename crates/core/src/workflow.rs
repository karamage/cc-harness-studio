//! ワークフローの形式。Markdown の中の mermaid `flowchart` を図の正本にする。
//! GitHub でもそのまま描かれ、AI もそのまま読めるので、専用の形式を発明しない。
//!
//! - ノードの形がハーネスでの役割を表す（`[[ ]]` はスキル、`(( ))` はエージェントなど）
//! - 手で動かした位置は `%% @layout id:x,y` のコメントに残す。mermaid は `%%` を無視する
//! - ノードごとの指示は図の後ろの `## <id> · <label>` の節に書く
use crate::frontmatter;
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// 開始と終了 `([ ])`
    Terminal,
    /// 1 回の指示 `[ ]`
    Step,
    /// 分岐 `{ }`
    Decision,
    /// スキルの呼び出し `[[ ]]`
    Skill,
    /// サブエージェント `(( ))`
    Agent,
    /// 文脈の読み込み `[( )]`
    Context,
    /// 繰り返し `{{ }}`
    Loop,
    /// 人の確認 `> ]`
    Human,
}

impl NodeKind {
    pub const ALL: [NodeKind; 8] = [
        NodeKind::Terminal,
        NodeKind::Step,
        NodeKind::Decision,
        NodeKind::Skill,
        NodeKind::Agent,
        NodeKind::Context,
        NodeKind::Loop,
        NodeKind::Human,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NodeKind::Terminal => "開始 / 終了",
            NodeKind::Step => "ステップ",
            NodeKind::Decision => "判定",
            NodeKind::Skill => "スキル",
            NodeKind::Agent => "エージェント",
            NodeKind::Context => "文脈",
            NodeKind::Loop => "ループ",
            NodeKind::Human => "人の確認",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            NodeKind::Terminal => "terminal",
            NodeKind::Step => "step",
            NodeKind::Decision => "decision",
            NodeKind::Skill => "skill",
            NodeKind::Agent => "agent",
            NodeKind::Context => "context",
            NodeKind::Loop => "loop",
            NodeKind::Human => "human",
        }
    }

    pub fn from_slug(s: &str) -> Option<NodeKind> {
        NodeKind::ALL.into_iter().find(|k| k.slug() == s)
    }

    fn brackets(self) -> (&'static str, &'static str) {
        match self {
            NodeKind::Terminal => ("([", "])"),
            NodeKind::Step => ("[", "]"),
            NodeKind::Decision => ("{", "}"),
            NodeKind::Skill => ("[[", "]]"),
            NodeKind::Agent => ("((", "))"),
            NodeKind::Context => ("[(", ")]"),
            NodeKind::Loop => ("{{", "}}"),
            NodeKind::Human => (">", "]"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeStyle {
    #[default]
    Solid,
    Dotted,
    Thick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    #[default]
    TD,
    LR,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    /// ノードの節に書く指示
    #[serde(default)]
    pub body: String,
    /// 手で置いた位置。None なら自動で並べる
    #[serde(default)]
    pub pos: Option<(f32, f32)>,
}

impl Node {
    /// スキルやエージェントのノードが指す名前。`skill: name` や `/name` の形も受け付ける。
    pub fn reference(&self) -> Option<String> {
        if !matches!(self.kind, NodeKind::Skill | NodeKind::Agent) {
            return None;
        }
        let l = self.label.trim();
        let l = l
            .strip_prefix("skill:")
            .or_else(|| l.strip_prefix("agent:"))
            .or_else(|| l.strip_prefix("Skill:"))
            .or_else(|| l.strip_prefix("Agent:"))
            .unwrap_or(l)
            .trim()
            .trim_start_matches('/');
        let name: String = l.split_whitespace().next()?.to_string();
        (!name.is_empty()).then_some(name)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub style: EdgeStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub name: String,
    pub description: String,
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Workflow {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// 使われていない id を作る。
    pub fn fresh_id(&self, base: &str) -> String {
        let base: String = base
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>()
            .trim_matches('_')
            .to_string();
        let base = if base.is_empty() { "node".to_string() } else { base };
        if self.node(&base).is_none() {
            return base;
        }
        (2..).map(|i| format!("{base}{i}")).find(|id| self.node(id).is_none()).unwrap()
    }

    pub fn remove_node(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.from != id && e.to != id);
    }

    /// 同じ向きの辺がまだなく、自分自身へでもなければつなぐ。
    pub fn connect(&mut self, from: &str, to: &str) -> bool {
        if from == to || self.edges.iter().any(|e| e.from == from && e.to == to) {
            return false;
        }
        self.edges.push(Edge { from: from.into(), to: to.into(), label: String::new(), style: EdgeStyle::Solid });
        true
    }

    /// 前に戻る辺があるか。自律的なループを持つかどうかの目安。
    pub fn has_cycle(&self) -> bool {
        crate::layout::back_edges(self).iter().any(|b| *b)
    }
}

/// Markdown の中で見つけたワークフロー。
#[derive(Clone, Debug, PartialEq)]
pub struct Located {
    pub workflow: Workflow,
    /// mermaid のコードブロックの中身の範囲（` ``` ` の行は含まない）
    pub block: Range<usize>,
}

/// 文書に flowchart があるか。スキャンで使う軽い判定。
pub fn has_flowchart(text: &str) -> bool {
    find_block(text).is_some()
}

/// 最初の mermaid flowchart のコードブロックを探す。中身の範囲を返す。
fn find_block(text: &str) -> Option<Range<usize>> {
    let mut offset = 0;
    let mut in_block: Option<usize> = None;
    let mut is_flow = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        match in_block {
            None => {
                if t.starts_with("```mermaid") || t.starts_with("~~~mermaid") {
                    in_block = Some(offset + line.len());
                    is_flow = false;
                }
            }
            Some(start) => {
                if t.starts_with("```") || t.starts_with("~~~") {
                    if is_flow {
                        return Some(start..offset);
                    }
                    in_block = None;
                } else if !is_flow && !t.is_empty() && !t.starts_with("%%") {
                    let head = t.split_whitespace().next().unwrap_or("");
                    if head == "flowchart" || head == "graph" {
                        is_flow = true;
                    } else {
                        in_block = None;
                        // この図は flowchart ではないので、閉じるまで読み飛ばす
                        is_flow = false;
                    }
                }
            }
        }
        offset += line.len();
    }
    None
}

pub fn parse(text: &str) -> Option<Located> {
    let block = find_block(text)?;
    let mut wf = parse_mermaid(&text[block.clone()]);
    let fm = frontmatter::parse(text);
    let body = &text[fm.body_start..];
    wf.name = fm
        .fields
        .get("name")
        .cloned()
        .or_else(|| frontmatter::first_heading(body))
        .unwrap_or_default();
    wf.description = fm.fields.get("description").cloned().unwrap_or_default();
    // ノードの節を読む。閉じの ``` の行は飛ばす
    let tail = &text[block.end..];
    let after_fence = tail.find('\n').map_or("", |p| &tail[p + 1..]);
    for (id, content) in sections(after_fence) {
        if let Some(n) = wf.node_mut(&id) {
            n.body = content.trim().to_string();
        }
    }
    Some(Located { workflow: wf, block })
}

/// `## id · label` の節を (id, 本文) で返す。
fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_fence = false;
    for line in text.split_inclusive('\n') {
        let t = line.trim_end();
        if t.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some(h) = t.strip_prefix("## ") {
            out.push((heading_id(h), String::new()));
            continue;
        }
        if let Some(last) = out.last_mut() {
            last.1.push_str(line);
        }
    }
    out
}

fn heading_id(h: &str) -> String {
    let h = h.trim().trim_matches('`');
    h.split(|c: char| c.is_whitespace() || c == '·' || c == ':' || c == '`')
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn parse_mermaid(src: &str) -> Workflow {
    let mut wf = Workflow::default();
    let mut layout: Vec<(String, (f32, f32))> = Vec::new();
    let mut seen_header = false;
    for raw in src.lines() {
        let line = raw.trim().trim_end_matches(';').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("%%") {
            if let Some(l) = rest.trim().strip_prefix("@layout") {
                layout.extend(parse_layout(l));
            }
            continue;
        }
        if !seen_header {
            let mut words = line.split_whitespace();
            if matches!(words.next(), Some("flowchart" | "graph")) {
                seen_header = true;
                wf.direction = match words.next() {
                    Some("LR" | "RL") => Direction::LR,
                    _ => Direction::TD,
                };
                continue;
            }
        }
        let first = line.split_whitespace().next().unwrap_or("");
        if matches!(
            first,
            "classDef" | "class" | "style" | "linkStyle" | "click" | "subgraph" | "end" | "direction"
        ) {
            continue;
        }
        parse_statement(line, &mut wf);
    }
    for (id, pos) in layout {
        if let Some(n) = wf.node_mut(&id) {
            n.pos = Some(pos);
        }
    }
    wf
}

fn parse_layout(s: &str) -> Vec<(String, (f32, f32))> {
    s.split_whitespace()
        .filter_map(|part| {
            let (id, xy) = part.rsplit_once(':')?;
            let (x, y) = xy.split_once(',')?;
            Some((id.to_string(), (x.parse().ok()?, y.parse().ok()?)))
        })
        .collect()
}

struct Cursor<'a> {
    s: &'a str,
    i: usize,
}

impl Cursor<'_> {
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }
    fn skip_ws(&mut self) {
        while let Some(c) = self.rest().chars().next() {
            if c.is_whitespace() {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
    }
    fn eat(&mut self, p: &str) -> bool {
        if self.rest().starts_with(p) {
            self.i += p.len();
            true
        } else {
            false
        }
    }
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }
}

fn parse_statement(line: &str, wf: &mut Workflow) {
    let mut c = Cursor { s: line, i: 0 };
    let mut prev: Vec<String> = Vec::new();
    let mut pending: Option<(String, EdgeStyle)> = None;
    loop {
        c.skip_ws();
        if c.done() {
            break;
        }
        // ノードの並び（`a & b`）
        let mut group: Vec<String> = Vec::new();
        loop {
            c.skip_ws();
            let Some(id) = parse_node_ref(&mut c, wf) else { break };
            group.push(id);
            c.skip_ws();
            if !c.eat("&") {
                break;
            }
        }
        if group.is_empty() {
            return;
        }
        if let Some((label, style)) = pending.take() {
            for from in &prev {
                for to in &group {
                    wf.edges.push(Edge { from: from.clone(), to: to.clone(), label: label.clone(), style });
                }
            }
        }
        prev = group;
        c.skip_ws();
        match parse_edge(&mut c) {
            Some(e) => pending = Some(e),
            None => break,
        }
    }
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn parse_node_ref(c: &mut Cursor, wf: &mut Workflow) -> Option<String> {
    let start = c.i;
    let chars: Vec<(usize, char)> = c.rest().char_indices().collect();
    let mut end = 0;
    for (k, &(off, ch)) in chars.iter().enumerate() {
        let ok = is_id_char(ch)
            || (ch == '-' && chars.get(k + 1).is_some_and(|(_, n)| is_id_char(*n)) && end > 0);
        if !ok {
            break;
        }
        end = off + ch.len_utf8();
    }
    if end == 0 {
        return None;
    }
    let id = c.s[start..start + end].to_string();
    c.i = start + end;
    let shape = parse_shape(c);
    match wf.node_mut(&id) {
        Some(n) => {
            if let Some((kind, label)) = shape {
                n.kind = kind;
                n.label = label;
            }
        }
        None => {
            let (kind, label) = shape.unwrap_or((NodeKind::Step, id.clone()));
            wf.nodes.push(Node { id: id.clone(), kind, label, body: String::new(), pos: None });
        }
    }
    Some(id)
}

fn parse_shape(c: &mut Cursor) -> Option<(NodeKind, String)> {
    // 長い開き括弧から順に試す
    const SHAPES: [(&str, &str, NodeKind); 11] = [
        ("([", "])", NodeKind::Terminal),
        ("[[", "]]", NodeKind::Skill),
        ("[(", ")]", NodeKind::Context),
        ("((", "))", NodeKind::Agent),
        ("{{", "}}", NodeKind::Loop),
        ("[/", "/]", NodeKind::Step),
        ("[\\", "\\]", NodeKind::Step),
        ("[", "]", NodeKind::Step),
        ("(", ")", NodeKind::Step),
        ("{", "}", NodeKind::Decision),
        (">", "]", NodeKind::Human),
    ];
    for (open, close, kind) in SHAPES {
        if !c.rest().starts_with(open) {
            continue;
        }
        // `-->` の `>` と区別する。`>` は id の直後にあるときだけ図形
        let body_start = c.i + open.len();
        let rest = &c.s[body_start..];
        let close_at = if rest.starts_with('"') {
            rest[1..].find('"').map(|q| 1 + q + 1).and_then(|after| rest[after..].find(close).map(|p| after + p))
        } else {
            rest.find(close)
        }?;
        let label = clean_label(&rest[..close_at]);
        c.i = body_start + close_at + close.len();
        return Some((kind, label));
    }
    None
}

fn clean_label(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(s);
    s.replace("<br/>", " ").replace("<br>", " ").replace("#quot;", "\"").trim().to_string()
}

/// 辺を読む。`-->`、`---`、`-.->`、`==>`、`-->|label|`、`-- label -->` の形。
fn parse_edge(c: &mut Cursor) -> Option<(String, EdgeStyle)> {
    let rest = c.rest();
    let start = rest.chars().next()?;
    if !matches!(start, '-' | '=' | '.' | '~') {
        return None;
    }
    // 途中に文字を挟む形 `-- text -->`
    for (open, closes, style) in [
        ("-- ", ["-->", "---"], EdgeStyle::Solid),
        ("== ", ["==>", "==="], EdgeStyle::Thick),
        ("-. ", [".->", ".-"], EdgeStyle::Dotted),
    ] {
        if rest.starts_with(open) {
            let after = &rest[open.len()..];
            for close in closes {
                if let Some(p) = after.find(close) {
                    let label = clean_label(&after[..p]);
                    c.i += open.len() + p + close.len();
                    return Some((label, style));
                }
            }
        }
    }
    let token_len = rest
        .char_indices()
        .take_while(|(_, ch)| matches!(ch, '-' | '=' | '.' | '>' | '~' | 'x' | 'o' | '<'))
        .map(|(i, ch)| i + ch.len_utf8())
        .last()?;
    // `-->o` の o が次の id の頭文字の場合は辺に含めない
    let mut token = &rest[..token_len];
    while token.ends_with(['x', 'o']) && token.len() > 2 {
        let next = rest[token.len()..].chars().next();
        if next.is_some_and(is_id_char) || next.is_none() {
            token = &token[..token.len() - 1];
        } else {
            break;
        }
    }
    if token.len() < 2 {
        return None;
    }
    let style = if token.contains('=') {
        EdgeStyle::Thick
    } else if token.contains('.') {
        EdgeStyle::Dotted
    } else {
        EdgeStyle::Solid
    };
    c.i += token.len();
    c.skip_ws();
    let mut label = String::new();
    if c.rest().starts_with('|') {
        let r = &c.rest()[1..];
        if let Some(p) = r.find('|') {
            label = clean_label(&r[..p]);
            c.i += 1 + p + 1;
        }
    }
    Some((label, style))
}

/// mermaid の文字列にする。
pub fn to_mermaid(wf: &Workflow) -> String {
    let mut out = String::new();
    out.push_str(match wf.direction {
        Direction::TD => "flowchart TD\n",
        Direction::LR => "flowchart LR\n",
    });
    let placed: Vec<String> = wf
        .nodes
        .iter()
        .filter_map(|n| n.pos.map(|(x, y)| format!("{}:{},{}", n.id, x.round(), y.round())))
        .collect();
    if !placed.is_empty() {
        out.push_str(&format!("  %% @layout {}\n", placed.join(" ")));
    }
    for n in &wf.nodes {
        let (open, close) = n.kind.brackets();
        out.push_str(&format!("  {}{open}{}{close}\n", n.id, quote_label(&n.label)));
    }
    for e in &wf.edges {
        let arrow = match e.style {
            EdgeStyle::Solid => "-->",
            EdgeStyle::Dotted => "-.->",
            EdgeStyle::Thick => "==>",
        };
        if e.label.is_empty() {
            out.push_str(&format!("  {} {arrow} {}\n", e.from, e.to));
        } else {
            out.push_str(&format!("  {} {arrow}|{}| {}\n", e.from, quote_label(&e.label), e.to));
        }
    }
    out
}

fn quote_label(s: &str) -> String {
    let needs = s.chars().any(|c| "[](){}|<>\"#;&".contains(c));
    if needs { format!("\"{}\"", s.replace('"', "#quot;")) } else { s.to_string() }
}

/// 元の文書の図とノードの節を書き換える。それ以外の文章はそのまま残す。
pub fn write_back(original: &str, wf: &Workflow) -> String {
    let Some(loc) = parse(original) else { return new_document(wf) };
    let mut head = original[..loc.block.start].to_string();
    head = update_frontmatter(&head, "name", &wf.name, &loc.workflow.name);
    head = update_frontmatter(&head, "description", &wf.description, &loc.workflow.description);
    let tail = &original[loc.block.end..];
    // 閉じの ``` の行
    let fence_end = tail.find('\n').map_or(tail.len(), |p| p + 1);
    let fence = &tail[..fence_end];
    let after = &tail[fence_end..];

    // 図の後ろを、ノードの節とそれ以外に分ける
    let mut before_nodes = String::new();
    let mut others: Vec<String> = Vec::new();
    let mut current: Option<(bool, String)> = None;
    let mut in_fence = false;
    let flush = |current: &mut Option<(bool, String)>, others: &mut Vec<String>| {
        if let Some((is_node, text)) = current.take()
            && !is_node
        {
            others.push(text);
        }
    };
    for line in after.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        }
        if !in_fence && let Some(h) = line.trim_end().strip_prefix("## ") {
            flush(&mut current, &mut others);
            let id = heading_id(h);
            let is_node = wf.node(&id).is_some() || loc.workflow.node(&id).is_some();
            current = Some((is_node, line.to_string()));
            continue;
        }
        match &mut current {
            Some((_, text)) => text.push_str(line),
            None => before_nodes.push_str(line),
        }
    }
    flush(&mut current, &mut others);

    let mut out = head;
    out.push_str(&to_mermaid(wf));
    out.push_str(fence);
    out.push_str(&before_nodes);
    let node_sections = node_sections(wf);
    if !node_sections.is_empty() {
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&node_sections);
    }
    for o in others {
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&o);
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn node_sections(wf: &Workflow) -> String {
    let mut out = String::new();
    for n in wf.nodes.iter().filter(|n| !n.body.trim().is_empty()) {
        out.push_str(&format!("## {} · {}\n\n{}\n\n", n.id, n.label, n.body.trim()));
    }
    out.trim_end().to_string() + if out.is_empty() { "" } else { "\n" }
}

fn update_frontmatter(head: &str, key: &str, new: &str, old: &str) -> String {
    if new == old {
        return head.to_string();
    }
    let fm = frontmatter::parse(head);
    if !fm.present {
        if key == "name" && !new.is_empty() {
            // frontmatter が無ければ名前の見出しを書き換える
            if let Some(h) = frontmatter::first_heading(head) {
                return head.replacen(&format!("# {h}"), &format!("# {new}"), 1);
            }
        }
        return head.to_string();
    }
    let value = frontmatter::quote_if_needed(new);
    let mut lines: Vec<String> = head.lines().map(String::from).collect();
    let prefix = format!("{key}:");
    if let Some(i) = (1..fm.end_line).find(|&i| lines[i].starts_with(&prefix)) {
        // 続きの行（複数行の値）を消す
        let mut j = i + 1;
        while j < fm.end_line && lines[j].starts_with([' ', '\t']) {
            j += 1;
        }
        lines.splice(i..j, [format!("{key}: {value}")]);
    } else {
        lines.insert(fm.end_line, format!("{key}: {value}"));
    }
    let mut s = lines.join("\n");
    if head.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 新しいワークフローの文書。
pub fn new_document(wf: &Workflow) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("name: {}\n", frontmatter::quote_if_needed(&wf.name)));
    out.push_str(&format!("description: {}\n", frontmatter::quote_if_needed(&wf.description)));
    out.push_str("---\n\n");
    out.push_str(&format!("# {}\n\n", wf.name));
    if !wf.description.is_empty() {
        out.push_str(&format!("{}\n\n", wf.description));
    }
    out.push_str("```mermaid\n");
    out.push_str(&to_mermaid(wf));
    out.push_str("```\n");
    let sections = node_sections(wf);
    if !sections.is_empty() {
        out.push('\n');
        out.push_str(&sections);
    }
    out
}

/// 新規作成の雛形。
pub fn starter(name: &str) -> Workflow {
    let node = |id: &str, kind, label: &str, body: &str| Node {
        id: id.into(),
        kind,
        label: label.into(),
        body: body.into(),
        pos: None,
    };
    let edge = |f: &str, t: &str, l: &str| Edge { from: f.into(), to: t.into(), label: l.into(), style: EdgeStyle::Solid };
    Workflow {
        name: name.into(),
        description: "目的と、いつ使うかを一文で書く".into(),
        direction: Direction::TD,
        nodes: vec![
            node("start", NodeKind::Terminal, "依頼を受け取る", ""),
            node("load", NodeKind::Context, "AGENTS.md を読む", "作業の前に AGENTS.md と関連する規約を読み込む。"),
            node("work", NodeKind::Step, "作業する", "依頼を小さな単位に分け、1 つずつ進める。"),
            node("verify", NodeKind::Decision, "検証は通った?", "テストと lint を実行し、結果で分岐する。"),
            node("done", NodeKind::Terminal, "完了を報告", ""),
        ],
        edges: vec![
            edge("start", "load", ""),
            edge("load", "work", ""),
            edge("work", "verify", ""),
            edge("verify", "done", "yes"),
            edge("verify", "work", "no"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"---
name: pr-loop
description: レビューして直すループ
---

# PR Loop

前書き。

```mermaid
flowchart TD
  %% @layout start:10,20 review:30,40
  start([PRを受け取る])
  ctx[(AGENTS.md)]
  review[差分をレビュー]
  judge{重大な指摘?}
  fix[[skill: fix-findings]]
  rev((reviewer))
  gate>人が承認]
  again{{3回まで}}
  start --> ctx --> review --> judge
  judge -->|yes| fix --> review
  judge -- no --> gate
  gate -.-> done([完了])
  a & b ==> again
```

## review · 差分をレビュー

差分を読む。

## Notes

その他のメモ。
"#;

    #[test]
    fn parses_shapes_edges_layout_and_sections() {
        let loc = parse(DOC).unwrap();
        let wf = &loc.workflow;
        assert_eq!(wf.name, "pr-loop");
        assert_eq!(wf.description, "レビューして直すループ");
        let kind = |id: &str| wf.node(id).unwrap().kind;
        assert_eq!(kind("start"), NodeKind::Terminal);
        assert_eq!(kind("ctx"), NodeKind::Context);
        assert_eq!(kind("review"), NodeKind::Step);
        assert_eq!(kind("judge"), NodeKind::Decision);
        assert_eq!(kind("fix"), NodeKind::Skill);
        assert_eq!(kind("rev"), NodeKind::Agent);
        assert_eq!(kind("gate"), NodeKind::Human);
        assert_eq!(kind("again"), NodeKind::Loop);
        assert_eq!(kind("done"), NodeKind::Terminal);
        assert_eq!(wf.node("fix").unwrap().reference().as_deref(), Some("fix-findings"));
        assert_eq!(wf.node("start").unwrap().pos, Some((10., 20.)));
        assert_eq!(wf.node("review").unwrap().body, "差分を読む。");
        let has = |f: &str, t: &str, l: &str| wf.edges.iter().any(|e| e.from == f && e.to == t && e.label == l);
        assert!(has("start", "ctx", ""));
        assert!(has("ctx", "review", ""));
        assert!(has("judge", "fix", "yes"));
        assert!(has("fix", "review", ""));
        assert!(has("judge", "gate", "no"));
        assert!(has("gate", "done", ""));
        assert!(has("a", "again", "") && has("b", "again", ""));
        assert_eq!(wf.edges.iter().find(|e| e.to == "done").unwrap().style, EdgeStyle::Dotted);
        assert_eq!(wf.edges.iter().find(|e| e.to == "again").unwrap().style, EdgeStyle::Thick);
        assert!(wf.has_cycle());
    }

    #[test]
    fn round_trips_without_losing_prose() {
        let loc = parse(DOC).unwrap();
        let mut wf = loc.workflow.clone();
        wf.node_mut("judge").unwrap().pos = Some((100., 200.));
        wf.node_mut("fix").unwrap().body = "指摘を直す。".into();
        wf.name = "pr-loop-2".into();
        let out = write_back(DOC, &wf);
        assert!(out.contains("前書き。"));
        assert!(out.contains("## Notes\n\nその他のメモ。"));
        assert!(out.contains("name: pr-loop-2"));
        assert!(out.contains("## fix · skill: fix-findings\n\n指摘を直す。"));
        let again = parse(&out).unwrap().workflow;
        assert_eq!(again.nodes.len(), wf.nodes.len());
        assert_eq!(again.edges.len(), wf.edges.len());
        assert_eq!(again.node("judge").unwrap().pos, Some((100., 200.)));
        assert_eq!(again.node("fix").unwrap().body, "指摘を直す。");
        assert_eq!(again.node("review").unwrap().body, "差分を読む。");
        // 2 回書き戻しても同じになる
        assert_eq!(write_back(&out, &again), out);
    }

    #[test]
    fn quotes_labels_with_special_characters() {
        let mut wf = starter("x");
        wf.nodes[0].label = "a (b) | c".into();
        let m = to_mermaid(&wf);
        assert!(m.contains("start([\"a (b) | c\"])"));
        let back = parse_mermaid(&m);
        assert_eq!(back.nodes[0].label, "a (b) | c");
    }

    #[test]
    fn ignores_non_flowchart_mermaid_and_finds_later_flowchart() {
        let t = "```mermaid\nsequenceDiagram\nA->>B: hi\n```\n\n```mermaid\ngraph LR\na-->b\n```\n";
        let wf = parse(t).unwrap().workflow;
        assert_eq!(wf.direction, Direction::LR);
        assert_eq!(wf.edges.len(), 1);
        assert!(!has_flowchart("```mermaid\nsequenceDiagram\n```"));
    }

    #[test]
    fn new_document_parses_back() {
        let wf = starter("demo");
        let doc = new_document(&wf);
        let back = parse(&doc).unwrap().workflow;
        assert_eq!(back.name, "demo");
        assert_eq!(back.nodes.len(), 5);
        assert_eq!(back.node("verify").unwrap().body, "テストと lint を実行し、結果で分岐する。");
        assert_eq!(wf.fresh_id("work"), "work2");
        assert_eq!(wf.fresh_id("新しい"), "node");
    }

    #[test]
    fn hyphenated_ids_and_trailing_o_ids() {
        let wf = parse_mermaid("flowchart TD\nfix-it --> open\nopen-->ok");
        assert!(wf.node("fix-it").is_some());
        assert!(wf.edges.iter().any(|e| e.from == "fix-it" && e.to == "open"));
        assert!(wf.edges.iter().any(|e| e.from == "open" && e.to == "ok"));
    }
}
