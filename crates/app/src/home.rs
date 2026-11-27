//! ホーム。リポジトリの登録と一覧。背景には、ハーネスを織物に見立てた糸を描く。
use crate::state::{AppState, ClaudeStatus};
use crate::theme;
use crate::ui::{self, Tone};
use gpui::{
    App, Bounds, Context, EventEmitter, ExternalPaths, FontWeight, MouseButton, PathPromptOptions,
    Pixels, Point, SharedString, Window, canvas, div, point, prelude::*, px,
};
use hc_core::model::{Inventory, Kind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub enum HomeEvent {
    Open(PathBuf),
}

#[derive(Clone)]
struct RepoInfo {
    inventory: Inventory,
    score: Option<u32>,
}

pub struct Home {
    error: Option<SharedString>,
    opened: Instant,
    reduce_motion: bool,
    info: HashMap<PathBuf, RepoInfo>,
    mouse: Option<Point<Pixels>>,
}

impl EventEmitter<HomeEvent> for Home {}

pub fn validate_repo(path: &Path) -> Result<PathBuf, String> {
    if !path.is_dir() {
        return Err(format!("{} はフォルダーではありません。", path.display()));
    }
    path.canonicalize().map_err(|e| e.to_string())
}

/// サンプルを展開する。既にあれば上書きしない（利用者の変更を残す）。
pub fn extract_sample(root: &Path) -> std::io::Result<PathBuf> {
    let dir = root.join("sample").join("pocket-ledger");
    for (rel, text) in crate::sample_files::FILES {
        let p = dir.join(rel);
        if p.exists() {
            continue;
        }
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, text)?;
    }
    dir.canonicalize()
}

/// 織物の印。縦糸と横糸を交互に重ねる。
pub fn logo(size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let s = f32::from(b.size.width);
            let o = b.origin;
            let p = |x: f32, y: f32| point(o.x + px(x * s), o.y + px(y * s));
            let w = (s / 8.5).max(1.6);
            let gap = 0.13;
            let rows = [0.27, 0.5, 0.73];
            let cols = [0.27, 0.5, 0.73];
            // 横糸
            for (ri, y) in rows.iter().enumerate() {
                let mut x0 = 0.1;
                for (ci, x) in cols.iter().enumerate() {
                    let over = (ri + ci) % 2 == 0;
                    if !over {
                        ui::stroke_points(&[p(x0, *y), p(x - gap, *y)], w, theme::signal(), window);
                        x0 = x + gap;
                    }
                }
                ui::stroke_points(&[p(x0, *y), p(0.9, *y)], w, theme::signal(), window);
            }
            // 縦糸
            for (ci, x) in cols.iter().enumerate() {
                let mut y0 = 0.1;
                for (ri, y) in rows.iter().enumerate() {
                    let over = (ri + ci) % 2 == 0;
                    if over {
                        ui::stroke_points(&[p(*x, y0), p(*x, y - gap)], w, theme::bone(), window);
                        y0 = y + gap;
                    }
                }
                ui::stroke_points(&[p(*x, y0), p(*x, 0.9)], w, theme::bone(), window);
            }
        },
    )
    .size(px(size))
    .flex_none()
}

const THREAD_COLORS: [Kind; 7] = [Kind::Context, Kind::Agent, Kind::Command, Kind::Skill, Kind::Workflow, Kind::Hook, Kind::Mcp];

/// 背景の糸。左から右へ流れ、マウスの近くでわずかにたわむ。
fn paint_loom(b: Bounds<Pixels>, t: f32, intro: f32, mouse: Option<Point<Pixels>>, window: &mut Window) {
    let w = f32::from(b.size.width);
    let h = f32::from(b.size.height);
    let n = 26;
    // 縦糸
    for i in 0..14 {
        let x = b.left() + px(w * (0.38 + i as f32 * 0.048));
        ui::stroke_points(&[point(x, b.top()), point(x, b.bottom())], 1.0, theme::alpha(theme::bone(), 0.022), window);
    }
    for i in 0..n {
        let f = i as f32 / (n - 1) as f32;
        let base_y = h * (0.12 + 0.8 * f);
        let color = theme::kind_color(THREAD_COLORS[i % THREAD_COLORS.len()]);
        let amp = 18.0 + 26.0 * ((i as f32 * 1.7).sin() * 0.5 + 0.5);
        let speed = 0.12 + 0.05 * ((i * 7 % 5) as f32);
        let phase = i as f32 * 0.63;
        let steps = 52;
        let reveal = (intro * 1.6 - f * 0.6).clamp(0.0, 1.0);
        if reveal <= 0.0 {
            continue;
        }
        let end = (steps as f32 * ui::ease_out(reveal)) as usize;
        let mut pts = Vec::with_capacity(end + 1);
        for k in 0..=end {
            let u = k as f32 / steps as f32;
            // 左の文字の領域では糸を薄く平らにし、右へ向かって大きく波打たせる
            let open = ((u - 0.3) / 0.4).clamp(0.0, 1.0);
            let mut y = base_y + amp * open * (u * 7.0 + t * speed * 6.0 + phase).sin() + 8.0 * (u * 19.0 - t * 0.7 + phase).sin() * open;
            let x = b.left() + px(w * u);
            if let Some(m) = mouse {
                let dx = f32::from(m.x - x);
                let dy = f32::from(m.y - b.top()) - y;
                let d2 = dx * dx + dy * dy;
                y -= dy * 0.35 * (-d2 / 18000.0).exp();
            }
            pts.push(point(x, b.top() + px(y)));
        }
        let alpha = 0.08 + 0.14 * ((i as f32 * 2.3 + t * 0.4).sin() * 0.5 + 0.5);
        ui::stroke_points(&pts, 1.2, theme::alpha(color, alpha), window);
        // 糸の上を進む光
        if pts.len() > 4 {
            let k = ((t * speed * 0.9 + phase * 0.31).fract() * (pts.len() - 1) as f32) as usize;
            let q = pts[k.min(pts.len() - 1)];
            ui::circle(q, 6.0, theme::alpha(color, 0.07), window);
            ui::circle(q, 1.8, theme::alpha(color, 0.75), window);
        }
    }
}

impl Home {
    pub fn new(reduce_motion: bool, cx: &mut Context<Self>) -> Home {
        let mut h = Home { error: None, opened: Instant::now(), reduce_motion, info: HashMap::new(), mouse: None };
        h.load_info(cx);
        if !reduce_motion {
            // 糸の動きは 20fps に抑え、ウィンドウが前面にないときは止める
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                    let active = cx.update(|cx| cx.active_window().is_some()).unwrap_or(false);
                    if this.update(cx, |_, cx| if active { cx.notify() }).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        h
    }

    fn load_info(&mut self, cx: &mut Context<Self>) {
        let repos: Vec<PathBuf> = cx.global::<AppState>().settings.repos.iter().map(|r| r.path.clone()).collect();
        let store = cx.global::<AppState>().store.clone();
        for path in repos {
            if self.info.contains_key(&path) || !path.exists() {
                continue;
            }
            let score = store.load_analysis(&path).map(|a| a.scores.overall());
            let p = path.clone();
            let task = cx.background_executor().spawn(async move { hc_core::scan::scan(&p).inventory });
            cx.spawn(async move |this, cx| {
                let inventory = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.info.insert(path, RepoInfo { inventory, score });
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn add(&mut self, path: &Path, cx: &mut Context<Self>) {
        match validate_repo(path) {
            Ok(path) => {
                self.error = None;
                AppState::register(cx, path.clone());
                cx.emit(HomeEvent::Open(path));
            }
            Err(m) => self.error = Some(m.into()),
        }
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("登録".into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.add(&path, cx));
            }
        })
        .detach();
    }

    fn open_sample(&mut self, cx: &mut Context<Self>) {
        let root = cx.global::<AppState>().store.root().to_path_buf();
        match extract_sample(&root) {
            Ok(p) => self.add(&p, cx),
            Err(e) => {
                self.error = Some(format!("サンプルを用意できませんでした: {e}").into());
                cx.notify();
            }
        }
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let intro = if self.reduce_motion { 1.0 } else { (self.opened.elapsed().as_millis() as f32 / theme::INTRO_MS as f32).min(1.0) };
        let t = ui::start_time().elapsed().as_secs_f32();
        let mouse = self.mouse;
        let mut repos = cx.global::<AppState>().settings.repos.clone();
        repos.sort_by(|a, b| b.last_opened.cmp(&a.last_opened));
        let status = cx.global::<AppState>().claude_status.clone();
        let rise = |delay: f32| {
            let k = ((intro - delay) / 0.45).clamp(0.0, 1.0);
            (ui::ease_out(k), 18.0 * (1.0 - ui::ease_out(k)))
        };
        let (a1, d1) = rise(0.05);
        let (a2, d2) = rise(0.16);
        let (a3, d3) = rise(0.28);
        let (a4, d4) = rise(0.4);
        let wide = f32::from(window.viewport_size().width) > 1180.0;

        div()
            .id("home")
            .relative()
            .size_full()
            .bg(theme::ink())
            .text_color(theme::bone())
            .overflow_hidden()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(p) = paths.paths().first() {
                    this.add(p, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, _| this.mouse = Some(e.position)))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        paint_loom(b, t, intro, mouse, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            // 左側の文字を読みやすくする暗がり
            .child(div().absolute().top_0().left_0().bottom_0().w(px(720.)).bg(gpui::linear_gradient(90., gpui::linear_color_stop(theme::alpha(theme::ink(), 0.0), 1.0), gpui::linear_color_stop(theme::alpha(theme::ink(), 0.92), 0.0))))
            .child(div().id("drag").absolute().top_0().left_0().right_0().h(px(44.)).on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()))
            .child(
                div()
                    .absolute()
                    .top(px(18.))
                    .right(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.5))
                    .text_color(theme::ash())
                    .child(div().size(px(7.)).rounded_full().bg(match status {
                        ClaudeStatus::Ready => theme::signal(),
                        ClaudeStatus::Checking => theme::warn(),
                        ClaudeStatus::Problem(_) => theme::danger(),
                    }))
                    .child(match &status {
                        ClaudeStatus::Ready => "Claude Code 接続済み".to_string(),
                        ClaudeStatus::Checking => "Claude Code を確認中".to_string(),
                        ClaudeStatus::Problem(m) => m.clone(),
                    }),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .px(px(88.))
                    .gap(px(64.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(560.))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(px(28.))
                            .child(div().flex().items_center().gap(px(12.)).opacity(a1).mt(px(d1)).child(logo(26.)).child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::ash()).child("CC HARNESS CODE")))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .opacity(a2)
                                    .mt(px(d2))
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(48.))
                                    .line_height(px(60.))
                                    .child(div().child("AI ハーネスを、"))
                                    .child(div().text_color(theme::signal()).child("ひとつの画面で。")),
                            )
                            .child(
                                div()
                                    .opacity(a3)
                                    .mt(px(d3))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .text_size(px(15.))
                                    .line_height(px(25.))
                                    .text_color(theme::ash())
                                    .child("AGENTS.md、スキル、エージェント、ワークフロー、フック。")
                                    .child("散らばったハーネスを一枚の織物として見渡し、フロー図で編み、")
                                    .child("Claude に評価させ、自分で良くしていく。AI ハーネスのための IDE。"),
                            )
                            .child(
                                div()
                                    .opacity(a4)
                                    .mt(px(d4))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(ui::button("add", "リポジトリを登録", Tone::Primary).h(px(40.)).px(px(18.)).text_size(px(13.5)).on_click(cx.listener(|this, _, _, cx| this.choose(cx))))
                                    .child(ui::button("sample", "サンプルで試す", Tone::Secondary).h(px(40.)).px(px(18.)).text_size(px(13.5)).on_click(cx.listener(|this, _, _, cx| this.open_sample(cx))))
                                    .child(div().pl(px(6.)).text_size(px(12.)).text_color(theme::smoke()).child("フォルダーのドロップでも登録できます")),
                            )
                            .when_some(self.error.clone(), |d, e| d.child(div().text_size(px(12.5)).text_color(theme::danger()).child(e)))
                            .child(
                                div().opacity(a4).flex().gap(px(22.)).pt(px(16.)).children(
                                    [("全体図", "参照を糸でたどる"), ("フロー図", "mermaid を直接編む"), ("自律改善", "評価と適用を繰り返す")].into_iter().enumerate().map(|(i, (t1, t2))| {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .pl(px(12.))
                                            .border_l_1()
                                            .border_color(theme::alpha(theme::kind_color(THREAD_COLORS[i * 2]), 0.6))
                                            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(t1))
                                            .child(div().text_size(px(11.5)).text_color(theme::smoke()).child(t2))
                                    }),
                                ),
                            ),
                    )
                    .when(wide || !repos.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .items_end()
                                .child(
                                    div()
                                        .id("repos")
                                        .w(px(440.))
                                        .max_h(px(560.))
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.))
                                        .opacity(a3)
                                        .when(!repos.is_empty(), |d| d.child(div().pb(px(4.)).child(ui::eyebrow("最近のリポジトリ"))))
                                        .children(repos.into_iter().enumerate().map(|(i, r)| {
                                            let info = self.info.get(&r.path).cloned();
                                            let exists = r.path.exists();
                                            let path = r.path.clone();
                                            let rm = r.path.clone();
                                            div()
                                                .id(("repo", i))
                                                .group("repo")
                                                .p(px(16.))
                                                .rounded(px(16.))
                                                .bg(theme::alpha(theme::ink2(), 0.86))
                                                .border_1()
                                                .border_color(theme::hairline())
                                                .flex()
                                                .flex_col()
                                                .gap(px(12.))
                                                .when(exists, |d| d.cursor_pointer().hover(|s| s.border_color(theme::alpha(theme::signal(), 0.5)).bg(theme::alpha(theme::ink3(), 0.95))).on_click(cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::Open(path.clone())))))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(14.))
                                                        .child(
                                                            div()
                                                                .relative()
                                                                .size(px(44.))
                                                                .child(ui::score_ring(info.as_ref().and_then(|i| i.score), 44., 3., intro))
                                                                .child(div().absolute().inset_0().flex().items_center().justify_center().font_weight(FontWeight::SEMIBOLD).text_size(px(17.)).child(info.as_ref().and_then(|i| i.score).map_or("—".into(), |s| s.to_string()))),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(2.))
                                                                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(r.name.clone()))
                                                                .child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).whitespace_nowrap().overflow_hidden().child(ui::middle_ellipsis(&ui::tilde(&r.path), 40))),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("rm", i))
                                                                .invisible()
                                                                .group_hover("repo", |s| s.visible())
                                                                .px(px(8.))
                                                                .h(px(24.))
                                                                .flex()
                                                                .items_center()
                                                                .rounded(px(6.))
                                                                .text_size(px(11.))
                                                                .text_color(theme::smoke())
                                                                .hover(|s| s.bg(theme::ink4()).text_color(theme::danger()))
                                                                .child("登録解除")
                                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    AppState::unregister(cx, &rm);
                                                                    cx.notify();
                                                                })),
                                                        ),
                                                )
                                                .child(match (&info, exists) {
                                                    (_, false) => div().text_size(px(12.)).text_color(theme::danger()).child("フォルダーが見つかりません").into_any_element(),
                                                    (Some(info), _) => {
                                                        // 種類ごとの数を、色付きの帯で表す
                                                        let total = info.inventory.items.len().max(1) as f32;
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(8.))
                                                            .child(div().flex().h(px(4.)).rounded(px(2.)).overflow_hidden().gap(px(2.)).children(Kind::ALL.into_iter().filter(|k| info.inventory.count(*k) > 0).map(|k| {
                                                                div().h_full().w(gpui::relative(info.inventory.count(k) as f32 / total)).bg(theme::kind_color(k))
                                                            })))
                                                            .child(div().flex().flex_wrap().gap(px(10.)).children(Kind::ALL.into_iter().filter(|k| info.inventory.count(*k) > 0).map(|k| {
                                                                div().flex().items_center().gap(px(5.)).text_size(px(11.)).text_color(theme::ash()).child(div().size(px(5.)).rounded_full().bg(theme::kind_color(k))).child(format!("{} {}", k.label_ja(), info.inventory.count(k)))
                                                            })))
                                                            .into_any_element()
                                                    }
                                                    (None, _) => div().flex().items_center().gap(px(8.)).child(ui::spinner(12., theme::ash())).child(div().text_size(px(11.)).text_color(theme::smoke()).child("走査中")).into_any_element(),
                                                })
                                        })),
                                ),
                        )
                    }),
            )
            .child(div().absolute().bottom(px(20.)).left(px(88.)).text_size(px(11.)).text_color(theme::smoke()).child(format!("v{} · Rust + gpui · ローカルの claude -p で動きます", env!("CARGO_PKG_VERSION"))))
    }
}
