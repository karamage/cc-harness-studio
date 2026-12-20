//! Harness Doctor（harness-doctor 静的診断 IDE）の REST API。
//!
//! 診断・ルール解説・各種エクスポート・証拠ファイル読み取りは完全に読み取り専用で実行し、
//! Quick Fix とベースライン保存のみ `hc_core::sandbox` の `TransactionPlan` として返す。

use crate::doctor_ai::{DoctorAiFixResult, run_doctor_ai_fix};
use crate::server::{ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::i18n::with_locale;
use hc_core::ir::{ModelChoice, TransactionPlan};
use hc_doctor::{
    DiagnoseRequest, DoctorReport, EvidenceFileView, ExportFormat, ExportOutput, RuleCatalogItem,
    RuleExplanation,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/doctor/diagnose", post(api_diagnose))
        .route("/api/doctor/rules", get(api_rules))
        .route("/api/doctor/explain/{id}", get(api_explain))
        .route("/api/doctor/export", post(api_export))
        .route("/api/doctor/prompt", post(api_rule_prompt))
        .route("/api/doctor/file", post(api_read_file))
        .route("/api/doctor/quickfix", post(api_quickfix))
        .route("/api/doctor/quickfix-all", post(api_quickfix_all))
        .route("/api/doctor/ai-fix", post(api_ai_fix))
        .route("/api/doctor/baseline/save", post(api_save_baseline))
}

async fn repo_of(st: &StudioState) -> PathBuf {
    st.repo_root.read().await.clone()
}

async fn blocking<T, F>(f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

async fn api_diagnose(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<DiagnoseRequest>,
) -> ApiResult<DoctorReport> {
    let repo = repo_of(&st).await;
    blocking(move || hc_doctor::diagnose(&repo, &req)).await
}

async fn api_rules() -> ApiResult<Vec<RuleCatalogItem>> {
    Ok(Json(hc_doctor::catalog::catalog()))
}

async fn api_explain(AxumPath(id): AxumPath<String>) -> ApiResult<RuleExplanation> {
    let upper = id.trim().to_ascii_uppercase();
    match hc_doctor::catalog::explain_rule(&upper) {
        Some(exp) => Ok(Json(exp)),
        None => Err(err_resp(
            StatusCode::NOT_FOUND,
            format!("未知のルール ID です: {id}"),
        )),
    }
}

#[derive(Deserialize)]
struct ExportReq {
    #[serde(default)]
    diagnose: DiagnoseRequest,
    format: ExportFormat,
}

async fn api_export(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<ExportReq>,
) -> ApiResult<ExportOutput> {
    let repo = repo_of(&st).await;
    blocking(move || hc_doctor::export(&repo, &req.diagnose, req.format)).await
}

#[derive(Deserialize)]
struct RulePromptReq {
    rule_id: String,
}

#[derive(Serialize)]
struct RulePromptResp {
    rule_id: String,
    prompt: String,
}

async fn api_rule_prompt(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<RulePromptReq>,
) -> ApiResult<RulePromptResp> {
    let repo = repo_of(&st).await;
    blocking(move || {
        let prompt = hc_doctor::rule_fix_prompt(&repo, &req.rule_id)?;
        Ok(RulePromptResp {
            rule_id: req.rule_id.trim().to_ascii_uppercase(),
            prompt,
        })
    })
    .await
}

#[derive(Deserialize)]
struct ReadFileReq {
    path: String,
    #[serde(default)]
    field: Option<String>,
}

async fn api_read_file(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<ReadFileReq>,
) -> ApiResult<EvidenceFileView> {
    let repo = repo_of(&st).await;
    blocking(move || {
        hc_doctor::inspector::read_evidence_file_with_field(&repo, &req.path, req.field.as_deref())
    })
    .await
}

#[derive(Deserialize)]
struct QuickFixReq {
    rule_id: String,
    #[serde(default)]
    diagnose: DiagnoseRequest,
}

async fn api_quickfix(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<QuickFixReq>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        with_locale(locale, || {
            let raw = hc_doctor::diagnose_raw(&repo, &req.diagnose)?;
            hc_doctor::quickfix::generate_quickfix(&repo, &raw, &req.rule_id)
        })
    })
    .await
}

async fn api_quickfix_all(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<DiagnoseRequest>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        with_locale(locale, || {
            let raw = hc_doctor::diagnose_raw(&repo, &req)?;
            hc_doctor::quickfix::generate_fix_all_plan(&repo, &raw)
        })
    })
    .await
}

#[derive(Deserialize)]
struct AiFixReq {
    rule_id: String,
    #[serde(default)]
    diagnose: DiagnoseRequest,
    /// 省略時は設定画面の `doctor_fix` を使う
    #[serde(default)]
    model: Option<ModelChoice>,
}

/// 読み取り専用の `claude -p` に Doctor 指摘の修正案を作らせる。
/// 返すのは Diff プレビュー用の計画と手動提案だけで、ここではファイルを書き込まない。
async fn api_ai_fix(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<AiFixReq>,
) -> ApiResult<DoctorAiFixResult> {
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    let model = match req.model {
        Some(m) => m,
        None => st.settings.read().await.models.doctor_fix.clone(),
    };
    run_doctor_ai_fix(&repo, &req.diagnose, &req.rule_id, &model, locale)
        .await
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))
}

async fn api_save_baseline(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<DiagnoseRequest>,
) -> ApiResult<TransactionPlan> {
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        with_locale(locale, || {
            let raw = hc_doctor::diagnose_raw(&repo, &req)?;
            hc_doctor::quickfix::build_save_baseline_plan(&repo, &raw)
        })
    })
    .await
}
