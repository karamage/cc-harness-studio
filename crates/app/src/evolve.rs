//! 自律改善ループの画面。評価 → 提案 → 適用 → 再評価を、目標点か上限の周回まで繰り返す。
use crate::theme;
use crate::ui::{self, Tone};
use crate::workspace::{Job, Workspace};
use gpui::{Bounds, Context, FontWeight, Pixels, SharedString, Window, canvas, div, point, prelude::*, px};
use hc_core::model::{Axis, ProposalStatus, Scores};

fn stepper(id: &'static str, value: u32, step: u32, min: u32, max: u32, suffix: &'static str, cx: &mut Context<Workspace>, set: fn(&mut Workspace, u32)) -> impl IntoElement + use<> {
    let btn = |key: &'static str, glyph: &'static str| {
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .bg(theme::ink4())
            .text_color(theme::ash())
            .cursor_pointer()
            .hover(|s| s.bg(theme::ink5()).text_color(theme::bone()))
            .child(glyph)
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(btn("dec", "−").on_click(cx.listener(move |this, _, _, cx| {
            set(this, value.saturating_sub(step).max(min));
            cx.notify();
        })))
        .child(div().w(px(60.)).text_center().flex().items_baseline().justify_center().gap(px(3.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(28.)).line_height(px(30.)).child(value.to_string())).child(div().text_size(px(10.5)).text_color(theme::smoke()).child(suffix)))
        .child(btn("inc", "+").on_click(cx.listener(move |this, _, _, cx| {
            set(this, (value + step).min(max));
            cx.notify();
        })))
}

fn chart(points: Vec<Scores>, target: u32, progress: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (l, t) = (b.left() + px(36.), b.top() + px(14.));
            let w = f32::from(b.size.width) - 52.0;
            let h = f32::from(b.size.height) - 40.0;
            let y_of = |v: f32| t + px(h * (1.0 - v / 100.0));
            for g in [0.0, 25.0, 50.0, 75.0, 100.0] {
                ui::stroke_points(&[point(l, y_of(g)), point(l + px(w), y_of(g))], 1.0, theme::alpha(theme::bone(), 0.05), window);
            }
            // 目標の線
            let mut tp = gpui::PathBuilder::stroke(px(1.2)).dash_array(&[px(5.), px(5.)]);
            tp.move_to(point(l, y_of(target as f32)));
            tp.line_to(point(l + px(w), y_of(target as f32)));
            if let Ok(p) = tp.build() {
                window.paint_path(p, theme::alpha(theme::signal(), 0.5));
            }
            let n = points.len();
            if n == 0 {
                return;
            }
            let x_of = |i: usize| if n == 1 { l + px(w / 2.0) } else { l + px(w * i as f32 / (n - 1) as f32) };
            let p = ui::ease_out(progress);
            for ax in Axis::ALL {
                let pts: Vec<_> = points.iter().enumerate().map(|(i, s)| point(x_of(i), y_of(s.get(ax) as f32 * p))).collect();
                ui::stroke_points(&pts, 1.0, theme::alpha(theme::axis_color(ax), 0.45), window);
            }
            let overall: Vec<_> = points.iter().enumerate().map(|(i, s)| point(x_of(i), y_of(s.overall() as f32 * p))).collect();
            // 線の下の面
            if n > 1 {
                let mut area = overall.clone();
                area.push(point(x_of(n - 1), y_of(0.0)));
                area.push(point(x_of(0), y_of(0.0)));
                ui::fill_points(&area, theme::alpha(theme::signal(), 0.06), window);
            }
            ui::stroke_points(&overall, 2.4, theme::signal(), window);
            for (i, q) in overall.iter().enumerate() {
                let last = i == n - 1;
                if last {
                    ui::circle(*q, 9.0, theme::alpha(theme::signal(), 0.18), window);
                }
                ui::circle(*q, 4.5, theme::signal(), window);
                ui::circle(*q, 2.0, theme::ink(), window);
            }
        },
    )
    .size_full()
}

impl Workspace {
    pub(crate) fn render_evolve(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let cfg = &self.evolve;
        let rounds = self.journal.rounds.clone();
        let running_round = match self.running.as_ref().map(|r| &r.job) {
            Some(Job::Evolve(n)) => Some(*n),
            _ => None,
        };
        let busy = self.running.is_some();
        let progress = (self.opened.elapsed().as_secs_f32() / 1.6).min(1.0);
        let first = rounds.first().map(|r| r.scores.overall());
        let last = rounds.last().map(|r| r.scores.overall());
        let delta = match (first, last) {
            (Some(a), Some(b)) if rounds.len() > 1 => Some(b as i32 - a as i32),
            _ => None,
        };
        let mode_btn = |label: &'static str, auto: bool, cx: &mut Context<Self>| {
            let on = cfg.auto == auto;
            div()
                .id(SharedString::from(format!("mode-{label}")))
                .flex_1()
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(if on { theme::ink() } else { theme::ash() })
                .when(on, |d| d.bg(theme::bone()))
                .when(!on, |d| d.hover(|s| s.text_color(theme::bone())))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.evolve.auto = auto;
                    cx.notify();
                }))
        };

        div()
            .id("evolve")
            .size_full()
            .overflow_y_scroll()
            .bg(theme::ink())
            .child(
                div()
                    .max_w(px(1120.))
                    .mx_auto()
                    .px(px(40.))
                    .py(px(36.))
                    .flex()
                    .flex_col()
                    .gap(px(22.))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(20.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(ui::display("自律改善ループ", ""))
                                    .child(div().w(px(640.)).child(crate::ja_text::ja("Claude がハーネスを評価し、最も弱い観点を直す変更を提案します。アプリが安全なパスか確かめて書き込み、もう一度評価する。目標点に届くか、予定の周回を終えるまで繰り返します。", 13., 21., theme::ash()))),
                            )
                            .child(div().flex_1())
                            .when_some(last, |d, s| {
                                d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_end()
                                        .child(div().flex().items_baseline().gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(64.)).line_height(px(64.)).text_color(theme::score_color(s)).child(s.to_string())).when_some(delta, |d, dl| {
                                            d.child(div().text_size(px(15.)).font_family(theme::MONO).text_color(if dl >= 0 { theme::signal() } else { theme::danger() }).child(format!("{}{dl}", if dl >= 0 { "+" } else { "" })))
                                        }))
                                        .child(div().text_size(px(11.)).text_color(theme::smoke()).child(format!("{} 周の記録", rounds.len()))),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(16.))
                            .child(
                                div()
                                    .w(px(360.))
                                    .flex_none()
                                    .p(px(22.))
                                    .rounded(px(18.))
                                    .bg(theme::ink2())
                                    .border_1()
                                    .border_color(theme::hairline())
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.))
                                    .child(ui::eyebrow("ループの設定"))
                                    .child(div().flex().items_center().child(div().flex_1().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).child("目標の点数")).child(div().text_size(px(11.)).text_color(theme::smoke()).child("届いたら止める"))).child(stepper("target", cfg.target, 5, 50, 100, "点", cx, |w, v| w.evolve.target = v)))
                                    .child(div().flex().items_center().child(div().flex_1().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).child("最大の周回")).child(div().text_size(px(11.)).text_color(theme::smoke()).child("1 周 = 評価と変更"))).child(stepper("rounds", cfg.rounds, 1, 1, 8, "周", cx, |w, v| w.evolve.rounds = v)))
                                    .child(div().flex().flex_col().gap(px(8.)).child(div().text_size(px(13.)).child("変更の適用")).child(div().flex().p(px(3.)).gap(px(3.)).rounded(px(9.)).bg(theme::ink()).border_1().border_color(theme::hairline()).child(mode_btn("自動で適用", true, cx)).child(mode_btn("1 周ずつ承認", false, cx))))
                                    .child(div().flex().flex_col().gap(px(8.)).child(div().text_size(px(13.)).child("重視すること")).child(div().px(px(10.)).py(px(7.)).rounded(px(8.)).bg(theme::ink()).border_1().border_color(theme::hairline_strong()).child(self.focus_input.clone())))
                                    .child(if cfg.active || busy {
                                        ui::button("stop-evolve", "ループを止める", Tone::Danger).on_click(cx.listener(|this, _, _, cx| this.cancel_job(cx))).into_any_element()
                                    } else {
                                        ui::button("start-evolve", "✦ 自律改善を始める", Tone::Primary).h(px(38.)).on_click(cx.listener(|this, _, _, cx| this.start_evolve(cx))).into_any_element()
                                    })
                                    .child(div().text_size(px(11.)).line_height(px(17.)).text_color(theme::smoke()).child("書き込めるのは AGENTS.md / CLAUDE.md、.claude/ 配下のスキル・エージェント・コマンド、.harness/ だけです。各周の変更はバックアップされ、いつでも元に戻せます。")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(22.))
                                    .rounded(px(18.))
                                    .bg(theme::ink2())
                                    .border_1()
                                    .border_color(theme::hairline())
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(div().flex().items_center().child(ui::eyebrow("周ごとの点数")).child(div().flex_1()).child(div().flex().gap(px(10.)).children(Axis::ALL.into_iter().map(|a| div().flex().items_center().gap(px(4.)).text_size(px(10.5)).text_color(theme::smoke()).child(div().w(px(10.)).h(px(2.)).bg(theme::axis_color(a))).child(a.label())))))
                                    .child(div().relative().w_full().h(px(300.)).child(div().absolute().inset_0().child(chart(rounds.iter().map(|r| r.scores.clone()).collect(), cfg.target, progress)))
                                        .children([100u32, 75, 50, 25, 0].into_iter().map(|v| {
                                            div().absolute().left_0().w(px(28.)).top(px(14.0 + 260.0 * (1.0 - v as f32 / 100.0) - 7.0)).text_right().text_size(px(10.)).font_family(theme::MONO).text_color(theme::smoke()).child(v.to_string())
                                        })).when(rounds.is_empty(), |d| {
                                        d.child(div().absolute().inset_0().flex().items_center().justify_center().child(ui::empty_state("まだ記録がありません", "ループを始めると、周ごとの点数がここに描かれます。点線は目標の点数です。")))
                                    }))
                                    .child(div().flex().pl(px(36.)).pr(px(16.)).justify_between().text_size(px(10.5)).font_family(theme::MONO).text_color(theme::smoke()).children(rounds.iter().map(|r| div().child(format!("R{}", r.index))))),
                            ),
                    )
                    .when_some(running_round, |d, n| d.child(self.render_live(format!("第 {n} 周 · 評価と提案"), cx)))
                    .when(cfg.waiting && !busy, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .p(px(16.))
                                .rounded(px(14.))
                                .bg(theme::alpha(theme::signal(), 0.06))
                                .border_1()
                                .border_color(theme::alpha(theme::signal(), 0.3))
                                .child(div().size(px(8.)).rounded_full().bg(theme::signal()))
                                .child(div().flex_1().text_size(px(13.)).child("この周の提案を適用するか見送るかを決めてから、次の周へ進みます。"))
                                .child(ui::button("next-round", "次の周へ →", Tone::Primary).on_click(cx.listener(|this, _, _, cx| this.continue_evolve(cx)))),
                        )
                    })
                    .children(rounds.iter().enumerate().rev().map(|(ri, r)| {
                        let prev = ri.checked_sub(1).and_then(|p| rounds.get(p)).map(|p| p.scores.overall());
                        let s = r.scores.overall();
                        let dl = prev.map(|p| s as i32 - p as i32);
                        let applied = r.proposals.iter().filter(|p| p.status == ProposalStatus::Applied).count();
                        let latest = ri == rounds.len() - 1;
                        let can_rollback = applied > 0 && r.backup.as_ref().is_some_and(|b| b.exists());
                        div()
                            .flex()
                            .gap(px(20.))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(110.))
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .gap(px(2.))
                                    .child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).child(format!("第 {} 周", r.index)))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(48.)).line_height(px(50.)).text_color(theme::score_color(s)).child(s.to_string()))
                                    .when_some(dl, |d, dl| d.child(div().text_size(px(12.)).font_family(theme::MONO).text_color(if dl >= 0 { theme::signal() } else { theme::danger() }).child(format!("{}{dl}", if dl >= 0 { "+" } else { "" }))))
                                    .child(div().text_size(px(10.5)).text_color(theme::smoke()).child(ui::ago(r.started_at))),
                            )
                            .child(div().flex_none().w(px(1.)).bg(theme::hairline()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .pb(px(12.))
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(12.))
                                            .child(div().flex_1().min_w_0().child(crate::ja_text::ja(r.summary.clone(), 13., 21., theme::ash())))
                                            .when(can_rollback, |d| d.child(ui::button(SharedString::from(format!("rb-{ri}")), "この周を元に戻す", Tone::Ghost).on_click(cx.listener(move |this, _, _, cx| this.rollback_round(ri, cx))))),
                                    )
                                    .child(div().flex().gap(px(6.)).children(Axis::ALL.into_iter().map(|a| {
                                        let v = r.scores.get(a);
                                        div().flex().items_center().gap(px(6.)).px(px(8.)).h(px(22.)).rounded(px(6.)).bg(theme::ink2()).text_size(px(10.5)).child(div().text_color(theme::axis_color(a)).child(a.label())).child(div().font_family(theme::MONO).text_color(theme::bone()).child(v.to_string()))
                                    })))
                                    .children(r.proposals.iter().map(|p| self.proposal_card(Some(ri), p, latest && !busy, cx))),
                            )
                    })),
            )
    }
}
