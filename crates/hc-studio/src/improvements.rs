//! 同じリポジトリで得た通常診断・Doctor・MCP・仕様・直近の実行結果を統合し、
//! 優先順の一覧と適用なしの Auto 試算を返す。
use crate::state::{BaseScanCache, RecordedRun};
use anyhow::Result;
use hc_core::i18n::tr;
use hc_core::ir::{
    DiagnosticSeverity, ExecutionRunKind, ExecutionStatus, HarnessGraph, TransactionPlan,
};
use hc_core::mcp::{self, Addition, Client, Issue as McpIssue, Selection, Status as McpStatus};
use hc_core::sandbox::sha256_hex;
use hc_core::scan::scan_repository;
use hc_doctor::quickfix::{
    Ctx005AutoRejection, Lop001AutoRejection, plan_ctx005_auto_exact_match,
    plan_lop001_auto_single_file,
};
use hc_doctor::{BaselineMatch, DoctorReport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const MAX_SPEC_SCAN_FILES: usize = 50;
pub(crate) const AUTO_MAX_ITEMS: usize = 5;
pub(crate) const AUTO_MAX_MINUTES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceState {
    Ready,
    Pending,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceStatus {
    pub state: SourceState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SourceStatus {
    fn ready() -> Self {
        Self { state: SourceState::Ready, error: None }
    }

    fn pending() -> Self {
        Self { state: SourceState::Pending, error: None }
    }

    fn error(msg: impl Into<String>) -> Self {
        Self { state: SourceState::Error, error: Some(msg.into()) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceStatuses {
    pub core: SourceStatus,
    pub doctor: SourceStatus,
    pub mcp: SourceStatus,
    pub spec: SourceStatus,
    pub prose: SourceStatus,
    pub runs: SourceStatus,
    pub auto_preview: SourceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Core,
    Doctor,
    Mcp,
    Spec,
    Prose,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoExclusionReason {
    SampleExcluded,
    NeedsHumanJudgment,
    PermissionOrGuardrail,
    McpExcluded,
    SpecExcluded,
    RunExcluded,
    UnknownExcluded,
    MultiFrameOrMissingFrame,
    ExistingValueChange,
    OtherFieldsMissing,
    LimitMismatch,
    ContentMismatch,
    ImportsNotPreserved,
    NotYetAllowed,
    ConflictOrDirty,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoStopConditions {
    pub max_items: usize,
    pub max_minutes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoCandidate {
    pub item_key: String,
    pub rule_id: String,
    pub path: String,
    pub title: String,
    pub before_sha256: String,
    pub after_sha256: String,
    pub verification: String,
    pub plan: TransactionPlan,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoExcludedItem {
    pub item_key: String,
    pub path: String,
    pub code: String,
    pub reason: AutoExclusionReason,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoPreview {
    pub dry_run: bool,
    pub status: SourceState,
    pub candidates: Vec<AutoCandidate>,
    pub excluded: Vec<AutoExcludedItem>,
    pub stop_conditions: AutoStopConditions,
}

impl AutoPreview {
    fn pending() -> Self {
        Self {
            dry_run: true,
            status: SourceState::Pending,
            candidates: Vec::new(),
            excluded: Vec::new(),
            stop_conditions: AutoStopConditions {
                max_items: AUTO_MAX_ITEMS,
                max_minutes: AUTO_MAX_MINUTES,
            },
        }
    }
}

#[derive(Serialize)]
pub struct Overview {
    pub scan_generation: u64,
    pub graph: HarnessGraph,
    pub doctor: Option<DoctorReport>,
    pub doctor_error: Option<String>,
    pub sources: SourceStatuses,
    pub items: Vec<Improvement>,
    pub auto_preview: AutoPreview,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Critical,
    Warning,
    Improvement,
    Unknown,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord, Debug, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Root,
    Multiple,
    Local,
}

#[derive(Serialize)]
pub struct Improvement {
    pub key: String,
    // 連番は同一応答内で元の詳細を引くためだけに使う。
    pub diagnostic_id: Option<String>,
    pub rule_id: Option<&'static str>,
    pub sources: Vec<SourceKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub preview: bool,
    pub path: String,
    pub field: Option<String>,
    pub line: Option<usize>,
    pub priority: Priority,
    pub reach: Reach,
    pub is_new: bool,
    pub sample: bool,
    pub stale: bool,
    pub auto_eligible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_exclusion: Option<AutoExclusionReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp_selection: Option<Selection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// 現行のハーネス構成を表す決定論的フィンガープリント（実行結果の鮮度判定に使う）。
pub fn config_fingerprint(graph: &HarnessGraph) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in &graph.contexts {
        parts.push(format!("ctx:{}:{}", c.rel_path, sha256_hex(c.content.as_bytes())));
    }
    for h in &graph.hooks {
        parts.push(format!(
            "hook:{}:{}:{}:{}:{:?}:{:?}",
            h.source_path,
            h.stage.as_str(),
            h.matcher,
            h.command,
            h.script_exists,
            h.script_executable
        ));
    }
    parts.push(format!(
        "perm:{}:{:?}:{:?}:{:?}",
        graph.permissions.source_path,
        graph.permissions.allow,
        graph.permissions.deny,
        graph.permissions.ask
    ));
    for w in &graph.workflows {
        parts.push(format!("wf:{}:{}", w.rel_path, sha256_hex(w.raw_content.as_bytes())));
    }
    for m in &graph.mcps {
        parts.push(format!(
            "mcp:{}:{}:{}:{}:{:?}",
            m.source_path, m.name, m.transport, m.command_or_url, m.args
        ));
    }
    for a in &graph.agents {
        parts.push(format!("agent:{}:{}", a.rel_path, sha256_hex(a.raw_content.as_bytes())));
    }
    for s in &graph.skills {
        parts.push(format!("skill:{}:{}", s.skill_md_path, sha256_hex(s.raw_content.as_bytes())));
    }
    parts.sort();
    sha256_hex(parts.join("\n").as_bytes())
}

/// リポジトリの現行構成フィンガープリントを計算する。
pub fn repo_config_fingerprint(repo: &Path) -> String {
    scan_repository(repo)
        .map(|g| config_fingerprint(&g))
        .unwrap_or_default()
}

#[cfg(test)]
pub fn scan(repo: &Path, sample: Option<&Path>) -> Result<Overview> {
    scan_full(repo, sample, &[], &[], 0)
}

/// Stage 1: 通常診断・Doctor・直近の実行結果を即時返却し、追加診断（MCP/Spec/Prose/Auto試算）は `pending` とする。
pub fn scan_base(
    repo: &Path,
    sample: Option<&Path>,
    runs: &[RecordedRun],
    repo_generation: u64,
    scan_generation: u64,
) -> Result<(Overview, BaseScanCache)> {
    let graph = scan_repository(repo)?;
    let (doctor, doctor_error) = match hc_doctor::diagnose(repo, &Default::default()) {
        Ok(report) => (Some(report), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let fingerprint = config_fingerprint(&graph);
    let mut items = collect_core_and_doctor(&graph, doctor.as_ref(), sample);
    items.extend(collect_runs(&graph, runs, &fingerprint));
    sort_items(&mut items);

    let sources = SourceStatuses {
        core: SourceStatus::ready(),
        doctor: match &doctor_error {
            Some(err) => SourceStatus::error(err.clone()),
            None => SourceStatus::ready(),
        },
        mcp: SourceStatus::pending(),
        spec: SourceStatus::pending(),
        prose: SourceStatus::pending(),
        runs: SourceStatus::ready(),
        auto_preview: SourceStatus::pending(),
    };

    let cache = BaseScanCache {
        repo_root: repo.to_path_buf(),
        repo_generation,
        scan_generation,
        graph: graph.clone(),
        doctor: doctor.clone(),
        doctor_error: doctor_error.clone(),
    };

    let overview = Overview {
        scan_generation,
        graph,
        doctor,
        doctor_error,
        sources,
        items,
        auto_preview: AutoPreview::pending(),
    };
    Ok((overview, cache))
}

/// Stage 2: 同一リポジトリ・同一世代の Stage 1 結果に MCP・Spec・Prose・Auto試算を取り込む。
pub fn enrich(
    base: &BaseScanCache,
    sample: Option<&Path>,
    runs: &[RecordedRun],
    busy_paths: &[String],
) -> Overview {
    let repo = &base.repo_root;
    let fingerprint = config_fingerprint(&base.graph);
    let nested_sample = nested_sample_prefix(&base.graph.repo_root, sample);

    let mut items = collect_core_and_doctor(&base.graph, base.doctor.as_ref(), sample);
    let (mcp_items, mcp_status) = collect_mcp(repo);
    let (spec_items, spec_status) = collect_spec(repo, nested_sample);
    let (prose_items, prose_status) = collect_prose(repo, nested_sample);
    let run_items = collect_runs(&base.graph, runs, &fingerprint);

    items.extend(mcp_items);
    items.extend(spec_items);
    items.extend(prose_items);
    items.extend(run_items);
    sort_items(&mut items);

    let auto_preview = evaluate_auto_preview(repo, &base.graph, &mut items, busy_paths);

    let sources = SourceStatuses {
        core: SourceStatus::ready(),
        doctor: match &base.doctor_error {
            Some(err) => SourceStatus::error(err.clone()),
            None => SourceStatus::ready(),
        },
        mcp: mcp_status,
        spec: spec_status,
        prose: prose_status,
        runs: SourceStatus::ready(),
        auto_preview: SourceStatus::ready(),
    };

    Overview {
        scan_generation: base.scan_generation,
        graph: base.graph.clone(),
        doctor: base.doctor.clone(),
        doctor_error: base.doctor_error.clone(),
        sources,
        items,
        auto_preview,
    }
}

/// 一括スキャン（Stage 1 + Stage 2 を単一呼び出しで実行）。
pub fn scan_full(
    repo: &Path,
    sample: Option<&Path>,
    runs: &[RecordedRun],
    busy_paths: &[String],
    scan_generation: u64,
) -> Result<Overview> {
    let (_, base) = scan_base(repo, sample, runs, 0, scan_generation)?;
    Ok(enrich(&base, sample, runs, busy_paths))
}

fn nested_sample_prefix<'a>(repo_root: &str, sample: Option<&'a Path>) -> Option<&'a Path> {
    sample
        .and_then(|p| p.strip_prefix(repo_root).ok())
        .filter(|p| !p.as_os_str().is_empty())
}

fn is_sample_path(path: &str, nested_sample: Option<&Path>) -> bool {
    nested_sample.is_some_and(|prefix| Path::new(path).starts_with(prefix))
}

fn reach(path: &str, multiple: bool) -> Reach {
    match path {
        "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" => Reach::Root,
        _ if multiple => Reach::Multiple,
        _ => Reach::Local,
    }
}

pub(crate) fn sort_items(items: &mut [Improvement]) {
    items.sort_by(|a, b| {
        (a.sample, a.priority, a.reach, !a.is_new, &a.path, &a.key)
            .cmp(&(b.sample, b.priority, b.reach, !b.is_new, &b.path, &b.key))
    });
}

pub(crate) fn collect_core_and_doctor(
    graph: &HarnessGraph,
    doctor: Option<&DoctorReport>,
    sample: Option<&Path>,
) -> Vec<Improvement> {
    let nested_sample = nested_sample_prefix(&graph.repo_root, sample);
    let is_sample = |path: &str| is_sample_path(path, nested_sample);
    let mut items = BTreeMap::new();
    let mut imports: BTreeMap<(&str, usize), Vec<String>> = BTreeMap::new();

    for d in &graph.diagnostics {
        let path = d.file_path.as_deref().unwrap_or_default();
        let soft_rule = d
            .quick_fix_id
            .as_deref()
            .and_then(|id| id.strip_prefix("fix-soft-rule:"))
            .and_then(|id| graph.soft_rules.iter().find(|r| r.id == id));
        let reference = d.broken_import.as_ref();
        let target = reference
            .map(|i| i.raw_ref.as_str())
            .or_else(|| soft_rule.map(|r| r.text.as_str()))
            .or(d.target_node_id.as_deref());
        let key = serde_json::json!([d.code, path, target]).to_string();
        if let Some(i) = reference {
            imports.entry((path, i.line)).or_default().push(key.clone());
        }
        items.insert(
            key.clone(),
            Improvement {
                key,
                diagnostic_id: Some(d.id.clone()),
                rule_id: None,
                sources: vec![SourceKind::Core],
                code: Some(d.code.clone()),
                title: None,
                detail: None,
                preview: d.quick_fix_id.is_some() && !is_sample(path),
                path: path.into(),
                line: reference.map(|i| i.line).or_else(|| soft_rule.map(|r| r.line_number)),
                field: None,
                priority: match d.severity {
                    DiagnosticSeverity::Blocker => Priority::Critical,
                    DiagnosticSeverity::Warning => Priority::Warning,
                    DiagnosticSeverity::Optimization => Priority::Improvement,
                },
                reach: reach(path, d.code == "DUPLICATE_ROOT_CONTEXT"),
                is_new: false,
                sample: is_sample(path),
                stale: false,
                auto_eligible: false,
                auto_exclusion: None,
                mcp_selection: None,
                run_id: None,
            },
        );
    }

    for rule in doctor.into_iter().flat_map(|report| &report.results) {
        let priority = match (rule.status, rule.severity) {
            ("unknown", _) => Priority::Unknown,
            ("fail", "critical") => Priority::Critical,
            ("fail", "warning") => Priority::Warning,
            ("fail", _) => Priority::Improvement,
            _ => continue,
        };
        let is_new = rule.baseline_status == Some(BaselineMatch::New);
        // 指示書のペアは一つの修正で解消する。両ファイルの根拠は元のレポートに保持する。
        let shared_target = match rule.id {
            "CTX-001" => Some("AGENTS.md"),
            "CTX-005" | "CTX-006" => Some("CLAUDE.md"),
            _ => None,
        };
        // 証拠が空でも、未設定の指摘そのものは残す。
        for index in 0..rule.evidence.len().max(1) {
            let ev = rule.evidence.get(index);
            if let Some(target) = shared_target
                && rule.evidence.iter().any(|e| e.path == target)
                && ev.is_some_and(|e| e.path != target)
            {
                continue;
            }
            let path = ev.map_or("", |e| e.path.as_str());
            let line = ev.and_then(|e| e.line);
            let field = ev.and_then(|e| e.field.clone());
            // 同じ行に複数の参照先がある場合、Doctor の行情報では一意に決められない。
            if rule.id == "CTX-002"
                && rule.status == "fail"
                && field.as_deref() == Some("reference")
                && let Some(keys) = line.and_then(|n| imports.get(&(path, n)))
                && let [key] = keys.as_slice()
                && let Some(item) = items.get_mut(key)
            {
                item.rule_id = Some(rule.id);
                if !item.sources.contains(&SourceKind::Doctor) {
                    item.sources.push(SourceKind::Doctor);
                }
                item.field = field;
                item.is_new = is_new;
                continue;
            }
            // 通常診断の重複と Doctor の二重管理は、同じ CLAUDE.md の同じ原因を指す。
            if rule.id == "CTX-005"
                && rule.status == "fail"
                && let Some(item) = items.values_mut().find(|i: &&mut Improvement| {
                    i.path == path && i.code.as_deref() == Some("DUPLICATE_ROOT_CONTEXT")
                })
            {
                item.rule_id = Some(rule.id);
                item.sources.push(SourceKind::Doctor);
                item.is_new = is_new;
                continue;
            }
            let key = serde_json::json!([rule.id, path, field, line]).to_string();
            items.insert(
                key.clone(),
                Improvement {
                    key,
                    diagnostic_id: None,
                    rule_id: Some(rule.id),
                    sources: vec![SourceKind::Doctor],
                    code: Some(rule.id.into()),
                    title: None,
                    detail: None,
                    // 個別の証拠から別の対象までまとめて変更する提案には直接遷移しない。
                    preview: rule.quick_fix.is_some()
                        && !is_sample(path)
                        && (shared_target.is_some() || rule.evidence.len() <= 1),
                    path: path.into(),
                    line,
                    field,
                    priority,
                    reach: reach(path, rule.evidence.len() > 1),
                    is_new,
                    sample: is_sample(path),
                    stale: false,
                    auto_eligible: false,
                    auto_exclusion: None,
                    mcp_selection: None,
                    run_id: None,
                },
            );
        }
    }

    items.into_values().collect()
}

fn client_name(client: Client) -> &'static str {
    match client {
        Client::Claude => "Claude Code",
        Client::Codex => "Codex",
        Client::Gemini => "Gemini CLI",
    }
}

fn mcp_issue_label(issue: McpIssue) -> &'static str {
    match issue {
        McpIssue::Private => tr("認証情報・環境変数などを含む", "Contains private settings or variables"),
        McpIssue::Invalid => tr("設定形式が不正", "Invalid server definition"),
        McpIssue::Custom => tr("クライアント固有の設定または SSE", "Client-specific options or SSE"),
        McpIssue::Name => tr("名前に英数字・_・- 以外を使用", "Name uses non-portable characters"),
        McpIssue::Command => tr("実行コマンドがクライアント間で異なります", "Commands differ across clients"),
        McpIssue::Arguments => tr("引数がクライアント間で異なります", "Arguments differ across clients"),
        McpIssue::Endpoint => tr("接続先 URL がクライアント間で異なります", "Endpoints differ across clients"),
        McpIssue::Transport => tr("通信方式がクライアント間で異なります", "Transports differ across clients"),
    }
}

fn collect_mcp(repo: &Path) -> (Vec<Improvement>, SourceStatus) {
    let present_clients: Vec<Client> = Client::ALL
        .into_iter()
        .filter(|c| repo.join(c.path()).exists())
        .collect();
    if present_clients.is_empty() {
        return (Vec::new(), SourceStatus::ready());
    }

    let inspect_clients: &[Client] = if present_clients.len() >= 2 {
        &present_clients
    } else {
        &Client::ALL
    };

    let report = match mcp::inspect(repo, inspect_clients) {
        Ok(r) => r,
        Err(err) => return (Vec::new(), SourceStatus::error(err.to_string())),
    };

    let mut out = Vec::new();
    for row in &report.rows {
        match row.status {
            McpStatus::Aligned => {}
            McpStatus::Conflict => {
                let path = row
                    .present
                    .first()
                    .map(|c| c.path())
                    .unwrap_or(".mcp.json");
                let reason = row.issue.map(mcp_issue_label).unwrap_or("");
                let present_list: Vec<&str> = row.present.iter().map(|c| client_name(*c)).collect();
                out.push(Improvement {
                    key: serde_json::json!(["mcp", "conflict", row.name]).to_string(),
                    diagnostic_id: None,
                    rule_id: None,
                    sources: vec![SourceKind::Mcp],
                    code: Some("MCP_CONFLICT".into()),
                    title: Some(format!(
                        "{}: {}",
                        tr("MCP サーバー定義が競合しています", "Conflicting MCP server definition"),
                        row.name
                    )),
                    detail: Some(format!("{reason} ({})", present_list.join(", "))),
                    preview: false,
                    path: path.into(),
                    field: Some(row.name.clone()),
                    line: None,
                    priority: Priority::Warning,
                    reach: Reach::Multiple,
                    is_new: false,
                    sample: false,
                    stale: false,
                    auto_eligible: false,
                    auto_exclusion: None,
                    mcp_selection: None,
                    run_id: None,
                });
            }
            McpStatus::Review => {
                // 単一クライアントのみ存在するリポジトリでは、設定形式エラー（Invalid）のみ報告する。
                if present_clients.len() < 2 && row.issue != Some(McpIssue::Invalid) {
                    continue;
                }
                let path = row
                    .present
                    .first()
                    .map(|c| c.path())
                    .unwrap_or(".mcp.json");
                let reason = row.issue.map(mcp_issue_label).unwrap_or("");
                let priority = if row.issue == Some(McpIssue::Invalid) {
                    Priority::Warning
                } else {
                    Priority::Unknown
                };
                out.push(Improvement {
                    key: serde_json::json!(["mcp", "review", row.name]).to_string(),
                    diagnostic_id: None,
                    rule_id: None,
                    sources: vec![SourceKind::Mcp],
                    code: Some("MCP_REVIEW".into()),
                    title: Some(format!(
                        "{}: {}",
                        tr("MCP サーバー設定を確認してください", "Review MCP server configuration"),
                        row.name
                    )),
                    detail: Some(reason.into()),
                    preview: false,
                    path: path.into(),
                    field: Some(row.name.clone()),
                    line: None,
                    priority,
                    reach: if row.present.len() > 1 { Reach::Multiple } else { Reach::Local },
                    is_new: false,
                    sample: false,
                    stale: false,
                    auto_eligible: false,
                    auto_exclusion: None,
                    mcp_selection: None,
                    run_id: None,
                });
            }
            McpStatus::Missing => {
                // 2 つ以上のクライアント設定ファイルが存在する場合のみ、設定済みクライアント間の不足を検出する。
                if present_clients.len() < 2 {
                    continue;
                }
                let missing_clients: Vec<Client> = present_clients
                    .iter()
                    .copied()
                    .filter(|c| !row.present.contains(c))
                    .collect();
                if missing_clients.is_empty() {
                    continue;
                }
                let target_path = missing_clients[0].path();
                let missing_names: Vec<&str> = missing_clients.iter().map(|c| client_name(*c)).collect();
                let selection = Selection {
                    revision: report.revision.clone(),
                    clients: report.clients.clone(),
                    additions: missing_clients
                        .iter()
                        .map(|&client| Addition {
                            client,
                            name: row.name.clone(),
                        })
                        .collect(),
                };
                out.push(Improvement {
                    key: serde_json::json!(["mcp", "missing", row.name]).to_string(),
                    diagnostic_id: None,
                    rule_id: None,
                    sources: vec![SourceKind::Mcp],
                    code: Some("MCP_MISSING".into()),
                    title: Some(format!(
                        "{}: {}",
                        tr("MCP サーバーが一部クライアントで不足しています", "MCP server missing in client config"),
                        row.name
                    )),
                    detail: Some(format!(
                        "{}: {}",
                        tr("追加候補", "Missing in"),
                        missing_names.join(", ")
                    )),
                    preview: true,
                    path: target_path.into(),
                    field: Some(row.name.clone()),
                    line: None,
                    priority: Priority::Improvement,
                    reach: Reach::Multiple,
                    is_new: false,
                    sample: false,
                    stale: false,
                    auto_eligible: false,
                    auto_exclusion: None,
                    mcp_selection: Some(selection),
                    run_id: None,
                });
            }
        }
    }

    (out, SourceStatus::ready())
}

fn collect_spec(repo: &Path, nested_sample: Option<&Path>) -> (Vec<Improvement>, SourceStatus) {
    let files = hc_spec::workspace::list_spec_files(repo);
    let mut out = Vec::new();
    let mut errors = Vec::new();

    for file in files.into_iter().take(MAX_SPEC_SCAN_FILES) {
        let text = match hc_spec::workspace::read_spec(repo, &file.path) {
            Ok(t) => t,
            Err(err) => {
                errors.push(format!("{}: {err}", file.path));
                continue;
            }
        };
        let base_dir = repo
            .join(&file.path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo.to_path_buf());
        let analysis = hc_spec::analyze(&text, Some(&base_dir));
        let sample = is_sample_path(&file.path, nested_sample);

        for diag in analysis.diagnostics {
            let priority = match diag.severity {
                "error" => Priority::Warning,
                "warning" => Priority::Improvement,
                _ => continue,
            };
            let line = (diag.range.line > 0).then_some(diag.range.line);
            let detail = match (&diag.help, &diag.label) {
                (Some(help), Some(label)) if label != &diag.message => format!("{label} — {help}"),
                (Some(help), _) => help.clone(),
                (None, Some(label)) if label != &diag.message => label.clone(),
                _ => diag.message.clone(),
            };
            out.push(Improvement {
                key: serde_json::json!([
                    "spec",
                    file.path,
                    diag.code,
                    diag.range.line,
                    diag.range.col
                ])
                .to_string(),
                diagnostic_id: None,
                rule_id: None,
                sources: vec![SourceKind::Spec],
                code: Some(diag.code.into()),
                title: Some(diag.message),
                detail: Some(detail),
                preview: false,
                path: file.path.clone(),
                field: None,
                line,
                priority,
                reach: Reach::Local,
                is_new: false,
                sample,
                stale: false,
                auto_eligible: false,
                auto_exclusion: None,
                mcp_selection: None,
                run_id: None,
            });
        }
    }

    let status = if errors.is_empty() {
        SourceStatus::ready()
    } else {
        SourceStatus::error(errors.join("; "))
    };
    (out, status)
}

fn collect_prose(repo: &Path, nested_sample: Option<&Path>) -> (Vec<Improvement>, SourceStatus) {
    let files = hc_prose::workspace::list_files(repo);
    let mut out = Vec::new();
    let mut errors = Vec::new();

    for file in files.into_iter().take(MAX_SPEC_SCAN_FILES) {
        let text = match hc_prose::workspace::read_file(repo, &file.path) {
            Ok(t) => t,
            Err(err) => {
                errors.push(format!("{}: {err}", file.path));
                continue;
            }
        };
        let base_dir = repo
            .join(&file.path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo.to_path_buf());
        let analysis = hc_prose::analyze(
            &text,
            Some(&file.path),
            &base_dir,
            &hc_prose::ProseOptions::default(),
        );
        let sample = is_sample_path(&file.path, nested_sample);

        for diag in analysis.diagnostics {
            let priority = match diag.severity {
                "error" => Priority::Warning,
                "warning" => Priority::Improvement,
                _ => continue,
            };
            let line = (diag.range.line > 0).then_some(diag.range.line);
            let detail = match &diag.help {
                Some(help) if !help.is_empty() => format!("{} — {help}", diag.message),
                _ => diag.message.clone(),
            };
            let title = if diag.title.is_empty() {
                diag.message
            } else {
                diag.title
            };
            out.push(Improvement {
                key: serde_json::json!([
                    "prose",
                    file.path,
                    diag.code,
                    diag.range.line,
                    diag.range.col
                ])
                .to_string(),
                diagnostic_id: None,
                rule_id: None,
                sources: vec![SourceKind::Prose],
                code: Some(diag.code.into()),
                title: Some(title),
                detail: Some(detail),
                preview: false,
                path: file.path.clone(),
                field: diag.requirement,
                line,
                priority,
                reach: Reach::Local,
                is_new: false,
                sample,
                stale: false,
                auto_eligible: false,
                auto_exclusion: None,
                mcp_selection: None,
                run_id: None,
            });
        }
    }

    let status = if errors.is_empty() {
        SourceStatus::ready()
    } else {
        SourceStatus::error(errors.join("; "))
    };
    (out, status)
}

fn collect_runs(
    graph: &HarnessGraph,
    runs: &[RecordedRun],
    current_fingerprint: &str,
) -> Vec<Improvement> {
    let mut seen_targets: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();

    for recorded in runs {
        let run = &recorded.run;
        let target_key = match run.kind {
            ExecutionRunKind::WorkflowDryRun => format!(
                "workflow:{}",
                run.metadata.get("workflow").map(String::as_str).unwrap_or(&run.title)
            ),
            ExecutionRunKind::HookTest => format!(
                "hook:{}:{}",
                run.metadata.get("stage").map(String::as_str).unwrap_or(""),
                run.metadata.get("file_path").map(String::as_str).unwrap_or("")
            ),
            ExecutionRunKind::AiAudit => "ai:audit".into(),
            ExecutionRunKind::AiImprove => "ai:improve".into(),
            ExecutionRunKind::AiWorkflowDesign => "ai:workflow_design".into(),
        };

        // 対象ごとに最新の実行結果だけを見る。最新が成功していれば過去の失敗は解消済み。
        if !seen_targets.insert(target_key.clone()) {
            continue;
        }

        let is_failure = match run.kind {
            ExecutionRunKind::WorkflowDryRun => {
                matches!(run.status, ExecutionStatus::Failed | ExecutionStatus::Blocked)
            }
            // HookTest の Blocked (exit 2) はガードレールが意図通りブロックした正常挙動。
            ExecutionRunKind::HookTest
            | ExecutionRunKind::AiAudit
            | ExecutionRunKind::AiImprove
            | ExecutionRunKind::AiWorkflowDesign => run.status == ExecutionStatus::Failed,
        };
        if !is_failure {
            continue;
        }

        let stale = !recorded.config_fingerprint.is_empty()
            && !current_fingerprint.is_empty()
            && recorded.config_fingerprint != current_fingerprint;

        let path = match run.kind {
            ExecutionRunKind::WorkflowDryRun => run
                .metadata
                .get("workflow")
                .and_then(|name| graph.workflows.iter().find(|w| &w.name == name))
                .map(|w| w.rel_path.clone())
                .unwrap_or_default(),
            ExecutionRunKind::HookTest => ".claude/settings.json".into(),
            _ => String::new(),
        };

        let last_err = run
            .events
            .iter()
            .rev()
            .find(|e| e.status == "error" || e.status == "blocked")
            .map(|e| {
                if e.detail.is_empty() {
                    e.title.clone()
                } else {
                    format!("{}: {}", e.title, e.detail)
                }
            })
            .unwrap_or_else(|| {
                tr(
                    "直近の検証実行でエラーが発生しました。Execution Lab で詳細を確認してください。",
                    "The latest verification run failed. Inspect details in Execution Lab.",
                )
                .into()
            });

        let detail = if stale {
            format!(
                "{} — {last_err}",
                tr(
                    "構成変更前の実行結果です（未再実行）",
                    "Recorded before configuration changes (re-run needed)"
                )
            )
        } else {
            last_err
        };

        out.push(Improvement {
            key: serde_json::json!(["run", target_key]).to_string(),
            diagnostic_id: None,
            rule_id: None,
            sources: vec![SourceKind::Run],
            code: Some(if stale { "RUN_STALE_FAILURE".into() } else { "RUN_FAILED".into() }),
            title: Some(run.title.clone()),
            detail: Some(detail),
            preview: false,
            path,
            field: None,
            line: None,
            priority: if stale { Priority::Unknown } else { Priority::Warning },
            reach: Reach::Local,
            is_new: false,
            sample: false,
            stale,
            auto_eligible: false,
            auto_exclusion: None,
            mcp_selection: None,
            run_id: Some(run.id.clone()),
        });
    }

    out
}

/// 候補の書き込み先か、その前提になるファイルが編集中・未適用差分の対象か。
pub(crate) fn is_auto_target_busy(rule_id: &str, path: &str, busy: &BTreeSet<&str>) -> bool {
    // 指示書の統合は AGENTS.md を正本にするため、AGENTS.md の編集中も始めない。
    busy.contains(path) || (rule_id == "CTX-005" && busy.contains("AGENTS.md"))
}

fn is_permission_or_guardrail_item(item: &Improvement, graph: &HarnessGraph) -> bool {
    if item.rule_id.is_some_and(|id| id.starts_with("GRD-")) {
        return true;
    }
    if let Some(diag_id) = &item.diagnostic_id
        && let Some(d) = graph.diagnostics.iter().find(|d| &d.id == diag_id)
    {
        return matches!(d.category.as_str(), "Guardrails" | "Permissions")
            || matches!(
                d.code.as_str(),
                "BROKEN_HOOK_ENV_VAR"
                    | "MISSING_HOOK_SCRIPT"
                    | "HOOK_NOT_EXECUTABLE"
                    | "UNENFORCED_SOFT_RULE"
                    | "BROAD_PERMISSION"
            );
    }
    false
}

/// 適用を一切行わずに、各改善項目の Auto 適用可否と除外理由、および候補ごとの単一ファイル計画を試算する。
pub(crate) fn evaluate_auto_preview(
    repo: &Path,
    graph: &HarnessGraph,
    items: &mut [Improvement],
    busy_paths: &[String],
) -> AutoPreview {
    let busy: BTreeSet<&str> = busy_paths.iter().map(String::as_str).collect();
    let mut candidates = Vec::new();
    let mut excluded = Vec::new();

    for item in items.iter_mut() {
        let code_label = item
            .rule_id
            .map(String::from)
            .or_else(|| item.code.clone())
            .unwrap_or_default();

        if item.sample {
            item.auto_eligible = false;
            item.auto_exclusion = Some(AutoExclusionReason::SampleExcluded);
            continue;
        }

        if item.priority == Priority::Unknown {
            item.auto_eligible = false;
            item.auto_exclusion = Some(AutoExclusionReason::UnknownExcluded);
            excluded.push(AutoExcludedItem {
                item_key: item.key.clone(),
                path: item.path.clone(),
                code: code_label,
                reason: AutoExclusionReason::UnknownExcluded,
            });
            continue;
        }

        if item.sources.contains(&SourceKind::Mcp) {
            item.auto_eligible = false;
            item.auto_exclusion = Some(AutoExclusionReason::McpExcluded);
            excluded.push(AutoExcludedItem {
                item_key: item.key.clone(),
                path: item.path.clone(),
                code: code_label,
                reason: AutoExclusionReason::McpExcluded,
            });
            continue;
        }

        if item.sources.contains(&SourceKind::Spec)
            || item.sources.contains(&SourceKind::Prose)
            || item.rule_id.is_some_and(|id| id.starts_with("SPC-"))
        {
            item.auto_eligible = false;
            item.auto_exclusion = Some(AutoExclusionReason::SpecExcluded);
            excluded.push(AutoExcludedItem {
                item_key: item.key.clone(),
                path: item.path.clone(),
                code: code_label,
                reason: AutoExclusionReason::SpecExcluded,
            });
            continue;
        }

        if item.sources.contains(&SourceKind::Run) {
            item.auto_eligible = false;
            item.auto_exclusion = Some(AutoExclusionReason::RunExcluded);
            excluded.push(AutoExcludedItem {
                item_key: item.key.clone(),
                path: item.path.clone(),
                code: code_label,
                reason: AutoExclusionReason::RunExcluded,
            });
            continue;
        }

        if item.rule_id == Some("LOP-001") {
            if busy.contains(item.path.as_str()) {
                item.auto_eligible = false;
                item.auto_exclusion = Some(AutoExclusionReason::ConflictOrDirty);
                excluded.push(AutoExcludedItem {
                    item_key: item.key.clone(),
                    path: item.path.clone(),
                    code: code_label,
                    reason: AutoExclusionReason::ConflictOrDirty,
                });
                continue;
            }
            match plan_lop001_auto_single_file(repo, &item.path) {
                Ok(Ok(draft)) => {
                    item.auto_eligible = true;
                    item.auto_exclusion = None;
                    // 単一ファイルごとの安全な局所差分をプレビュー可能にする。
                    item.preview = true;
                    candidates.push(AutoCandidate {
                        item_key: item.key.clone(),
                        rule_id: "LOP-001".into(),
                        path: draft.path.clone(),
                        title: draft.plan.title.clone(),
                        before_sha256: draft.before_sha256,
                        after_sha256: draft.after_sha256,
                        verification: format!(
                            "{}: {} (max_iterations: 5)",
                            tr("解消条件", "Verification"),
                            draft.path
                        ),
                        plan: draft.plan,
                    });
                }
                Ok(Err(rej)) => {
                    let reason = match rej {
                        Lop001AutoRejection::MultiFrameOrMissingFrame => {
                            AutoExclusionReason::MultiFrameOrMissingFrame
                        }
                        Lop001AutoRejection::ExistingValueChange => {
                            AutoExclusionReason::ExistingValueChange
                        }
                        Lop001AutoRejection::OtherFieldsMissing => {
                            AutoExclusionReason::OtherFieldsMissing
                        }
                        Lop001AutoRejection::LimitMismatch => AutoExclusionReason::LimitMismatch,
                        Lop001AutoRejection::UnpatchableFormat => {
                            AutoExclusionReason::NeedsHumanJudgment
                        }
                    };
                    item.auto_eligible = false;
                    item.auto_exclusion = Some(reason);
                    excluded.push(AutoExcludedItem {
                        item_key: item.key.clone(),
                        path: item.path.clone(),
                        code: code_label,
                        reason,
                    });
                }
                Err(_) => {
                    item.auto_eligible = false;
                    item.auto_exclusion = Some(AutoExclusionReason::NeedsHumanJudgment);
                    excluded.push(AutoExcludedItem {
                        item_key: item.key.clone(),
                        path: item.path.clone(),
                        code: code_label,
                        reason: AutoExclusionReason::NeedsHumanJudgment,
                    });
                }
            }
            continue;
        }

        if item.rule_id == Some("CTX-005") {
            let planned = if is_auto_target_busy("CTX-005", &item.path, &busy) {
                Err(AutoExclusionReason::ConflictOrDirty)
            } else {
                match plan_ctx005_auto_exact_match(repo) {
                    Ok(Ok(draft)) => Ok(draft),
                    Ok(Err(Ctx005AutoRejection::ContentMismatch)) => {
                        Err(AutoExclusionReason::ContentMismatch)
                    }
                    Ok(Err(Ctx005AutoRejection::ImportsNotPreserved)) => {
                        Err(AutoExclusionReason::ImportsNotPreserved)
                    }
                    Ok(Err(Ctx005AutoRejection::UnsupportedFile)) | Err(_) => {
                        Err(AutoExclusionReason::NeedsHumanJudgment)
                    }
                }
            };
            match planned {
                Ok(draft) => {
                    item.auto_eligible = true;
                    item.auto_exclusion = None;
                    item.preview = true;
                    candidates.push(AutoCandidate {
                        item_key: item.key.clone(),
                        rule_id: "CTX-005".into(),
                        path: draft.path,
                        title: draft.plan.title.clone(),
                        before_sha256: draft.before_sha256,
                        after_sha256: draft.after_sha256,
                        verification: format!(
                            "{}: CLAUDE.md → @AGENTS.md",
                            tr("解消条件", "Verification")
                        ),
                        plan: draft.plan,
                    });
                }
                Err(reason) => {
                    item.auto_eligible = false;
                    item.auto_exclusion = Some(reason);
                    excluded.push(AutoExcludedItem {
                        item_key: item.key.clone(),
                        path: item.path.clone(),
                        code: code_label,
                        reason,
                    });
                }
            }
            continue;
        }

        let reason = if is_permission_or_guardrail_item(item, graph) {
            AutoExclusionReason::PermissionOrGuardrail
        } else if !item.preview {
            AutoExclusionReason::NeedsHumanJudgment
        } else {
            AutoExclusionReason::NotYetAllowed
        };
        item.auto_eligible = false;
        item.auto_exclusion = Some(reason);
        excluded.push(AutoExcludedItem {
            item_key: item.key.clone(),
            path: item.path.clone(),
            code: code_label,
            reason,
        });
    }

    AutoPreview {
        dry_run: true,
        status: SourceState::Ready,
        candidates,
        excluded,
        stop_conditions: AutoStopConditions {
            max_items: AUTO_MAX_ITEMS,
            max_minutes: AUTO_MAX_MINUTES,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::i18n::{Locale, with_locale};
    use hc_core::ir::{ExecutionRun, TraceEvent};
    use hc_core::sandbox::{apply_transaction, rollback_snapshot};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn sample_merges_evidence_and_prioritizes_the_root_reference() {
        let sample = crate::server::find_sample_repo().unwrap();
        let result = scan(&sample, Some(&sample)).unwrap();
        let first = &result.items[0];
        assert_eq!(first.path, "AGENTS.md");
        assert_eq!(first.line, Some(22));
        assert_eq!(first.rule_id, Some("CTX-002"));
        assert!(first.diagnostic_id.is_some());
        assert!(!first.sample);
        assert_eq!(result.items.iter().filter(|i| i.priority == Priority::Critical).count(), 2);
        assert!(result.items.iter().all(|i| !i.is_new));
        let links: Vec<_> = result.items.iter().filter(|i| i.rule_id == Some("CTX-006")).collect();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].path, "CLAUDE.md");
        assert!(links[0].preview);
        assert_eq!(result.auto_preview.candidates.len(), 0);
        assert!(!result.auto_preview.excluded.is_empty());
    }

    #[test]
    fn references_stay_distinct_and_order_survives_locale_and_input_changes() {
        let repo = tempdir().unwrap();
        fs::write(repo.path().join("AGENTS.md"), "@docs/b.md\n@docs/a.md\n").unwrap();
        let ja = scan(repo.path(), None).unwrap();
        assert_eq!(
            ja.items
                .iter()
                .filter(|i| i.rule_id == Some("CTX-002") && i.diagnostic_id.is_some())
                .count(),
            2
        );
        let mut en = with_locale(Locale::En, || scan(repo.path(), None)).unwrap();
        en.graph.diagnostics.reverse();
        en.doctor.as_mut().unwrap().results.reverse();
        let mut reordered = collect_core_and_doctor(&en.graph, en.doctor.as_ref(), None);
        sort_items(&mut reordered);
        assert!(ja.items.iter().map(|i| &i.key).eq(reordered.iter().map(|i| &i.key)));
        let mut core_only = collect_core_and_doctor(&en.graph, None, None);
        sort_items(&mut core_only);
        assert_eq!(core_only.len(), en.graph.diagnostics.len());
    }

    #[test]
    fn empty_repo_has_one_starter_action_without_writing_files() {
        let dir = tempdir().unwrap();
        let result = scan(dir.path(), None).unwrap();
        assert_eq!(result.items[0].rule_id, Some("CTX-001"));
        assert!(result.items[0].preview);
        assert_eq!(result.items.iter().filter(|i| i.rule_id == Some("CTX-001")).count(), 1);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn only_the_known_nested_sample_is_separated() {
        let parent = tempdir().unwrap();
        let sample = parent.path().join("examples/demo");
        for dir in [sample.clone(), parent.path().join("examples/other")] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("AGENTS.md"), "@docs/missing.md\n").unwrap();
        }
        let overview = scan(parent.path(), Some(&sample.canonicalize().unwrap())).unwrap();
        assert_eq!(overview.items[0].path, "examples/other/AGENTS.md");
        assert!(!overview.items[0].sample);
        assert!(overview.items.last().unwrap().sample);
    }

    #[test]
    fn auto_dry_run_plans_per_file_without_modifying_disk_and_apply_rollback_syncs_list() {
        let dir = tempdir().unwrap();
        let wf_dir = dir.path().join(".harness/workflows");
        fs::create_dir_all(&wf_dir).unwrap();
        let wf_content = "\
---
name: feature-loop
description: Feature workflow
# preserve comment
loop_frames:
  - id: f1
    label: Feature loop
    node_ids:
      - impl
    exit_condition: tests pass
    escalation_target: 5回失敗時は人間へエスカレーション
---

# Feature loop
Stop after 5 failed attempts.
";
        let wf1 = wf_dir.join("a-loop.md");
        let wf2 = wf_dir.join("b-loop.md");
        fs::write(&wf1, wf_content).unwrap();
        fs::write(&wf2, wf_content.replace("feature-loop", "bugfix-loop")).unwrap();

        let before = scan(dir.path(), None).unwrap();
        assert_eq!(before.auto_preview.candidates.len(), 2);
        // 試算によるファイル変更は 0 件
        assert_eq!(fs::read_to_string(&wf1).unwrap(), wf_content);
        assert!(before.auto_preview.candidates.iter().all(|c| c.plan.changes.len() == 1));

        // 1件目を適用するとそのファイルの LOP-001 だけが消え、2件目は残る
        let first_plan = &before.auto_preview.candidates[0].plan;
        let first_path = before.auto_preview.candidates[0].path.clone();
        let snap = apply_transaction(dir.path(), first_plan, None).unwrap();

        let after_apply = scan(dir.path(), None).unwrap();
        assert_eq!(after_apply.auto_preview.candidates.len(), 1);
        assert!(!after_apply.items.iter().any(|i| i.rule_id == Some("LOP-001") && i.path == first_path));

        // 復元すると消えた項目が戻る
        rollback_snapshot(dir.path(), &snap.id).unwrap();
        let after_rollback = scan(dir.path(), None).unwrap();
        assert_eq!(after_rollback.auto_preview.candidates.len(), 2);
        assert!(after_rollback.items.iter().any(|i| i.rule_id == Some("LOP-001") && i.path == first_path));
    }

    #[test]
    fn busy_path_excludes_auto_candidate_as_conflict() {
        let dir = tempdir().unwrap();
        let wf_dir = dir.path().join(".harness/workflows");
        fs::create_dir_all(&wf_dir).unwrap();
        let rel = ".harness/workflows/a-loop.md";
        fs::write(
            dir.path().join(rel),
            "---\nname: a\nloop_frames:\n  - id: f1\n    exit_condition: ok\n    escalation_target: 5回失敗時は停止\n---\nbody\n",
        )
        .unwrap();

        let result = scan_full(dir.path(), None, &[], &[rel.to_string()], 1).unwrap();
        assert_eq!(result.auto_preview.candidates.len(), 0);
        let item = result
            .items
            .iter()
            .find(|i| i.rule_id == Some("LOP-001") && i.path == rel)
            .unwrap();
        assert_eq!(item.auto_exclusion, Some(AutoExclusionReason::ConflictOrDirty));
    }

    #[test]
    fn identical_root_guides_are_one_auto_candidate_and_near_duplicates_are_not() {
        let dir = tempdir().unwrap();
        let guide = "# Guide\n\n- Keep the public interface stable.\n- Run `cargo test`.\n";
        fs::write(dir.path().join("AGENTS.md"), guide).unwrap();
        fs::write(dir.path().join("CLAUDE.md"), guide).unwrap();

        let result = scan_full(dir.path(), None, &[], &[], 1).unwrap();
        let merged: Vec<_> = result
            .items
            .iter()
            .filter(|i| {
                i.rule_id == Some("CTX-005") || i.code.as_deref() == Some("DUPLICATE_ROOT_CONTEXT")
            })
            .collect();
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].sources, vec![SourceKind::Core, SourceKind::Doctor]);
        assert!(merged[0].auto_eligible);
        assert_eq!(result.auto_preview.candidates.len(), 1);
        assert_eq!(result.auto_preview.candidates[0].path, "CLAUDE.md");
        assert_eq!(fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap(), guide);

        // 正本の AGENTS.md が編集中でも候補にしない
        for busy in ["AGENTS.md", "CLAUDE.md"] {
            let result = scan_full(dir.path(), None, &[], &[busy.into()], 2).unwrap();
            assert!(result.auto_preview.candidates.is_empty());
            let item = result.items.iter().find(|i| i.rule_id == Some("CTX-005")).unwrap();
            assert_eq!(item.auto_exclusion, Some(AutoExclusionReason::ConflictOrDirty));
        }

        // Doctor が同一とみなす空白だけの違いも、Auto では対象外にする
        fs::write(dir.path().join("CLAUDE.md"), format!("{guide}\n")).unwrap();
        let result = scan_full(dir.path(), None, &[], &[], 3).unwrap();
        assert!(result.auto_preview.candidates.is_empty());
        let item = result.items.iter().find(|i| i.rule_id == Some("CTX-005")).unwrap();
        assert_eq!(item.auto_exclusion, Some(AutoExclusionReason::ContentMismatch));
    }

    #[test]
    fn mcp_spec_prose_and_runs_are_collected_and_stale_runs_demote_to_unknown() {
        let dir = tempdir().unwrap();
        // MCP drift (2 clients)
        fs::write(
            dir.path().join(".mcp.json"),
            r#"{"mcpServers":{"docs":{"command":"npx","args":["docs-mcp"]},"metrics":{"command":"npx","args":["a"]}}}"#,
        )
        .unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        fs::write(
            dir.path().join(".codex/config.toml"),
            "[mcp_servers.metrics]\ncommand = \"npx\"\nargs = [\"b\"]\n",
        )
        .unwrap();
        // Broken meta-lang spec
        fs::write(dir.path().join("gate.meta"), "spec broken { invalid syntax !!! }\n").unwrap();
        // Broken prose spec
        fs::create_dir_all(dir.path().join("specs")).unwrap();
        fs::write(
            dir.path().join("specs/broken.md"),
            include_str!("../../hc-prose/templates/broken-en.md"),
        )
        .unwrap();

        let base_graph = scan_repository(dir.path()).unwrap();
        let current_fp = config_fingerprint(&base_graph);

        let failed_run = RecordedRun {
            repo_root: dir.path().to_path_buf(),
            config_fingerprint: current_fp.clone(),
            run: ExecutionRun {
                id: "run-1".into(),
                kind: ExecutionRunKind::HookTest,
                title: "Hook Test: PreToolUse [Edit]".into(),
                status: ExecutionStatus::Failed,
                started_at: "2026-12-19T00:00:00Z".into(),
                finished_at: Some("2026-12-19T00:00:01Z".into()),
                duration_ms: 100,
                events: vec![TraceEvent {
                    id: "ev-1".into(),
                    timestamp: "2026-12-19T00:00:01Z".into(),
                    phase: "PreToolUse".into(),
                    kind: "hook_finish".into(),
                    title: "Hook failed".into(),
                    detail: "exit 1".into(),
                    status: "error".into(),
                    duration_ms: Some(100),
                    exit_code: Some(1),
                }],
                proposed_plan: None,
                metadata: BTreeMap::from([
                    ("stage".into(), "PreToolUse".into()),
                    ("file_path".into(), "src/app.ts".into()),
                ]),
            },
        };

        let overview = scan_full(dir.path(), None, &[failed_run.clone()], &[], 1).unwrap();
        assert!(overview.items.iter().any(|i| i.code.as_deref() == Some("MCP_CONFLICT")));
        let missing = overview
            .items
            .iter()
            .find(|i| i.code.as_deref() == Some("MCP_MISSING"))
            .unwrap();
        assert!(missing.preview);
        assert!(missing.mcp_selection.is_some());
        assert!(overview.items.iter().any(|i| i.sources.contains(&SourceKind::Spec) && i.path == "gate.meta"));
        assert!(overview.items.iter().any(|i| i.sources.contains(&SourceKind::Prose) && i.path == "specs/broken.md"));
        let run_item = overview
            .items
            .iter()
            .find(|i| i.sources.contains(&SourceKind::Run))
            .unwrap();
        assert_eq!(run_item.priority, Priority::Warning);
        assert!(!run_item.stale);

        // 構成変更後は古い実行結果として Unknown + stale に降格する
        let stale_run = RecordedRun {
            config_fingerprint: "different-fingerprint".into(),
            ..failed_run
        };
        let after_change = scan_full(dir.path(), None, &[stale_run], &[], 2).unwrap();
        let stale_item = after_change
            .items
            .iter()
            .find(|i| i.sources.contains(&SourceKind::Run))
            .unwrap();
        assert_eq!(stale_item.priority, Priority::Unknown);
        assert!(stale_item.stale);

        // MCP 不足サーバーの差分を適用すると消え、復元すると戻る
        let sel = missing.mcp_selection.as_ref().unwrap();
        let plan = mcp::preview(dir.path(), sel).unwrap();
        let snap = mcp::apply(dir.path(), sel, &plan.id, None).unwrap();
        let after_mcp_apply = scan(dir.path(), None).unwrap();
        assert!(!after_mcp_apply.items.iter().any(|i| i.code.as_deref() == Some("MCP_MISSING")));
        rollback_snapshot(dir.path(), &snap.id).unwrap();
        let after_mcp_rollback = scan(dir.path(), None).unwrap();
        assert!(after_mcp_rollback.items.iter().any(|i| i.code.as_deref() == Some("MCP_MISSING")));
    }
}
