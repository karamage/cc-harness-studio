//! ハーネスの全体図。要素を種類ごとの列に並べ、参照を糸で結ぶ。
use crate::flow::paint_edge;
use crate::theme;
use crate::ui;
use gpui::{
    Bounds, BoxShadow, Context, EventEmitter, FontWeight, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, ScrollWheelEvent, SharedString, Window, canvas, div, point,
    prelude::*, px,
};
use hc_core::layout::layered;
use hc_core::model::{Inventory, Kind, LinkKind};
use hc_core::tokens;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub enum AtlasEvent {
    Open(String),
}

struct Placed {
    id: String,
    kind: Kind,
    name: String,
    detail: String,
    tokens: usize,
    errors: usize,
    x: f32,
    y: f32,
}

pub struct Atlas {
    nodes: Vec<Placed>,
    links: Vec<(usize, usize, LinkKind)>,
    columns: Vec<(Kind, f32, usize)>,
    zoom: f32,
    pan: (f32, f32),
    hover: Option<usize>,
    bounds: Option<Bounds<Pixels>>,
    fitted: bool,
    drag: Option<(Point<Pixels>, (f32, f32))>,
    started: Instant,
    reduce_motion: bool,
}

impl EventEmitter<AtlasEvent> for Atlas {}

pub const CARD_W: f32 = 220.0;
pub const CARD_H: f32 = 54.0;
const COL_GAP: f32 = 110.0;
const KIND_GAP: f32 = 46.0;
const ROW_GAP: f32 = 16.0;

impl Atlas {
    pub fn new(reduce_motion: bool) -> Atlas {
        Atlas {
            nodes: Vec::new(),
            links: Vec::new(),
            columns: Vec::new(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            hover: None,
            bounds: None,
            fitted: false,
            drag: None,
            started: Instant::now(),
            reduce_motion,
        }
    }

    pub fn set(&mut self, inv: &Inventory, errors: &HashMap<String, usize>, cx: &mut Context<Self>) {
        let items: Vec<_> = inv.items.iter().collect();
        let index: HashMap<String, usize> = items.iter().enumerate().map(|(i, it)| (it.id(), i)).collect();
        // 近い役割の種類は同じ列にまとめ、図を大きく見せる
        let groups: Vec<Vec<Kind>> = [vec![Kind::Context], vec![Kind::Agent, Kind::Command], vec![Kind::Skill], vec![Kind::Workflow], vec![Kind::Hook, Kind::Mcp]]
            .into_iter()
            .map(|g| g.into_iter().filter(|k| inv.count(*k) > 0).collect::<Vec<_>>())
            .filter(|g| !g.is_empty())
            .collect();
        let col_of = |k: Kind| groups.iter().position(|g| g.contains(&k)).unwrap_or(0);
        let rank: Vec<usize> = items.iter().map(|it| col_of(it.kind)).collect();
        let edges: Vec<(usize, usize)> = inv.links.iter().filter_map(|l| Some((*index.get(&l.from)?, *index.get(&l.to)?))).collect();
        let roots: Vec<usize> = (0..items.len()).collect();
        let (_, order) = layered(items.len(), &edges, &roots, Some(&rank));
        let mut per_col: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
        for (i, r) in rank.iter().enumerate() {
            per_col[*r].push(i);
        }
        let col_height = |c: &Vec<usize>| c.len() as f32 * (CARD_H + ROW_GAP) + KIND_GAP * (c.iter().map(|i| items[*i].kind).collect::<HashSet<_>>().len().saturating_sub(1)) as f32;
        let tallest = per_col.iter().map(col_height).fold(0.0, f32::max);
        let mut nodes = Vec::new();
        let mut remap = vec![0usize; items.len()];
        let mut columns = Vec::new();
        for (c, col) in per_col.iter_mut().enumerate() {
            col.sort_by_key(|i| (items[*i].kind, order[*i]));
            let height = col_height(col);
            let mut y = (tallest - height) / 2.0;
            let x = c as f32 * (CARD_W + COL_GAP);
            for k in &groups[c] {
                columns.push((*k, x, items.iter().filter(|it| it.kind == *k).count()));
            }
            let mut prev_kind: Option<Kind> = None;
            for i in col.iter() {
                let it = items[*i];
                if prev_kind.is_some_and(|p| p != it.kind) {
                    y += KIND_GAP;
                }
                prev_kind = Some(it.kind);
                remap[*i] = nodes.len();
                let detail = match it.kind {
                    Kind::Hook => it.description.clone(),
                    Kind::Mcp => it.description.clone(),
                    _ => it.path.clone(),
                };
                nodes.push(Placed {
                    id: it.id(),
                    kind: it.kind,
                    name: it.name.clone(),
                    detail,
                    tokens: it.tokens,
                    errors: errors.get(&it.path).copied().unwrap_or(0),
                    x,
                    y,
                });
                y += CARD_H + ROW_GAP;
            }
        }
        let links: Vec<(usize, usize, LinkKind)> = inv
            .links
            .iter()
            .filter_map(|l| Some((remap[*index.get(&l.from)?], remap[*index.get(&l.to)?], l.why)))
            .collect();
        self.nodes = nodes;
        self.links = links;
        self.columns = columns;
        self.fitted = false;
        cx.notify();
    }

    fn fit(&mut self) {
        let Some(b) = self.bounds else { return };
        if self.nodes.is_empty() {
            return;
        }
        let x1 = self.nodes.iter().map(|n| n.x + CARD_W).fold(0.0, f32::max);
        let y1 = self.nodes.iter().map(|n| n.y + CARD_H).fold(0.0, f32::max);
        let top_reserved = 150.0;
        let vw = f32::from(b.size.width) - 80.0;
        let vh = f32::from(b.size.height) - top_reserved - 60.0;
        self.zoom = (vw / x1).min(vh / (y1 + 40.0)).clamp(0.45, 1.3);
        self.pan = ((f32::from(b.size.width) - x1 * self.zoom) / 2.0, top_reserved + 28.0 + (vh - y1 * self.zoom).max(0.0) / 2.0);
    }

    fn to_screen(&self, x: f32, y: f32) -> Point<Pixels> {
        let o = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        point(o.x + px(self.pan.0 + x * self.zoom), o.y + px(self.pan.1 + y * self.zoom))
    }

    fn node_at(&self, p: Point<Pixels>) -> Option<usize> {
        self.nodes.iter().position(|n| {
            let a = self.to_screen(n.x, n.y);
            let b = self.to_screen(n.x + CARD_W, n.y + CARD_H);
            p.x >= a.x && p.x <= b.x && p.y >= a.y && p.y <= b.y
        })
    }

    fn on_down(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.node_at(e.position) {
            cx.emit(AtlasEvent::Open(self.nodes[i].id.clone()));
            return;
        }
        self.drag = Some((e.position, self.pan));
    }

    fn on_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let h = self.node_at(e.position);
        if h != self.hover {
            self.hover = h;
            cx.notify();
        }
        if let Some((start, pan0)) = self.drag {
            if e.pressed_button == Some(MouseButton::Left) {
                let d = e.position - start;
                self.pan = (pan0.0 + f32::from(d.x), pan0.1 + f32::from(d.y));
                cx.notify();
            } else {
                self.drag = None;
            }
        }
    }

    fn on_scroll(&mut self, e: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(20.));
        if e.modifiers.platform || e.modifiers.control {
            let o = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
            let wx = (f32::from(e.position.x - o.x) - self.pan.0) / self.zoom;
            let wy = (f32::from(e.position.y - o.y) - self.pan.1) / self.zoom;
            self.zoom = (self.zoom * (1.0 + f32::from(d.y) * 0.004)).clamp(0.3, 2.0);
            self.pan = (f32::from(e.position.x - o.x) - wx * self.zoom, f32::from(e.position.y - o.y) - wy * self.zoom);
        } else {
            self.pan.0 += f32::from(d.x);
            self.pan.1 += f32::from(d.y);
        }
        cx.notify();
    }
}

impl Render for Atlas {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.fitted && self.bounds.is_some() {
            self.fit();
            self.fitted = true;
        }
        let z = self.zoom;
        let hover = self.hover;
        let related: HashSet<usize> = hover
            .map(|h| self.links.iter().filter(|l| l.0 == h || l.1 == h).flat_map(|l| [l.0, l.1]).collect())
            .unwrap_or_default();
        let curves: Vec<([Point<Pixels>; 4], Hsla, bool, LinkKind)> = self
            .links
            .iter()
            .map(|(a, b, why)| {
                let (na, nb) = (&self.nodes[*a], &self.nodes[*b]);
                let hot = hover.is_some_and(|h| h == *a || h == *b);
                let dim = hover.is_some() && !hot;
                let color = theme::alpha(theme::kind_color(na.kind), if hot { 0.95 } else if dim { 0.07 } else { 0.32 });
                let pts = if (na.x - nb.x).abs() < 1.0 {
                    // 同じ列の中の参照は右へ膨らませる
                    let x = na.x + CARD_W;
                    let bulge = 50.0 + (na.y - nb.y).abs() * 0.15;
                    [self.to_screen(x, na.y + CARD_H / 2.0), self.to_screen(x + bulge, na.y + CARD_H / 2.0), self.to_screen(x + bulge, nb.y + CARD_H / 2.0), self.to_screen(x, nb.y + CARD_H / 2.0)]
                } else {
                    let (ax, bx) = if na.x < nb.x { (na.x + CARD_W, nb.x) } else { (na.x, nb.x + CARD_W) };
                    let dx = (bx - ax) * 0.5;
                    [self.to_screen(ax, na.y + CARD_H / 2.0), self.to_screen(ax + dx, na.y + CARD_H / 2.0), self.to_screen(bx - dx, nb.y + CARD_H / 2.0), self.to_screen(bx, nb.y + CARD_H / 2.0)]
                };
                (pts, color, hot, *why)
            })
            .collect();
        let t = self.started.elapsed().as_secs_f32();
        // 光の粒はホバーした要素の糸だけに流す。常に動かすと CPU を使い続けるため
        let animate = !self.reduce_motion && hover.is_some();
        let entity = cx.entity();
        let origin = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        let column_heads: Vec<(Kind, Point<Pixels>, usize)> = self
            .columns
            .iter()
            .map(|(k, x, n)| {
                let top = self.nodes.iter().filter(|p| p.kind == *k).map(|p| p.y).fold(f32::MAX, f32::min);
                (*k, self.to_screen(*x, top - 34.0), *n)
            })
            .collect();

        div()
            .id("atlas")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(
                canvas(
                    move |bounds, _, cx| entity.update(cx, |this, _| this.bounds = Some(bounds)),
                    move |bounds, _, window, _| {
                        // 背景の淡い光
                        let c = point(bounds.left() + bounds.size.width * 0.5, bounds.top() + bounds.size.height * 0.55);
                        for (r, a) in [(560.0, 0.010), (380.0, 0.012), (220.0, 0.014)] {
                            ui::circle(c, r, theme::alpha(theme::signal(), a), window);
                        }
                        for (i, (pts, color, hot, why)) in curves.iter().enumerate() {
                            let width = if *hot { 1.8 } else { 1.1 } * z.clamp(0.7, 1.3);
                            let pulse = (animate && *hot).then(|| (t * 0.22 + i as f32 * 0.173).fract());
                            paint_edge(pts, *color, width, *why == LinkKind::Nested, 0.0, pulse, window);
                        }
                        if animate {
                            window.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(column_heads.into_iter().map(|(k, p, n)| {
                div()
                    .absolute()
                    .left(p.x - origin.x)
                    .top(p.y - origin.y)
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(ui::kind_icon(k, 13.))
                    .child(div().text_size(px(11.5 * z.clamp(0.8, 1.1))).font_weight(FontWeight::SEMIBOLD).text_color(theme::kind_color(k)).child(k.label_ja()))
                    .child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).child(n.to_string()))
            }))
            .children(self.nodes.iter().enumerate().map(|(i, n)| {
                let p = self.to_screen(n.x, n.y);
                let color = theme::kind_color(n.kind);
                let hot = hover == Some(i);
                let near = related.contains(&i);
                let dim = hover.is_some() && !hot && !near;
                div()
                    .id(SharedString::from(format!("atlas-{i}")))
                    .absolute()
                    .left(p.x - origin.x)
                    .top(p.y - origin.y)
                    .w(px(CARD_W * z))
                    .h(px(CARD_H * z))
                    .rounded(px(11. * z))
                    .bg(if hot { theme::mix(theme::ink3(), color, 0.08) } else { theme::ink3() })
                    .border_1()
                    .border_color(if hot { theme::alpha(color, 0.9) } else if near { theme::alpha(color, 0.5) } else { theme::alpha(color, 0.18) })
                    .opacity(if dim { 0.35 } else { 1.0 })
                    .when(hot, |d| d.shadow(vec![BoxShadow { color: theme::alpha(color, 0.25), offset: point(px(0.), px(0.)), blur_radius: px(26.), spread_radius: px(0.) }]))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10. * z))
                    .px(px(12. * z))
                    .child(div().flex_none().size(px(28. * z)).rounded(px(8. * z)).bg(theme::alpha(color, 0.12)).flex().items_center().justify_center().child(ui::kind_icon(n.kind, 16. * z)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(12.5 * z)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()).whitespace_nowrap().overflow_hidden().text_ellipsis().child(n.name.clone()))
                            .child(div().text_size(px(10. * z)).font_family(theme::MONO).text_color(theme::smoke()).whitespace_nowrap().overflow_hidden().text_ellipsis().child(ui::middle_ellipsis(&n.detail, 34))),
                    )
                    .when(n.errors > 0, |d| d.child(div().flex_none().size(px(7. * z)).rounded_full().bg(theme::danger())))
                    .when(n.tokens > 0 && z > 0.6, |d| d.child(div().flex_none().text_size(px(10. * z)).font_family(theme::MONO).text_color(theme::smoke()).child(tokens::short(n.tokens))))
            }))
    }
}
