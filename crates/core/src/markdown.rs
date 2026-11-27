//! エディタの色分けとプレビューのための Markdown 解析。
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Plain,
    HeadingMark,
    Heading(u8),
    Strong,
    Emphasis,
    Code,
    Fence,
    CodeBlock,
    LinkText,
    LinkUrl,
    ListMark,
    Quote,
    MetaDelim,
    MetaKey,
    MetaValue,
    Comment,
    Import,
    Rule,
    TablePipe,
    Mermaid,
}

/// 行をまたぐ状態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineState {
    #[default]
    Normal,
    Frontmatter,
    Fence { mermaid: bool, tilde: bool },
    Comment,
}

/// 行ごとの色分け。`states[i]` は i 行目の始まりの状態。
pub fn highlight_lines(lines: &[&str]) -> Vec<Vec<(Range<usize>, Tok)>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut state = LineState::Normal;
    for (i, line) in lines.iter().enumerate() {
        let (spans, next) = highlight_line(line, state, i == 0);
        out.push(spans);
        state = next;
    }
    out
}

pub fn highlight_line(line: &str, state: LineState, first: bool) -> (Vec<(Range<usize>, Tok)>, LineState) {
    let t = line.trim_start();
    let indent = line.len() - t.len();
    let all = 0..line.len();
    match state {
        LineState::Frontmatter => {
            if line.trim_end() == "---" {
                return (vec![(all, Tok::MetaDelim)], LineState::Normal);
            }
            if let Some(colon) = line.find(':')
                && !line.starts_with([' ', '\t', '-'])
            {
                return (vec![(0..colon + 1, Tok::MetaKey), (colon + 1..line.len(), Tok::MetaValue)], LineState::Frontmatter);
            }
            return (vec![(all, Tok::MetaValue)], LineState::Frontmatter);
        }
        LineState::Fence { mermaid, tilde } => {
            let closes = if tilde { t.starts_with("~~~") } else { t.starts_with("```") };
            if closes {
                return (vec![(all, Tok::Fence)], LineState::Normal);
            }
            return (vec![(all, if mermaid { Tok::Mermaid } else { Tok::CodeBlock })], state);
        }
        LineState::Comment => {
            if let Some(p) = line.find("-->") {
                let mut v = vec![(0..p + 3, Tok::Comment)];
                v.extend(inline(line, p + 3));
                return (v, LineState::Normal);
            }
            return (vec![(all, Tok::Comment)], LineState::Comment);
        }
        LineState::Normal => {}
    }
    if first && line.trim_end() == "---" {
        return (vec![(all, Tok::MetaDelim)], LineState::Frontmatter);
    }
    if t.starts_with("```") || t.starts_with("~~~") {
        let mermaid = t[3..].trim().starts_with("mermaid");
        return (vec![(all, Tok::Fence)], LineState::Fence { mermaid, tilde: t.starts_with("~~~") });
    }
    if t.starts_with("<!--") {
        if let Some(p) = line.find("-->") {
            return (vec![(0..p + 3, Tok::Comment)], LineState::Normal);
        }
        return (vec![(all, Tok::Comment)], LineState::Comment);
    }
    if let Some(level) = heading_level(t) {
        let mark_end = indent + level as usize;
        return (vec![(0..mark_end, Tok::HeadingMark), (mark_end..line.len(), Tok::Heading(level))], LineState::Normal);
    }
    let tt = t.trim_end();
    if tt.len() >= 3 && (tt.chars().all(|c| c == '-') || tt.chars().all(|c| c == '*') || tt.chars().all(|c| c == '_')) {
        return (vec![(all, Tok::Rule)], LineState::Normal);
    }
    let mut spans = Vec::new();
    let mut start = indent;
    if t.starts_with('>') {
        let end = indent + 1;
        spans.push((0..end, Tok::ListMark));
        let rest: Vec<(Range<usize>, Tok)> = inline(line, end).into_iter().map(|(r, k)| (r, if k == Tok::Plain { Tok::Quote } else { k })).collect();
        spans.extend(rest);
        return (spans, LineState::Normal);
    }
    if let Some(m) = list_marker(t) {
        spans.push((indent..indent + m, Tok::ListMark));
        start = indent + m;
    }
    if t.starts_with('|') {
        let mut v = Vec::new();
        let mut last = 0;
        for (i, c) in line.char_indices() {
            if c == '|' {
                if i > last {
                    v.extend(inline(&line[..i], last));
                }
                v.push((i..i + 1, Tok::TablePipe));
                last = i + 1;
            }
        }
        if last < line.len() {
            v.extend(inline(line, last));
        }
        return (v, LineState::Normal);
    }
    if start > 0 && spans.is_empty() {
        spans.push((0..start, Tok::Plain));
    }
    spans.extend(inline(line, start));
    (spans, LineState::Normal)
}

fn heading_level(t: &str) -> Option<u8> {
    let n = t.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&n) && (t.len() == n || t.as_bytes()[n] == b' ')).then_some(n as u8)
}

fn list_marker(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        // チェックボックス
        if t[2..].starts_with("[ ] ") || t[2..].starts_with("[x] ") {
            return Some(6);
        }
        return Some(2);
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && b.len() > digits + 1 && matches!(b[digits], b'.' | b')') && b[digits + 1] == b' ' {
        return Some(digits + 2);
    }
    None
}

/// 行の中の装飾。`from` から行末までを読む。
fn inline(line: &str, from: usize) -> Vec<(Range<usize>, Tok)> {
    let s = line.as_bytes();
    let mut out: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut i = from;
    let mut plain_start = from;
    let flush = |out: &mut Vec<(Range<usize>, Tok)>, a: usize, b: usize| {
        if b > a {
            out.push((a..b, Tok::Plain));
        }
    };
    while i < s.len() {
        let c = s[i];
        let found: Option<(usize, Vec<(Range<usize>, Tok)>)> = match c {
            b'`' => line[i + 1..].find('`').map(|p| {
                let end = i + 1 + p + 1;
                (end, vec![(i..end, Tok::Code)])
            }),
            b'*' | b'_' if i + 1 < s.len() && s[i + 1] == c => {
                let pat = if c == b'*' { "**" } else { "__" };
                line[i + 2..].find(pat).filter(|p| *p > 0).map(|p| {
                    let end = i + 2 + p + 2;
                    (end, vec![(i..end, Tok::Strong)])
                })
            }
            b'*' | b'_' => {
                let prev_word = i > 0 && (s[i - 1] as char).is_alphanumeric();
                let next_space = i + 1 >= s.len() || s[i + 1] == b' ';
                if prev_word || next_space {
                    None
                } else {
                    line[i + 1..].find(c as char).filter(|p| *p > 0).map(|p| {
                        let end = i + 1 + p + 1;
                        (end, vec![(i..end, Tok::Emphasis)])
                    })
                }
            }
            b'[' => {
                let close = line[i..].find("](").map(|p| i + p);
                close.and_then(|cl| {
                    line[cl + 2..].find(')').map(|p| {
                        let end = cl + 2 + p + 1;
                        (end, vec![(i..cl + 1, Tok::LinkText), (cl + 1..end, Tok::LinkUrl)])
                    })
                })
            }
            b'@' if i == 0 || s[i - 1] == b' ' => {
                let end = line[i..].find(char::is_whitespace).map_or(line.len(), |p| i + p);
                let word = &line[i + 1..end];
                (word.contains('/') || word.ends_with(".md")).then(|| (end, vec![(i..end, Tok::Import)]))
            }
            _ => None,
        };
        match found {
            Some((end, spans)) => {
                flush(&mut out, plain_start, i);
                out.extend(spans);
                i = end;
                plain_start = end;
            }
            None => {
                i += line[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    flush(&mut out, plain_start, s.len());
    out
}

// ---------- プレビュー ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub strong: bool,
    pub emphasis: bool,
    pub code: bool,
    pub link: Option<String>,
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading { level: u8, spans: Vec<Span> },
    Paragraph(Vec<Span>),
    List { ordered: bool, items: Vec<ListItem> },
    Code { lang: String, text: String },
    Mermaid(String),
    Quote(Vec<Block>),
    Table { header: Vec<Vec<Span>>, rows: Vec<Vec<Vec<Span>>> },
    Rule,
    Meta(Vec<(String, String)>),
    Html(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

pub fn blocks(text: &str) -> Vec<Block> {
    let fm = crate::frontmatter::parse(text);
    let mut out = Vec::new();
    if fm.present && !fm.fields.is_empty() {
        out.push(Block::Meta(fm.fields.into_iter().collect()));
    }
    let body = &text[fm.body_start..];
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let events: Vec<Event> = Parser::new_ext(body, opts).collect();
    let mut i = 0;
    out.extend(parse_blocks(&events, &mut i, None));
    out
}

#[derive(Default, Clone, Copy)]
struct Style {
    strong: bool,
    emphasis: bool,
    strike: bool,
}

fn parse_blocks(ev: &[Event], i: &mut usize, until: Option<TagEnd>) -> Vec<Block> {
    let mut out = Vec::new();
    while *i < ev.len() {
        let e = &ev[*i];
        *i += 1;
        match e {
            Event::End(end) if Some(*end) == until => return out,
            Event::Start(Tag::Heading { level, .. }) => {
                let spans = parse_inlines(ev, i, TagEnd::Heading(*level));
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                out.push(Block::Heading { level, spans });
            }
            Event::Start(Tag::Paragraph) => out.push(Block::Paragraph(parse_inlines(ev, i, TagEnd::Paragraph))),
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let mut text = String::new();
                while *i < ev.len() {
                    match &ev[*i] {
                        Event::Text(t) => text.push_str(t),
                        Event::End(TagEnd::CodeBlock) => {
                            *i += 1;
                            break;
                        }
                        _ => {}
                    }
                    *i += 1;
                }
                let is_flow = lang == "mermaid" && {
                    let head = text.trim_start().split_whitespace().next().unwrap_or("");
                    head == "flowchart" || head == "graph"
                };
                if is_flow {
                    out.push(Block::Mermaid(text));
                } else {
                    out.push(Block::Code { lang, text: text.trim_end_matches('\n').to_string() });
                }
            }
            Event::Start(Tag::BlockQuote(_)) => out.push(Block::Quote(parse_blocks(ev, i, Some(TagEnd::BlockQuote(None))))),
            Event::Start(Tag::List(first)) => {
                let ordered = first.is_some();
                let mut items = Vec::new();
                while *i < ev.len() {
                    match &ev[*i] {
                        Event::Start(Tag::Item) => {
                            *i += 1;
                            let mut checked = None;
                            if let Some(Event::TaskListMarker(c)) = ev.get(*i) {
                                checked = Some(*c);
                                *i += 1;
                            }
                            let blocks = parse_item(ev, i);
                            items.push(ListItem { checked, blocks });
                        }
                        Event::End(TagEnd::List(_)) => {
                            *i += 1;
                            break;
                        }
                        _ => *i += 1,
                    }
                }
                out.push(Block::List { ordered, items });
            }
            Event::Start(Tag::Table(_)) => {
                let mut header = Vec::new();
                let mut rows = Vec::new();
                let mut row: Vec<Vec<Span>> = Vec::new();
                let mut in_head = false;
                while *i < ev.len() {
                    match &ev[*i] {
                        Event::Start(Tag::TableHead) => {
                            in_head = true;
                            *i += 1;
                        }
                        Event::End(TagEnd::TableHead) => {
                            in_head = false;
                            header = std::mem::take(&mut row);
                            *i += 1;
                        }
                        Event::Start(Tag::TableCell) => {
                            *i += 1;
                            row.push(parse_inlines(ev, i, TagEnd::TableCell));
                        }
                        Event::End(TagEnd::TableRow) => {
                            if !in_head {
                                rows.push(std::mem::take(&mut row));
                            }
                            *i += 1;
                        }
                        Event::End(TagEnd::Table) => {
                            *i += 1;
                            break;
                        }
                        _ => *i += 1,
                    }
                }
                out.push(Block::Table { header, rows });
            }
            Event::Rule => out.push(Block::Rule),
            Event::Html(h) => {
                let t = h.trim();
                if !t.starts_with("<!--") && !t.is_empty() {
                    out.push(Block::Html(t.to_string()));
                }
            }
            Event::Text(t) => out.push(Block::Paragraph(vec![plain(t)])),
            _ => {}
        }
    }
    out
}

/// リストの項目。緩いリストは段落を含み、詰まったリストは文字が直に来る。
fn parse_item(ev: &[Event], i: &mut usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut style = Style::default();
    let mut link: Option<String> = None;
    while *i < ev.len() {
        match &ev[*i] {
            Event::End(TagEnd::Item) => {
                *i += 1;
                break;
            }
            Event::Start(Tag::Paragraph | Tag::List(_) | Tag::CodeBlock(_) | Tag::BlockQuote(_) | Tag::Heading { .. } | Tag::Table(_)) => {
                if !spans.is_empty() {
                    blocks.push(Block::Paragraph(std::mem::take(&mut spans)));
                }
                // 1 つのブロックだけ読む
                let start = *i;
                let mut depth = 0;
                let mut end = start;
                for (k, e) in ev.iter().enumerate().skip(start) {
                    match e {
                        Event::Start(_) => depth += 1,
                        Event::End(_) => {
                            depth -= 1;
                            if depth == 0 {
                                end = k + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let mut j = 0;
                blocks.extend(parse_blocks(&ev[start..end], &mut j, None));
                *i = end;
            }
            e => {
                *i += 1;
                apply_inline(e, &mut spans, &mut style, &mut link);
            }
        }
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
    blocks
}

fn plain(t: &str) -> Span {
    Span { text: t.to_string(), strong: false, emphasis: false, code: false, link: None, strike: false }
}

fn apply_inline(e: &Event, spans: &mut Vec<Span>, style: &mut Style, link: &mut Option<String>) {
    let span = |text: &str, code: bool, style: &Style, link: &Option<String>| Span {
        text: text.to_string(),
        strong: style.strong,
        emphasis: style.emphasis,
        code,
        link: link.clone(),
        strike: style.strike,
    };
    match e {
        Event::Text(t) => spans.push(span(t, false, style, link)),
        Event::Code(t) => spans.push(span(t, true, style, link)),
        Event::SoftBreak => spans.push(span(" ", false, style, link)),
        Event::HardBreak => spans.push(span("\n", false, style, link)),
        Event::Start(Tag::Strong) => style.strong = true,
        Event::End(TagEnd::Strong) => style.strong = false,
        Event::Start(Tag::Emphasis) => style.emphasis = true,
        Event::End(TagEnd::Emphasis) => style.emphasis = false,
        Event::Start(Tag::Strikethrough) => style.strike = true,
        Event::End(TagEnd::Strikethrough) => style.strike = false,
        Event::Start(Tag::Link { dest_url, .. }) => *link = Some(dest_url.to_string()),
        Event::End(TagEnd::Link) => *link = None,
        Event::InlineHtml(h) if h.trim() == "<br>" || h.trim() == "<br/>" => spans.push(span("\n", false, style, link)),
        _ => {}
    }
}

fn parse_inlines(ev: &[Event], i: &mut usize, end: TagEnd) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut style = Style::default();
    let mut link = None;
    while *i < ev.len() {
        let e = &ev[*i];
        *i += 1;
        if let Event::End(t) = e
            && *t == end
        {
            break;
        }
        apply_inline(e, &mut spans, &mut style, &mut link);
    }
    spans
}

/// 見出しの一覧（目次）。行番号は 0 始まり。
pub fn outline(text: &str) -> Vec<(u8, String, usize)> {
    let mut out = Vec::new();
    let mut state = LineState::Normal;
    for (i, line) in text.lines().enumerate() {
        let (_, next) = highlight_line(line, state, i == 0);
        if state == LineState::Normal
            && let Some(level) = heading_level(line.trim_start())
        {
            out.push((level, line.trim_start()[level as usize..].trim().to_string(), i));
        }
        state = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(line: &str) -> Vec<(String, Tok)> {
        highlight_line(line, LineState::Normal, false).0.into_iter().map(|(r, t)| (line[r].to_string(), t)).collect()
    }

    #[test]
    fn highlights_inline_marks() {
        let t = toks("- **bold** and `code` [x](y.md) @docs/a.md");
        assert!(t.contains(&("- ".into(), Tok::ListMark)));
        assert!(t.contains(&("**bold**".into(), Tok::Strong)));
        assert!(t.contains(&("`code`".into(), Tok::Code)));
        assert!(t.contains(&("[x]".into(), Tok::LinkText)));
        assert!(t.contains(&("(y.md)".into(), Tok::LinkUrl)));
        assert!(t.contains(&("@docs/a.md".into(), Tok::Import)));
        assert_eq!(toks("## Title")[0], ("##".into(), Tok::HeadingMark));
        assert_eq!(toks("snake_case_word")[0].1, Tok::Plain);
    }

    #[test]
    fn tracks_frontmatter_fences_and_comments_across_lines() {
        let lines = ["---", "name: x", "---", "```mermaid", "a-->b", "```", "<!-- c", "d -->", "# h"];
        let h = highlight_lines(&lines);
        assert_eq!(h[1][0].1, Tok::MetaKey);
        assert_eq!(h[4][0].1, Tok::Mermaid);
        assert_eq!(h[5][0].1, Tok::Fence);
        assert_eq!(h[7][0].1, Tok::Comment);
        assert_eq!(h[8][1].1, Tok::Heading(1));
    }

    #[test]
    fn builds_preview_blocks() {
        let t = "---\nname: s\n---\n# T\n\nPara **b**.\n\n- [x] done\n- todo\n\n```mermaid\nflowchart TD\na-->b\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
        let b = blocks(t);
        assert!(matches!(&b[0], Block::Meta(m) if m[0].0 == "name"));
        assert!(matches!(&b[1], Block::Heading { level: 1, .. }));
        assert!(matches!(&b[2], Block::Paragraph(s) if s.iter().any(|x| x.strong)));
        assert!(matches!(&b[3], Block::List { items, .. } if items[0].checked == Some(true) && items.len() == 2));
        assert!(matches!(&b[4], Block::Mermaid(_)));
        assert!(matches!(&b[5], Block::Table { header, rows } if header.len() == 2 && rows.len() == 1));
        let o = outline("# A\n```\n# not\n```\n## B");
        assert_eq!(o, vec![(1, "A".into(), 0), (2, "B".into(), 4)]);
    }
}
