//! Prose Studio（自然言語 Markdown 仕様書エディタ）の REST API。
//!
//! 解析・シーン生成・互換性比較・静的ゲートは `hc_prose` を通じてプロセス内で rubicon を直接呼び出す。
//! 書き込み（仕様書の保存・生成ゲートの書き出し・フック配線）は必ず `hc_core::sandbox` の
//! TransactionPlan を経由し、適用前に差分を提示する。

use crate::server::{ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::i18n::{tr_loc, with_locale};
use hc_core::ir::TransactionPlan;
use hc_core::sandbox::build_single_file_plan;
use hc_prose::ProseOptions;
use hc_prose::workspace::{FileHealth, ProseFile, ProseTemplate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// 1 回の解析で受け付ける仕様テキストの上限
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// 解析リクエストの世代番号。入力中は古いリクエストを実行せずに捨てる（最新だけを検証する）。
static ANALYZE_GEN: AtomicU64 = AtomicU64::new(0);
/// 形式検証は CPU を使うため、同時に走らせる解析は 1 本に絞る
static ANALYZE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/prose/files", get(api_files))
        .route("/api/prose/health", get(api_health))
        .route("/api/prose/read", post(api_read))
        .route("/api/prose/analyze", post(api_analyze))
        .route("/api/prose/save", post(api_save))
        .route("/api/prose/scene", post(api_scene))
        .route("/api/prose/scenes", get(api_scenes))
        .route("/api/prose/compat", post(api_compat))
        .route("/api/prose/gate", post(api_gate))
        .route("/api/prose/build-gate", post(api_build_gate))
        .route("/api/prose/templates", get(api_templates))
        .route("/api/prose/rules", get(api_rules))
        .route("/api/prose/hooks", post(api_hooks))
}

async fn repo_of(st: &StudioState) -> PathBuf {
    st.repo_root.read().await.clone()
}

/// ブロッキング処理を専用スレッドで走らせ、エラーを 400 として返す。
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

fn check_size(text: &str) -> Result<(), (StatusCode, Json<crate::server::ApiError>)> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(err_resp(StatusCode::PAYLOAD_TOO_LARGE, "spec text is larger than 2 MiB"));
    }
    Ok(())
}

/// 検証済みの相対パス（未保存の新規文書は `None`）と、埋め込み meta-lang の解決基準ディレクトリ。
fn resolve(repo: &Path, path: Option<&str>) -> (Option<String>, PathBuf) {
    let rel = path.and_then(|p| hc_prose::workspace::validate_rel(p).ok());
    let base = rel
        .as_deref()
        .and_then(|p| repo.join(p).parent().map(Path::to_path_buf))
        .unwrap_or_else(|| repo.to_path_buf());
    (rel, base)
}

async fn api_files(State(st): State<Arc<StudioState>>) -> ApiResult<Vec<ProseFile>> {
    let repo = repo_of(&st).await;
    blocking(move || Ok(hc_prose::workspace::list_files(&repo))).await
}

async fn api_health(State(st): State<Arc<StudioState>>) -> ApiResult<Vec<FileHealth>> {
    let repo = repo_of(&st).await;
    blocking(move || Ok(hc_prose::workspace::health(&repo))).await
}

#[derive(Deserialize)]
struct ReadReq {
    path: String,
}

#[derive(Serialize)]
struct ReadResp {
    path: String,
    text: String,
    writable: bool,
}

async fn api_read(State(st): State<Arc<StudioState>>, Json(req): Json<ReadReq>) -> ApiResult<ReadResp> {
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        let text = hc_prose::workspace::read_file(&repo, &path)?;
        let writable = hc_core::sandbox::is_allowed_path(&path);
        Ok(ReadResp { path, text, writable })
    })
    .await
}

#[derive(Deserialize)]
struct AnalyzeReq {
    text: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    options: ProseOptions,
}

async fn api_analyze(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<AnalyzeReq>,
) -> ApiResult<hc_prose::ProseAnalysis> {
    check_size(&req.text)?;
    let my_gen = ANALYZE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _permit = ANALYZE_SLOT.acquire().await.map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    // 待っている間により新しい解析要求が来ていれば、この要求は破棄する
    if ANALYZE_GEN.load(Ordering::SeqCst) != my_gen {
        return Err(err_resp(StatusCode::CONFLICT, "superseded by a newer analysis request"));
    }
    let repo = repo_of(&st).await;
    blocking(move || {
        let (rel, base) = resolve(&repo, req.path.as_deref());
        Ok(hc_prose::analyze(&req.text, rel.as_deref(), &base, &req.options))
    })
    .await
}

#[derive(Deserialize)]
struct SaveReq {
    path: String,
    text: String,
}

async fn api_save(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<SaveReq>,
) -> ApiResult<TransactionPlan> {
    check_size(&req.text)?;
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        let title = format!("{}: {path}", tr_loc(locale, "仕様書を保存", "Save specification"));
        with_locale(locale, || build_single_file_plan(&repo, &path, req.text, title))
    })
    .await
}

#[derive(Deserialize)]
struct SceneReq {
    text: String,
    #[serde(default)]
    path: Option<String>,
    scene: String,
    #[serde(default)]
    tags: Option<String>,
    #[serde(default)]
    options: ProseOptions,
}

async fn api_scene(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<SceneReq>,
) -> ApiResult<hc_prose::scenes::SceneOut> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let (rel, base) = resolve(&repo, req.path.as_deref());
        hc_prose::scenes::emit(&req.text, rel.as_deref(), &base, &req.scene, req.tags.as_deref(), &req.options)
    })
    .await
}

#[derive(Serialize)]
struct SceneInfo {
    id: &'static str,
    label: &'static str,
    ext: &'static str,
}

async fn api_scenes() -> ApiResult<Vec<SceneInfo>> {
    Ok(Json(hc_prose::scenes::SCENES.iter().map(|(id, label, ext)| SceneInfo { id, label, ext }).collect()))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum CompatBase {
    /// 任意のテキスト（保存済みの内容など）
    Text { text: String, label: Option<String> },
    /// git のリビジョン（`HEAD`, `main`, `origin/main` など）
    Git { rev: String },
}

#[derive(Deserialize)]
struct CompatReq {
    text: String,
    path: String,
    base: CompatBase,
    #[serde(default)]
    options: ProseOptions,
}

async fn api_compat(State(st): State<Arc<StudioState>>, Json(req): Json<CompatReq>) -> ApiResult<Value> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        let (_, base_dir) = resolve(&repo, Some(&path));
        let (old_text, old_label) = match req.base {
            CompatBase::Text { text, label } => {
                check_size(&text).map_err(|_| anyhow::anyhow!("base text is larger than 2 MiB"))?;
                (text, label.unwrap_or_else(|| format!("saved:{path}")))
            }
            CompatBase::Git { rev } => {
                let text = hc_prose::compat::read_at_revision(&repo, &rev, &path)?;
                (text, format!("{}:{path}", rev.trim()))
            }
        };
        Ok(hc_prose::compat::compare(&old_text, &old_label, &req.text, Some(&path), &base_dir, &req.options))
    })
    .await
}

#[derive(Deserialize)]
struct SpecReq {
    text: String,
    path: String,
    #[serde(default)]
    options: ProseOptions,
}

async fn api_gate(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<SpecReq>,
) -> ApiResult<hc_prose::gate::GateRun> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        hc_prose::gate::run_static_gate(&req.text, &path, &repo, &req.options)
    })
    .await
}

/// 生成ゲート（`.meta`）を仕様書の隣に書き出す TransactionPlan を作る（`rubicon build` 相当）。
async fn api_build_gate(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<SpecReq>,
) -> ApiResult<TransactionPlan> {
    check_size(&req.text)?;
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        let (gate_rel, text) = hc_prose::gate::generated_gate(&req.text, &path, &repo, &req.options);
        let title = format!(
            "{}: {gate_rel}",
            tr_loc(locale, "仕様書から Quality Gate を生成", "Build the Quality Gate from the spec")
        );
        with_locale(locale, || build_single_file_plan(&repo, &gate_rel, text, title))
    })
    .await
}

async fn api_templates() -> ApiResult<Vec<ProseTemplate>> {
    Ok(Json(hc_prose::workspace::templates()))
}

async fn api_rules() -> ApiResult<Vec<hc_prose::RuleInfo>> {
    Ok(Json(hc_prose::rules()))
}

#[derive(Deserialize)]
struct HooksReq {
    path: String,
}

#[derive(Serialize)]
struct HooksResp {
    /// 既に導入済みのときは `None`
    plan: Option<TransactionPlan>,
}

async fn api_hooks(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<HooksReq>,
) -> ApiResult<HooksResp> {
    let locale = extract_locale(&headers);
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_prose::workspace::validate_rel(&req.path)?;
        let settings_rel = ".claude/settings.json";
        let existing = std::fs::read_to_string(repo.join(settings_rel)).ok();
        let Some(merged) = hc_prose::workspace::merge_claude_hooks(existing.as_deref(), &path)? else {
            return Ok(HooksResp { plan: None });
        };
        let title = tr_loc(
            locale,
            "仕様書の論理検査（rubicon）を Claude Code の Stop フックに配線",
            "Wire the spec logic check (rubicon) into the Claude Code Stop hook",
        );
        let plan = with_locale(locale, || build_single_file_plan(&repo, settings_rel, merged, title))?;
        Ok(HooksResp { plan: Some(plan) })
    })
    .await
}
