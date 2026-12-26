//! PR レビュー診断＆改善サイクル機能の REST API エンドポイント。

use super::model::{
    ImprovementStatus, Mechanizability, MechanismKind, PatternCategory, PrReviewPreflight,
    PrReviewWorkspaceState, RawPullRequest, ScanEngine,
};
use super::localize::localize_state;
use super::plan_gen::ApplyTargetKind;
use super::{
    CreateImprovementInput, ScanRequest, UpdateImprovementPatch, ai_deep, ai_plan, analyze_collected,
    collect_import, collect_scan, collector, create_improvement, delete_improvement,
    load_or_init_state, plan_gen, run_ai_preflight, store, update_improvement,
};
use crate::server::{ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::i18n::{Locale, with_locale};
use hc_core::ir::{ModelChoice, TransactionPlan};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/pr-review/preflight", get(api_preflight))
        .route("/api/pr-review/ai-preflight", post(api_ai_preflight))
        .route("/api/pr-review/state", get(api_get_state))
        .route("/api/pr-review/scan", post(api_scan))
        .route("/api/pr-review/import", post(api_import))
        .route("/api/pr-review/ai-analyze", post(api_ai_analyze))
        .route("/api/pr-review/improvements", post(api_create_improvement))
        .route(
            "/api/pr-review/improvements/update",
            post(api_update_improvement),
        )
        .route(
            "/api/pr-review/improvements/delete",
            post(api_delete_improvement),
        )
        .route(
            "/api/pr-review/improvements/preview-plan",
            post(api_preview_plan),
        )
        .route("/api/pr-review/improvements/ai-plan", post(api_ai_plan))
        .route("/api/pr-review/prompt", post(api_fix_prompt))
        .route("/api/pr-review/export", get(api_export_markdown))
        .route("/api/pr-review/reset", post(api_reset_state))
}

async fn repo_of(st: &StudioState) -> PathBuf {
    st.repo_root.read().await.clone()
}

/// リクエストの言語を引き継いで、ブロッキング処理を別スレッドで動かす。
async fn blocking<T, F>(locale: Locale, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || with_locale(locale, f))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

async fn api_preflight(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<PrReviewPreflight> {
    let repo = repo_of(&st).await;
    let locale = extract_locale(&headers);
    blocking(locale, move || Ok(collector::check_preflight(&repo))).await
}

#[derive(Deserialize)]
struct AiPreflightBody {
    /// 省略時は設定画面の `pr_review_scan` を使う
    #[serde(default)]
    model: Option<ModelChoice>,
}

async fn api_ai_preflight(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<AiPreflightBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let model = scan_model(&st, body.model).await;
    let locale = extract_locale(&headers);
    run_ai_preflight(&repo, &model, locale)
        .await
        .map(|s| Json(with_locale(locale, || localize_state(s))))
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

async fn scan_model(st: &StudioState, requested: Option<ModelChoice>) -> ModelChoice {
    match requested {
        Some(m) => m,
        None => st.settings.read().await.models.pr_review_scan.clone(),
    }
}

async fn api_get_state(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let locale = extract_locale(&headers);
    blocking(locale, move || Ok(localize_state(load_or_init_state(&repo)))).await
}

#[derive(Deserialize)]
struct ScanBody {
    #[serde(default)]
    repo_slug: Option<String>,
    #[serde(default = "default_days")]
    days: u32,
    #[serde(default)]
    include_bots: bool,
    #[serde(default = "default_max_prs")]
    max_prs: usize,
    #[serde(default)]
    demo_mode: bool,
    #[serde(default)]
    engine: ScanEngine,
    /// AI モードのモデル。省略時は設定画面の `pr_review_scan` を使う
    #[serde(default)]
    model: Option<ModelChoice>,
}

fn default_days() -> u32 {
    30
}

fn default_max_prs() -> usize {
    80
}

async fn api_scan(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<ScanBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let req = ScanRequest {
        repo_slug: body.repo_slug,
        days: body.days,
        include_bots: body.include_bots,
        max_prs: body.max_prs,
        demo_mode: body.demo_mode,
    };
    let model = scan_model(&st, body.model).await;
    let locale = extract_locale(&headers);
    let Json(collected) = blocking(locale, {
        let repo = repo.clone();
        move || collect_scan(&repo, &req)
    })
    .await?;
    analyze_collected(&repo, collected, body.engine, &model, locale)
        .await
        .map(|s| Json(with_locale(locale, || localize_state(s))))
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

#[derive(Deserialize)]
struct ImportBody {
    #[serde(default)]
    repo_slug: Option<String>,
    #[serde(default = "default_days")]
    days: u32,
    #[serde(default)]
    include_bots: bool,
    prs: Vec<RawPullRequest>,
    #[serde(default)]
    engine: ScanEngine,
    #[serde(default)]
    model: Option<ModelChoice>,
}

async fn api_import(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<ImportBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let model = scan_model(&st, body.model).await;
    let engine = body.engine;
    let locale = extract_locale(&headers);
    let Json(collected) = blocking(locale, {
        let repo = repo.clone();
        move || collect_import(&repo, body.prs, body.repo_slug, body.days, body.include_bots)
    })
    .await?;
    analyze_collected(&repo, collected, engine, &model, locale)
        .await
        .map(|s| Json(with_locale(locale, || localize_state(s))))
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

#[derive(Deserialize)]
struct AiAnalyzeBody {
    /// 省略時は設定画面の `pr_review_deep` を使う
    #[serde(default)]
    model: Option<ModelChoice>,
}

async fn api_ai_analyze(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<AiAnalyzeBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let mut state = tokio::task::spawn_blocking({
        let repo = repo.clone();
        move || load_or_init_state(&repo)
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let model = match body.model {
        Some(m) => m,
        None => st.settings.read().await.models.pr_review_deep.clone(),
    };
    let locale = extract_locale(&headers);
    // 保存する `state` は元のまま残し、プロンプトには表示用の文言を使う
    let localized = with_locale(locale, || localize_state(state.clone()));
    let insights = ai_deep::run_ai_deep_analysis(&repo, &localized, &model, locale)
        .await
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;

    state.ai_insights = Some(insights);
    let saved_state = state.clone();
    tokio::task::spawn_blocking(move || store::save_state(&repo, &saved_state))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(with_locale(locale, || localize_state(state))))
}

#[derive(Deserialize)]
struct CreateImprovementBody {
    title: String,
    #[serde(default)]
    description: String,
    category: PatternCategory,
    mechanizability: Mechanizability,
    mechanism: MechanismKind,
    #[serde(default = "default_priority")]
    priority: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    suggested_check_snippet: String,
    #[serde(default)]
    evidence_prs: Vec<u64>,
}

fn default_priority() -> String {
    "medium".into()
}

async fn api_create_improvement(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<CreateImprovementBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let input = CreateImprovementInput {
        title: body.title,
        description: body.description,
        category: body.category,
        mechanizability: body.mechanizability,
        mechanism: body.mechanism,
        priority: body.priority,
        owner: body.owner,
        suggested_check_snippet: body.suggested_check_snippet,
        evidence_prs: body.evidence_prs,
    };
    let locale = extract_locale(&headers);
    blocking(locale, move || create_improvement(&repo, input).map(localize_state)).await
}

#[derive(Deserialize)]
struct UpdateImprovementBody {
    id: String,
    #[serde(default)]
    status: Option<ImprovementStatus>,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    implementation_pr: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    suggested_check_snippet: Option<String>,
}

async fn api_update_improvement(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<UpdateImprovementBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let patch = UpdateImprovementPatch {
        id: body.id,
        status: body.status,
        owner: body.owner,
        notes: body.notes,
        implementation_pr: body.implementation_pr,
        title: body.title,
        suggested_check_snippet: body.suggested_check_snippet,
    };
    let locale = extract_locale(&headers);
    blocking(locale, move || update_improvement(&repo, patch).map(localize_state)).await
}

#[derive(Deserialize)]
struct DeleteImprovementBody {
    id: String,
}

async fn api_delete_improvement(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<DeleteImprovementBody>,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    let locale = extract_locale(&headers);
    blocking(locale, move || delete_improvement(&repo, &body.id).map(localize_state)).await
}

#[derive(Deserialize)]
struct PreviewPlanBody {
    improvement_id: String,
    target: ApplyTargetKind,
}

async fn api_preview_plan(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<PreviewPlanBody>,
) -> ApiResult<TransactionPlan> {
    let repo = repo_of(&st).await;
    blocking(extract_locale(&headers), move || {
        let state = localize_state(load_or_init_state(&repo));
        let item = state
            .improvements
            .iter()
            .find(|i| i.id == body.improvement_id)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "{}",
                    trf!(
                        "改善項目 `{}` が見つかりません",
                        "Improvement item `{}` was not found",
                        body.improvement_id
                    )
                )
            })?;
        let pattern = state
            .patterns
            .iter()
            .find(|p| Some(p.id.as_str()) == item.pattern_id.as_deref());
        plan_gen::build_improvement_plan(&repo, item, pattern, body.target)
    })
    .await
}

#[derive(Deserialize)]
struct AiPlanBody {
    improvement_id: String,
    /// 省略時は設定画面の `pr_review_plan` を使う
    #[serde(default)]
    model: Option<ModelChoice>,
}

/// 読み取り専用の `claude -p` に改善アイテムの修正案を作らせる。
/// 返すのは Diff プレビュー用の計画だけで、ここではファイルを書き込まない。
async fn api_ai_plan(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<AiPlanBody>,
) -> ApiResult<ai_plan::AiPlanResult> {
    let repo = repo_of(&st).await;
    let locale = extract_locale(&headers);
    let state = tokio::task::spawn_blocking({
        let repo = repo.clone();
        move || with_locale(locale, || localize_state(load_or_init_state(&repo)))
    })
    .await
    .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let model = match body.model {
        Some(m) => m,
        None => st.settings.read().await.models.pr_review_plan.clone(),
    };
    ai_plan::run_ai_plan(&repo, &state, &body.improvement_id, &model, locale)
        .await
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

#[derive(Deserialize)]
struct FixPromptBody {
    #[serde(default)]
    improvement_id: Option<String>,
    #[serde(default)]
    pattern_id: Option<String>,
}

#[derive(Serialize)]
struct FixPromptResp {
    prompt: String,
}

/// 改善項目・反復パターン・未対応一覧から、Claude Code / Codex へそのまま貼れる修正プロンプトを返す。
async fn api_fix_prompt(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(body): Json<FixPromptBody>,
) -> ApiResult<FixPromptResp> {
    let repo = repo_of(&st).await;
    blocking(extract_locale(&headers), move || {
        let state = localize_state(load_or_init_state(&repo));
        let imp_id = body
            .improvement_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let pat_id = body
            .pattern_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let prompt = match (imp_id, pat_id) {
            (Some(id), _) => plan_gen::build_improvement_fix_prompt(&state, id)?,
            (None, Some(id)) => plan_gen::build_pattern_fix_prompt(&state, id)?,
            (None, None) => plan_gen::build_workspace_fix_prompt(&state)?,
        };
        Ok(FixPromptResp { prompt })
    })
    .await
}

#[derive(Serialize)]
struct ExportMarkdownResp {
    markdown: String,
    filename: String,
}

async fn api_export_markdown(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<ExportMarkdownResp> {
    let repo = repo_of(&st).await;
    blocking(extract_locale(&headers), move || {
        let state = localize_state(load_or_init_state(&repo));
        let markdown = plan_gen::export_markdown_report(&state);
        let slug = state
            .repo_slug
            .as_deref()
            .unwrap_or("repository")
            .replace('/', "-");
        Ok(ExportMarkdownResp {
            markdown,
            filename: format!("pr-review-diagnosis-{slug}.md"),
        })
    })
    .await
}

async fn api_reset_state(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
) -> ApiResult<PrReviewWorkspaceState> {
    let repo = repo_of(&st).await;
    blocking(extract_locale(&headers), move || {
        store::clear_state(&repo)?;
        Ok(localize_state(load_or_init_state(&repo)))
    })
    .await
}
