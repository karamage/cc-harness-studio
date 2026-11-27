//! インサイトの画面。点数、レーダー、指摘、提案。提案の差分の部品もここに置く。
use crate::ja_text;
use crate::theme;
use crate::ui::{self, Tone};
use crate::workspace::{Job, Workspace, diff_counts};
use gpui::{AnyElement, Bounds, Context, FontWeight, Pixels, SharedString, Window, canvas, div, point, prelude::*, px};
use hc_core::diff::{Diff, LineKind, diff};
use hc_core::model::{Axis, Finding, Proposal, ProposalStatus, Scores, Severity};
use std::f32::consts::TAU;

pub fn diff_view(d: &Diff) -> impl IntoElement + use<> {
    div().flex().flex_col().py(px(6.)).font_family(theme::MONO).text_size(px(12.)).line_height(px(19.)).children(d.lines.iter().map(|l| {
        let (bg, fg, mark) = match l.kind {
            LineKind::Added => (theme::alpha(theme::signal(), 0.08), theme::mix(theme::signal(), theme::bone(), 0.4), "+"),
            LineKind::Removed => (theme::alpha(theme::danger(), 0.08), theme::mix(theme::danger(), theme::bone(), 0.35), "−"),
            LineKind::Same => (theme::alpha(theme::ink(), 0.0), theme::ash(), " "),
            LineKind::Fold => (theme::alpha(theme::bone(), 0.03), theme::smoke(), "⋯"),
        };
        let no = l.new_no.or(l.old_no).map(|n| n.to_string()).unwrap_or_default();
        div()
            .flex()
            .bg(bg)
            .child(div().flex_none().w(px(44.)).pr(px(10.)).text_right().text_color(theme::smoke()).child(no))
            .child(div().flex_none().w(px(16.)).text_color(fg).child(mark))
            .child(div().flex_1().min_w_0().pr(px(12.)).text_color(fg).child(if l.text.is_empty() { " ".to_string() } else { l.text.clone() }))
    }))
}

fn radar(ai: Option<Scores>, base: Scores, size: f32, progress: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let c = b.center();
            let r = size / 2.0 - 34.0;
            let n = Axis::ALL.len();
            let at = |i: usize, v: f32| {
                let a = i as f32 / n as f32 * TAU - std::f32::consts::FRAC_PI_2;
                point(c.x + px(r * v * a.cos()), c.y + px(r * v * a.sin()))
            };
            for ring in [0.25, 0.5, 0.75, 1.0] {
                let mut pts: Vec<_> = (0..n).map(|i| at(i, ring)).collect();
                pts.push(pts[0]);
                ui::stroke_points(&pts, 1.0, theme::alpha(theme::bone(), if ring == 1.0 { 0.12 } else { 0.06 }), window);
            }
            for i in 0..n {
                ui::stroke_points(&[c, at(i, 1.0)], 1.0, theme::alpha(theme::bone(), 0.06), window);
            }
            let p = ui::ease_out(progress);
            let mut bp: Vec<_> = Axis::ALL.iter().enumerate().map(|(i, a)| at(i, base.get(*a) as f32 / 100.0 * p)).collect();
            bp.push(bp[0]);
            let mut path = gpui::PathBuilder::stroke(px(1.2)).dash_array(&[px(4.), px(4.)]);
            path.move_to(bp[0]);
            for q in &bp[1..] {
                path.line_to(*q);
            }
            if let Ok(pp) = path.build() {
                window.paint_path(pp, theme::alpha(theme::ash(), 0.6));
            }
            if let Some(s) = &ai {
                let pts: Vec<_> = Axis::ALL.iter().enumerate().map(|(i, a)| at(i, s.get(*a) as f32 / 100.0 * p)).collect();
                ui::fill_points(&pts, theme::alpha(theme::signal(), 0.13), window);
                let mut closed = pts.clone();
                closed.push(pts[0]);
                ui::stroke_points(&closed, 1.8, theme::signal(), window);
                for (i, q) in pts.iter().enumerate() {
                    ui::circle(*q, 4.0, theme::axis_color(Axis::ALL[i]), window);
                    ui::circle(*q, 1.6, theme::ink(), window);
                }
            }
        },
    )
    .size(px(size))
}

fn card() -> gpui::Div {
    div().p(px(22.)).rounded(px(18.)).bg(theme::ink2()).border_1().border_color(theme::hairline())
}

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::Error => "重大",
        Severity::Warn => "注意",
        Severity::Info => "提案",
    }
}

impl Workspace {
    pub(crate) fn render_live(&self, title: String, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = &self.running else { return div().into_any_element() };
        let secs = r.started.elapsed().as_secs();
        let n = r.log.len();
        div()
            .p(px(22.))
            .rounded(px(18.))
            .bg(theme::mix(theme::ink2(), theme::signal(), 0.03))
            .border_1()
            .border_color(theme::alpha(theme::signal(), 0.28))
            .flex()
            .gap(px(22.))
            .child(
                div()
                    .flex_none()
                    .w(px(220.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().flex().items_center().gap(px(10.)).child(ui::spinner(18., theme::signal())).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title)))
                    .child(div().flex().items_baseline().gap(px(6.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(44.)).line_height(px(46.)).child(format!("{}:{:02}", secs / 60, secs % 60))).child(div().text_size(px(11.)).text_color(theme::smoke()).child("経過")))
                    .child(div().text_size(px(12.)).text_color(theme::ash()).child(format!("{} ファイルを読みました", r.reads)))
                    .child(div().text_size(px(11.)).line_height(px(17.)).text_color(theme::smoke()).child("Claude は読み取り専用で動きます。変更は提案として返り、アプリが検証してから書き込みます。"))
                    .child(ui::button("cancel-live", "中断する", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| this.cancel_job(cx)))),
            )
            .child(div().flex_1().min_w_0().flex().flex_col().justify_end().gap(px(3.)).font_family(theme::MONO).text_size(px(11.5)).line_height(px(19.)).children(r.log.iter().skip(n.saturating_sub(10)).enumerate().map(|(i, (_, line))| {
                let age = (n.min(10) - i) as f32;
                let (verb, rest) = line.split_at(line.char_indices().nth(4).map_or(line.len(), |(k, _)| k));
                div()
                    .flex()
                    .gap(px(10.))
                    .opacity((1.15 - age * 0.09).clamp(0.25, 1.0))
                    .child(div().flex_none().w(px(36.)).text_color(if verb.starts_with("考察") { theme::signal() } else { theme::smoke() }).child(verb.trim().to_string()))
                    .child(div().flex_1().min_w_0().text_color(if age <= 1.0 { theme::bone() } else { theme::ash() }).whitespace_nowrap().overflow_hidden().text_ellipsis().child(rest.trim().to_string()))
            })))
            .into_any_element()
    }

    pub(crate) fn proposal_card(&self, round: Option<usize>, p: &Proposal, actionable: bool, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("{}:{}", round.map_or("a".to_string(), |r| r.to_string()), p.id);
        let open = self.expanded.contains(&key);
        let color = theme::axis_color(p.axis);
        let exists = self.project.root.join(&p.path).exists();
        let (status_label, status_color) = match p.status {
            ProposalStatus::Pending => (None, theme::ash()),
            ProposalStatus::Applied => (Some("適用済み"), theme::signal()),
            ProposalStatus::Rejected => (Some("見送り"), theme::smoke()),
            ProposalStatus::Blocked => (Some("書き込み不可"), theme::danger()),
        };
        let d = open.then(|| diff(&self.project.read(&p.path), &p.content, 3));
        let (id_a, id_r, key2) = (p.id.clone(), p.id.clone(), key.clone());
        div()
            .flex()
            .flex_col()
            .rounded(px(14.))
            .bg(theme::ink3())
            .border_1()
            .border_color(if p.status == ProposalStatus::Applied { theme::alpha(theme::signal(), 0.3) } else { theme::hairline().into() })
            .overflow_hidden()
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .gap(px(14.))
                    .child(div().flex_none().w(px(3.)).rounded(px(2.)).bg(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()).child(p.title.clone()))
                                    .child(ui::chip(p.axis.label(), color))
                                    .when(p.impact > 0, |d| d.child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::signal()).child(format!("+{}", p.impact))))
                                    .child(div().flex_1())
                                    .when_some(status_label, |d, s| d.child(div().text_size(px(11.)).text_color(status_color).child(s))),
                            )
                            .child(div().flex().items_center().gap(px(6.)).text_size(px(11.5)).font_family(theme::MONO).text_color(theme::ash()).child(if exists { "更新" } else { "新規" }).child(p.path.clone()))
                            .child(ja_text::ja(p.rationale.clone(), 12.5, 19., theme::ash()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .pt(px(4.))
                                    .child(ui::button(SharedString::from(format!("diff-{key}")), if open { "差分を閉じる" } else { "差分を見る" }, Tone::Ghost).on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.expanded.remove(&key2) {
                                            this.expanded.insert(key2.clone());
                                        }
                                        cx.notify();
                                    })))
                                    .child(div().flex_1())
                                    .when(actionable && p.status == ProposalStatus::Pending, |d| {
                                        d.child(ui::button(SharedString::from(format!("rej-{key}")), "見送る", Tone::Ghost).on_click(cx.listener(move |this, _, _, cx| this.reject_proposal(round, &id_r, cx))))
                                            .child(ui::button(SharedString::from(format!("app-{key}")), "適用する", Tone::Primary).on_click(cx.listener(move |this, _, _, cx| this.apply_proposal(round, &id_a, cx))))
                                    }),
                            ),
                    ),
            )
            .when_some(d, |el, d| {
                el.child(div().border_t_1().border_color(theme::hairline()).bg(theme::ink()).child(div().px(px(16.)).pt(px(10.)).child(diff_counts(d.added, d.removed))).child(div().id(SharedString::from(format!("dv-{key}"))).max_h(px(380.)).overflow_y_scroll().child(diff_view(&d))))
            })
            .into_any_element()
    }

    fn finding_row(&self, f: &Finding, i: usize, ai: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = theme::severity_color(f.severity);
        let path = f.path.clone();
        div()
            .id(("finding", i))
            .flex()
            .gap(px(14.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(theme::ink3())
            .border_1()
            .border_color(theme::hairline())
            .when(path.is_some(), |d| d.cursor_pointer().hover(|s| s.border_color(theme::hairline_strong())))
            .child(div().flex_none().mt(px(2.)).px(px(7.)).h(px(20.)).flex().items_center().rounded(px(6.)).bg(theme::alpha(c, 0.12)).text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c).child(severity_label(f.severity)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().flex().items_center().gap(px(8.)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(theme::bone()).child(f.title.clone())).when(ai, |d| d.child(div().text_size(px(10.5)).text_color(theme::signal()).child("✦ Claude"))))
                    .child(ja_text::ja(f.detail.clone(), 12., 18., theme::ash()))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .text_size(px(10.5))
                            .font_family(theme::MONO)
                            .text_color(theme::smoke())
                            .child(div().text_color(theme::axis_color(f.axis)).child(f.axis.label()))
                            .when_some(f.path.clone(), |d, p| d.child(p))
                            .when_some(f.rule.clone(), |d, r| d.child(r)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(p) = &path {
                    let p = p.clone();
                    this.open_doc(&p, cx);
                }
            }))
    }

    pub(crate) fn render_insights(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let a = self.analysis.clone();
        let base = self.project.baseline.clone();
        let progress = (self.opened.elapsed().as_secs_f32() / 1.4).min(1.0);
        let score = a.as_ref().map(|a| a.scores.overall());
        let shown = score.unwrap_or(base.overall());
        let auditing = matches!(self.running.as_ref().map(|r| &r.job), Some(Job::Audit));
        let busy = self.running.is_some();
        let mut findings: Vec<(Finding, bool)> = a.as_ref().map(|a| a.findings.iter().map(|f| (f.clone(), true)).collect()).unwrap_or_default();
        findings.extend(self.project.findings.iter().map(|f| (f.clone(), false)));
        findings.sort_by(|x, y| y.0.severity.cmp(&x.0.severity).then(y.1.cmp(&x.1)));
        let filter = self.axis_filter;
        let shown_findings: Vec<_> = findings.iter().filter(|(f, _)| filter.is_none_or(|a| f.axis == a)).cloned().collect();
        let meta = a.as_ref().map(|a| {
            let mut parts = vec![ui::ago(a.created_at), a.model.label().to_string()];
            if let Some(h) = &a.head {
                parts.push(h.clone());
            }
            parts.join(" · ")
        });

        div()
            .id("insights")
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
                            .gap(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(ui::display("インサイト", ""))
                                    .child(div().text_size(px(13.)).text_color(theme::ash()).child(match &meta {
                                        Some(m) => format!("最後の解析: {m}"),
                                        None => "まだ Claude で解析していません。静的な検査の結果を表示しています。".into(),
                                    })),
                            )
                            .child(div().flex_1())
                            .when(!busy, |d| d.child(ui::button("analyze", if a.is_some() { "✦ もう一度解析" } else { "✦ Claude で解析" }, Tone::Primary).on_click(cx.listener(|this, _, _, cx| this.start_audit(cx))))),
                    )
                    .when(auditing, |d| d.child(self.render_live("ハーネスを解析中".into(), cx)))
                    .when_some(self.last_error.clone().filter(|_| !busy), |d, e| d.child(div().p(px(14.)).rounded(px(12.)).bg(theme::alpha(theme::danger(), 0.08)).border_1().border_color(theme::alpha(theme::danger(), 0.3)).text_size(px(12.5)).text_color(theme::danger()).child(e)))
                    .child(
                        div()
                            .flex()
                            .gap(px(16.))
                            .child(
                                card()
                                    .w(px(280.))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(div().w_full().child(ui::eyebrow(if score.is_some() { "総合点 · Claude の評価" } else { "総合点 · 静的な検査" })))
                                    .child(
                                        div()
                                            .relative()
                                            .size(px(176.))
                                            .child(ui::score_ring(Some(shown), 176., 7., progress))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .inset_0()
                                                    .flex()
                                                    .flex_col()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(72.)).line_height(px(72.)).text_color(theme::bone()).child(((shown as f32) * ui::ease_out(progress)).round().to_string()))
                                                    .child(div().text_size(px(11.)).text_color(theme::smoke()).child("/ 100")),
                                            ),
                                    )
                                    .child(div().text_size(px(12.)).text_center().line_height(px(18.)).text_color(theme::ash()).child(match score {
                                        Some(s) if s >= 80 => "自律的に動ける土台が整っています",
                                        Some(s) if s >= 60 => "基本はあります。検証と境界を厚くしましょう",
                                        Some(_) => "エージェントが迷いやすい状態です",
                                        None => "Claude の解析で内容の質まで評価できます",
                                    })),
                            )
                            .child(
                                card()
                                    .w(px(330.))
                                    .flex_none()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(div().flex().items_center().child(ui::eyebrow("5 つの観点")).child(div().flex_1()).child(
                                        div().flex().items_center().gap(px(10.)).text_size(px(10.5)).text_color(theme::smoke()).child(div().flex().items_center().gap(px(4.)).child(div().w(px(10.)).h(px(2.)).bg(theme::signal())).child("Claude")).child(div().flex().items_center().gap(px(4.)).child(div().w(px(10.)).h(px(1.)).bg(theme::ash())).child("静的")),
                                    ))
                                    .child(
                                        div()
                                            .relative()
                                            .size(px(286.))
                                            .child(radar(a.as_ref().map(|a| a.scores.clone()), base.clone(), 286., progress))
                                            .children(Axis::ALL.iter().enumerate().map(|(i, ax)| {
                                                let ang = i as f32 / 5.0 * TAU - std::f32::consts::FRAC_PI_2;
                                                let (x, y) = (143.0 + 128.0 * ang.cos(), 143.0 + 128.0 * ang.sin());
                                                let v = a.as_ref().map_or(base.get(*ax), |a| a.scores.get(*ax));
                                                div()
                                                    .absolute()
                                                    .left(px(x - 40.))
                                                    .top(px(y - 14.))
                                                    .w(px(80.))
                                                    .flex()
                                                    .flex_col()
                                                    .items_center()
                                                    .child(div().text_size(px(10.5)).text_color(theme::axis_color(*ax)).child(ax.label()))
                                                    .child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::bone()).child(v.to_string()))
                                            })),
                                    ),
                            )
                            .child(
                                card()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.))
                                    .child(ui::eyebrow("観点ごとの内訳"))
                                    .children(Axis::ALL.into_iter().map(|ax| {
                                        let b = base.get(ax);
                                        let v = a.as_ref().map(|a| a.scores.get(ax));
                                        let shown = v.unwrap_or(b);
                                        let c = theme::axis_color(ax);
                                        let p = ui::ease_out(progress);
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_baseline()
                                                    .child(div().flex_1().text_size(px(12.5)).text_color(theme::bone()).child(ax.label()))
                                                    .when(v.is_some(), |d| d.child(div().mr(px(10.)).text_size(px(10.5)).font_family(theme::MONO).text_color(theme::smoke()).child(format!("静的 {b}"))))
                                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(22.)).line_height(px(22.)).text_color(theme::score_color(shown)).child(shown.to_string())),
                                            )
                                            .child(
                                                div()
                                                    .relative()
                                                    .h(px(6.))
                                                    .rounded(px(3.))
                                                    .bg(theme::ink4())
                                                    .child(div().absolute().left_0().top_0().h_full().rounded(px(3.)).w(gpui::relative(shown as f32 / 100.0 * p)).bg(c))
                                                    .when(v.is_some(), |d| d.child(div().absolute().top(px(-3.)).h(px(12.)).w(px(2.)).left(gpui::relative(b as f32 / 100.0)).bg(theme::ash()))),
                                            )
                                    })),
                            ),
                    )
                    .child(
                        card()
                            .flex()
                            .gap(px(32.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.))
                                    .child(ui::eyebrow("リポジトリの読み取り"))
                                    .child(ja_text::ja(a.as_ref().map_or_else(|| "解析すると、Claude がこのリポジトリの目的、技術スタック、エージェントが繰り返しそうな作業を読み取り、ハーネスの足りない部分を指摘します。".to_string(), |a| a.summary.clone()), 13.5, 24., theme::bone())),
                            )
                            .when_some(a.as_ref(), |d, a| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .w(px(340.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(16.))
                                        .when(!a.stack.is_empty(), |d| d.child(div().flex().flex_col().gap(px(8.)).child(ui::eyebrow("技術スタック")).child(div().flex().flex_wrap().gap(px(6.)).children(a.stack.iter().map(|s| ui::chip(s.clone(), theme::ash()))))))
                                        .when(!a.recurring_tasks.is_empty(), |d| {
                                            d.child(div().flex().flex_col().gap(px(6.)).child(ui::eyebrow("繰り返す作業")).children(a.recurring_tasks.iter().take(5).map(|t| div().flex().gap(px(8.)).child(div().text_size(px(12.5)).text_color(theme::signal()).child("→")).child(div().flex_1().min_w_0().child(ja_text::ja(t.clone(), 12.5, 19., theme::ash()))))))
                                        })
                                        .when(!a.strengths.is_empty(), |d| {
                                            d.child(div().flex().flex_col().gap(px(6.)).child(ui::eyebrow("良い点")).children(a.strengths.iter().take(3).map(|t| div().flex().gap(px(8.)).child(div().text_size(px(12.5)).text_color(theme::kind_color(hc_core::model::Kind::Skill)).child("✓")).child(div().flex_1().min_w_0().child(ja_text::ja(t.clone(), 12.5, 19., theme::ash()))))))
                                        }),
                                )
                            }),
                    )
                    .when_some(a.as_ref().filter(|a| !a.proposals.is_empty()), |d, an| {
                        let pending = an.proposals.iter().filter(|p| p.status == ProposalStatus::Pending).count();
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.))
                                .child(div().flex().items_baseline().gap(px(12.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(28.)).child("改善案")).child(div().text_size(px(12.)).text_color(theme::smoke()).child(format!("{} 件 · 未判断 {pending}", an.proposals.len()))))
                                .children(an.proposals.iter().map(|p| self.proposal_card(None, p, true, cx))),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(28.)).child("指摘"))
                                    .child(div().text_size(px(12.)).text_color(theme::smoke()).child(format!("{} 件", findings.len())))
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(4.))
                                            .child(filter_chip("すべて", filter.is_none(), theme::bone(), None, cx))
                                            .children(Axis::ALL.into_iter().map(|ax| {
                                                let n = findings.iter().filter(|(f, _)| f.axis == ax).count();
                                                filter_chip_owned(format!("{} {n}", ax.label()), filter == Some(ax), theme::axis_color(ax), Some(ax), cx)
                                            })),
                                    ),
                            )
                            .children(shown_findings.iter().enumerate().map(|(i, (f, ai))| self.finding_row(f, i, *ai, cx)))
                            .when(shown_findings.is_empty(), |d| d.child(ui::empty_state("指摘はありません", "この観点では問題が見つかりませんでした。"))),
                    ),
            )
    }
}

fn filter_chip(label: &'static str, on: bool, color: gpui::Rgba, axis: Option<Axis>, cx: &mut Context<Workspace>) -> impl IntoElement + use<> {
    filter_chip_owned(label.to_string(), on, color, axis, cx)
}

fn filter_chip_owned(label: String, on: bool, color: gpui::Rgba, axis: Option<Axis>, cx: &mut Context<Workspace>) -> impl IntoElement + use<> {
    div()
        .id(SharedString::from(format!("fc-{label}")))
        .px(px(10.))
        .h(px(26.))
        .flex()
        .items_center()
        .rounded(px(13.))
        .cursor_pointer()
        .text_size(px(11.5))
        .border_1()
        .border_color(if on { theme::alpha(color, 0.6) } else { theme::hairline().into() })
        .bg(if on { theme::alpha(color, 0.1) } else { theme::alpha(color, 0.0) })
        .text_color(if on { theme::bone() } else { theme::ash() })
        .hover(|s| s.text_color(theme::bone()))
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.axis_filter = axis;
            cx.notify();
        }))
}
