//! Axum HTTP API + WebSocket + 埋め込み Studio フロントエンド配信サーバー。

use crate::state::{StudioState, WsEvent};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use hc_core::compiler::{CompileOptions, compile_loop_graph};
use hc_core::i18n::{Locale, tr_loc, with_locale};
use hc_core::ir::{LoopGraph, TransactionPlan};
use hc_core::lint::generate_quick_fix;
use hc_core::mcp::{self, Client, Selection};
use hc_core::rules::compile_soft_rule_to_guardrail;
use hc_core::sandbox::{
    RollbackResult, apply_transaction, build_single_file_plan, list_snapshots,
    rollback_snapshot_checked,
};
use hc_core::scan::scan_repository;
use hc_core::simulator::{build_consolidate_claude_md_plan, simulate_context_stack};
use hc_core::wiring::{
    CreateAssetRequest, SaveGuardrailsRequest, UpdateAgentMatrixRequest, build_create_asset_plan,
    build_save_guardrails_plan, build_update_agent_plan, wire_topology_nodes,
};
use hc_core::workflow::{builtin_templates, serialize_workflow_md};
use hc_runtime::ai_runner::{AiTaskRequest, check_claude_preflight, run_ai_harness_task_with_locale};
use hc_runtime::hook_test::{HookTestRequest, run_hook_test_with_locale};
use hc_runtime::loop_runner::{WorkflowRunOptions, run_workflow_verification_with_locale};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

#[derive(Embed)]
#[folder = "../../ui/dist"]
struct UiAssets;

#[derive(Debug, Serialize)]
pub(crate) struct ApiError {
    error: String,
}

pub(crate) type ApiResult<T> = Result<Json<T>, (StatusCode, Json<ApiError>)>;

pub(crate) fn err_resp(code: StatusCode, msg: impl ToString) -> (StatusCode, Json<ApiError>) {
    (code, Json(ApiError { error: msg.to_string() }))
}

pub(crate) fn extract_locale(headers: &HeaderMap) -> Locale {
    let raw = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok());
    Locale::from_accept_language(raw)
}

pub fn build_router(state: Arc<StudioState>) -> Router {
    Router::new()
        .route("/api/graph", get(api_get_graph))
        .route("/api/overview", get(api_overview))
        .route("/api/overview/enrich", post(api_overview_enrich))
        .route("/api/mcp/inspect", post(api_mcp_inspect))
        .route("/api/mcp/preview", post(api_mcp_preview))
        .route("/api/projects", get(api_get_projects))
        .route("/api/projects/open", post(api_open_project))
        .route("/api/simulate/context", post(api_simulate_context))
        .route("/api/context/consolidate", post(api_consolidate_context))
        .route("/api/wire", post(api_wire_nodes))
        .route("/api/assets/create", post(api_create_asset))
        .route("/api/file/preview", post(api_file_preview))
        .route("/api/agents/update", post(api_update_agent))
        .route("/api/guardrails/save", post(api_save_guardrails))
        .route("/api/rules/compile", post(api_compile_soft_rule))
        .route("/api/workflows/templates", get(api_workflow_templates))
        .route("/api/workflows/save", post(api_save_workflow))
        .route("/api/workflows/compile", post(api_compile_workflow))
        .route("/api/workflows/run", post(api_run_workflow))
        .route("/api/diagnostics/quickfix", post(api_quickfix))
        .route("/api/transactions/apply", post(api_apply_transaction))
        .route("/api/snapshots", get(api_list_snapshots))
        .route("/api/snapshots/rollback", post(api_rollback_snapshot))
        .route("/api/hooks/test", post(api_test_hook))
        .route("/api/ai/preflight", get(api_ai_preflight))
        .route("/api/ai/run", post(api_ai_run))
        .route("/api/runs", get(api_list_runs))
        .merge(crate::spec_api::routes())
        .merge(crate::prose_api::routes())
        .merge(crate::doctor_api::routes())
        .merge(crate::pr_review::api::routes())
        .merge(crate::pr_create::routes())
        .merge(crate::settings_api::routes())
        .merge(crate::auto::routes())
        .merge(crate::editor_api::routes())
        .merge(crate::harness_test_api::routes())
        .merge(crate::skill_lab_api::routes())
        .route("/ws", get(ws_handler))
        .fallback(serve_ui_asset)
        .layer(axum::middleware::from_fn(crate::keep_alive::keep_alive))
        .layer(axum::middleware::from_fn(local_requests))
        .with_state(state)
}

pub(crate) fn is_local_request(headers: &HeaderMap) -> bool {
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    let local = host.parse::<axum::http::uri::Authority>()
        .is_ok_and(|a| matches!(a.host(), "localhost" | "127.0.0.1" | "[::1]"));
    let foreign = headers.get(header::ORIGIN)
        .is_some_and(|origin| origin.as_bytes() != format!("http://{host}").as_bytes());
    local && !foreign
}

// 開発時の Vite プロキシを含め、ローカルの同一オリジンだけを受け付ける。
pub(crate) async fn local_requests(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if !is_local_request(req.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

async fn api_mcp_inspect(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(clients): Json<Vec<Client>>,
) -> ApiResult<mcp::Report> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    tokio::task::spawn_blocking(move || with_locale(locale, || mcp::inspect(&repo, &clients)))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

async fn api_mcp_preview(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(selection): Json<Selection>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    tokio::task::spawn_blocking(move || with_locale(locale, || mcp::preview(&repo, &selection)))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

#[derive(Deserialize, Default)]
struct OverviewQuery {
    #[serde(default)]
    stage: Option<String>,
}

async fn api_overview(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Query(query): Query<OverviewQuery>,
) -> ApiResult<crate::improvements::Overview> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let repo_gen = st.repo_generation();
    let scan_gen = st.next_scan_generation();
    let base_only = query.stage.as_deref() == Some("base");

    // 連続したファイル変更やリロードで複数スキャンが同時に走るのを防ぎ、
    // 待機中に新しい世代が来ていたらスキャンを実行せず 409 で即座に間引く。
    let _scan_guard = st.overview_scan_lock.lock().await;
    if st.repo_generation() != repo_gen || st.latest_scan_generation() != scan_gen {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "superseded by a newer scan or repository switch",
        ));
    }
    let runs = st.runs_for_repo(&repo).await;

    if base_only {
        let (overview, cache) = tokio::task::spawn_blocking(move || {
            with_locale(locale, || {
                crate::improvements::scan_base(
                    &repo,
                    find_sample_repo().as_deref(),
                    &runs,
                    repo_gen,
                    scan_gen,
                )
            })
        })
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

        if st.repo_generation() != repo_gen || st.latest_scan_generation() != scan_gen {
            return Err(err_resp(
                StatusCode::CONFLICT,
                "superseded by a newer scan or repository switch",
            ));
        }
        st.store_base_scan(cache).await;
        return Ok(Json(overview));
    }

    let overview = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            crate::improvements::scan_full(
                &repo,
                find_sample_repo().as_deref(),
                &runs,
                &[],
                scan_gen,
            )
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

    if st.repo_generation() != repo_gen || st.latest_scan_generation() != scan_gen {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "superseded by a newer scan or repository switch",
        ));
    }
    Ok(Json(overview))
}

#[derive(Deserialize)]
struct OverviewEnrichReq {
    scan_generation: u64,
    #[serde(default)]
    busy_paths: Vec<String>,
}

async fn api_overview_enrich(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<OverviewEnrichReq>,
) -> ApiResult<crate::improvements::Overview> {
    let locale = extract_locale(&headers);
    let Some(base) = st.get_matching_base_scan(req.scan_generation).await else {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "superseded by a newer scan or repository switch",
        ));
    };
    let expected_repo_gen = base.repo_generation;
    let expected_scan_gen = base.scan_generation;
    let runs = st.runs_for_repo(&base.repo_root).await;
    let busy_paths = req.busy_paths;

    let overview = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            crate::improvements::enrich(&base, find_sample_repo().as_deref(), &runs, &busy_paths)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if st.repo_generation() != expected_repo_gen
        || st.latest_scan_generation() != expected_scan_gen
    {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "superseded by a newer scan or repository switch",
        ));
    }
    Ok(Json(overview))
}

async fn api_get_graph(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<hc_core::ir::HarnessGraph> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let graph = tokio::task::spawn_blocking(move || with_locale(locale, || scan_repository(&repo)))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(graph))
}

#[derive(Serialize)]
struct ProjectsInfo {
    current: String,
    recent: Vec<String>,
    sample_repo: Option<String>,
}

async fn api_get_projects(State(st): State<Arc<StudioState>>) -> ApiResult<ProjectsInfo> {
    let current = st.repo_root.read().await.to_string_lossy().to_string();
    let recent = st.recent_repos.read().await.clone();
    let sample_repo = find_sample_repo().map(|p| p.to_string_lossy().to_string());
    Ok(Json(ProjectsInfo {
        current,
        recent,
        sample_repo,
    }))
}

#[derive(Deserialize)]
struct OpenProjectReq {
    path: Option<String>,
    #[serde(default)]
    pick_dialog: bool,
}

async fn api_open_project(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<OpenProjectReq>,
) -> ApiResult<hc_core::ir::HarnessGraph> {
    let locale = extract_locale(&headers);
    let target = if req.pick_dialog {
        let dialog_title = tr_loc(
            locale,
            "ハーネスを開くリポジトリフォルダを選択",
            "Select a repository folder to open",
        )
        .to_string();
        let picked = tokio::task::spawn_blocking(move || {
            rfd::FileDialog::new()
                .set_title(&dialog_title)
                .pick_folder()
        })
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        match picked {
            Some(p) => p,
            None => {
                return Err(err_resp(
                    StatusCode::BAD_REQUEST,
                    tr_loc(locale, "キャンセルされました", "Cancelled"),
                ));
            }
        }
    } else if let Some(p) = req.path {
        PathBuf::from(p)
    } else {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            tr_loc(locale, "path を指定してください", "Please specify a path"),
        ));
    };

    if crate::state::is_unsafe_repo_root(&target) {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            tr_loc(
                locale,
                "ルートディレクトリやシステムディレクトリ、ホームディレクトリ直下はスキャン対象が広すぎるため開けません。個別のリポジトリフォルダを選択してください。",
                "Cannot open the filesystem root, a system directory, or your home directory directly. Please select a project repository folder.",
            ),
        ));
    }

    let canonical = st
        .set_repo(target)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    let graph =
        tokio::task::spawn_blocking(move || with_locale(locale, || scan_repository(&canonical)))
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(graph))
}

#[derive(Deserialize)]
struct SimulateContextReq {
    target_path: String,
    #[serde(default)]
    task_prompt: String,
}

async fn api_simulate_context(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<SimulateContextReq>,
) -> ApiResult<hc_core::ir::ContextSimulationResult> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let result = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let graph = scan_repository(&repo)?;
            Ok::<_, anyhow::Error>(simulate_context_stack(
                &graph,
                &req.target_path,
                &req.task_prompt,
            ))
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(result))
}

async fn api_consolidate_context(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let repo2 = repo.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let g = scan_repository(&repo)?;
            build_consolidate_claude_md_plan(&repo2, &g)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct WireReq {
    source_id: String,
    target_id: String,
}

async fn api_wire_nodes(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<WireReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let g = scan_repository(&repo)?;
            wire_topology_nodes(&repo, &g, &req.source_id, &req.target_id)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

async fn api_create_asset(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<CreateAssetRequest>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || build_create_asset_plan(&repo, &req))
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct FilePreviewReq {
    rel_path: String,
    content: String,
    #[serde(default)]
    title: Option<String>,
}

async fn api_file_preview(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<FilePreviewReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let title = req.title.unwrap_or_else(|| {
        if locale.is_en() {
            format!("Edit file: {}", req.rel_path)
        } else {
            format!("ファイル編集: {}", req.rel_path)
        }
    });
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            build_single_file_plan(&repo, &req.rel_path, req.content, title)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

async fn api_update_agent(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<UpdateAgentMatrixRequest>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let g = scan_repository(&repo)?;
            build_update_agent_plan(&repo, &g, &req)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

async fn api_save_guardrails(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<SaveGuardrailsRequest>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || build_save_guardrails_plan(&repo, &req))
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct CompileSoftRuleReq {
    rule_id: String,
}

async fn api_compile_soft_rule(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<CompileSoftRuleReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let g = scan_repository(&repo)?;
            let rule = g
                .soft_rules
                .iter()
                .find(|r| r.id == req.rule_id)
                .ok_or_else(|| {
                    if locale.is_en() {
                        anyhow::anyhow!("Rule not found: {}", req.rule_id)
                    } else {
                        anyhow::anyhow!("ルールが見つかりません: {}", req.rule_id)
                    }
                })?;
            compile_soft_rule_to_guardrail(&repo, rule)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

async fn api_workflow_templates() -> ApiResult<Vec<LoopGraph>> {
    Ok(Json(builtin_templates()))
}

async fn api_save_workflow(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(graph): Json<LoopGraph>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let rel_path = if graph.rel_path.is_empty() {
        format!(".harness/workflows/{}.md", graph.name)
    } else {
        graph.rel_path.clone()
    };
    let md = serialize_workflow_md(&graph);
    let title = if locale.is_en() {
        format!("Save workflow: {}", graph.name)
    } else {
        format!("ワークフロー保存: {}", graph.name)
    };
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || build_single_file_plan(&repo, &rel_path, md, title))
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct CompileWorkflowReq {
    graph: LoopGraph,
    #[serde(default)]
    options: CompileOptions,
}

async fn api_compile_workflow(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<CompileWorkflowReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || compile_loop_graph(&repo, &req.graph, &req.options))
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct RunWorkflowReq {
    graph: LoopGraph,
    #[serde(default)]
    options: WorkflowRunOptions,
}

async fn api_run_workflow(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RunWorkflowReq>,
) -> ApiResult<hc_core::ir::ExecutionRun> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let repo_fp = repo.clone();
    let fp = tokio::task::spawn_blocking(move || crate::improvements::repo_config_fingerprint(&repo_fp))
        .await
        .unwrap_or_default();
    let run = run_workflow_verification_with_locale(
        &repo,
        &req.graph,
        &req.options,
        Some(&st.trace_tx),
        locale,
    )
    .await
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    st.record_run(repo, fp, run.clone()).await;
    Ok(Json(run))
}

#[derive(Deserialize)]
struct QuickFixReq {
    quick_fix_id: String,
}

async fn api_quickfix(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<QuickFixReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let plan = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let g = scan_repository(&repo)?;
            generate_quick_fix(&repo, &g, &req.quick_fix_id)
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(plan))
}

#[derive(Deserialize)]
struct ApplyTransactionReq {
    mcp: Option<Selection>,
    plan: TransactionPlan,
    selected_paths: Option<Vec<String>>,
}

#[derive(Serialize)]
struct ApplyTransactionResp {
    snapshot: hc_core::ir::SnapshotMeta,
    graph: hc_core::ir::HarnessGraph,
}

async fn api_apply_transaction(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<ApplyTransactionReq>,
) -> ApiResult<ApplyTransactionResp> {
    let locale = extract_locale(&headers);
    if st.auto.is_running() {
        return Err(err_resp(
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "Auto 実行中は手動で適用できません。先に Auto を停止してください。",
                "Cannot apply changes manually while Auto is running. Stop Auto first.",
            ),
        ));
    }
    let _write_guard = st.write_lock.lock().await;
    if st.auto.is_running() {
        return Err(err_resp(
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "Auto 実行中は手動で適用できません。先に Auto を停止してください。",
                "Cannot apply changes manually while Auto is running. Stop Auto first.",
            ),
        ));
    }
    let repo = st.repo_root.read().await.clone();
    let (snapshot, graph) = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let paths = req.selected_paths.as_deref();
            let snap = match req.mcp {
                Some(selection) => mcp::apply(&repo, &selection, &req.plan.id, paths)?,
                None => apply_transaction(&repo, &req.plan, paths)?,
            };
            let g = scan_repository(&repo)?;
            Ok::<_, anyhow::Error>((snap, g))
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    st.invalidate_scan_cache().await;
    Ok(Json(ApplyTransactionResp { snapshot, graph }))
}

async fn api_list_snapshots(
    State(st): State<Arc<StudioState>>,
) -> ApiResult<Vec<hc_core::ir::SnapshotMeta>> {
    let repo = st.repo_root.read().await.clone();
    let snaps = tokio::task::spawn_blocking(move || list_snapshots(&repo))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(snaps))
}

#[derive(Deserialize)]
struct RollbackReq {
    snapshot_id: String,
}

#[derive(Serialize)]
struct RollbackResp {
    restored_files: Vec<String>,
    graph: hc_core::ir::HarnessGraph,
}

async fn api_rollback_snapshot(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RollbackReq>,
) -> ApiResult<RollbackResp> {
    let locale = extract_locale(&headers);
    if st.auto.is_running() {
        return Err(err_resp(
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "Auto 実行中は手動で復元できません。先に Auto を停止してください。",
                "Cannot roll back manually while Auto is running. Stop Auto first.",
            ),
        ));
    }
    let _write_guard = st.write_lock.lock().await;
    if st.auto.is_running() {
        return Err(err_resp(
            StatusCode::CONFLICT,
            tr_loc(
                locale,
                "Auto 実行中は手動で復元できません。先に Auto を停止してください。",
                "Cannot roll back manually while Auto is running. Stop Auto first.",
            ),
        ));
    }
    let repo = st.repo_root.read().await.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        with_locale(locale, || {
            let res = rollback_snapshot_checked(&repo, &req.snapshot_id)?;
            match res {
                RollbackResult::Restored { files } => {
                    let g = scan_repository(&repo)?;
                    Ok::<_, anyhow::Error>(Ok((files, g)))
                }
                RollbackResult::Deferred { conflicts } => {
                    let summary = conflicts
                        .iter()
                        .map(|c| format!("{}: {}", c.rel_path, c.reason))
                        .collect::<Vec<_>>()
                        .join("; ");
                    Ok(Err(summary))
                }
            }
        })
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
    .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

    let (restored_files, graph) = match outcome {
        Ok(ok) => ok,
        Err(conflict_msg) => return Err(err_resp(StatusCode::CONFLICT, conflict_msg)),
    };
    st.invalidate_scan_cache().await;
    Ok(Json(RollbackResp {
        restored_files,
        graph,
    }))
}

async fn api_test_hook(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<HookTestRequest>,
) -> ApiResult<hc_runtime::hook_test::HookTestResult> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let repo_fp = repo.clone();
    let fp = tokio::task::spawn_blocking(move || crate::improvements::repo_config_fingerprint(&repo_fp))
        .await
        .unwrap_or_default();
    let res = run_hook_test_with_locale(&repo, &req, Some(&st.trace_tx), locale)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    st.record_run(repo, fp, res.run.clone()).await;
    Ok(Json(res))
}

async fn api_ai_preflight(
    headers: HeaderMap,
) -> ApiResult<hc_runtime::ai_runner::AiPreflightStatus> {
    Ok(Json(check_claude_preflight(extract_locale(&headers)).await))
}

async fn api_ai_run(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<AiTaskRequest>,
) -> ApiResult<hc_core::ir::ExecutionRun> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let repo_scan = repo.clone();
    let graph =
        tokio::task::spawn_blocking(move || with_locale(locale, || scan_repository(&repo_scan)))
            .await
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    let fp = crate::improvements::config_fingerprint(&graph);

    let run = run_ai_harness_task_with_locale(&repo, &graph, &req, Some(&st.trace_tx), locale)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    st.record_run(repo, fp, run.clone()).await;
    Ok(Json(run))
}

async fn api_list_runs(
    State(st): State<Arc<StudioState>>,
) -> ApiResult<Vec<hc_core::ir::ExecutionRun>> {
    Ok(Json(st.current_runs().await))
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(st): State<Arc<StudioState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, st))
}

async fn handle_ws(mut socket: WebSocket, st: Arc<StudioState>) {
    let mut rx = st.ws_tx.subscribe();
    loop {
        tokio::select! {
            evt = rx.recv() => {
                let evt = match evt {
                    Ok(evt) => evt,
                    // 通知が溜まって取りこぼしたら、画面に再取得させて追いつかせる
                    Err(RecvError::Lagged(_)) => WsEvent::GraphChanged {
                        repo_root: st.repo_root.read().await.to_string_lossy().to_string(),
                    },
                    Err(RecvError::Closed) => break,
                };
                if let Ok(text) = serde_json::to_string(&evt) {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
            }
            msg = socket.next() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

async fn serve_ui_asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let req_path = if path.is_empty() { "index.html" } else { path };

    let asset = UiAssets::get(req_path).or_else(|| UiAssets::get("index.html"));
    match asset {
        Some(content) => {
            let mime = mime_guess::from_path(req_path).first_or_octet_stream();
            let mut resp = Response::new(axum::body::Body::from(content.data.into_owned()));
            if let Ok(hv) = HeaderValue::from_str(mime.as_ref()) {
                resp.headers_mut().insert(header::CONTENT_TYPE, hv);
            }
            resp
        }
        None => (StatusCode::NOT_FOUND, "UI assets not found").into_response(),
    }
}

pub fn find_sample_repo() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("examples/pocket-ledger"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/pocket-ledger"),
    ];
    for c in candidates {
        if c.is_dir() {
            if let Ok(canon) = c.canonicalize() {
                return Some(canon);
            }
        }
    }
    // 配布用 `.app` バンドル内の同梱サンプルを書き込み可能なデータ領域へ展開して返す
    if let Some(bundled) = bundled_sample_source() {
        return materialize_sample_repo(&bundled);
    }
    None
}

fn bundled_sample_source() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let resources = exe.parent()?.join("../Resources/examples/pocket-ledger");
    resources.is_dir().then_some(resources)
}

/// `.app/Contents/Resources` 配下の同梱サンプルを、署名済みバンドル外（書き込み可能領域）へ一度だけ複製する。
fn materialize_sample_repo(source: &std::path::Path) -> Option<PathBuf> {
    let target = crate::state::studio_data_dir()?
        .join("samples")
        .join("pocket-ledger");
    materialize_sample_repo_into(source, &target)
}

fn materialize_sample_repo_into(source: &std::path::Path, target: &std::path::Path) -> Option<PathBuf> {
    static COPY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = COPY_LOCK.lock().ok()?;
    if target.join("AGENTS.md").is_file() {
        return Some(target.canonicalize().unwrap_or_else(|_| target.to_path_buf()));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    let staging = target.with_extension(format!("staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    if copy_dir_recursive(source, &staging).is_err() {
        let _ = std::fs::remove_dir_all(&staging);
        return None;
    }
    if target.exists() {
        let _ = std::fs::remove_dir_all(target);
    }
    if std::fs::rename(&staging, target).is_err() {
        let _ = std::fs::remove_dir_all(&staging);
        return None;
    }
    Some(target.canonicalize().unwrap_or_else(|_| target.to_path_buf()))
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".DS_Store" {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            std::fs::copy(&from, &to)?;
            if let Ok(meta) = std::fs::metadata(&from) {
                let _ = std::fs::set_permissions(&to, meta.permissions());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::ir::{ExecutionRun, ExecutionRunKind, ExecutionStatus};
    use std::collections::BTreeMap;
    use tempfile::tempdir;

    #[tokio::test]
    async fn enrich_rejects_stale_generation_and_repo_switch() {
        let dir_a = tempdir().unwrap();
        let dir_b = tempdir().unwrap();
        std::fs::write(dir_a.path().join("AGENTS.md"), "# Repo A\n").unwrap();
        std::fs::write(dir_b.path().join("AGENTS.md"), "# Repo B\n").unwrap();

        let state = StudioState::new_for_test(dir_a.path().canonicalize().unwrap());
        let headers = HeaderMap::new();

        // Stage 1 base scan on Repo A
        let Json(base) = api_overview(
            State(state.clone()),
            headers.clone(),
            Query(OverviewQuery {
                stage: Some("base".into()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(base.sources.mcp.state, crate::improvements::SourceState::Pending);
        assert_eq!(base.auto_preview.status, crate::improvements::SourceState::Pending);

        // Matching Stage 2 enrich succeeds
        let Json(enriched) = api_overview_enrich(
            State(state.clone()),
            headers.clone(),
            Json(OverviewEnrichReq {
                scan_generation: base.scan_generation,
                busy_paths: vec![],
            }),
        )
        .await
        .unwrap();
        assert_eq!(enriched.scan_generation, base.scan_generation);
        assert_eq!(enriched.sources.mcp.state, crate::improvements::SourceState::Ready);
        assert_eq!(enriched.auto_preview.status, crate::improvements::SourceState::Ready);

        // Switching to Repo B invalidates Repo A's scan_generation
        state.set_repo(dir_b.path().to_path_buf()).await.unwrap();
        let stale_err = api_overview_enrich(
            State(state.clone()),
            headers.clone(),
            Json(OverviewEnrichReq {
                scan_generation: base.scan_generation,
                busy_paths: vec![],
            }),
        )
        .await
        .err()
        .expect("stale enrich must fail with 409");
        assert_eq!(stale_err.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn runs_are_isolated_per_repository() {
        let dir_a = tempdir().unwrap();
        let dir_b = tempdir().unwrap();
        let repo_a = dir_a.path().canonicalize().unwrap();
        let repo_b = dir_b.path().canonicalize().unwrap();

        let state = StudioState::new_for_test(repo_a.clone());
        let run_a = ExecutionRun {
            id: "run-a".into(),
            kind: ExecutionRunKind::HookTest,
            title: "Hook Test A".into(),
            status: ExecutionStatus::Failed,
            started_at: "2026-12-19T00:00:00Z".into(),
            finished_at: Some("2026-12-19T00:00:01Z".into()),
            duration_ms: 10,
            events: vec![],
            proposed_plan: None,
            metadata: BTreeMap::new(),
        };
        state.record_run(repo_a, "fp-a".into(), run_a).await;
        assert_eq!(state.current_runs().await.len(), 1);

        state.set_repo(repo_b).await.unwrap();
        assert!(state.current_runs().await.is_empty());
    }

    #[tokio::test]
    async fn manual_rollback_api_returns_conflict_when_file_externally_edited() {
        let dir = tempdir().unwrap();
        let repo = dir.path().canonicalize().unwrap();
        std::fs::write(repo.join("AGENTS.md"), "# Before\n").unwrap();

        let state = StudioState::new_for_test(repo.clone());
        let headers = HeaderMap::new();
        let plan = build_single_file_plan(&repo, "AGENTS.md", "# After\n".into(), "edit").unwrap();

        let Json(applied) = api_apply_transaction(
            State(state.clone()),
            headers.clone(),
            Json(ApplyTransactionReq {
                mcp: None,
                plan,
                selected_paths: None,
            }),
        )
        .await
        .unwrap();

        // 適用後に外部編集された場合、API も 409 Conflict で上書きを拒否する
        std::fs::write(repo.join("AGENTS.md"), "# After\n# External\n").unwrap();
        let err = api_rollback_snapshot(
            State(state.clone()),
            headers,
            Json(RollbackReq {
                snapshot_id: applied.snapshot.id,
            }),
        )
        .await
        .err()
        .expect("externally edited file must defer rollback with 409");
        assert_eq!(err.0, StatusCode::CONFLICT);
        assert_eq!(
            std::fs::read_to_string(repo.join("AGENTS.md")).unwrap(),
            "# After\n# External\n"
        );
    }

    #[test]
    fn materialize_sample_repo_copies_once_to_writable_target() {
        let src = tempdir().unwrap();
        std::fs::create_dir_all(src.path().join(".claude")).unwrap();
        std::fs::write(src.path().join("AGENTS.md"), "# Sample\n").unwrap();
        std::fs::write(src.path().join(".claude/settings.json"), "{}\n").unwrap();
        std::fs::write(src.path().join(".DS_Store"), "ignore").unwrap();

        let dst_parent = tempdir().unwrap();
        let target = dst_parent.path().join("samples/pocket-ledger");

        let first = materialize_sample_repo_into(src.path(), &target).unwrap();
        assert_eq!(std::fs::read_to_string(first.join("AGENTS.md")).unwrap(), "# Sample\n");
        assert!(first.join(".claude/settings.json").is_file());
        assert!(!first.join(".DS_Store").exists());

        // 2 回目は既存コピーを上書きせずそのまま返す
        std::fs::write(first.join("AGENTS.md"), "# Edited\n").unwrap();
        let second = materialize_sample_repo_into(src.path(), &target).unwrap();
        assert_eq!(second, first);
        assert_eq!(std::fs::read_to_string(second.join("AGENTS.md")).unwrap(), "# Edited\n");
    }
}
