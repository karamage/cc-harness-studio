//! ワークフローの図の編集。ノードを置き、ドラッグで動かし、ポートを引いてつなぐ。
//! 変更は `FlowEvent::Changed` で知らせ、ワークスペースが Markdown へ書き戻す。
use crate::editor::{Editor, EditorEvent, EditorOptions};
use crate::text_input::{InputChanged, TextInput};
use crate::theme;
use crate::ui::{self, Tone};
use gpui::{
    App, Bounds, BoxShadow, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, Point, ScrollWheelEvent, SharedString, Subscription, Window, actions, canvas, div,
    point, prelude::*, px, size,
};
use hc_core::layout::{back_edges, layout_workflow, node_size};
use hc_core::workflow::{Direction, Edge, EdgeStyle, Node, NodeKind, Workflow};
use std::collections::HashSet;
use std::time::Instant;

actions!(flow, [DeleteSelection, FitView, ZoomIn, ZoomOut, AutoLayout, Deselect]);

pub fn bind_keys(cx: &mut App) {
    let c = Some("Flow");
    cx.bind_keys([
        KeyBinding::new("backspace", DeleteSelection, c),
        KeyBinding::new("delete", DeleteSelection, c),
        KeyBinding::new("cmd-0", FitView, c),
        KeyBinding::new("cmd-=", ZoomIn, c),
        KeyBinding::new("cmd--", ZoomOut, c),
        KeyBinding::new("cmd-shift-a", AutoLayout, c),
        KeyBinding::new("escape", Deselect, c),
    ]);
}

pub enum FlowEvent {
    Changed,
    /// スキルやエージェントのノードの参照先を開く
    OpenRef(String),
}

enum Drag {
    Node { id: String, grab: Point<f32>, moved: bool },
    Pan { start: Point<Pixels>, pan0: (f32, f32) },
    Connect { from: String, to: Point<Pixels> },
}

#[derive(Clone, PartialEq)]
enum Selection {
    Node(String),
    Edge(usize),
}

pub struct FlowView {
    pub wf: Workflow,
    zoom: f32,
    pan: (f32, f32),
    selection: Option<Selection>,
    hover: Option<String>,
    drag: Option<Drag>,
    bounds: Option<Bounds<Pixels>>,
    fitted: bool,
    focus: FocusHandle,
    started: Instant,
    /// リポジトリにあるスキル・エージェントの名前
    known: HashSet<String>,
    reduce_motion: bool,
    label_input: Option<Entity<TextInput>>,
    body_editor: Option<Entity<Editor>>,
    edge_input: Option<Entity<TextInput>>,
    name_input: Entity<TextInput>,
    desc_input: Entity<TextInput>,
    _subs: Vec<Subscription>,
    _inspector_subs: Vec<Subscription>,
    pub show_inspector: bool,
}

impl EventEmitter<FlowEvent> for FlowView {}

impl Focusable for FlowView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

const WORLD_PAD: f32 = 80.0;

impl FlowView {
    pub fn new(wf: Workflow, known: HashSet<String>, reduce_motion: bool, cx: &mut Context<Self>) -> FlowView {
        let name_input = cx.new(|cx| {
            let mut i = TextInput::new("ワークフローの名前", cx);
            i.set_content(wf.name.clone(), cx);
            i
        });
        let desc_input = cx.new(|cx| {
            let mut i = TextInput::new("いつ使うか", cx);
            i.set_content(wf.description.clone(), cx);
            i
        });
        let subs = vec![
            cx.subscribe(&name_input, |this: &mut Self, input, _: &InputChanged, cx| {
                this.wf.name = input.read(cx).content().to_string();
                cx.emit(FlowEvent::Changed);
            }),
            cx.subscribe(&desc_input, |this: &mut Self, input, _: &InputChanged, cx| {
                this.wf.description = input.read(cx).content().to_string();
                cx.emit(FlowEvent::Changed);
            }),
        ];
        let mut v = FlowView {
            wf,
            zoom: 1.0,
            pan: (0.0, 0.0),
            selection: None,
            hover: None,
            drag: None,
            bounds: None,
            fitted: false,
            focus: cx.focus_handle(),
            started: Instant::now(),
            known,
            reduce_motion,
            label_input: None,
            body_editor: None,
            edge_input: None,
            name_input,
            desc_input,
            _subs: subs,
            _inspector_subs: Vec::new(),
            show_inspector: true,
        };
        v.ensure_positions();
        v
    }

    pub fn set_known(&mut self, known: HashSet<String>) {
        self.known = known;
    }

    /// 撮影用に、指示のあるノードを選ぶ。
    pub fn demo_select(&mut self, cx: &mut Context<Self>) {
        let id = self.wf.nodes.iter().find(|n| !n.body.is_empty() && n.kind == NodeKind::Decision).or_else(|| self.wf.nodes.iter().find(|n| !n.body.is_empty())).map(|n| n.id.clone());
        if let Some(id) = id {
            self.select(Some(Selection::Node(id)), cx);
        }
    }

    /// 外から図を差し替える（エディタで文章を直したとき）。表示位置と選択は保つ。
    pub fn replace(&mut self, wf: Workflow, cx: &mut Context<Self>) {
        let keep = self.selection.clone();
        self.wf = wf;
        self.ensure_positions();
        self.selection = match keep {
            Some(Selection::Node(id)) if self.wf.node(&id).is_some() => Some(Selection::Node(id)),
            _ => None,
        };
        self.name_input.update(cx, |i, cx| {
            if i.content().as_ref() != self.wf.name {
                i.set_content(self.wf.name.clone(), cx)
            }
        });
        self.rebuild_inspector(cx);
        cx.notify();
    }

    fn ensure_positions(&mut self) {
        let pos = layout_workflow(&self.wf);
        for (n, p) in self.wf.nodes.iter_mut().zip(pos) {
            if n.pos.is_none() {
                n.pos = Some(p);
            }
        }
    }

    fn rect(&self, n: &Node) -> (f32, f32, f32, f32) {
        let (x, y) = n.pos.unwrap_or((0.0, 0.0));
        let (w, h) = node_size(n.kind, &n.label);
        (x, y, w, h)
    }

    fn world_bounds(&self) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for n in &self.wf.nodes {
            let (x, y, w, h) = self.rect(n);
            b = (b.0.min(x), b.1.min(y), b.2.max(x + w), b.3.max(y + h));
        }
        if self.wf.nodes.is_empty() { (0.0, 0.0, 400.0, 300.0) } else { b }
    }

    fn fit(&mut self) {
        let Some(bounds) = self.bounds else { return };
        let (x0, y0, x1, y1) = self.world_bounds();
        let inspector = if self.show_inspector { 320.0 } else { 0.0 };
        let vw = f32::from(bounds.size.width) - inspector;
        let vh = f32::from(bounds.size.height);
        let ww = (x1 - x0) + WORLD_PAD * 2.0;
        let wh = (y1 - y0) + WORLD_PAD * 2.0 + 40.0;
        self.zoom = (vw / ww).min(vh / wh).clamp(0.72, 1.2);
        self.pan = (
            (vw - (x1 - x0) * self.zoom) / 2.0 - x0 * self.zoom,
            ((vh - (y1 - y0) * self.zoom) / 2.0).max(76.0) - y0 * self.zoom + 18.0,
        );
    }

    fn to_screen(&self, x: f32, y: f32) -> Point<Pixels> {
        let o = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        point(o.x + px(self.pan.0 + x * self.zoom), o.y + px(self.pan.1 + y * self.zoom))
    }

    fn to_world(&self, p: Point<Pixels>) -> (f32, f32) {
        let o = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        ((f32::from(p.x - o.x) - self.pan.0) / self.zoom, (f32::from(p.y - o.y) - self.pan.1) / self.zoom)
    }

    fn node_at(&self, p: Point<Pixels>) -> Option<String> {
        let (wx, wy) = self.to_world(p);
        self.wf.nodes.iter().rev().find(|n| {
            let (x, y, w, h) = self.rect(n);
            wx >= x && wx <= x + w && wy >= y && wy <= y + h
        }).map(|n| n.id.clone())
    }

    fn select(&mut self, sel: Option<Selection>, cx: &mut Context<Self>) {
        if self.selection != sel {
            self.selection = sel;
            self.rebuild_inspector(cx);
        }
        cx.notify();
    }

    fn rebuild_inspector(&mut self, cx: &mut Context<Self>) {
        self._inspector_subs.clear();
        self.label_input = None;
        self.body_editor = None;
        self.edge_input = None;
        match self.selection.clone() {
            Some(Selection::Node(id)) => {
                let Some(n) = self.wf.node(&id).cloned() else { return };
                let label = cx.new(|cx| {
                    let mut i = TextInput::new("ラベル", cx);
                    i.set_content(n.label.clone(), cx);
                    i
                });
                let body = cx.new(|cx| Editor::new(&n.body, EditorOptions::compact("このノードでエージェントが行うことを、具体的に書く"), cx));
                let id2 = id.clone();
                self._inspector_subs.push(cx.subscribe(&label, move |this: &mut Self, input, _: &InputChanged, cx| {
                    let v = input.read(cx).content().to_string();
                    if let Some(n) = this.wf.node_mut(&id2) {
                        n.label = v;
                        cx.emit(FlowEvent::Changed);
                        cx.notify();
                    }
                }));
                let id3 = id.clone();
                self._inspector_subs.push(cx.subscribe(&body, move |this: &mut Self, ed, e: &EditorEvent, cx| {
                    if let EditorEvent::Changed = e {
                        let v = ed.read(cx).text().to_string();
                        if let Some(n) = this.wf.node_mut(&id3) {
                            n.body = v;
                            cx.emit(FlowEvent::Changed);
                        }
                    }
                }));
                self.label_input = Some(label);
                self.body_editor = Some(body);
            }
            Some(Selection::Edge(i)) => {
                let Some(e) = self.wf.edges.get(i).cloned() else { return };
                let input = cx.new(|cx| {
                    let mut t = TextInput::new("yes / no など", cx);
                    t.set_content(e.label.clone(), cx);
                    t
                });
                self._inspector_subs.push(cx.subscribe(&input, move |this: &mut Self, input, _: &InputChanged, cx| {
                    let v = input.read(cx).content().to_string();
                    if let Some(e) = this.wf.edges.get_mut(i) {
                        e.label = v;
                        cx.emit(FlowEvent::Changed);
                        cx.notify();
                    }
                }));
                self.edge_input = Some(input);
            }
            None => {}
        }
    }

    pub fn add_node(&mut self, kind: NodeKind, cx: &mut Context<Self>) {
        let label = match kind {
            NodeKind::Terminal => "完了",
            NodeKind::Step => "新しいステップ",
            NodeKind::Decision => "条件を満たした?",
            NodeKind::Skill => "skill: name",
            NodeKind::Agent => "reviewer",
            NodeKind::Context => "AGENTS.md を読む",
            NodeKind::Loop => "最大 3 回まで",
            NodeKind::Human => "人が確認する",
        };
        let id = self.wf.fresh_id(kind.slug());
        // 選択中のノードの下（または右）に置き、自動でつなぐ
        let (pos, from) = match &self.selection {
            Some(Selection::Node(sel)) => {
                let n = self.wf.node(sel).cloned();
                match n {
                    Some(n) => {
                        let (x, y, w, h) = self.rect(&n);
                        let p = if self.wf.direction == Direction::LR { (x + w + 70.0, y) } else { (x, y + h + 60.0) };
                        (p, Some(n.id))
                    }
                    None => (self.view_center(), None),
                }
            }
            _ => (self.view_center(), None),
        };
        self.wf.nodes.push(Node { id: id.clone(), kind, label: label.into(), body: String::new(), pos: Some(pos) });
        if let Some(f) = from {
            self.wf.connect(&f, &id);
        }
        self.select(Some(Selection::Node(id)), cx);
        cx.emit(FlowEvent::Changed);
    }

    fn view_center(&self) -> (f32, f32) {
        let Some(b) = self.bounds else { return (0.0, 0.0) };
        let (x, y) = self.to_world(point(b.left() + b.size.width * 0.4, b.top() + b.size.height * 0.45));
        (x - 80.0, y - 30.0)
    }

    fn delete_selection(&mut self, _: &DeleteSelection, _: &mut Window, cx: &mut Context<Self>) {
        match self.selection.take() {
            Some(Selection::Node(id)) => self.wf.remove_node(&id),
            Some(Selection::Edge(i)) if i < self.wf.edges.len() => {
                self.wf.edges.remove(i);
            }
            _ => return,
        }
        self.rebuild_inspector(cx);
        cx.emit(FlowEvent::Changed);
        cx.notify();
    }

    fn fit_view(&mut self, _: &FitView, _: &mut Window, cx: &mut Context<Self>) {
        self.fit();
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let Some(b) = self.bounds else { return };
        let c = point(b.left() + b.size.width / 2.0, b.top() + b.size.height / 2.0);
        self.zoom_at(c, factor);
        cx.notify();
    }

    fn zoom_at(&mut self, at: Point<Pixels>, factor: f32) {
        let (wx, wy) = self.to_world(at);
        self.zoom = (self.zoom * factor).clamp(0.25, 2.5);
        let o = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        self.pan = (f32::from(at.x - o.x) - wx * self.zoom, f32::from(at.y - o.y) - wy * self.zoom);
    }

    fn zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(1.2, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by(1.0 / 1.2, cx);
    }

    pub fn auto_layout(&mut self, cx: &mut Context<Self>) {
        for n in &mut self.wf.nodes {
            n.pos = None;
        }
        self.ensure_positions();
        self.fit();
        cx.emit(FlowEvent::Changed);
        cx.notify();
    }

    fn auto_layout_action(&mut self, _: &AutoLayout, _: &mut Window, cx: &mut Context<Self>) {
        self.auto_layout(cx);
    }

    fn deselect(&mut self, _: &Deselect, _: &mut Window, cx: &mut Context<Self>) {
        self.select(None, cx);
    }

    fn toggle_direction(&mut self, cx: &mut Context<Self>) {
        self.wf.direction = if self.wf.direction == Direction::TD { Direction::LR } else { Direction::TD };
        self.auto_layout(cx);
    }

    // ---------- マウス ----------

    fn on_canvas_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        // 辺のラベルや辺の近くをクリックしたら辺を選ぶ
        if let Some(i) = self.edge_at(e.position) {
            self.select(Some(Selection::Edge(i)), cx);
            return;
        }
        self.drag = Some(Drag::Pan { start: e.position, pan0: self.pan });
        self.select(None, cx);
    }

    fn on_node_down(&mut self, id: &str, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        cx.stop_propagation();
        if e.click_count >= 2 {
            if let Some(r) = self.wf.node(id).and_then(Node::reference) {
                cx.emit(FlowEvent::OpenRef(r));
            }
            return;
        }
        let (wx, wy) = self.to_world(e.position);
        let (x, y) = self.wf.node(id).and_then(|n| n.pos).unwrap_or((0.0, 0.0));
        self.drag = Some(Drag::Node { id: id.to_string(), grab: point(wx - x, wy - y), moved: false });
        self.select(Some(Selection::Node(id.to_string())), cx);
    }

    fn on_port_down(&mut self, id: &str, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        cx.stop_propagation();
        self.drag = Some(Drag::Connect { from: id.to_string(), to: e.position });
        cx.notify();
    }

    fn on_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let hover = self.node_at(e.position);
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
        if e.pressed_button != Some(MouseButton::Left) {
            if self.drag.is_some() {
                self.finish_drag(e.position, cx);
            }
            return;
        }
        let world = self.to_world(e.position);
        match &mut self.drag {
            Some(Drag::Node { id, grab, moved }) => {
                let id = id.clone();
                let (gx, gy) = (grab.x, grab.y);
                *moved = true;
                // 8 の倍数に吸着させ、並びを揃えやすくする
                let snap = |v: f32| (v / 8.0).round() * 8.0;
                if let Some(n) = self.wf.node_mut(&id) {
                    n.pos = Some((snap(world.0 - gx), snap(world.1 - gy)));
                }
                cx.notify();
            }
            Some(Drag::Pan { start, pan0 }) => {
                let d = e.position - *start;
                self.pan = (pan0.0 + f32::from(d.x), pan0.1 + f32::from(d.y));
                cx.notify();
            }
            Some(Drag::Connect { to, .. }) => {
                *to = e.position;
                cx.notify();
            }
            None => {}
        }
    }

    fn on_up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_drag(e.position, cx);
    }

    fn finish_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Node { moved: true, .. }) => cx.emit(FlowEvent::Changed),
            Some(Drag::Connect { from, .. }) => {
                if let Some(to) = self.node_at(at)
                    && self.wf.connect(&from, &to)
                {
                    let i = self.wf.edges.len() - 1;
                    self.select(Some(Selection::Edge(i)), cx);
                    cx.emit(FlowEvent::Changed);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_scroll(&mut self, e: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(20.));
        if e.modifiers.platform || e.modifiers.control {
            let factor = (1.0 + f32::from(d.y) * 0.004).clamp(0.8, 1.25);
            self.zoom_at(e.position, factor);
        } else {
            self.pan.0 += f32::from(d.x);
            self.pan.1 += f32::from(d.y);
        }
        cx.stop_propagation();
        cx.notify();
    }

    // ---------- 辺の形 ----------

    /// 辺の 3 次ベジェの 4 点（画面の座標）。戻る辺は横へ回り込む。
    fn edge_curve(&self, e: &Edge, back: bool) -> Option<[Point<Pixels>; 4]> {
        let a = self.wf.node(&e.from)?;
        let b = self.wf.node(&e.to)?;
        let (ax, ay, aw, ah) = self.rect(a);
        let (bx, by, bw, bh) = self.rect(b);
        let z = self.zoom;
        let s = |x: f32, y: f32| self.to_screen(x, y);
        let pts = if self.wf.direction == Direction::LR {
            if back {
                let dy = 70.0 + (ay - by).abs() * 0.1;
                [s(ax + aw / 2.0, ay + ah), s(ax + aw / 2.0, ay + ah + dy), s(bx + bw / 2.0, by + bh + dy), s(bx + bw / 2.0, by + bh)]
            } else {
                let dx = ((bx - (ax + aw)) * 0.5).max(40.0);
                [s(ax + aw, ay + ah / 2.0), s(ax + aw + dx, ay + ah / 2.0), s(bx - dx, by + bh / 2.0), s(bx, by + bh / 2.0)]
            }
        } else if back {
            let right = (ax + aw).max(bx + bw);
            let dx = 60.0 + (ay - by).abs() * 0.08;
            [s(ax + aw, ay + ah / 2.0), s(right + dx, ay + ah / 2.0), s(right + dx, by + bh / 2.0), s(bx + bw, by + bh / 2.0)]
        } else {
            let dy = ((by - (ay + ah)) * 0.5).max(30.0);
            [s(ax + aw / 2.0, ay + ah), s(ax + aw / 2.0, ay + ah + dy), s(bx + bw / 2.0, by - dy), s(bx + bw / 2.0, by)]
        };
        let _ = z;
        Some(pts)
    }

    fn edge_at(&self, p: Point<Pixels>) -> Option<usize> {
        let back = back_edges(&self.wf);
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.wf.edges.iter().enumerate() {
            let Some(c) = self.edge_curve(e, back[i]) else { continue };
            for k in 0..=24 {
                let q = bezier(&c, k as f32 / 24.0);
                let d = ((f32::from(q.x - p.x)).powi(2) + (f32::from(q.y - p.y)).powi(2)).sqrt();
                if d < 8.0 && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
        }
        best.map(|(i, _)| i)
    }

    // ---------- 描画 ----------

    fn render_node(&self, n: &Node, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (x, y, w, h) = self.rect(n);
        let z = self.zoom;
        let p = self.to_screen(x, y);
        let origin = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        let color = theme::node_color(n.kind);
        let selected = self.selection == Some(Selection::Node(n.id.clone()));
        let hovered = self.hover.as_deref() == Some(n.id.as_str());
        let unknown = n.reference().is_some_and(|r| !self.known.contains(&r));
        let has_body = !n.body.trim().is_empty();
        let radius = match n.kind {
            NodeKind::Terminal => h / 2.0,
            NodeKind::Agent => 30.0,
            _ => 12.0,
        } * z;
        let border: Hsla = if selected {
            theme::signal().into()
        } else if unknown {
            theme::alpha(theme::danger(), 0.8)
        } else if hovered {
            theme::alpha(color, 0.75)
        } else {
            theme::alpha(color, 0.32)
        };
        let id_down = n.id.clone();
        let id_port = n.id.clone();
        let port_side_lr = self.wf.direction == Direction::LR;
        let caption: SharedString = match (n.kind, unknown) {
            (_, true) => "見つかりません".into(),
            (NodeKind::Skill | NodeKind::Agent, false) => format!("{} · ダブルクリックで開く", n.kind.label()).into(),
            _ => n.kind.label().into(),
        };
        let glyph_size = 26.0 * z;
        let show_caption = z > 0.55;
        div()
            .id(SharedString::from(format!("node-{}", n.id)))
            .absolute()
            .left(p.x - origin.x)
            .top(p.y - origin.y)
            .w(px(w * z))
            .h(px(h * z))
            .rounded(px(radius))
            .bg(if selected { theme::mix(theme::ink3(), color, 0.07) } else { theme::ink3() })
            .border(px(if selected { 1.5 } else { 1.0 }))
            .border_color(border)
            .when(n.kind == NodeKind::Decision, |d| d.border_dashed())
            .shadow(if selected {
                vec![BoxShadow { color: theme::alpha(theme::signal(), 0.22), offset: point(px(0.), px(0.)), blur_radius: px(24.), spread_radius: px(1.) }]
            } else {
                vec![BoxShadow { color: Hsla { h: 0., s: 0., l: 0., a: 0.45 }, offset: point(px(0.), px(8. * z)), blur_radius: px(22. * z), spread_radius: px(0.) }]
            })
            .flex()
            .items_center()
            .gap(px(10. * z))
            .px(px(12. * z))
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e, w, cx| this.on_node_down(&id_down, e, w, cx)))
            .child(
                div()
                    .flex_none()
                    .size(px(glyph_size + 8.0 * z))
                    .rounded(px(if n.kind == NodeKind::Terminal { (glyph_size + 8.0 * z) / 2.0 } else { 8.0 * z }))
                    .bg(theme::alpha(color, 0.12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::node_glyph(n.kind, glyph_size * 0.7)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1. * z))
                    .child(
                        div()
                            .text_size(px(13. * z))
                            .line_height(px(17. * z))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::bone())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(n.label.clone()),
                    )
                    .when(show_caption, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5. * z))
                                .text_size(px(10. * z))
                                .text_color(if unknown { theme::danger() } else { theme::smoke() })
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .child(caption)
                                .when(has_body, |d| d.child(div().size(px(4. * z)).rounded_full().bg(theme::alpha(color, 0.8)))),
                        )
                    }),
            )
            // 出口のポート。引いてほかのノードへつなぐ
            .child(
                div()
                    .id(SharedString::from(format!("port-{}", n.id)))
                    .absolute()
                    .when(port_side_lr, |d| d.right(px(-7. * z)).top(px(h * z / 2.0 - 7. * z)))
                    .when(!port_side_lr, |d| d.bottom(px(-7. * z)).left(px(w * z / 2.0 - 7. * z)))
                    .size(px(14. * z))
                    .rounded_full()
                    .bg(theme::ink())
                    .border(px(1.5))
                    .border_color(if hovered || selected { Hsla::from(theme::signal()) } else { theme::alpha(color, 0.0) })
                    .cursor_crosshair()
                    .hover(|s| s.bg(theme::signal()))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, e, w, cx| this.on_port_down(&id_port, e, w, cx))),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = (self.zoom * 100.0).round() as u32;
        let dir = if self.wf.direction == Direction::TD { "↓ 縦" } else { "→ 横" };
        div()
            .absolute()
            .top(px(14.))
            .left(px(14.))
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(12.))
            .bg(theme::alpha(theme::ink2(), 0.92))
            .border_1()
            .border_color(theme::hairline_strong())
            .shadow(vec![BoxShadow { color: Hsla { h: 0., s: 0., l: 0., a: 0.5 }, offset: point(px(0.), px(10.)), blur_radius: px(30.), spread_radius: px(0.) }])
            .children(NodeKind::ALL.into_iter().map(|k| {
                div()
                    .id(SharedString::from(format!("add-{}", k.slug())))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(theme::ash())
                    .hover(|s| s.bg(theme::ink4()).text_color(theme::bone()))
                    .child(ui::node_glyph(k, 14.))
                    .child(k.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.add_node(k, cx)))
            }))
            .child(div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(theme::hairline_strong()))
            .child(ui::button("dir", dir, Tone::Ghost).on_click(cx.listener(|this, _, _, cx| this.toggle_direction(cx))))
            .child(ui::button("layout", "整列", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| this.auto_layout(cx))))
            .child(ui::button("fit", "全体", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| {
                this.fit();
                cx.notify();
            })))
            .child(div().w(px(42.)).text_center().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).child(format!("{zoom}%")))
    }

    fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = |label: &'static str| div().text_size(px(10.5)).text_color(theme::smoke()).font_weight(FontWeight::SEMIBOLD).child(label);
        let input_box = |child: gpui::AnyElement| {
            div().px(px(10.)).py(px(6.)).rounded(px(8.)).bg(theme::ink()).border_1().border_color(theme::hairline_strong()).child(child)
        };
        let mut panel = div()
            .id("flow-inspector")
            .absolute()
            .top(px(14.))
            .right(px(14.))
            .bottom(px(14.))
            .w(px(300.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(14.))
            .bg(theme::alpha(theme::ink2(), 0.95))
            .border_1()
            .border_color(theme::hairline_strong())
            .shadow(vec![BoxShadow { color: Hsla { h: 0., s: 0., l: 0., a: 0.55 }, offset: point(px(0.), px(16.)), blur_radius: px(40.), spread_radius: px(0.) }])
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation());

        match self.selection.clone() {
            Some(Selection::Node(id)) => {
                let Some(n) = self.wf.node(&id).cloned() else { return panel };
                let color = theme::node_color(n.kind);
                let incoming = self.wf.edges.iter().filter(|e| e.to == id).count();
                let outgoing = self.wf.edges.iter().filter(|e| e.from == id).count();
                panel = panel
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().size(px(34.)).rounded(px(9.)).bg(theme::alpha(color, 0.14)).flex().items_center().justify_center().child(ui::node_glyph(n.kind, 20.)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(10.5)).text_color(theme::smoke()).child("ノード"))
                                    .child(div().text_size(px(13.)).font_family(theme::MONO).text_color(theme::bone()).child(n.id.clone())),
                            )
                            .child(div().flex_1())
                            .child(div().text_size(px(11.)).text_color(theme::smoke()).child(format!("入 {incoming} · 出 {outgoing}"))),
                    )
                    .child(div().flex().flex_col().gap(px(6.)).child(field("ラベル")).when_some(self.label_input.clone(), |d, i| d.child(input_box(i.into_any_element()))))
                    .child(
                        div().flex().flex_col().gap(px(6.)).child(field("種類")).child(
                            div().flex().flex_wrap().gap(px(5.)).children(NodeKind::ALL.into_iter().map(|k| {
                                let active = k == n.kind;
                                let c = theme::node_color(k);
                                let id = id.clone();
                                div()
                                    .id(SharedString::from(format!("kind-{}", k.slug())))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .h(px(26.))
                                    .px(px(8.))
                                    .rounded(px(7.))
                                    .cursor_pointer()
                                    .text_size(px(11.))
                                    .border_1()
                                    .border_color(if active { theme::alpha(c, 0.7) } else { theme::hairline().into() })
                                    .bg(if active { theme::alpha(c, 0.12) } else { theme::alpha(c, 0.0) })
                                    .text_color(if active { theme::bone() } else { theme::ash() })
                                    .hover(|s| s.bg(theme::ink4()))
                                    .child(ui::node_glyph(k, 12.))
                                    .child(k.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(n) = this.wf.node_mut(&id) {
                                            n.kind = k;
                                            cx.emit(FlowEvent::Changed);
                                            cx.notify();
                                        }
                                    }))
                            })),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(field("指示（## 節として Markdown に書かれます）"))
                            .when_some(self.body_editor.clone(), |d, e| {
                                d.child(div().h(px(200.)).rounded(px(8.)).bg(theme::ink()).border_1().border_color(theme::hairline_strong()).overflow_hidden().child(e))
                            }),
                    )
                    .when_some(n.reference(), |d, r| {
                        let known = self.known.contains(&r);
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .p(px(10.))
                                .rounded(px(8.))
                                .bg(theme::alpha(if known { color } else { theme::danger() }, 0.08))
                                .child(div().flex_1().text_size(px(11.5)).text_color(theme::ash()).child(if known {
                                    format!("{r} を呼び出します")
                                } else {
                                    format!("{r} はリポジトリにありません")
                                }))
                                .when(known, |d| {
                                    d.child(ui::button("open-ref", "開く", Tone::Secondary).on_click(cx.listener(move |_, _, _, cx| cx.emit(FlowEvent::OpenRef(r.clone())))))
                                }),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div().flex().gap(px(8.)).child(ui::button("del-node", "ノードを削除", Tone::Danger).on_click(cx.listener(|this, _, w, cx| this.delete_selection(&DeleteSelection, w, cx)))),
                    );
            }
            Some(Selection::Edge(i)) => {
                let Some(e) = self.wf.edges.get(i).cloned() else { return panel };
                let label_of = |id: &str| self.wf.node(id).map_or(id.to_string(), |n| n.label.clone());
                panel = panel
                    .child(div().flex().flex_col().gap(px(4.)).child(div().text_size(px(10.5)).text_color(theme::smoke()).child("つながり")).child(
                        div().text_size(px(13.)).text_color(theme::bone()).child(format!("{} → {}", label_of(&e.from), label_of(&e.to))),
                    ))
                    .child(div().flex().flex_col().gap(px(6.)).child(field("条件のラベル")).when_some(self.edge_input.clone(), |d, i| d.child(input_box(i.into_any_element()))))
                    .child(
                        div().flex().flex_col().gap(px(6.)).child(field("線の種類")).child(div().flex().gap(px(6.)).children(
                            [(EdgeStyle::Solid, "実線"), (EdgeStyle::Dotted, "点線"), (EdgeStyle::Thick, "太線")].into_iter().map(|(st, label)| {
                                let active = e.style == st;
                                ui::button(SharedString::from(format!("style-{label}")), label, if active { Tone::Secondary } else { Tone::Ghost }).on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(e) = this.wf.edges.get_mut(i) {
                                        e.style = st;
                                        cx.emit(FlowEvent::Changed);
                                        cx.notify();
                                    }
                                }))
                            }),
                        )),
                    )
                    .child(div().flex_1())
                    .child(ui::button("del-edge", "つながりを削除", Tone::Danger).on_click(cx.listener(|this, _, w, cx| this.delete_selection(&DeleteSelection, w, cx))));
            }
            None => {
                let loops = back_edges(&self.wf).iter().filter(|b| **b).count();
                let counts: Vec<(NodeKind, usize)> = NodeKind::ALL.iter().map(|k| (*k, self.wf.nodes.iter().filter(|n| n.kind == *k).count())).filter(|(_, c)| *c > 0).collect();
                panel = panel
                    .child(ui::eyebrow("ワークフロー"))
                    .child(div().flex().flex_col().gap(px(6.)).child(field("名前")).child(input_box(self.name_input.clone().into_any_element())))
                    .child(div().flex().flex_col().gap(px(6.)).child(field("説明（いつ使うか）")).child(input_box(self.desc_input.clone().into_any_element())))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(stat(self.wf.nodes.len().to_string(), "ノード"))
                            .child(stat(self.wf.edges.len().to_string(), "つながり"))
                            .child(stat(loops.to_string(), "ループ")),
                    )
                    .child(div().flex().flex_wrap().gap(px(6.)).children(counts.into_iter().map(|(k, c)| ui::chip(format!("{} {c}", k.label()), theme::node_color(k)))))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .line_height(px(18.))
                            .text_color(theme::smoke())
                            .child("ツールバーからノードを追加。選択中のノードの後ろに自動でつながります。")
                            .child("ノードの下の点をドラッグして別のノードへつなぐ。")
                            .child("⌘ + スクロールで拡大、ドラッグで移動、⌫ で削除。"),
                    );
            }
        }
        panel
    }
}

fn stat(value: String, label: &'static str) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(10.))
        .rounded(px(10.))
        .bg(theme::ink3())
        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(26.)).line_height(px(28.)).text_color(theme::bone()).child(value))
        .child(div().text_size(px(10.5)).text_color(theme::smoke()).child(label))
}


pub fn bezier(c: &[Point<Pixels>; 4], t: f32) -> Point<Pixels> {
    let u = 1.0 - t;
    let f = |a: Pixels, b: Pixels, cc: Pixels, d: Pixels| {
        px(u * u * u * f32::from(a) + 3.0 * u * u * t * f32::from(b) + 3.0 * u * t * t * f32::from(cc) + t * t * t * f32::from(d))
    };
    point(f(c[0].x, c[1].x, c[2].x, c[3].x), f(c[0].y, c[1].y, c[2].y, c[3].y))
}

/// 辺を描く。矢印と、流れを表す光の粒を付ける。
#[allow(clippy::too_many_arguments)]
pub fn paint_edge(c: &[Point<Pixels>; 4], color: Hsla, width: f32, dashed: bool, arrow: f32, pulse: Option<f32>, window: &mut Window) {
    let mut b = PathBuilder::stroke(px(width));
    if dashed {
        b = b.dash_array(&[px(6.), px(5.)]);
    }
    b.move_to(c[0]);
    b.cubic_bezier_to(c[3], c[1], c[2]);
    if let Ok(p) = b.build() {
        window.paint_path(p, color);
    }
    if arrow > 0.0 {
        let tip = c[3];
        let before = bezier(c, 0.96);
        let dx = f32::from(tip.x - before.x);
        let dy = f32::from(tip.y - before.y);
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let (ux, uy) = (dx / len, dy / len);
        let l = arrow;
        let w = arrow * 0.55;
        let base = point(tip.x - px(ux * l), tip.y - px(uy * l));
        ui::fill_points(&[tip, point(base.x - px(uy * w), base.y + px(ux * w)), point(base.x + px(uy * w), base.y - px(ux * w))], color, window);
    }
    if let Some(t) = pulse {
        let p = bezier(c, t);
        let mut glow = color;
        glow.a *= 0.25;
        ui::circle(p, 5.5, glow, window);
        let mut core = color;
        core.a = (core.a * 1.6).min(1.0);
        ui::circle(p, 2.2, core, window);
    }
}

impl Render for FlowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.fitted && self.bounds.is_some() {
            self.fit();
            self.fitted = true;
        }
        let back = back_edges(&self.wf);
        let curves: Vec<Option<[Point<Pixels>; 4]>> = self.wf.edges.iter().zip(&back).map(|(e, b)| self.edge_curve(e, *b)).collect();
        let edge_data: Vec<(Option<[Point<Pixels>; 4]>, bool, EdgeStyle, Hsla, bool)> = self
            .wf
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let from_color = self.wf.node(&e.from).map_or(theme::ash(), |n| theme::node_color(n.kind));
                let selected = self.selection == Some(Selection::Edge(i));
                let related = matches!(&self.selection, Some(Selection::Node(id)) if *id == e.from || *id == e.to)
                    || self.hover.as_ref().is_some_and(|h| *h == e.from || *h == e.to);
                let color: Hsla = if selected {
                    theme::signal().into()
                } else if back[i] {
                    theme::alpha(theme::kind_color(hc_core::model::Kind::Command), if related { 0.95 } else { 0.6 })
                } else {
                    theme::alpha(from_color, if related { 0.9 } else { 0.42 })
                };
                (curves[i], back[i], e.style, color, selected || related)
            })
            .collect();
        let connecting = match &self.drag {
            Some(Drag::Connect { from, to }) => self.wf.node(from).map(|n| {
                let (x, y, w, h) = self.rect(n);
                let start = if self.wf.direction == Direction::LR { self.to_screen(x + w, y + h / 2.0) } else { self.to_screen(x + w / 2.0, y + h) };
                (start, *to)
            }),
            _ => None,
        };
        let t = self.started.elapsed().as_secs_f32();
        // 選択やホバーに関係する辺だけを動かし、何もしていないときは描き直さない
        let animate = !self.reduce_motion && (self.selection.is_some() || self.hover.is_some());
        let zoom = self.zoom;
        let pan = self.pan;
        let entity = cx.entity();

        // 辺のラベル
        let labels: Vec<_> = self
            .wf
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.label.is_empty())
            .filter_map(|(i, e)| {
                let c = curves[i]?;
                let m = bezier(&c, 0.5);
                Some((i, e.label.clone(), m, back[i]))
            })
            .collect();
        let origin = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        let selection = self.selection.clone();

        div()
            .id("flow")
            .key_context("Flow")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme::ink())
            .on_action(cx.listener(Self::delete_selection))
            .on_action(cx.listener(Self::fit_view))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::auto_layout_action))
            .on_action(cx.listener(Self::deselect))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_canvas_down))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        entity.update(cx, |this, _| {
                            this.bounds = Some(bounds);
                        });
                    },
                    move |bounds, _, window, _| {
                        // 点の格子。拡大に合わせて間隔を変える
                        let step = 24.0 * zoom;
                        if step > 8.0 {
                            let ox = pan.0.rem_euclid(step);
                            let oy = pan.1.rem_euclid(step);
                            let cols = (f32::from(bounds.size.width) / step) as i32 + 2;
                            let rows = (f32::from(bounds.size.height) / step) as i32 + 2;
                            let dot = theme::alpha(theme::bone(), 0.055);
                            for r in 0..rows {
                                for c in 0..cols {
                                    let p = point(bounds.left() + px(ox + c as f32 * step), bounds.top() + px(oy + r as f32 * step));
                                    window.paint_quad(gpui::fill(Bounds::new(p, size(px(1.2), px(1.2))), dot));
                                }
                            }
                        }
                        for (i, (curve, back, style, color, hot)) in edge_data.iter().enumerate() {
                            let Some(c) = curve else { continue };
                            let width = match style {
                                EdgeStyle::Thick => 2.6,
                                _ => if *hot { 1.9 } else { 1.4 },
                            } * zoom.clamp(0.6, 1.4);
                            let pulse = (animate && *hot && !*back).then(|| (t * 0.32 + i as f32 * 0.137).fract());
                            paint_edge(c, *color, width, *back || *style == EdgeStyle::Dotted, 9.0 * zoom.clamp(0.6, 1.3), pulse, window);
                        }
                        if let Some((a, b)) = connecting {
                            let dy = f32::from(b.y - a.y).abs().max(40.0) * 0.5;
                            let c = [a, point(a.x, a.y + px(dy)), point(b.x, b.y - px(dy)), b];
                            paint_edge(&c, theme::signal().into(), 1.8, true, 9.0, None, window);
                            ui::circle(b, 4.0, theme::signal(), window);
                        }
                        if animate {
                            window.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(labels.into_iter().map(|(i, label, m, back)| {
                let selected = selection == Some(Selection::Edge(i));
                let c = if back { theme::kind_color(hc_core::model::Kind::Command) } else { theme::ash() };
                div()
                    .id(("edge-label", i))
                    .absolute()
                    .left(m.x - origin.x - px(30.))
                    .top(m.y - origin.y - px(11.))
                    .w(px(60.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(8.))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .rounded(px(10.))
                            .bg(theme::ink2())
                            .border_1()
                            .border_color(if selected { theme::signal().into() } else { theme::alpha(c, 0.45) })
                            .text_size(px(10.5 * zoom.clamp(0.8, 1.2)))
                            .text_color(theme::mix(c, theme::bone(), 0.3))
                            .whitespace_nowrap()
                            .child(label),
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus);
                        cx.stop_propagation();
                        this.select(Some(Selection::Edge(i)), cx);
                    }))
            }))
            .children(self.wf.nodes.clone().iter().map(|n| self.render_node(n, cx)))
            .when(self.wf.nodes.is_empty(), |d| {
                d.child(div().absolute().size_full().flex().items_center().justify_center().child(ui::empty_state("ノードがありません", "上のツールバーからノードを追加しましょう。")))
            })
            .child(self.render_toolbar(cx))
            .child(self.render_minimap())
            .when(self.show_inspector, |d| d.child(self.render_inspector(cx)))
    }
}

impl FlowView {
    fn render_minimap(&self) -> impl IntoElement + use<> {
        let (x0, y0, x1, y1) = self.world_bounds();
        let (ww, wh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let (mw, mh) = (168.0f32, 108.0f32);
        let s = ((mw - 16.0) / ww).min((mh - 16.0) / wh);
        let rects: Vec<(f32, f32, f32, f32, Hsla)> = self
            .wf
            .nodes
            .iter()
            .map(|n| {
                let (x, y, w, h) = self.rect(n);
                (8.0 + (x - x0) * s, 8.0 + (y - y0) * s, (w * s).max(3.0), (h * s).max(2.0), theme::alpha(theme::node_color(n.kind), 0.8))
            })
            .collect();
        // 表示中の範囲
        let view = self.bounds.map(|b| {
            let (vx0, vy0) = self.to_world(b.origin);
            let (vx1, vy1) = self.to_world(point(b.right() - px(if self.show_inspector { 320. } else { 0. }), b.bottom()));
            (8.0 + (vx0 - x0) * s, 8.0 + (vy0 - y0) * s, (vx1 - vx0) * s, (vy1 - vy0) * s)
        });
        let right = if self.show_inspector { 328.0 } else { 14.0 };
        div()
            .absolute()
            .bottom(px(14.))
            .right(px(right))
            .w(px(mw))
            .h(px(mh))
            .rounded(px(10.))
            .bg(theme::alpha(theme::ink2(), 0.9))
            .border_1()
            .border_color(theme::hairline_strong())
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        for (x, y, w, h, c) in &rects {
                            window.paint_quad(gpui::fill(Bounds::new(point(b.left() + px(*x), b.top() + px(*y)), size(px(*w), px(*h))), *c).corner_radii(px(1.5)));
                        }
                        if let Some((x, y, w, h)) = view {
                            let r = Bounds::new(point(b.left() + px(x), b.top() + px(y)), size(px(w.max(4.0)), px(h.max(4.0))));
                            window.paint_quad(gpui::outline(r, theme::alpha(theme::signal(), 0.6), gpui::BorderStyle::Solid));
                        }
                    },
                )
                .size_full(),
            )
    }
}
