//! リポジトリを開いた画面。サイドバー、タブ、エディタと図、インスペクタ、AI の仕事をまとめる。
use crate::ai_task::run_ai;
use crate::atlas::{Atlas, AtlasEvent};
use crate::editor::{Editor, EditorEvent, EditorOptions};
use crate::flow::{FlowEvent, FlowView};
use crate::preview;
use crate::project::Project;
use crate::state::{AppState, ClaudeStatus};
use crate::text_input::{InputChanged, InputSubmit, TextInput};
use crate::theme;
use crate::ui::{self, Tone};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, Hsla, KeyBinding, MouseButton, SharedString, Subscription, Window, actions, div,
    point, prelude::*, px,
};
use hc_ai::prompt::AuditInput;
use hc_ai::runner::RunEvent;
use hc_core::apply;
use hc_core::model::{Analysis, Axis, Journal, Kind, ProposalStatus, Round, now_secs};
use hc_core::tokens;
use hc_core::workflow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

actions!(
    workspace,
    [
        Save,
        OpenPalette,
        CloseTab,
        ShowAtlas,
        ShowInsights,
        ShowEvolve,
        GoHome,
        NewWorkflow,
        Analyze,
        CycleMode,
        NextTab,
        PrevTab,
        CloseModal,
        PaletteUp,
        PaletteDown,
        PaletteConfirm,
        ToggleSidebar,
        ImproveFile,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let w = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("cmd-s", Save, w),
        KeyBinding::new("cmd-k", OpenPalette, w),
        KeyBinding::new("cmd-p", OpenPalette, w),
        KeyBinding::new("cmd-w", CloseTab, w),
        KeyBinding::new("cmd-1", ShowAtlas, w),
        KeyBinding::new("cmd-2", ShowInsights, w),
        KeyBinding::new("cmd-3", ShowEvolve, w),
        KeyBinding::new("cmd-shift-o", GoHome, w),
        KeyBinding::new("cmd-n", NewWorkflow, w),
        KeyBinding::new("cmd-shift-enter", Analyze, w),
        KeyBinding::new("cmd-shift-i", ImproveFile, w),
        KeyBinding::new("cmd-\\", CycleMode, w),
        KeyBinding::new("ctrl-tab", NextTab, w),
        KeyBinding::new("ctrl-shift-tab", PrevTab, w),
        KeyBinding::new("cmd-shift-]", NextTab, w),
        KeyBinding::new("cmd-shift-[", PrevTab, w),
        KeyBinding::new("cmd-b", ToggleSidebar, Some("Workspace && !Editor")),
        KeyBinding::new("cmd-alt-s", ToggleSidebar, w),
        KeyBinding::new("escape", CloseModal, Some("Modal")),
        KeyBinding::new("up", PaletteUp, Some("Modal")),
        KeyBinding::new("down", PaletteDown, Some("Modal")),
        KeyBinding::new("enter", PaletteConfirm, Some("Modal && TextInput")),
    ]);
}

pub enum WorkspaceEvent {
    GoHome,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Edit,
    Split,
    Preview,
    Flow,
}

pub(crate) struct Doc {
    pub path: String,
    pub editor: Entity<Editor>,
    pub saved: String,
    pub mode: Mode,
    pub flow: Option<Entity<FlowView>>,
    pub flow_version: u64,
    pub has_flow: bool,
    _subs: Vec<Subscription>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Tab {
    Atlas,
    Insights,
    Evolve,
    Doc(String),
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Job {
    Audit,
    Evolve(u32),
    Generate,
    Improve(String),
}

pub(crate) struct Running {
    pub job: Job,
    pub started: Instant,
    pub log: Vec<(Instant, String)>,
    pub cancel: Arc<AtomicBool>,
    pub reads: usize,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Modal {
    None,
    Palette,
    NewWorkflow,
    Improve(String),
    ImproveResult { path: String, summary: String, content: String },
}

pub(crate) struct EvolveCfg {
    pub auto: bool,
    pub target: u32,
    pub rounds: u32,
    pub active: bool,
    /// 承認制で、利用者の判断を待っている
    pub waiting: bool,
}

pub struct Workspace {
    pub(crate) project: Project,
    focus: FocusHandle,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
    pub(crate) docs: HashMap<String, Doc>,
    atlas: Entity<Atlas>,
    pub(crate) analysis: Option<Analysis>,
    pub(crate) journal: Journal,
    pub(crate) running: Option<Running>,
    pub(crate) last_error: Option<String>,
    pub(crate) evolve: EvolveCfg,
    filter: Entity<TextInput>,
    collapsed: HashSet<Kind>,
    pub(crate) modal: Modal,
    goal_input: Entity<TextInput>,
    improve_input: Entity<TextInput>,
    palette_input: Entity<TextInput>,
    pub(crate) focus_input: Entity<TextInput>,
    palette_sel: usize,
    pub(crate) expanded: HashSet<String>,
    toast: Option<(String, Instant, bool)>,
    pub(crate) axis_filter: Option<Axis>,
    pub(crate) opened: Instant,
    sidebar: bool,
    reduce_motion: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Workspace {
        let project = Project::load(&root);
        let state = cx.global::<AppState>();
        let reduce_motion = state.reduce_motion;
        let analysis = state.store.load_analysis(&root);
        let journal = state.store.load_journal(&root);
        let (target, rounds) = (state.settings.evolve_target, state.settings.evolve_rounds);
        let atlas = cx.new(|_| Atlas::new(reduce_motion));
        let filter = cx.new(|cx| TextInput::new("ハーネスを絞り込む", cx));
        let goal_input = cx.new(|cx| TextInput::new("例: CI が落ちたら原因を調べて直し、緑になるまで繰り返す", cx));
        let improve_input = cx.new(|cx| TextInput::new("任意: どう良くしたいか（空なら Claude にお任せ）", cx));
        let palette_input = cx.new(|cx| TextInput::new("ファイル、スキル、コマンドを検索…", cx));
        let focus_input = cx.new(|cx| TextInput::new("任意: 重視したいこと（例: 安全境界を厚くしたい）", cx));
        let subs = vec![
            cx.subscribe(&atlas, |this: &mut Self, _, e: &AtlasEvent, cx| match e {
                AtlasEvent::Open(id) => {
                    let path = id.split('#').next().unwrap_or(id).to_string();
                    this.open_doc(&path, cx);
                }
            }),
            cx.subscribe(&filter, |_: &mut Self, _, _: &InputChanged, cx| cx.notify()),
            cx.subscribe(&palette_input, |this: &mut Self, _, _: &InputChanged, cx| {
                this.palette_sel = 0;
                cx.notify();
            }),
            cx.subscribe(&goal_input, |this: &mut Self, _, _: &InputSubmit, cx| this.generate_workflow(cx)),
            cx.subscribe(&improve_input, |this: &mut Self, _, _: &InputSubmit, cx| {
                if let Modal::Improve(p) = this.modal.clone() {
                    this.improve_file(p, cx);
                }
            }),
        ];
        let mut ws = Workspace {
            project,
            focus: cx.focus_handle(),
            tabs: vec![Tab::Atlas, Tab::Insights],
            active: 0,
            docs: HashMap::new(),
            atlas,
            analysis,
            journal,
            running: None,
            last_error: None,
            evolve: EvolveCfg { auto: true, target, rounds, active: false, waiting: false },
            filter,
            collapsed: HashSet::new(),
            modal: Modal::None,
            goal_input,
            improve_input,
            palette_input,
            focus_input,
            palette_sel: 0,
            expanded: HashSet::new(),
            toast: None,
            axis_filter: None,
            opened: Instant::now(),
            sidebar: true,
            reduce_motion,
            _subs: subs,
        };
        ws.refresh_atlas(cx);
        ws
    }

    fn refresh_atlas(&mut self, cx: &mut Context<Self>) {
        let errors: HashMap<String, usize> = self.project.items().iter().map(|i| (i.path.clone(), self.project.errors_for(&i.path))).collect();
        let inv = self.project.scan.inventory.clone();
        self.atlas.update(cx, |a, cx| a.set(&inv, &errors, cx));
    }

    pub(crate) fn rescan(&mut self, cx: &mut Context<Self>) {
        self.project = Project::load(&self.project.root.clone());
        self.refresh_atlas(cx);
        let known = self.project.known_refs();
        for d in self.docs.values() {
            if let Some(f) = &d.flow {
                let k = known.clone();
                f.update(cx, |f, cx| {
                    f.set_known(k);
                    cx.notify();
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn toast(&mut self, msg: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.toast = Some((msg.into(), Instant::now(), error));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(3200)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.1.elapsed() >= Duration::from_millis(3100)) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ---------- タブと文書 ----------

    pub fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        // 点数の輪や図表を、開くたびに描き直す
        if matches!(tab, Tab::Insights | Tab::Evolve) && self.active_tab() != Some(&tab) {
            self.opened = Instant::now();
        }
        if let Some(i) = self.tabs.iter().position(|t| *t == tab) {
            self.active = i;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        cx.notify();
    }

    pub fn open_doc(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.docs.contains_key(path) {
            let text = self.project.read(path);
            let kind = self.project.scan.inventory.by_path(path).map(|i| i.kind);
            let has_flow = workflow::has_flowchart(&text);
            let mode = if kind == Some(Kind::Workflow) { Mode::Flow } else { Mode::Edit };
            let editor = cx.new(|cx| Editor::new(&text, EditorOptions::default(), cx));
            let p = path.to_string();
            let sub = cx.subscribe(&editor, move |this: &mut Self, ed, e: &EditorEvent, cx| {
                if let EditorEvent::Changed = e {
                    let has = workflow::has_flowchart(ed.read(cx).text());
                    if let Some(d) = this.docs.get_mut(&p) {
                        d.has_flow = has;
                    }
                    cx.notify();
                }
            });
            self.docs.insert(path.to_string(), Doc { path: path.to_string(), editor, saved: text, mode: Mode::Edit, flow: None, flow_version: 0, has_flow, _subs: vec![sub] });
            self.show_tab(Tab::Doc(path.to_string()), cx);
            self.set_mode(path, mode, cx);
            return;
        }
        self.show_tab(Tab::Doc(path.to_string()), cx);
    }

    pub(crate) fn set_mode(&mut self, path: &str, mode: Mode, cx: &mut Context<Self>) {
        let known = self.project.known_refs();
        let reduce = self.reduce_motion;
        let Some(doc) = self.docs.get_mut(path) else { return };
        let mode = if mode == Mode::Flow && !doc.has_flow { Mode::Edit } else { mode };
        doc.mode = mode;
        if mode == Mode::Flow {
            let text = doc.editor.read(cx).text().to_string();
            let version = doc.editor.read(cx).buffer.version;
            if let Some(loc) = workflow::parse(&text) {
                match &doc.flow {
                    Some(f) if doc.flow_version != version => {
                        f.update(cx, |f, cx| f.replace(loc.workflow, cx));
                    }
                    Some(_) => {}
                    None => {
                        let flow = cx.new(|cx| FlowView::new(loc.workflow, known, reduce, cx));
                        let p = path.to_string();
                        let sub = cx.subscribe(&flow, move |this: &mut Self, f, e: &FlowEvent, cx| match e {
                            FlowEvent::Changed => {
                                let wf = f.read(cx).wf.clone();
                                if let Some(d) = this.docs.get_mut(&p) {
                                    let current = d.editor.read(cx).text().to_string();
                                    let next = workflow::write_back(&current, &wf);
                                    d.editor.update(cx, |e, cx| e.set_text(&next, cx));
                                    d.flow_version = d.editor.read(cx).buffer.version;
                                }
                                cx.notify();
                            }
                            FlowEvent::OpenRef(name) => {
                                if let Some(item) = this.project.item_for_ref(name) {
                                    let path = item.path.clone();
                                    this.open_doc(&path, cx);
                                }
                            }
                        });
                        doc._subs.push(sub);
                        doc.flow = Some(flow);
                    }
                }
                doc.flow_version = version;
            }
        }
        cx.notify();
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn active_doc_path(&self) -> Option<String> {
        match self.active_tab() {
            Some(Tab::Doc(p)) => Some(p.clone()),
            _ => None,
        }
    }

    pub(crate) fn is_dirty(&self, path: &str, cx: &App) -> bool {
        self.docs.get(path).is_some_and(|d| d.editor.read(cx).text() != d.saved)
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_doc_path() else { return };
        let Some(doc) = self.docs.get_mut(&path) else { return };
        let text = doc.editor.read(cx).text().to_string();
        match std::fs::write(self.project.root.join(&path), &text) {
            Ok(()) => {
                doc.saved = text;
                self.rescan(cx);
                self.toast(format!("{path} を保存しました"), false, cx);
            }
            Err(e) => self.toast(format!("保存できませんでした: {e}"), true, cx),
        }
    }

    pub(crate) fn close_tab_at(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        if let Tab::Doc(p) = &self.tabs[i]
            && !self.is_dirty(p, cx)
        {
            self.docs.remove(p);
        }
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::Atlas);
        }
        if self.active >= self.tabs.len() || self.active > i {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        cx.notify();
    }

    fn close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        if self.modal != Modal::None {
            self.modal = Modal::None;
            cx.notify();
            return;
        }
        self.close_tab_at(self.active, cx);
    }

    /// 外で書き換えたファイルを、未保存の変更が無ければ読み直す。
    pub(crate) fn reload_doc(&mut self, path: &str, cx: &mut Context<Self>) {
        let text = self.project.read(path);
        let dirty = self.is_dirty(path, cx);
        if let Some(d) = self.docs.get_mut(path)
            && !dirty
        {
            d.editor.update(cx, |e, cx| e.set_text(&text, cx));
            d.saved = text.clone();
            d.has_flow = workflow::has_flowchart(&text);
            if d.mode == Mode::Flow {
                let mode = d.mode;
                self.set_mode(path, mode, cx);
            }
        }
    }

    // ---------- AI ----------

    pub(crate) fn claude_ready(&self, cx: &App) -> bool {
        cx.global::<AppState>().claude_status == ClaudeStatus::Ready
    }

    fn begin(&mut self, job: Job) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        self.running = Some(Running { job, started: Instant::now(), log: Vec::new(), cancel: cancel.clone(), reads: 0 });
        self.last_error = None;
        cancel
    }

    fn on_run_event(&mut self, e: RunEvent) {
        let root = self.project.root.display().to_string();
        let Some(r) = &mut self.running else { return };
        let line = match e {
            RunEvent::Reading(p) => {
                r.reads += 1;
                format!("読む  {}", p.strip_prefix(&root).unwrap_or(&p).trim_start_matches('/'))
            }
            RunEvent::Tool(t) => format!("探す  {}", t.replace(&root, ".")),
            RunEvent::Note(n) => format!("考察  {n}"),
        };
        r.log.push((Instant::now(), line));
        if r.log.len() > 60 {
            r.log.remove(0);
        }
    }

    pub(crate) fn cancel_job(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &self.running {
            r.cancel.store(true, Ordering::Relaxed);
        }
        self.evolve.active = false;
        cx.notify();
    }

    pub(crate) fn start_audit(&mut self, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        if !self.claude_ready(cx) {
            self.toast("Claude Code が使えません。ステータスを確認してください。", true, cx);
            return;
        }
        let cancel = self.begin(Job::Audit);
        let (cfg, model) = {
            let s = cx.global::<AppState>();
            (s.claude.clone(), s.settings.model)
        };
        let root = self.project.root.clone();
        let inv = self.project.scan.inventory.clone();
        let findings = self.project.findings.clone();
        let baseline = self.project.baseline.clone();
        let focus = self.focus_input.read(cx).content().to_string();
        self.show_tab(Tab::Insights, cx);
        run_ai(
            cx,
            move |on| {
                let input = AuditInput { repo: &root, inventory: &inv, findings: &findings, baseline: &baseline, journal: None, max_proposals: 4, focus: Some(&focus) };
                hc_ai::tasks::audit(&cfg, &input, model, cancel, on)
            },
            |this, e, _| this.on_run_event(e),
            |this, r, cx| {
                this.running = None;
                match r {
                    Ok(a) => {
                        let store = cx.global::<AppState>().store.clone();
                        if let Err(e) = store.save_analysis(&this.project.root, &a) {
                            eprintln!("解析を保存できませんでした: {e}");
                        }
                        let score = a.scores.overall();
                        this.analysis = Some(a);
                        this.toast(format!("解析が終わりました。総合 {score} 点"), false, cx);
                    }
                    Err(e) => {
                        this.last_error = Some(e.to_string());
                        this.toast(e.to_string(), true, cx);
                    }
                }
            },
        );
        cx.notify();
    }

    /// 改善ループを始める。
    pub(crate) fn start_evolve(&mut self, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        if !self.claude_ready(cx) {
            self.toast("Claude Code が使えません。", true, cx);
            return;
        }
        let (target, rounds) = (self.evolve.target, self.evolve.rounds);
        AppState::update_settings(cx, |s| {
            s.evolve_target = target;
            s.evolve_rounds = rounds;
        });
        self.evolve.active = true;
        self.evolve.waiting = false;
        self.run_round(cx);
    }

    fn rounds_this_session(&self) -> u32 {
        // 今回のループで回した周の数。前回のループの記録は数えない
        self.journal.rounds.iter().rev().take_while(|r| r.started_at >= self.evolve_started()).count() as u32
    }

    fn evolve_started(&self) -> u64 {
        EVOLVE_START.with(|s| s.get())
    }

    pub(crate) fn run_round(&mut self, cx: &mut Context<Self>) {
        if self.rounds_this_session() == 0 {
            EVOLVE_START.with(|s| s.set(now_secs()));
        }
        let index = self.journal.rounds.last().map_or(1, |r| r.index + 1);
        let cancel = self.begin(Job::Evolve(index));
        let (cfg, model) = {
            let s = cx.global::<AppState>();
            (s.claude.clone(), s.settings.model)
        };
        let root = self.project.root.clone();
        let inv = self.project.scan.inventory.clone();
        let findings = self.project.findings.clone();
        let baseline = self.project.baseline.clone();
        let journal = self.journal.clone();
        let focus = self.focus_input.read(cx).content().to_string();
        self.show_tab(Tab::Evolve, cx);
        run_ai(
            cx,
            move |on| {
                let input = AuditInput { repo: &root, inventory: &inv, findings: &findings, baseline: &baseline, journal: Some(&journal), max_proposals: 3, focus: Some(&focus) };
                hc_ai::tasks::audit(&cfg, &input, model, cancel, on)
            },
            move |this, e, _| this.on_run_event(e),
            move |this, r, cx| {
                this.running = None;
                match r {
                    Ok(a) => this.finish_round(index, a, cx),
                    Err(e) => {
                        this.evolve.active = false;
                        this.last_error = Some(e.to_string());
                        this.toast(e.to_string(), true, cx);
                    }
                }
            },
        );
        cx.notify();
    }

    fn finish_round(&mut self, index: u32, a: Analysis, cx: &mut Context<Self>) {
        let score = a.scores.overall();
        let store = cx.global::<AppState>().store.clone();
        let backup = store.backups_dir(&self.project.root).join(format!("round-{index}-{}", now_secs()));
        let round = Round { index, started_at: now_secs(), scores: a.scores.clone(), summary: a.summary.clone(), proposals: a.proposals.clone(), backup: Some(backup) };
        self.journal.rounds.push(round);
        // 最新の評価は解析としても残す
        let _ = store.save_analysis(&self.project.root, &a);
        self.analysis = Some(a);
        let reached = score >= self.evolve.target;
        let exhausted = self.rounds_this_session() >= self.evolve.rounds;
        let nothing = self.journal.rounds.last().is_some_and(|r| !r.proposals.iter().any(|p| p.status == ProposalStatus::Pending));
        if reached || nothing {
            self.evolve.active = false;
            self.toast(if reached { format!("目標の {} 点に届きました（{score} 点）", self.evolve.target) } else { "これ以上の提案はありません".into() }, false, cx);
        } else if self.evolve.auto {
            self.apply_round_all(cx);
            if exhausted {
                self.evolve.active = false;
                self.toast(format!("{} 周を終えました。最後の変更の効果は次の評価で測れます。", self.evolve.rounds), false, cx);
            } else {
                self.run_round(cx);
            }
        } else {
            self.evolve.waiting = true;
            self.toast(format!("第 {index} 周の提案を確認してください（{score} 点）"), false, cx);
        }
        self.save_journal(cx);
        cx.notify();
    }

    pub(crate) fn save_journal(&self, cx: &App) {
        let store = cx.global::<AppState>().store.clone();
        if let Err(e) = store.save_journal(&self.project.root, &self.journal) {
            eprintln!("記録を保存できませんでした: {e}");
        }
    }

    /// 承認制で、確認が終わったら次の周へ。
    pub(crate) fn continue_evolve(&mut self, cx: &mut Context<Self>) {
        self.evolve.waiting = false;
        if self.rounds_this_session() >= self.evolve.rounds {
            self.evolve.active = false;
            self.toast("予定の周回を終えました", false, cx);
            return;
        }
        self.run_round(cx);
    }

    fn apply_round_all(&mut self, cx: &mut Context<Self>) {
        let Some(last) = self.journal.rounds.len().checked_sub(1) else { return };
        let ids: Vec<String> = self.journal.rounds[last].proposals.iter().filter(|p| p.status == ProposalStatus::Pending).map(|p| p.id.clone()).collect();
        for id in ids {
            self.apply_proposal(Some(last), &id, cx);
        }
    }

    /// 提案を書き込む。`round` が None なら解析の提案。
    pub(crate) fn apply_proposal(&mut self, round: Option<usize>, id: &str, cx: &mut Context<Self>) {
        let store = cx.global::<AppState>().store.clone();
        let root = self.project.root.clone();
        let (proposal, backup) = match round {
            Some(r) => {
                let Some(rd) = self.journal.rounds.get(r) else { return };
                (rd.proposals.iter().find(|p| p.id == id).cloned(), rd.backup.clone())
            }
            None => (
                self.analysis.as_ref().and_then(|a| a.proposals.iter().find(|p| p.id == id).cloned()),
                Some(store.backups_dir(&root).join(format!("analysis-{}", self.analysis.as_ref().map_or(0, |a| a.created_at)))),
            ),
        };
        let Some(p) = proposal else { return };
        let status = match apply::write_file(&root, &p.path, &p.content, backup.as_deref()) {
            Ok(()) => ProposalStatus::Applied,
            Err(apply::ApplyError::NotAllowed(m)) => {
                self.toast(m, true, cx);
                ProposalStatus::Blocked
            }
            Err(e) => {
                self.toast(e.to_string(), true, cx);
                return;
            }
        };
        self.set_status(round, id, status);
        if status == ProposalStatus::Applied {
            self.rescan(cx);
            self.reload_doc(&p.path, cx);
            if round.is_none() {
                self.toast(format!("{} に書き込みました", p.path), false, cx);
            }
        }
        self.persist(round, cx);
        cx.notify();
    }

    pub(crate) fn reject_proposal(&mut self, round: Option<usize>, id: &str, cx: &mut Context<Self>) {
        self.set_status(round, id, ProposalStatus::Rejected);
        self.persist(round, cx);
        cx.notify();
    }

    fn set_status(&mut self, round: Option<usize>, id: &str, status: ProposalStatus) {
        let list = match round {
            Some(r) => self.journal.rounds.get_mut(r).map(|r| &mut r.proposals),
            None => self.analysis.as_mut().map(|a| &mut a.proposals),
        };
        if let Some(p) = list.and_then(|l| l.iter_mut().find(|p| p.id == id)) {
            p.status = status;
        }
    }

    fn persist(&self, round: Option<usize>, cx: &App) {
        let store = cx.global::<AppState>().store.clone();
        match round {
            Some(_) => self.save_journal(cx),
            None => {
                if let Some(a) = &self.analysis {
                    let _ = store.save_analysis(&self.project.root, a);
                }
            }
        }
    }

    /// 周の変更をバックアップから元に戻す。
    pub(crate) fn rollback_round(&mut self, r: usize, cx: &mut Context<Self>) {
        let Some(dir) = self.journal.rounds.get(r).and_then(|r| r.backup.clone()) else { return };
        if !dir.exists() {
            self.toast("この周の変更はありません", true, cx);
            return;
        }
        match apply::restore(&self.project.root, &dir) {
            Ok(files) => {
                for p in self.journal.rounds[r].proposals.iter_mut().filter(|p| p.status == ProposalStatus::Applied) {
                    p.status = ProposalStatus::Rejected;
                }
                let _ = std::fs::remove_dir_all(&dir);
                self.save_journal(cx);
                self.rescan(cx);
                for f in &files {
                    self.reload_doc(f, cx);
                }
                self.toast(format!("{} 個のファイルを元に戻しました", files.len()), false, cx);
            }
            Err(e) => self.toast(e.to_string(), true, cx),
        }
    }

    pub(crate) fn generate_workflow(&mut self, cx: &mut Context<Self>) {
        let goal = self.goal_input.read(cx).content().to_string();
        if goal.trim().is_empty() || self.running.is_some() {
            return;
        }
        if !self.claude_ready(cx) {
            self.toast("Claude Code が使えません。", true, cx);
            return;
        }
        self.modal = Modal::None;
        let cancel = self.begin(Job::Generate);
        let (cfg, model) = {
            let s = cx.global::<AppState>();
            (s.claude.clone(), s.settings.model)
        };
        let root = self.project.root.clone();
        let inv = self.project.scan.inventory.clone();
        run_ai(
            cx,
            move |on| hc_ai::tasks::generate_workflow(&cfg, &root, &inv, &goal, model, cancel, on),
            |this, e, _| this.on_run_event(e),
            |this, r, cx| {
                this.running = None;
                match r {
                    Ok(g) => this.create_workflow(&g.slug, &g.workflow, cx),
                    Err(e) => this.toast(e.to_string(), true, cx),
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn create_workflow(&mut self, slug: &str, wf: &workflow::Workflow, cx: &mut Context<Self>) {
        let path = self.project.fresh_workflow_path(slug);
        let doc = workflow::new_document(wf);
        match apply::write_file(&self.project.root, &path, &doc, None) {
            Ok(()) => {
                self.modal = Modal::None;
                self.rescan(cx);
                self.open_doc(&path, cx);
                self.toast(format!("{path} を作りました"), false, cx);
            }
            Err(e) => self.toast(e.to_string(), true, cx),
        }
    }

    pub(crate) fn improve_file(&mut self, path: String, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        if !self.claude_ready(cx) {
            self.toast("Claude Code が使えません。", true, cx);
            return;
        }
        let Some(doc) = self.docs.get(&path) else { return };
        let current = doc.editor.read(cx).text().to_string();
        let instruction = self.improve_input.read(cx).content().to_string();
        let kind = self.project.scan.inventory.by_path(&path).map(|i| i.kind);
        self.modal = Modal::None;
        let cancel = self.begin(Job::Improve(path.clone()));
        let (cfg, model) = {
            let s = cx.global::<AppState>();
            (s.claude.clone(), s.settings.model)
        };
        let root = self.project.root.clone();
        let p = path.clone();
        run_ai(
            cx,
            move |on| hc_ai::tasks::improve_file(&cfg, &root, &p, kind, &current, &instruction, model, cancel, on),
            |this, e, _| this.on_run_event(e),
            move |this, r, cx| {
                this.running = None;
                match r {
                    Ok((summary, content)) => this.modal = Modal::ImproveResult { path: path.clone(), summary, content },
                    Err(e) => this.toast(e.to_string(), true, cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    // ---------- アクション ----------

    fn open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = Modal::Palette;
        self.palette_sel = 0;
        self.palette_input.update(cx, |i, cx| i.set_content("", cx));
        self.palette_input.read(cx).focus(window);
        cx.notify();
    }

    fn close_modal(&mut self, _: &CloseModal, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = Modal::None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn new_workflow(&mut self, _: &NewWorkflow, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_workflow(window, cx);
    }

    pub(crate) fn open_new_workflow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = Modal::NewWorkflow;
        self.goal_input.read(cx).focus(window);
        cx.notify();
    }

    fn open_improve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.active_doc_path() {
            self.modal = Modal::Improve(p);
            self.improve_input.read(cx).focus(window);
            cx.notify();
        }
    }

    fn improve_action(&mut self, _: &ImproveFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_improve(window, cx);
    }

    fn show_atlas(&mut self, _: &ShowAtlas, _: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(Tab::Atlas, cx);
    }
    fn show_insights(&mut self, _: &ShowInsights, _: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(Tab::Insights, cx);
    }
    fn show_evolve(&mut self, _: &ShowEvolve, _: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(Tab::Evolve, cx);
    }
    fn go_home(&mut self, _: &GoHome, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(WorkspaceEvent::GoHome);
    }
    fn analyze(&mut self, _: &Analyze, _: &mut Window, cx: &mut Context<Self>) {
        self.start_audit(cx);
    }
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar = !self.sidebar;
        cx.notify();
    }
    fn cycle_mode(&mut self, _: &CycleMode, _: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.active_doc_path() else { return };
        let Some(d) = self.docs.get(&p) else { return };
        let next = match d.mode {
            Mode::Edit => Mode::Split,
            Mode::Split => Mode::Preview,
            Mode::Preview if d.has_flow => Mode::Flow,
            _ => Mode::Edit,
        };
        self.set_mode(&p, next, cx);
    }
    fn next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.active = (self.active + 1) % self.tabs.len();
        cx.notify();
    }
    fn prev_tab(&mut self, _: &PrevTab, _: &mut Window, cx: &mut Context<Self>) {
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        cx.notify();
    }

    // ---------- パレット ----------

    fn palette_entries(&self, cx: &App) -> Vec<PaletteEntry> {
        let q = self.palette_input.read(cx).content().to_lowercase();
        let mut out: Vec<(i32, PaletteEntry)> = Vec::new();
        let commands: [(&str, &str, PaletteAction); 9] = [
            ("全体図を開く", "⌘1", PaletteAction::Tab(Tab::Atlas)),
            ("インサイトを開く", "⌘2", PaletteAction::Tab(Tab::Insights)),
            ("自律改善ループを開く", "⌘3", PaletteAction::Tab(Tab::Evolve)),
            ("Claude でハーネスを解析", "⇧⌘↩", PaletteAction::Analyze),
            ("新しいワークフロー", "⌘N", PaletteAction::NewWorkflow),
            ("このファイルを Claude で改善", "⇧⌘I", PaletteAction::Improve),
            ("表示モードを切り替える", "⌘\\", PaletteAction::CycleMode),
            ("リポジトリを再走査", "", PaletteAction::Rescan),
            ("ホームに戻る", "⇧⌘O", PaletteAction::Home),
        ];
        for (label, keys, action) in commands {
            if let Some(s) = fuzzy(&q, &label.to_lowercase()) {
                out.push((s + 5, PaletteEntry { title: label.into(), detail: String::new(), keys: keys.into(), kind: None, action }));
            }
        }
        for it in self.project.items().iter().filter(|i| i.anchor.is_none() || i.kind == Kind::Hook || i.kind == Kind::Mcp) {
            let hay = format!("{} {}", it.name, it.path).to_lowercase();
            if let Some(s) = fuzzy(&q, &hay) {
                out.push((s, PaletteEntry { title: it.name.clone(), detail: it.path.clone(), keys: String::new(), kind: Some(it.kind), action: PaletteAction::Open(it.path.clone()) }));
            }
        }
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out.into_iter().map(|(_, e)| e).take(40).collect()
    }

    fn run_palette(&mut self, action: PaletteAction, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = Modal::None;
        window.focus(&self.focus);
        match action {
            PaletteAction::Tab(t) => self.show_tab(t, cx),
            PaletteAction::Open(p) => self.open_doc(&p, cx),
            PaletteAction::Analyze => self.start_audit(cx),
            PaletteAction::NewWorkflow => self.open_new_workflow(window, cx),
            PaletteAction::Improve => self.open_improve(window, cx),
            PaletteAction::CycleMode => self.cycle_mode(&CycleMode, window, cx),
            PaletteAction::Rescan => {
                self.rescan(cx);
                self.toast("再走査しました", false, cx);
            }
            PaletteAction::Home => cx.emit(WorkspaceEvent::GoHome),
        }
        cx.notify();
    }

    fn palette_up(&mut self, _: &PaletteUp, _: &mut Window, cx: &mut Context<Self>) {
        self.palette_sel = self.palette_sel.saturating_sub(1);
        cx.notify();
    }
    fn palette_down(&mut self, _: &PaletteDown, _: &mut Window, cx: &mut Context<Self>) {
        let n = self.palette_entries(cx).len();
        self.palette_sel = (self.palette_sel + 1).min(n.saturating_sub(1));
        cx.notify();
    }
    fn palette_confirm(&mut self, _: &PaletteConfirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal != Modal::Palette {
            return;
        }
        if let Some(e) = self.palette_entries(cx).into_iter().nth(self.palette_sel) {
            self.run_palette(e.action, window, cx);
        }
    }

    /// 撮影用の状態にする。
    pub fn apply_demo(&mut self, demo: &str, file: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let first_workflow = || self.project.scan.inventory.of_kind(Kind::Workflow).next().map(|i| i.path.clone());
        let pick = file.map(String::from).or_else(first_workflow).unwrap_or_else(|| "AGENTS.md".into());
        match demo {
            "insights" => self.show_tab(Tab::Insights, cx),
            "evolve" => self.show_tab(Tab::Evolve, cx),
            "flow" => self.open_doc(&pick, cx),
            "flow-select" => {
                self.open_doc(&pick, cx);
                if let Some(f) = self.docs.get(&pick).and_then(|d| d.flow.clone()) {
                    f.update(cx, |f, cx| f.demo_select(cx));
                }
            }
            "editor" | "split" | "preview" => {
                let p = file.unwrap_or("AGENTS.md");
                self.open_doc(p, cx);
                let mode = match demo {
                    "split" => Mode::Split,
                    "preview" => Mode::Preview,
                    _ => Mode::Edit,
                };
                self.set_mode(p, mode, cx);
                if let Some(d) = self.docs.get(p) {
                    let ed = d.editor.clone();
                    ed.update(cx, |e, cx| e.go_to_line(0, cx));
                    window.focus(&ed.focus_handle(cx));
                }
            }
            "palette" => self.open_palette(&OpenPalette, window, cx),
            "new-workflow" => self.open_new_workflow(window, cx),
            "running" => {
                self.running = Some(Running {
                    job: Job::Evolve(self.journal.rounds.len() as u32 + 1),
                    started: Instant::now() - Duration::from_secs(47),
                    log: [
                        "読む  package.json",
                        "読む  AGENTS.md",
                        "探す  Grep pnpm test",
                        "読む  .harness/workflows/feature-loop.md",
                        "考察  write-tests の description が短く、発動条件が無い",
                        "読む  .claude/agents/test-runner.md",
                    ]
                    .iter()
                    .map(|l| (Instant::now(), l.to_string()))
                    .collect(),
                    cancel: Default::default(),
                    reads: 14,
                });
                self.evolve.active = true;
                self.show_tab(Tab::Evolve, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

thread_local! {
    static EVOLVE_START: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[derive(Clone)]
enum PaletteAction {
    Tab(Tab),
    Open(String),
    Analyze,
    NewWorkflow,
    Improve,
    CycleMode,
    Rescan,
    Home,
}

struct PaletteEntry {
    title: String,
    detail: String,
    keys: String,
    kind: Option<Kind>,
    action: PaletteAction,
}

/// 部分列の一致の点数。続けて一致するほど高い。
pub fn fuzzy(q: &str, hay: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let mut score = 0;
    let mut it = hay.chars().enumerate();
    let mut last: Option<usize> = None;
    for qc in q.chars().filter(|c| !c.is_whitespace()) {
        let (i, _) = it.by_ref().find(|(_, h)| *h == qc)?;
        score += if last == Some(i.wrapping_sub(1)) { 6 } else { 1 };
        if i == 0 {
            score += 4;
        }
        last = Some(i);
    }
    Some(score - (hay.len() as i32 / 12))
}

// ---------- 描画 ----------

impl Workspace {
    fn render_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active = self.active_tab().cloned();
        let nav = [(Tab::Atlas, "全体図"), (Tab::Insights, "インサイト"), (Tab::Evolve, "自律改善")];
        let status = cx.global::<AppState>().claude_status.clone();
        let model = cx.global::<AppState>().settings.model;
        let (dot, label): (gpui::Rgba, String) = match &status {
            ClaudeStatus::Checking => (theme::warn(), "Claude を確認中".into()),
            ClaudeStatus::Ready => (theme::signal(), format!("Claude · {}", model.label())),
            ClaudeStatus::Problem(_) => (theme::danger(), "Claude が使えません".into()),
        };
        let branch = self.project.branch.clone();
        div()
            .id("titlebar")
            .flex_none()
            .h(px(46.))
            .flex()
            .items_center()
            .pl(px(84.))
            .pr(px(12.))
            .gap(px(10.))
            .border_b_1()
            .border_color(theme::hairline())
            .bg(theme::ink())
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(
                div()
                    .id("home-btn")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .h(px(30.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::ink3()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WorkspaceEvent::GoHome)))
                    .child(crate::home::logo(18.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()).child(self.project.name.clone()))
                    .when_some(branch, |d, b| d.child(div().px(px(6.)).h(px(18.)).flex().items_center().rounded(px(5.)).bg(theme::ink3()).text_size(px(10.5)).font_family(theme::MONO).text_color(theme::ash()).child(b))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .p(px(3.))
                    .gap(px(2.))
                    .rounded(px(10.))
                    .bg(theme::ink2())
                    .border_1()
                    .border_color(theme::hairline())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(nav.into_iter().map(|(tab, label)| {
                        let on = active.as_ref() == Some(&tab);
                        let t = tab.clone();
                        div()
                            .id(SharedString::from(format!("nav-{label}")))
                            .px(px(14.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .rounded(px(7.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(if on { theme::bone() } else { theme::ash() })
                            .when(on, |d| d.bg(theme::ink4()))
                            .hover(|s| s.text_color(theme::bone()))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| this.show_tab(t.clone(), cx)))
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("palette-btn")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .pl(px(10.))
                    .pr(px(6.))
                    .w(px(200.))
                    .rounded(px(8.))
                    .bg(theme::ink2())
                    .border_1()
                    .border_color(theme::hairline())
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::hairline_strong()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, w, cx| this.open_palette(&OpenPalette, w, cx)))
                    .child(div().flex_1().text_size(px(12.)).text_color(theme::smoke()).child("検索・コマンド"))
                    .child(ui::kbd("⌘K")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme::hairline())
                    .text_size(px(11.5))
                    .text_color(theme::ash())
                    .child(div().size(px(7.)).rounded_full().bg(dot))
                    .child(label),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let q = self.filter.read(cx).content().to_lowercase();
        let active_path = self.active_doc_path();
        let score = self.analysis.as_ref().map(|a| a.scores.overall());
        let shown_score = score.unwrap_or(self.project.baseline.overall());
        let inv = &self.project.scan.inventory;
        let mut groups: Vec<AnyElement> = Vec::new();
        for kind in Kind::ALL {
            let items: Vec<_> = inv
                .of_kind(kind)
                .filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q) || i.path.to_lowercase().contains(&q))
                .cloned()
                .collect();
            if items.is_empty() && !(kind == Kind::Workflow && q.is_empty()) {
                continue;
            }
            let collapsed = self.collapsed.contains(&kind) && q.is_empty();
            let color = theme::kind_color(kind);
            let header = div()
                .id(SharedString::from(format!("group-{}", kind.singular())))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .px(px(10.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::ink3()))
                .child(div().w(px(8.)).text_size(px(9.)).text_color(theme::smoke()).child(if collapsed { "▸" } else { "▾" }))
                .child(ui::kind_icon(kind, 13.))
                .child(div().flex_1().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(theme::ash()).child(kind.label_ja()))
                .when(kind == Kind::Workflow, |d| {
                    d.child(
                        div()
                            .id("new-wf")
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .text_size(px(13.))
                            .text_color(theme::smoke())
                            .hover(|s| s.bg(theme::ink5()).text_color(theme::signal()))
                            .child("+")
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                                cx.stop_propagation();
                                this.open_new_workflow(w, cx);
                            })),
                    )
                })
                .child(div().text_size(px(10.5)).font_family(theme::MONO).text_color(theme::alpha(color, 0.8)).child(items.len().to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.collapsed.remove(&kind) {
                        this.collapsed.insert(kind);
                    }
                    cx.notify();
                }));
            let rows: Vec<AnyElement> = if collapsed {
                Vec::new()
            } else {
                items
                    .into_iter()
                    .enumerate()
                    .map(|(i, it)| {
                        let on = active_path.as_deref() == Some(it.path.as_str()) && it.anchor.is_none();
                        let errors = self.project.errors_for(&it.path);
                        let path = it.path.clone();
                        let dirty = self.is_dirty(&it.path, cx);
                        div()
                            .id(SharedString::from(format!("item-{}-{i}", kind.singular())))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(28.))
                            .pl(px(30.))
                            .pr(px(10.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(on, |d| d.bg(theme::alpha(color, 0.10)))
                            .hover(|s| s.bg(theme::ink3()))
                            .child(div().w(px(2.)).h(px(14.)).rounded(px(1.)).bg(if on { color.into() } else { theme::alpha(color, 0.0) }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.5))
                                    .text_color(if on { theme::bone() } else { theme::ash() })
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(it.name.clone()),
                            )
                            .when(dirty, |d| d.child(div().size(px(6.)).rounded_full().bg(theme::bone())))
                            .when(errors > 0, |d| d.child(div().size(px(6.)).rounded_full().bg(theme::danger())))
                            .when(it.tokens > 0, |d| d.child(div().text_size(px(10.)).font_family(theme::MONO).text_color(theme::smoke()).child(tokens::short(it.tokens))))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_doc(&path, cx)))
                            .into_any_element()
                    })
                    .collect()
            };
            groups.push(div().flex().flex_col().gap(px(1.)).child(header).children(rows).into_any_element());
        }
        let total = inv.items.len();
        let loaded = inv.always_loaded_tokens();
        div()
            .flex_none()
            .w(px(264.))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme::ink())
            .border_r_1()
            .border_color(theme::hairline())
            .child(
                div().p(px(12.)).pb(px(8.)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(32.))
                        .px(px(10.))
                        .rounded(px(8.))
                        .bg(theme::ink2())
                        .border_1()
                        .border_color(theme::hairline())
                        .child(div().text_size(px(12.)).text_color(theme::smoke()).child("⌕"))
                        .child(div().flex_1().child(self.filter.clone())),
                ),
            )
            .child(div().px(px(14.)).pb(px(6.)).flex().items_center().child(ui::eyebrow(format!("ハーネス · {total}"))))
            .child(div().id("sidebar-scroll").flex_1().min_h_0().overflow_y_scroll().px(px(6.)).pb(px(12.)).flex().flex_col().gap(px(6.)).children(groups))
            .child(
                div()
                    .id("health")
                    .m(px(10.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(theme::ink2())
                    .border_1()
                    .border_color(theme::hairline())
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::hairline_strong()))
                    .on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Insights, cx)))
                    .child(
                        div()
                            .relative()
                            .size(px(46.))
                            .child(ui::score_ring(Some(shown_score), 46., 3.5, (self.opened.elapsed().as_secs_f32() / 1.2).min(1.0)))
                            .child(div().absolute().inset_0().flex().items_center().justify_center().font_weight(FontWeight::SEMIBOLD).text_size(px(19.)).text_color(theme::bone()).child(shown_score.to_string())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()).child(if score.is_some() { "ハーネスの健康度" } else { "静的な健康度" }))
                            .child(div().text_size(px(10.5)).text_color(theme::smoke()).child(format!("常時読み込み {} tok", tokens::short(loaded)))),
                    ),
            )
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("tabs")
            .flex_none()
            .h(px(38.))
            .flex()
            .items_end()
            .px(px(8.))
            .gap(px(2.))
            .bg(theme::ink())
            .border_b_1()
            .border_color(theme::hairline())
            .overflow_x_scroll()
            .children(self.tabs.iter().enumerate().map(|(i, t)| {
                let on = i == self.active;
                let (label, kind, dirty): (String, Option<Kind>, bool) = match t {
                    Tab::Atlas => ("全体図".into(), None, false),
                    Tab::Insights => ("インサイト".into(), None, false),
                    Tab::Evolve => ("自律改善".into(), None, false),
                    Tab::Doc(p) => {
                        let it = self.project.scan.inventory.by_path(p);
                        let name = match it.map(|i| i.kind) {
                            Some(Kind::Skill) => it.map(|i| i.name.clone()).unwrap_or_default(),
                            _ => p.rsplit('/').next().unwrap_or(p).to_string(),
                        };
                        (name, it.map(|i| i.kind), self.is_dirty(p, cx))
                    }
                };
                div()
                    .id(("tab", i))
                    .group("tab")
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(px(31.))
                    .pl(px(12.))
                    .pr(px(6.))
                    .rounded_t(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |d| d.bg(theme::ink2()).border_1().border_b_0().border_color(theme::hairline()))
                    .text_color(if on { theme::bone() } else { theme::ash() })
                    .hover(|s| s.text_color(theme::bone()))
                    .when_some(kind, |d, k| d.child(ui::kind_icon(k, 12.)))
                    .when(kind.is_none(), |d| d.child(div().size(px(6.)).rounded_full().bg(if on { theme::signal() } else { theme::smoke() })))
                    .child(label)
                    .child(
                        div()
                            .id(("close", i))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .text_size(px(11.))
                            .text_color(theme::smoke())
                            .hover(|s| s.bg(theme::ink5()).text_color(theme::bone()))
                            .child(if dirty { "●" } else { "×" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_tab_at(i, cx);
                            })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active = i;
                        cx.notify();
                    }))
            }))
    }

    fn render_doc_toolbar(&self, doc: &Doc, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let path = doc.path.clone();
        let item = self.project.scan.inventory.by_path(&path).cloned();
        let text_tokens = tokens::estimate(doc.editor.read(cx).text());
        let modes: Vec<(Mode, &str)> = {
            let mut v = vec![(Mode::Edit, "編集"), (Mode::Split, "分割"), (Mode::Preview, "プレビュー")];
            if doc.has_flow {
                v.push((Mode::Flow, "フロー図"));
            }
            v
        };
        let improving = matches!(&self.running, Some(Running { job: Job::Improve(p), .. }) if *p == path);
        div()
            .flex_none()
            .h(px(44.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .bg(theme::ink2())
            .border_b_1()
            .border_color(theme::hairline())
            .when_some(item.as_ref().map(|i| i.kind), |d, k| d.child(ui::chip(k.label_ja(), theme::kind_color(k))))
            .child(div().text_size(px(12.)).font_family(theme::MONO).text_color(theme::ash()).child(path.clone()))
            .child(div().flex_1())
            .child(div().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).child(format!("{} tok", tokens::short(text_tokens))))
            .child(
                div().flex().p(px(2.)).gap(px(2.)).rounded(px(8.)).bg(theme::ink()).border_1().border_color(theme::hairline()).children(modes.into_iter().map(|(m, label)| {
                    let on = doc.mode == m;
                    let p = path.clone();
                    div()
                        .id(SharedString::from(format!("mode-{label}")))
                        .px(px(10.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .text_color(if on { theme::ink() } else { theme::ash() })
                        .when(on, |d| d.bg(if m == Mode::Flow { theme::signal() } else { theme::bone() }))
                        .when(!on, |d| d.hover(|s| s.bg(theme::ink4()).text_color(theme::bone())))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.set_mode(&p, m, cx)))
                })),
            )
            .child(if improving {
                div().flex().items_center().gap(px(8.)).px(px(10.)).child(ui::spinner(14., theme::signal())).child(div().text_size(px(12.)).text_color(theme::ash()).child("Claude が改善中…")).into_any_element()
            } else {
                ui::button("improve", "✦ Claude で改善", Tone::Secondary).on_click(cx.listener(|this, _, w, cx| this.open_improve(w, cx))).into_any_element()
            })
    }

    fn render_doc(&self, path: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.docs.get(path) else { return div().into_any_element() };
        let toolbar = self.render_doc_toolbar(doc, cx);
        let text = doc.editor.read(cx).text().to_string();
        let width = f32::from(window.viewport_size().width) - if self.sidebar { 264.0 } else { 0.0 } - 300.0;
        let body: AnyElement = match doc.mode {
            Mode::Edit => div().flex().size_full().child(div().flex_1().min_w_0().bg(theme::ink2()).child(doc.editor.clone())).child(self.render_inspector(path, cx)).into_any_element(),
            Mode::Split => div()
                .flex()
                .size_full()
                .child(div().flex_1().min_w_0().bg(theme::ink2()).border_r_1().border_color(theme::hairline()).child(doc.editor.clone()))
                .child(div().id("split-preview").flex_1().min_w_0().overflow_y_scroll().bg(theme::ink()).px(px(36.)).py(px(28.)).child(preview::render(&text, width / 2.0 - 72.0)))
                .into_any_element(),
            Mode::Preview => div()
                .id("preview")
                .size_full()
                .overflow_y_scroll()
                .bg(theme::ink())
                .flex()
                .justify_center()
                .child(div().w_full().max_w(px(780.)).px(px(48.)).py(px(40.)).child(preview::render(&text, 684.0)))
                .into_any_element(),
            Mode::Flow => match &doc.flow {
                Some(f) => f.clone().into_any_element(),
                None => ui::empty_state("フロー図がありません", "このファイルには mermaid の flowchart がありません。").into_any_element(),
            },
        };
        div().flex().flex_col().size_full().child(toolbar).child(div().flex_1().min_h_0().child(body)).into_any_element()
    }

    fn render_inspector(&self, path: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let inv = &self.project.scan.inventory;
        let item = inv.by_path(path).cloned();
        let findings: Vec<_> = self.project.findings_for(path).into_iter().cloned().collect();
        let outgoing: Vec<String> = inv.links.iter().filter(|l| l.from == path).map(|l| l.to.clone()).collect();
        let incoming: Vec<String> = inv.links.iter().filter(|l| l.to == path).map(|l| l.from.clone()).collect();
        let text = self.docs.get(path).map(|d| d.editor.read(cx).text().to_string()).unwrap_or_default();
        let outline = hc_core::markdown::outline(&text);
        let editor = self.docs.get(path).map(|d| d.editor.clone());
        let section = |title: &'static str| div().mt(px(6.)).child(ui::eyebrow(title));
        let link_row = |id: String, i: usize, prefix: &'static str, cx: &mut Context<Self>| {
            let it = inv.find(&id).cloned();
            let target = id.split('#').next().unwrap_or(&id).to_string();
            div()
                .id(SharedString::from(format!("{prefix}-{i}")))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(26.))
                .px(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::ink3()))
                .when_some(it.as_ref().map(|i| i.kind), |d, k| d.child(ui::kind_icon(k, 12.)))
                .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(theme::ash()).whitespace_nowrap().overflow_hidden().text_ellipsis().child(it.map_or(id.clone(), |i| i.name)))
                .on_click(cx.listener(move |this, _, _, cx| this.open_doc(&target, cx)))
        };
        div()
            .id("inspector")
            .flex_none()
            .w(px(280.))
            .h_full()
            .overflow_y_scroll()
            .bg(theme::ink())
            .border_l_1()
            .border_color(theme::hairline())
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .when_some(item.clone(), |d, it| {
                let color = theme::kind_color(it.kind);
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(div().flex().items_center().gap(px(8.)).child(ui::kind_icon(it.kind, 16.)).child(div().text_size(px(11.)).text_color(color).child(it.kind.label_ja())))
                        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(theme::bone()).child(it.name.clone()))
                        .when(!it.description.is_empty(), |d| d.child(div().text_size(px(12.)).line_height(px(18.)).text_color(theme::ash()).child(it.description.clone()))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(mini_stat(tokens::short(it.tokens), "トークン"))
                        .child(mini_stat(it.lines.to_string(), "行"))
                        .child(mini_stat(format!("{}", incoming.len()), "被参照")),
                )
            })
            .when(!findings.is_empty(), |d| {
                d.child(section("指摘")).children(findings.iter().map(|f| {
                    let line = f.line;
                    let ed = editor.clone();
                    div()
                        .id(SharedString::from(format!("f-{}", f.title)))
                        .flex()
                        .gap(px(8.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(theme::alpha(theme::severity_color(f.severity), 0.06))
                        .border_1()
                        .border_color(theme::alpha(theme::severity_color(f.severity), 0.18))
                        .cursor_pointer()
                        .child(div().mt(px(5.)).flex_none().size(px(6.)).rounded_full().bg(theme::severity_color(f.severity)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(theme::bone()).child(f.title.clone()))
                                .child(div().text_size(px(11.)).line_height(px(16.)).text_color(theme::ash()).child(f.detail.clone())),
                        )
                        .on_click(move |_, _, cx| {
                            if let (Some(l), Some(ed)) = (line, &ed) {
                                ed.update(cx, |e, cx| e.go_to_line(l, cx));
                            }
                        })
                }))
            })
            .when(!outline.is_empty(), |d| {
                d.child(section("目次")).children(outline.into_iter().take(40).enumerate().map(|(i, (level, title, line))| {
                    let ed = editor.clone();
                    div()
                        .id(("toc", i))
                        .pl(px(8. + (level.saturating_sub(1) as f32) * 12.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(if level == 1 { theme::bone() } else { theme::ash() })
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .hover(|s| s.bg(theme::ink3()))
                        .child(title)
                        .on_click(move |_, window, cx| {
                            if let Some(ed) = &ed {
                                ed.update(cx, |e, cx| e.go_to_line(line, cx));
                                window.focus(&ed.focus_handle(cx));
                            }
                        })
                }))
            })
            .when(!outgoing.is_empty(), |d| d.child(section("参照している")).children(outgoing.into_iter().enumerate().map(|(i, id)| link_row(id, i, "out", cx))))
            .when(!incoming.is_empty(), |d| d.child(section("参照されている")).children(incoming.into_iter().enumerate().map(|(i, id)| link_row(id, i, "in", cx))))
    }

    fn render_atlas_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let inv = &self.project.scan.inventory;
        let score = self.analysis.as_ref().map(|a| a.scores.overall()).unwrap_or(self.project.baseline.overall());
        let t = (self.opened.elapsed().as_secs_f32() / 1.0).min(1.0);
        let errors = self.project.findings.iter().filter(|f| f.severity == hc_core::model::Severity::Error).count();
        div()
            .absolute()
            .top(px(28.))
            .left(px(36.))
            .right(px(36.))
            .flex()
            .items_start()
            .gap(px(24.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .opacity(ui::ease_out(t))
                    .child(ui::display("全体図", ""))
                    .child(div().text_size(px(13.)).text_color(theme::ash()).child(format!(
                        "{} 個の要素と {} 本の参照。{} ファイルを {}ms で走査しました。",
                        inv.items.len(),
                        inv.links.len(),
                        inv.scanned_files,
                        inv.scan_ms
                    ))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(big_stat(score.to_string(), "健康度", theme::score_color(score)))
                    .child(big_stat(tokens::short(inv.always_loaded_tokens()), "常時読み込み tok", theme::bone()))
                    .child(big_stat(errors.to_string(), "エラー", if errors > 0 { theme::danger() } else { theme::bone() }))
                    .child(
                        div().flex().flex_col().justify_center().gap(px(8.)).pl(px(6.)).child(ui::button("analyze-atlas", "✦ Claude で解析", Tone::Primary).on_click(cx.listener(|this, _, _, cx| this.start_audit(cx)))).child(
                            ui::button("evolve-atlas", "自律改善を始める", Tone::Secondary).on_click(cx.listener(|this, _, _, cx| this.show_tab(Tab::Evolve, cx))),
                        ),
                    ),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let inv = &self.project.scan.inventory;
        let loaded = inv.always_loaded_tokens();
        let frac = (loaded as f32 / 8000.0).min(1.0);
        let job = self.running.as_ref().map(|r| {
            let label = match &r.job {
                Job::Audit => "ハーネスを解析中".to_string(),
                Job::Evolve(n) => format!("自律改善 第 {n} 周"),
                Job::Generate => "ワークフローを設計中".to_string(),
                Job::Improve(p) => format!("{p} を改善中"),
            };
            (label, r.started.elapsed().as_secs(), r.log.last().map(|l| l.1.clone()).unwrap_or_default())
        });
        div()
            .flex_none()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(14.))
            .border_t_1()
            .border_color(theme::hairline())
            .bg(theme::ink())
            .text_size(px(11.))
            .text_color(theme::smoke())
            .child(div().font_family(theme::MONO).child(format!("{} files · {}ms", inv.scanned_files, inv.scan_ms)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child("常時読み込み")
                    .child(div().w(px(90.)).h(px(4.)).rounded(px(2.)).bg(theme::ink4()).child(div().h_full().w(px(90. * frac)).rounded(px(2.)).bg(if frac > 0.75 { theme::warn() } else { theme::signal_deep() })))
                    .child(div().font_family(theme::MONO).child(format!("{} tok", tokens::short(loaded)))),
            )
            .child(div().flex_1())
            .when_some(job, |d, (label, secs, last)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(ui::spinner(12., theme::signal()))
                        .child(div().text_color(theme::bone()).child(label))
                        .child(div().font_family(theme::MONO).child(format!("{secs}s")))
                        .child(div().max_w(px(380.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(last))
                        .child(div().id("cancel-job").px(px(6.)).rounded(px(4.)).cursor_pointer().hover(|s| s.bg(theme::ink4()).text_color(theme::bone())).child("中断").on_click(cx.listener(|this, _, _, cx| this.cancel_job(cx)))),
                )
            })
            .child(div().child("⌘K でコマンド"))
    }

    fn render_modal(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content: AnyElement = match &self.modal {
            Modal::None => return None,
            Modal::Palette => {
                let entries = self.palette_entries(cx);
                let sel = self.palette_sel.min(entries.len().saturating_sub(1));
                div()
                    .w(px(620.))
                    .flex()
                    .flex_col()
                    .child(div().flex().items_center().gap(px(10.)).px(px(16.)).h(px(52.)).border_b_1().border_color(theme::hairline()).child(div().text_color(theme::smoke()).child("⌕")).child(div().flex_1().child(self.palette_input.clone())))
                    .child(
                        div().id("palette-list").max_h(px(420.)).overflow_y_scroll().p(px(6.)).flex().flex_col().children(entries.into_iter().enumerate().map(|(i, e)| {
                            let on = i == sel;
                            let action = e.action.clone();
                            div()
                                .id(("pal", i))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .h(px(38.))
                                .px(px(12.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .when(on, |d| d.bg(theme::ink4()))
                                .hover(|s| s.bg(theme::ink3()))
                                .child(match e.kind {
                                    Some(k) => ui::kind_icon(k, 14.).into_any_element(),
                                    None => div().size(px(14.)).flex().items_center().justify_center().text_size(px(11.)).text_color(theme::signal()).child("✦").into_any_element(),
                                })
                                .child(div().text_size(px(13.)).text_color(theme::bone()).child(e.title))
                                .child(div().flex_1().min_w_0().text_size(px(11.)).font_family(theme::MONO).text_color(theme::smoke()).whitespace_nowrap().overflow_hidden().text_ellipsis().child(e.detail))
                                .when(!e.keys.is_empty(), |d| d.child(ui::kbd(e.keys)))
                                .on_click(cx.listener(move |this, _, w, cx| this.run_palette(action.clone(), w, cx)))
                        })),
                    )
                    .into_any_element()
            }
            Modal::NewWorkflow => div()
                .w(px(640.))
                .p(px(28.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .child(ui::display("新しいワークフロー", ""))
                .child(div().text_size(px(13.)).line_height(px(21.)).text_color(theme::ash()).child("自動化したい作業を一文で書くと、Claude がリポジトリを読み、既存のスキルとエージェントを組み合わせた流れを設計します。結果は .harness/workflows/ に Markdown + mermaid で保存されます。"))
                .child(div().px(px(14.)).py(px(12.)).rounded(px(10.)).bg(theme::ink()).border_1().border_color(theme::alpha(theme::signal(), 0.35)).child(self.goal_input.clone()))
                .child(div().flex().flex_wrap().gap(px(6.)).children(
                    ["PR を受けてレビューし、指摘を直して再レビューする", "依存パッケージを更新し、テストが通るまで直す", "障害の報告から原因を調べ、修正案を出して人が承認する"].into_iter().enumerate().map(|(i, s)| {
                        let input = self.goal_input.clone();
                        div()
                            .id(("example", i))
                            .px(px(10.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .rounded(px(13.))
                            .border_1()
                            .border_color(theme::hairline_strong())
                            .text_size(px(11.5))
                            .text_color(theme::ash())
                            .cursor_pointer()
                            .hover(|st| st.text_color(theme::bone()).border_color(theme::ash()))
                            .child(s)
                            .on_click(move |_, _, cx| input.update(cx, |i, cx| i.set_content(s, cx)))
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(ui::button("blank-wf", "空のテンプレートで作る", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| {
                            let n = this.project.scan.inventory.count(Kind::Workflow) + 1;
                            let wf = workflow::starter(&format!("workflow-{n}"));
                            this.create_workflow(&format!("workflow-{n}"), &wf, cx);
                        })))
                        .child(div().flex_1())
                        .child(ui::button("cancel-wf", "キャンセル", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| {
                            this.modal = Modal::None;
                            cx.notify();
                        })))
                        .child(ui::button("gen-wf", "✦ Claude で設計する", Tone::Primary).on_click(cx.listener(|this, _, _, cx| this.generate_workflow(cx)))),
                )
                .into_any_element(),
            Modal::Improve(path) => {
                let p = path.clone();
                div()
                    .w(px(600.))
                    .p(px(28.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(ui::display("Claude で改善", ""))
                    .child(div().text_size(px(13.)).text_color(theme::ash()).child(format!("{path} をリポジトリの実態に照らして書き直します。結果は差分で確認してから反映できます。")))
                    .child(div().px(px(14.)).py(px(12.)).rounded(px(10.)).bg(theme::ink()).border_1().border_color(theme::alpha(theme::signal(), 0.35)).child(self.improve_input.clone()))
                    .child(div().flex().gap(px(10.)).child(div().flex_1()).child(ui::button("cancel-imp", "キャンセル", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| {
                        this.modal = Modal::None;
                        cx.notify();
                    }))).child(ui::button("go-imp", "✦ 改善案を作る", Tone::Primary).on_click(cx.listener(move |this, _, _, cx| this.improve_file(p.clone(), cx)))))
                    .into_any_element()
            }
            Modal::ImproveResult { path, summary, content } => {
                let before = self.docs.get(path).map(|d| d.editor.read(cx).text().to_string()).unwrap_or_default();
                let d = hc_core::diff::diff(&before, content, 3);
                let (p, c) = (path.clone(), content.clone());
                div()
                    .w(px(860.))
                    .max_h(px(f32::from(window.viewport_size().height) - 120.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .p(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(div().flex().items_center().gap(px(12.)).child(ui::display("改善案", "")).child(div().flex_1()).child(diff_counts(d.added, d.removed)))
                            .child(div().text_size(px(13.)).line_height(px(20.)).text_color(theme::ash()).child(summary.clone())),
                    )
                    .child(div().id("improve-diff").flex_1().min_h_0().overflow_y_scroll().mx(px(24.)).rounded(px(10.)).border_1().border_color(theme::hairline()).bg(theme::ink()).child(crate::insights::diff_view(&d)))
                    .child(
                        div()
                            .p(px(20.))
                            .flex()
                            .gap(px(10.))
                            .child(div().text_size(px(11.5)).text_color(theme::smoke()).child("反映はエディタへ。⌘Z で戻せ、⌘S で保存します。"))
                            .child(div().flex_1())
                            .child(ui::button("discard-imp", "破棄", Tone::Ghost).on_click(cx.listener(|this, _, _, cx| {
                                this.modal = Modal::None;
                                cx.notify();
                            })))
                            .child(ui::button("apply-imp", "エディタに反映", Tone::Primary).on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(doc) = this.docs.get(&p) {
                                    doc.editor.update(cx, |e, cx| e.set_text(&c, cx));
                                }
                                this.modal = Modal::None;
                                this.toast("エディタに反映しました（未保存）", false, cx);
                            }))),
                    )
                    .into_any_element()
            }
        };
        Some(
            div()
                .id("modal-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .bg(Hsla { h: 0., s: 0., l: 0., a: 0.55 })
                .flex()
                .justify_center()
                .items_start()
                .pt(px(110.))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.modal = Modal::None;
                    cx.notify();
                }))
                .on_action(cx.listener(Self::close_modal))
                .on_action(cx.listener(Self::palette_up))
                .on_action(cx.listener(Self::palette_down))
                .on_action(cx.listener(Self::palette_confirm))
                .child(
                    div()
                        .id("modal")
                        .h_auto()
                        .max_h(px(f32::from(window.viewport_size().height) - 140.))
                        .rounded(px(16.))
                        .bg(theme::ink2())
                        .border_1()
                        .border_color(theme::hairline_strong())
                        .shadow(vec![BoxShadow { color: Hsla { h: 0., s: 0., l: 0., a: 0.6 }, offset: point(px(0.), px(30.)), blur_radius: px(80.), spread_radius: px(0.) }])
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content),
                )
                .into_any_element(),
        )
    }
}

fn mini_stat(v: String, label: &'static str) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .p(px(8.))
        .rounded(px(8.))
        .bg(theme::ink2())
        .border_1()
        .border_color(theme::hairline())
        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).text_color(theme::bone()).child(v))
        .child(div().text_size(px(10.)).text_color(theme::smoke()).child(label))
}

fn big_stat(v: String, label: &'static str, color: gpui::Rgba) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .min_w(px(104.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(14.))
        .bg(theme::alpha(theme::ink2(), 0.85))
        .border_1()
        .border_color(theme::hairline())
        .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(36.)).line_height(px(40.)).text_color(color).child(v))
        .child(div().text_size(px(10.5)).text_color(theme::smoke()).child(label))
}

pub fn diff_counts(added: usize, removed: usize) -> impl IntoElement {
    div()
        .flex()
        .gap(px(8.))
        .text_size(px(12.))
        .font_family(theme::MONO)
        .child(div().text_color(theme::signal()).child(format!("+{added}")))
        .child(div().text_color(theme::danger()).child(format!("−{removed}")))
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.opened.elapsed() < Duration::from_millis(1700) {
            window.request_animation_frame();
        }
        let active = self.active_tab().cloned();
        let main: AnyElement = match &active {
            Some(Tab::Atlas) => div().relative().size_full().child(self.atlas.clone()).child(self.render_atlas_overlay(cx)).into_any_element(),
            Some(Tab::Insights) => self.render_insights(cx).into_any_element(),
            Some(Tab::Evolve) => self.render_evolve(cx).into_any_element(),
            Some(Tab::Doc(p)) => {
                let p = p.clone();
                self.render_doc(&p, window, cx)
            }
            None => div().into_any_element(),
        };
        let toast = self.toast.clone().map(|(msg, at, error)| {
            let t = (at.elapsed().as_secs_f32() / 0.25).min(1.0);
            if t < 1.0 {
                window.request_animation_frame();
            }
            div()
                .absolute()
                .bottom(px(44. + 8. * ui::ease_out(t)))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .opacity(ui::ease_out(t))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(16.))
                        .h(px(38.))
                        .rounded(px(19.))
                        .bg(theme::ink4())
                        .border_1()
                        .border_color(if error { theme::alpha(theme::danger(), 0.5) } else { theme::hairline_strong().into() })
                        .shadow(vec![BoxShadow { color: Hsla { h: 0., s: 0., l: 0., a: 0.5 }, offset: point(px(0.), px(12.)), blur_radius: px(30.), spread_radius: px(0.) }])
                        .text_size(px(12.5))
                        .text_color(theme::bone())
                        .child(div().size(px(7.)).rounded_full().bg(if error { theme::danger() } else { theme::signal() }))
                        .child(msg),
                )
        });
        let modal = self.render_modal(window, cx);
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::ink())
            .text_color(theme::bone())
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::open_palette))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::show_atlas))
            .on_action(cx.listener(Self::show_insights))
            .on_action(cx.listener(Self::show_evolve))
            .on_action(cx.listener(Self::go_home))
            .on_action(cx.listener(Self::new_workflow))
            .on_action(cx.listener(Self::analyze))
            .on_action(cx.listener(Self::cycle_mode))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::prev_tab))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::improve_action))
            .child(self.render_titlebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(self.sidebar, |d| d.child(self.render_sidebar(cx)))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(self.render_tabs(cx)).child(div().flex_1().min_h_0().child(main))),
            )
            .child(self.render_status(cx))
            .children(modal)
            .children(toast)
    }
}

#[cfg(test)]
mod tests {
    use super::fuzzy;

    #[test]
    fn fuzzy_prefers_contiguous_and_prefix() {
        assert!(fuzzy("rel", "release").unwrap() > fuzzy("rel", "the reviewer list").unwrap());
        assert!(fuzzy("xyz", "release").is_none());
        assert_eq!(fuzzy("", "x"), Some(0));
    }
}
