//! 共通の部品。ボタン、チップ、種類のアイコン、点数の輪など。
use crate::theme;
use gpui::{
    AnyElement, App, Bounds, ElementId, FontWeight, Hsla, PathBuilder, Pixels, Point, Rgba,
    SharedString, Stateful, Window, canvas, div, point, prelude::*, px,
};
use hc_core::model::Kind;
use hc_core::workflow::NodeKind;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, tone: Tone) -> Stateful<gpui::Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(12.))
        .rounded(px(8.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .whitespace_nowrap()
        .child(label.into());
    match tone {
        Tone::Primary => base
            .bg(theme::signal())
            .text_color(theme::ink())
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.bg(theme::mix(theme::signal(), theme::bone(), 0.35)))
            .active(|s| s.bg(theme::signal_deep())),
        Tone::Secondary => base
            .bg(theme::ink4())
            .border_1()
            .border_color(theme::hairline_strong())
            .text_color(theme::bone())
            .hover(|s| s.bg(theme::ink5()).border_color(theme::alpha(theme::bone(), 0.25))),
        Tone::Ghost => base.text_color(theme::ash()).hover(|s| s.bg(theme::ink4()).text_color(theme::bone())),
        Tone::Danger => base
            .border_1()
            .border_color(theme::alpha(theme::danger(), 0.4))
            .text_color(theme::danger())
            .hover(|s| s.bg(theme::alpha(theme::danger(), 0.12))),
    }
}

/// 小さな四角いアイコンのボタン。
pub fn icon_button(id: impl Into<ElementId>, glyph: impl Into<SharedString>) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(theme::ash())
        .cursor_pointer()
        .hover(|s| s.bg(theme::ink4()).text_color(theme::bone()))
        .child(glyph.into())
}

pub fn chip(label: impl Into<SharedString>, color: Rgba) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(22.))
        .px(px(8.))
        .rounded(px(11.))
        .bg(theme::alpha(color, 0.10))
        .border_1()
        .border_color(theme::alpha(color, 0.22))
        .text_size(px(11.))
        .text_color(theme::mix(color, theme::bone(), 0.35))
        .whitespace_nowrap()
        .child(div().size(px(5.)).rounded_full().bg(color))
        .child(label.into())
}

pub fn kbd(keys: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_none()
        .px(px(5.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(theme::hairline_strong())
        .bg(theme::ink3())
        .text_size(px(10.5))
        .font_family(theme::MONO)
        .text_color(theme::ash())
        .child(keys.into())
}

/// 小さな大文字の見出し。
pub fn eyebrow(text: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme::smoke()).child(text.into())
}

/// ページの見出し。システム書体の太字で、補足があれば淡い色で添える。
pub fn display(title: impl Into<SharedString>, note: impl Into<SharedString>) -> gpui::Div {
    let note: SharedString = note.into();
    div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .text_size(px(24.))
        .line_height(px(30.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::bone())
        .child(div().child(title.into()))
        .when(!note.is_empty(), |d| d.child(div().text_size(px(14.)).font_weight(FontWeight::NORMAL).text_color(theme::ash()).child(note)))
}

pub fn divider() -> gpui::Div {
    div().h(px(1.)).w_full().bg(theme::hairline())
}

// ---------- 描画の小道具 ----------

pub fn stroke_points(points: &[Point<Pixels>], width: f32, color: impl Into<Hsla>, window: &mut Window) {
    if points.len() < 2 {
        return;
    }
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(points[0]);
    for p in &points[1..] {
        b.line_to(*p);
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color.into());
    }
}

pub fn fill_points(points: &[Point<Pixels>], color: impl Into<Hsla>, window: &mut Window) {
    if points.len() < 3 {
        return;
    }
    let mut b = PathBuilder::fill();
    b.move_to(points[0]);
    for p in &points[1..] {
        b.line_to(*p);
    }
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color.into());
    }
}

/// 円弧の点列。角度は 12 時を 0 とし時計回り。
pub fn arc(center: Point<Pixels>, r: f32, from: f32, to: f32) -> Vec<Point<Pixels>> {
    let steps = ((to - from).abs() / TAU * 96.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32 - PI / 2.0;
            point(center.x + px(r * a.cos()), center.y + px(r * a.sin()))
        })
        .collect()
}

pub fn circle(center: Point<Pixels>, r: f32, color: impl Into<Hsla>, window: &mut Window) {
    fill_points(&arc(center, r, 0.0, TAU), color, window);
}

/// 点数の輪。`progress` は描き始めの動き（0〜1）。
pub fn score_ring(score: Option<u32>, size: f32, stroke: f32, progress: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let c = bounds.center();
            let r = size / 2.0 - stroke;
            window.paint_path_maybe(arc(c, r, 0.0, TAU), stroke, theme::alpha(theme::bone(), 0.08));
            if let Some(s) = score {
                let frac = (s as f32 / 100.0) * ease_out(progress);
                if frac > 0.001 {
                    let color = theme::score_color(s);
                    window.paint_path_maybe(arc(c, r, 0.0, TAU * frac), stroke, color);
                    // 先端の光
                    let tip = arc(c, r, TAU * frac, TAU * frac);
                    circle(tip[0], stroke * 0.9, theme::alpha(color, 0.35), window);
                    circle(tip[0], stroke * 0.5, color, window);
                }
            }
        },
    )
    .size(px(size))
}

trait PaintExt {
    fn paint_path_maybe(&mut self, points: Vec<Point<Pixels>>, width: f32, color: impl Into<Hsla>);
}

impl PaintExt for Window {
    fn paint_path_maybe(&mut self, points: Vec<Point<Pixels>>, width: f32, color: impl Into<Hsla>) {
        stroke_points(&points, width, color, self);
    }
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// 回る円弧。AI の処理中に使う。
pub fn spinner(size: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let t = start_time().elapsed().as_secs_f32();
            let c = bounds.center();
            let r = size / 2.0 - 1.5;
            let head = t * 5.2;
            let len = 1.4 + 0.9 * (t * 2.1).sin();
            stroke_points(&arc(c, r, 0.0, TAU), 1.5, theme::alpha(color, 0.15), window);
            stroke_points(&arc(c, r, head, head + len), 1.6, color, window);
            window.request_animation_frame();
        },
    )
    .size(px(size))
}

pub fn start_time() -> std::time::Instant {
    static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *T.get_or_init(std::time::Instant::now)
}

/// 種類のアイコン。線だけの幾何学的な形で、どの大きさでも崩れない。
pub fn kind_icon(kind: Kind, size: f32) -> impl IntoElement {
    let color = theme::kind_color(kind);
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _: &mut App| paint_kind_glyph(kind, b, color, window),
    )
    .size(px(size))
    .flex_none()
}

pub fn paint_kind_glyph(kind: Kind, b: Bounds<Pixels>, color: Rgba, window: &mut Window) {
    let s = f32::from(b.size.width.min(b.size.height));
    let o = b.origin;
    let p = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
    let w = (s / 11.0).max(1.2);
    match kind {
        Kind::Context => {
            // 重なった紙
            stroke_points(&[p(0.2, 0.3), p(0.8, 0.3)], w, color, window);
            stroke_points(&[p(0.2, 0.5), p(0.8, 0.5)], w, color, window);
            stroke_points(&[p(0.2, 0.7), p(0.58, 0.7)], w, color, window);
        }
        Kind::Agent => {
            stroke_points(&arc(p(0.5, 0.5), s * 0.32, 0.0, TAU), w, color, window);
            circle(p(0.5, 0.5), s * 0.11, color, window);
        }
        Kind::Command => {
            stroke_points(&[p(0.2, 0.28), p(0.46, 0.5), p(0.2, 0.72)], w, color, window);
            stroke_points(&[p(0.54, 0.72), p(0.82, 0.72)], w, color, window);
        }
        Kind::Skill => {
            stroke_points(&[p(0.5, 0.14), p(0.86, 0.5), p(0.5, 0.86), p(0.14, 0.5), p(0.5, 0.14)], w, color, window);
            circle(p(0.5, 0.5), s * 0.09, color, window);
        }
        Kind::Workflow => {
            stroke_points(&[p(0.26, 0.26), p(0.26, 0.74), p(0.74, 0.74)], w, color, window);
            circle(p(0.26, 0.26), s * 0.12, color, window);
            circle(p(0.74, 0.74), s * 0.12, color, window);
            circle(p(0.26, 0.74), s * 0.08, color, window);
        }
        Kind::Hook => {
            let mut pts = vec![p(0.62, 0.16), p(0.62, 0.56)];
            pts.extend(arc(p(0.46, 0.56), s * 0.16, PI / 2.0, PI * 1.5));
            stroke_points(&pts, w, color, window);
        }
        Kind::Mcp => {
            stroke_points(&[p(0.38, 0.14), p(0.38, 0.34)], w, color, window);
            stroke_points(&[p(0.62, 0.14), p(0.62, 0.34)], w, color, window);
            stroke_points(&[p(0.24, 0.34), p(0.76, 0.34), p(0.76, 0.5), p(0.5, 0.72), p(0.24, 0.5), p(0.24, 0.34)], w, color, window);
            stroke_points(&[p(0.5, 0.72), p(0.5, 0.88)], w, color, window);
        }
    }
}

/// ノードの種類の小さな印。
pub fn node_glyph(kind: NodeKind, size: f32) -> impl IntoElement {
    let color = theme::node_color(kind);
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _: &mut App| paint_node_glyph(kind, b, color, window),
    )
    .size(px(size))
    .flex_none()
}

pub fn paint_node_glyph(kind: NodeKind, b: Bounds<Pixels>, color: Rgba, window: &mut Window) {
    let s = f32::from(b.size.width.min(b.size.height));
    let o = b.origin;
    let p = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
    let w = (s / 10.0).max(1.2);
    match kind {
        NodeKind::Terminal => {
            let mut pts = arc(p(0.32, 0.5), s * 0.2, PI, TAU);
            pts.extend(arc(p(0.68, 0.5), s * 0.2, 0.0, PI));
            pts.push(pts[0]);
            stroke_points(&pts, w, color, window);
        }
        NodeKind::Step => stroke_points(&[p(0.16, 0.28), p(0.84, 0.28), p(0.84, 0.72), p(0.16, 0.72), p(0.16, 0.28)], w, color, window),
        NodeKind::Decision => stroke_points(&[p(0.5, 0.12), p(0.88, 0.5), p(0.5, 0.88), p(0.12, 0.5), p(0.5, 0.12)], w, color, window),
        NodeKind::Skill => paint_kind_glyph(Kind::Skill, b, color, window),
        NodeKind::Agent => paint_kind_glyph(Kind::Agent, b, color, window),
        NodeKind::Context => {
            stroke_points(&arc(p(0.5, 0.28), s * 0.3, 0.0, TAU).iter().map(|q| point(q.x, o.y + (q.y - o.y) * 0.4 + px(s * 0.17))).collect::<Vec<_>>(), w, color, window);
            stroke_points(&[p(0.2, 0.3), p(0.2, 0.74)], w, color, window);
            stroke_points(&[p(0.8, 0.3), p(0.8, 0.74)], w, color, window);
            let bottom: Vec<_> = arc(p(0.5, 0.74), s * 0.3, PI / 2.0, PI * 1.5).iter().map(|q| point(q.x, o.y + px(s * 0.74) + (q.y - o.y - px(s * 0.74)) * 0.4)).collect();
            stroke_points(&bottom, w, color, window);
        }
        NodeKind::Loop => {
            let mut pts = arc(p(0.5, 0.5), s * 0.3, 0.3, TAU - 0.5);
            let end = *pts.last().unwrap();
            stroke_points(&pts, w, color, window);
            pts.clear();
            fill_points(&[end, point(end.x + px(s * 0.16), end.y - px(s * 0.02)), point(end.x + px(s * 0.02), end.y + px(s * 0.15))], color, window);
        }
        NodeKind::Human => {
            circle(p(0.5, 0.32), s * 0.13, color, window);
            stroke_points(&arc(p(0.5, 0.86), s * 0.28, -PI / 2.0, PI / 2.0), w, color, window);
        }
    }
}

pub fn empty_state(title: impl Into<SharedString>, body: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .py(px(32.))
        .child(div().text_size(px(14.)).text_color(theme::bone()).child(title.into()))
        .child(div().max_w(px(420.)).text_size(px(12.5)).line_height(px(19.)).text_color(theme::ash()).text_center().child(body.into()))
}

pub fn into_any(e: impl IntoElement) -> AnyElement {
    e.into_any_element()
}

/// 長いパスの真ん中を省く。
pub fn middle_ellipsis(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep / 2;
    let tail = keep - head;
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

/// ホームフォルダーを `~` に縮めたパス。
pub fn tilde(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && s.starts_with(&h) => format!("~{}", &s[h.len()..]),
        _ => s,
    }
}

/// 相対的な時刻。
pub fn ago(secs: u64) -> String {
    let now = hc_core::model::now_secs();
    let d = now.saturating_sub(secs);
    if secs == 0 {
        String::new()
    } else if d < 60 {
        "たった今".into()
    } else if d < 3600 {
        format!("{} 分前", d / 60)
    } else if d < 86_400 {
        format!("{} 時間前", d / 3600)
    } else {
        format!("{} 日前", d / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsis_keeps_both_ends() {
        assert_eq!(middle_ellipsis("abcdef", 10), "abcdef");
        assert_eq!(middle_ellipsis("abcdefghij", 5), "ab…ij");
        assert!(ease_out(1.0) == 1.0 && ease_out(0.0) == 0.0);
    }
}
