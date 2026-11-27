//! CC Harness Code。AI ハーネス（AGENTS.md、スキル、ワークフロー）のための IDE。
mod ai_task;
mod args;
mod atlas;
mod editor;
mod evolve;
mod flow;
mod home;
mod insights;
mod ja_text;
mod preview;
mod project;
mod sample_files;
mod state;
mod text_input;
mod theme;
mod ui;
mod workspace;

use args::parse_args;
use gpui::{
    App, AppContext, Application, Bounds, Context, Entity, Focusable, KeyBinding, Menu, MenuItem,
    Render, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div,
    point, prelude::*, px, size,
};
use hc_ai::preflight::login_shell_path;
use hc_ai::prompt::AuditInput;
use hc_ai::runner::{ClaudeConfig, RunEvent};
use hc_core::model::{Journal, ModelChoice, ProposalStatus, Round, now_secs};
use hc_core::store::Store;
use home::{Home, HomeEvent};
use state::{AppState, ClaudeStatus, check_claude, read_reduce_motion};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use workspace::{Workspace, WorkspaceEvent};

actions!(app, [Quit]);

enum Screen {
    Home(Entity<Home>),
    Workspace(Entity<Workspace>),
}

struct Root {
    screen: Screen,
    _sub: Option<Subscription>,
}

impl Root {
    fn show_home(&mut self, cx: &mut Context<Self>) {
        let reduce = cx.global::<AppState>().reduce_motion;
        let home = cx.new(|cx| Home::new(reduce, cx));
        self._sub = Some(cx.subscribe(&home, |this, _, e: &HomeEvent, cx| match e {
            HomeEvent::Open(p) => this.show_repo(p.clone(), cx),
        }));
        self.screen = Screen::Home(home);
        cx.notify();
    }

    fn show_repo(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        AppState::register(cx, path.clone());
        let ws = cx.new(|cx| Workspace::new(path, cx));
        self._sub = Some(cx.subscribe(&ws, |this, _, e: &WorkspaceEvent, cx| match e {
            WorkspaceEvent::GoHome => this.show_home(cx),
        }));
        self.screen = Screen::Workspace(ws);
        cx.notify();
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Screen::Workspace(w) = &self.screen
            && window.focused(cx).is_none()
        {
            window.focus(&w.focus_handle(cx));
        }
        div().size_full().font_family(theme::UI_FONT).bg(theme::ink()).child(match &self.screen {
            Screen::Home(h) => h.clone().into_any_element(),
            Screen::Workspace(w) => w.clone().into_any_element(),
        })
    }
}

fn bind_keys(cx: &mut App) {
    text_input::bind_keys(cx);
    editor::bind_keys(cx);
    flow::bind_keys(cx);
    workspace::bind_keys(cx);
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![Menu { name: "CC Harness Code".into(), items: vec![MenuItem::action("CC Harness Code を終了", Quit)] }]);
}

fn parse_model(name: Option<&str>) -> ModelChoice {
    ModelChoice::ALL.into_iter().find(|m| m.cli_alias() == name).unwrap_or_default()
}

fn log_event(e: RunEvent) {
    match e {
        RunEvent::Reading(p) => eprintln!("  read  {p}"),
        RunEvent::Tool(t) => eprintln!("  tool  {t}"),
        RunEvent::Note(n) => eprintln!("  note  {n}"),
    }
}

/// 画面を出さずに監査する。`rounds` が 2 以上なら、自動適用の改善ループとして回す。
fn audit_headless(repo: PathBuf, model: ModelChoice, rounds: u32, store: &Store) -> i32 {
    let repo = repo.canonicalize().unwrap_or(repo);
    let cfg = ClaudeConfig { bin: "claude".into(), path_env: login_shell_path() };
    let mut journal = if rounds > 1 { store.load_journal(&repo) } else { Journal::default() };
    for _ in 0..rounds.max(1) {
        let project = project::Project::load(&repo);
        let index = journal.rounds.last().map_or(1, |r| r.index + 1);
        eprintln!("round {index}: baseline {} / items {}", project.baseline.overall(), project.items().len());
        let input = AuditInput {
            repo: &repo,
            inventory: &project.scan.inventory,
            findings: &project.findings,
            baseline: &project.baseline,
            journal: (rounds > 1).then_some(&journal),
            max_proposals: if rounds > 1 { 3 } else { 4 },
            focus: None,
        };
        let a = match hc_ai::tasks::audit(&cfg, &input, model, Default::default(), &mut log_event) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        };
        eprintln!("score {} — {}", a.scores.overall(), a.summary);
        let _ = store.save_analysis(&repo, &a);
        if rounds <= 1 {
            return 0;
        }
        let backup = store.backups_dir(&repo).join(format!("round-{index}-{}", now_secs()));
        let mut proposals = a.proposals.clone();
        for p in proposals.iter_mut().filter(|p| p.status == ProposalStatus::Pending) {
            p.status = match hc_core::apply::write_file(&repo, &p.path, &p.content, Some(&backup)) {
                Ok(()) => ProposalStatus::Applied,
                Err(_) => ProposalStatus::Blocked,
            };
            eprintln!("  {:?} {}", p.status, p.path);
        }
        journal.rounds.push(Round { index, started_at: now_secs(), scores: a.scores.clone(), summary: a.summary.clone(), proposals, backup: Some(backup) });
        let _ = store.save_journal(&repo, &journal);
    }
    0
}

fn generate_headless(repo: PathBuf, goal: &str, model: ModelChoice) -> i32 {
    let repo = repo.canonicalize().unwrap_or(repo);
    let cfg = ClaudeConfig { bin: "claude".into(), path_env: login_shell_path() };
    let project = project::Project::load(&repo);
    match hc_ai::tasks::generate_workflow(&cfg, &repo, &project.scan.inventory, goal, model, Default::default(), &mut log_event) {
        Ok(g) => {
            println!("{}", hc_core::workflow::new_document(&g.workflow));
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn main() {
    let args = parse_args(std::env::args().skip(1));
    let store = Arc::new(Store::new(args.data_dir.clone().unwrap_or_else(Store::default_root)));
    let model = parse_model(args.model.as_deref());
    if let Some(repo) = args.audit.clone() {
        let rounds = std::env::var("HC_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        std::process::exit(audit_headless(repo, model, rounds, &store));
    }
    if let Some((repo, goal)) = args.generate.clone() {
        std::process::exit(generate_headless(repo, &goal, model));
    }

    Application::new().run(move |cx: &mut App| {
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
            Cow::Borrowed(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")),
        ];
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("書体を読み込めませんでした: {e}");
        }
        let mut settings = store.load_settings();
        if args.model.is_some() {
            settings.model = model;
        }
        let open = args.open.clone().and_then(|p| p.canonicalize().ok());
        cx.set_global(AppState {
            store: store.clone(),
            settings,
            claude: ClaudeConfig { bin: "claude".into(), path_env: None },
            claude_status: ClaudeStatus::Checking,
            reduce_motion: read_reduce_motion() || std::env::var("HC_STILL").is_ok(),
            demo: args.demo.clone(),
        });
        bind_keys(cx);
        check_claude(cx);
        let (w, h) = std::env::var("HC_WINDOW")
            .ok()
            .and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
            })
            .unwrap_or((1440., 900.));
        let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
        let demo = args.demo.clone();
        let file = args.file.clone();
        let show_home = demo.as_deref() == Some("home");
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(680.))),
                titlebar: Some(TitlebarOptions { title: Some("CC Harness Code".into()), appears_transparent: true, traffic_light_position: Some(point(px(16.), px(16.))) }),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let reduce = cx.global::<AppState>().reduce_motion;
                    let home = cx.new(|cx| Home::new(reduce, cx));
                    let mut root = Root { screen: Screen::Home(home), _sub: None };
                    match open.filter(|_| !show_home) {
                        Some(p) => {
                            root.show_repo(p, cx);
                            if let (Some(d), Screen::Workspace(ws)) = (demo.as_deref(), &root.screen) {
                                ws.update(cx, |ws, cx| ws.apply_demo(d, file.as_deref(), window, cx));
                            }
                        }
                        None => root.show_home(cx),
                    }
                    root
                })
            },
        )
        .expect("ウィンドウを開けませんでした");
        cx.activate(true);
    });
}
