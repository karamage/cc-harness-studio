//! Markdown のプレビュー。mermaid の flowchart は図として描く。
use crate::flow::{bezier, paint_edge};
use crate::theme;
use crate::ui;
use gpui::{
    AnyElement, Bounds, FontWeight, Hsla, Pixels, Point, SharedString, StyledText, TextRun, canvas,
    div, font, point, prelude::*, px,
};
use hc_core::layout::{back_edges, layout_workflow, node_size};
use hc_core::markdown::{Block, Span, blocks};
use hc_core::workflow::{Direction, Workflow, parse_mermaid};

pub fn render(text: &str, width: f32) -> impl IntoElement {
    let bs = blocks(text);
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .text_size(px(14.))
        .line_height(px(23.))
        .text_color(theme::md_plain())
        .children(bs.into_iter().map(|b| block(b, width)))
}

fn spans_text(spans: &[Span], base: Hsla) -> AnyElement {
    spans_text_in(spans, base, theme::UI_FONT)
}

fn spans_text_in(spans: &[Span], base: Hsla, family: &'static str) -> AnyElement {
    let mut text = String::new();
    let mut runs = Vec::new();
    for s in spans {
        if s.text.is_empty() {
            continue;
        }
        text.push_str(&s.text);
        let mut f = font(if s.code { theme::MONO } else { family });
        if s.strong {
            f.weight = FontWeight::BOLD;
        }
        if s.emphasis {
            f.style = gpui::FontStyle::Italic;
        }
        let color: Hsla = if s.link.is_some() {
            theme::md_link().into()
        } else if s.code {
            theme::md_code().into()
        } else if s.strong {
            theme::md_strong().into()
        } else {
            base
        };
        runs.push(TextRun {
            len: s.text.len(),
            font: f,
            color,
            background_color: s.code.then(|| theme::alpha(theme::bone(), 0.06)),
            underline: s.link.as_ref().map(|_| gpui::UnderlineStyle { color: Some(theme::alpha(theme::md_link(), 0.4)), thickness: px(1.), wavy: false }),
            strikethrough: s.strike.then(|| gpui::StrikethroughStyle { color: Some(theme::smoke().into()), thickness: px(1.) }),
        });
    }
    div().child(StyledText::new(SharedString::from(text)).with_runs(runs)).into_any_element()
}

fn block(b: Block, width: f32) -> AnyElement {
    match b {
        Block::Heading { level, spans } => {
            let (size, top) = match level {
                1 => (30.0, 6.0),
                2 => (21.0, 14.0),
                3 => (16.5, 8.0),
                _ => (14.5, 4.0),
            };
            let el = div().pt(px(top)).text_size(px(size)).line_height(px(size * 1.3)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone());
            let el = if level == 1 { el.text_size(px(26.)).line_height(px(34.)) } else { el };
            let el = el.child(spans_text_in(&spans, theme::bone().into(), theme::UI_FONT));
            if level == 2 {
                div().flex().flex_col().gap(px(8.)).child(el).child(ui::divider()).into_any_element()
            } else {
                el.into_any_element()
            }
        }
        Block::Paragraph(spans) => spans_text(&spans, theme::md_plain().into()),
        Block::List { ordered, items } => div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(items.into_iter().enumerate().map(|(i, item)| {
                let marker: AnyElement = match item.checked {
                    Some(c) => div()
                        .mt(px(5.))
                        .size(px(13.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if c { theme::signal() } else { theme::hairline_strong() })
                        .bg(if c { theme::signal() } else { theme::ink() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.))
                        .text_color(theme::ink())
                        .child(if c { "✓" } else { "" })
                        .into_any_element(),
                    None if ordered => div().w(px(18.)).text_color(theme::md_list()).font_family(theme::MONO).text_size(px(12.5)).child(format!("{}.", i + 1)).into_any_element(),
                    None => div().mt(px(9.)).size(px(5.)).rounded_full().bg(theme::md_list()).into_any_element(),
                };
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().flex_none().w(px(18.)).flex().justify_center().child(marker))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).children(item.blocks.into_iter().map(|b| block(b, width - 28.0))))
            }))
            .into_any_element(),
        Block::Code { lang, text } => div()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(theme::ink2())
            .border_1()
            .border_color(theme::hairline())
            .overflow_hidden()
            .when(!lang.is_empty(), |d| {
                d.child(div().px(px(14.)).pt(px(8.)).text_size(px(10.5)).font_family(theme::MONO).text_color(theme::smoke()).child(lang))
            })
            .child(div().px(px(14.)).py(px(10.)).font_family(theme::MONO).text_size(px(12.5)).line_height(px(20.)).text_color(theme::md_codeblock()).child(text))
            .into_any_element(),
        Block::Mermaid(src) => {
            let wf = parse_mermaid(&src);
            div()
                .rounded(px(12.))
                .bg(theme::ink2())
                .border_1()
                .border_color(theme::hairline())
                .p(px(16.))
                .child(mini_flow(&wf, (width - 34.0).max(200.0), 460.0))
                .into_any_element()
        }
        Block::Quote(inner) => div()
            .flex()
            .gap(px(12.))
            .child(div().flex_none().w(px(2.)).rounded(px(1.)).bg(theme::md_list()))
            .child(div().flex_1().flex().flex_col().gap(px(8.)).text_color(theme::md_quote()).children(inner.into_iter().map(|b| block(b, width - 20.0))))
            .into_any_element(),
        Block::Table { header, rows } => {
            let cols = header.len().max(1);
            let cell = |spans: &Vec<Span>, head: bool| {
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(10.))
                    .py(px(6.))
                    .when(head, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()))
                    .child(spans_text(spans, if head { theme::bone().into() } else { theme::md_plain().into() }))
            };
            div()
                .flex()
                .flex_col()
                .rounded(px(10.))
                .border_1()
                .border_color(theme::hairline())
                .overflow_hidden()
                .text_size(px(13.))
                .child(div().flex().bg(theme::ink3()).children(header.iter().map(|h| cell(h, true))))
                .children(rows.iter().map(|r| {
                    div()
                        .flex()
                        .border_t_1()
                        .border_color(theme::hairline())
                        .children((0..cols).map(|i| cell(r.get(i).unwrap_or(&Vec::new()), false)))
                }))
                .into_any_element()
        }
        Block::Rule => ui::divider().into_any_element(),
        Block::Meta(fields) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(theme::alpha(theme::kind_color(hc_core::model::Kind::Agent), 0.06))
            .border_1()
            .border_color(theme::alpha(theme::kind_color(hc_core::model::Kind::Agent), 0.18))
            .children(fields.into_iter().map(|(k, v)| {
                div()
                    .flex()
                    .gap(px(12.))
                    .text_size(px(12.5))
                    .line_height(px(19.))
                    .child(div().flex_none().w(px(96.)).font_family(theme::MONO).text_color(theme::md_meta_key()).child(k))
                    .child(div().flex_1().text_color(theme::md_meta_value()).child(v))
            }))
            .into_any_element(),
        Block::Html(h) => div().font_family(theme::MONO).text_size(px(12.)).text_color(theme::smoke()).child(h).into_any_element(),
    }
}

/// 読み取り専用の小さな図。プレビューや一覧で使う。
pub fn mini_flow(wf: &Workflow, max_w: f32, max_h: f32) -> impl IntoElement {
    let pos = layout_workflow(wf);
    if pos.is_empty() {
        return div().into_any_element();
    }
    let sizes: Vec<(f32, f32)> = wf.nodes.iter().map(|n| node_size(n.kind, &n.label)).collect();
    let x0 = pos.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let y0 = pos.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let x1 = pos.iter().zip(&sizes).map(|(p, s)| p.0 + s.0).fold(f32::MIN, f32::max);
    let y1 = pos.iter().zip(&sizes).map(|(p, s)| p.1 + s.1).fold(f32::MIN, f32::max);
    let pad = 40.0;
    let (ww, wh) = (x1 - x0 + pad * 2.0, y1 - y0 + pad);
    let s = (max_w / ww).min(max_h / wh).min(1.0);
    let (w, h) = (ww * s, wh * s);
    let rect = |i: usize| -> (f32, f32, f32, f32) { ((pos[i].0 - x0 + pad) * s, (pos[i].1 - y0 + pad / 2.0) * s, sizes[i].0 * s, sizes[i].1 * s) };
    let index = |id: &str| wf.nodes.iter().position(|n| n.id == id);
    let back = back_edges(wf);
    let lr = wf.direction == Direction::LR;
    let edges: Vec<([(f32, f32); 4], bool, Hsla)> = wf
        .edges
        .iter()
        .enumerate()
        .filter_map(|(k, e)| {
            let (a, b) = (index(&e.from)?, index(&e.to)?);
            let (ax, ay, aw, ah) = rect(a);
            let (bx, by, bw, bh) = rect(b);
            let pts = if back[k] {
                if lr {
                    [(ax + aw / 2.0, ay + ah), (ax + aw / 2.0, ay + ah + 40.0 * s), (bx + bw / 2.0, by + bh + 40.0 * s), (bx + bw / 2.0, by + bh)]
                } else {
                    let r = (ax + aw).max(bx + bw) + 40.0 * s;
                    [(ax + aw, ay + ah / 2.0), (r, ay + ah / 2.0), (r, by + bh / 2.0), (bx + bw, by + bh / 2.0)]
                }
            } else if lr {
                let d = ((bx - ax - aw) * 0.5).max(16.0);
                [(ax + aw, ay + ah / 2.0), (ax + aw + d, ay + ah / 2.0), (bx - d, by + bh / 2.0), (bx, by + bh / 2.0)]
            } else {
                let d = ((by - ay - ah) * 0.5).max(14.0);
                [(ax + aw / 2.0, ay + ah), (ax + aw / 2.0, ay + ah + d), (bx + bw / 2.0, by - d), (bx + bw / 2.0, by)]
            };
            let color = if back[k] { theme::alpha(theme::kind_color(hc_core::model::Kind::Command), 0.7) } else { theme::alpha(theme::node_color(wf.nodes[a].kind), 0.45) };
            Some((pts, back[k], color))
        })
        .collect();
    let started = ui::start_time();
    let nodes: Vec<_> = wf.nodes.iter().enumerate().map(|(i, n)| (rect(i), n.kind, n.label.clone())).collect();
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .child(
            canvas(
                |_, _, _| {},
                move |b: Bounds<Pixels>, _, window, _| {
                    let t = started.elapsed().as_secs_f32();
                    for (k, (pts, back, color)) in edges.iter().enumerate() {
                        let c: [Point<Pixels>; 4] = pts.map(|(x, y)| point(b.left() + px(x), b.top() + px(y)));
                        let _ = t;
                        let pulse: Option<f32> = None;
                        paint_edge(&c, *color, 1.3, *back, 7.0 * s.max(0.6), pulse, window);
                        let _ = bezier(&c, 0.5);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .children(nodes.into_iter().map(|((x, y, w, h), kind, label)| {
            let color = theme::node_color(kind);
            let radius = if kind == hc_core::workflow::NodeKind::Terminal { h / 2.0 } else { 8.0 * s.max(0.6) };
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .bg(theme::ink3())
                .border_1()
                .border_color(theme::alpha(color, 0.45))
                .when(kind == hc_core::workflow::NodeKind::Decision, |d| d.border_dashed())
                .flex()
                .items_center()
                .gap(px(6.0 * s))
                .px(px(10.0 * s))
                .child(ui::node_glyph(kind, (16.0 * s).max(8.0)))
                .child(div().text_size(px((12.5 * s).max(8.0))).text_color(theme::bone()).whitespace_nowrap().overflow_hidden().text_ellipsis().child(label))
        }))
        .into_any_element()
}
