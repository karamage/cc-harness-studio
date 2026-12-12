//! Spec Studio（meta-lang 仕様形式言語エディタ）の REST API。
//!
//! 解析・整形・エクスポートは `hc_spec` を通じてプロセス内で meta-lang を直接呼び出す。
//! 書き込みは必ず `hc_core::sandbox` の TransactionPlan を経由し、適用前に差分を提示する。

use crate::state::StudioState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::i18n::{tr_loc, with_locale};
use hc_core::ir::TransactionPlan;
use hc_core::sandbox::build_single_file_plan;
use hc_spec::workspace::{SpecFile, SpecTemplate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::server::{ApiResult, err_resp, extract_locale};

/// 1 回の解析で受け付ける仕様テキストの上限
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// 解析リクエストの世代番号。入力中は古いリクエストを実行せずに捨てる（最新だけを検証する）。
static ANALYZE_GEN: AtomicU64 = AtomicU64::new(0);
/// 形式検証は CPU を使い切りうるため、同時に走らせる解析は 1 本に絞る
static ANALYZE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/spec/files", get(api_files))
        .route("/api/spec/read", post(api_read))
        .route("/api/spec/analyze", post(api_analyze))
        .route("/api/spec/format", post(api_format))
        .route("/api/spec/save", post(api_save))
        .route("/api/spec/gate", post(api_gate))
        .route("/api/spec/contract", post(api_contract))
        .route("/api/spec/export", post(api_export))
        .route("/api/spec/export-targets", get(api_export_targets))
        .route("/api/spec/templates", get(api_templates))
        .route("/api/spec/hooks", post(api_hooks))
        .route("/api/spec/source-files", get(api_source_files))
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

/// 仕様の `include` 解決基準ディレクトリ（ファイル未保存時はリポジトリルート）。
fn base_dir(repo: &Path, path: Option<&str>) -> PathBuf {
    path.and_then(|p| hc_spec::workspace::validate_spec_rel(p).ok())
        .and_then(|p| repo.join(p).parent().map(Path::to_path_buf))
        .unwrap_or_else(|| repo.to_path_buf())
}

async fn api_files(State(st): State<Arc<StudioState>>) -> ApiResult<Vec<SpecFile>> {
    let repo = repo_of(&st).await;
    blocking(move || Ok(hc_spec::workspace::list_spec_files(&repo))).await
}

#[derive(Deserialize)]
struct ReadReq {
    path: String,
}

#[derive(Serialize)]
struct ReadResp {
    path: String,
    text: String,
}

async fn api_read(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<ReadReq>,
) -> ApiResult<ReadResp> {
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        let text = hc_spec::workspace::read_spec(&repo, &path)?;
        Ok(ReadResp { path, text })
    })
    .await
}

#[derive(Deserialize)]
struct AnalyzeReq {
    text: String,
    #[serde(default)]
    path: Option<String>,
}

async fn api_analyze(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<AnalyzeReq>,
) -> ApiResult<hc_spec::SpecAnalysis> {
    check_size(&req.text)?;
    let my_gen = ANALYZE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _permit =
        ANALYZE_SLOT.acquire().await.map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    // 待っている間により新しい解析要求が来ていれば、この要求は破棄する
    if ANALYZE_GEN.load(Ordering::SeqCst) != my_gen {
        return Err(err_resp(StatusCode::CONFLICT, "superseded by a newer analysis request"));
    }
    let repo = repo_of(&st).await;
    blocking(move || {
        let base = base_dir(&repo, req.path.as_deref());
        Ok(hc_spec::analyze(&req.text, Some(&base)))
    })
    .await
}

#[derive(Deserialize)]
struct FormatReq {
    text: String,
}

#[derive(Serialize)]
struct FormatResp {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    diagnostics: Vec<hc_spec::analyze::SpecDiagnostic>,
}

async fn api_format(Json(req): Json<FormatReq>) -> ApiResult<FormatResp> {
    check_size(&req.text)?;
    blocking(move || {
        Ok(match hc_spec::format(&req.text) {
            Ok(text) => FormatResp { ok: true, text: Some(text), diagnostics: Vec::new() },
            Err(diagnostics) => FormatResp { ok: false, text: None, diagnostics },
        })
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
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        let title = format!("{}: {path}", tr_loc(locale, "仕様を保存", "Save specification"));
        with_locale(locale, || build_single_file_plan(&repo, &path, req.text, title))
    })
    .await
}

#[derive(Deserialize)]
struct SpecReq {
    text: String,
    path: String,
}

async fn api_gate(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<SpecReq>,
) -> ApiResult<hc_spec::gate::GateRun> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        hc_spec::gate::run_static_gate(&req.text, &path, &repo)
    })
    .await
}

#[derive(Deserialize)]
struct ContractReq {
    text: String,
    path: String,
    file: String,
}

async fn api_contract(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<ContractReq>,
) -> ApiResult<Value> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        let file = req.file.trim().trim_start_matches("./").to_string();
        if file.is_empty() || file.starts_with('/') || file.split('/').any(|s| s == "..") {
            anyhow::bail!("invalid file path: {}", req.file);
        }
        hc_spec::gate::file_contract(&req.text, &path, &repo, &file)
    })
    .await
}

#[derive(Deserialize)]
struct ExportReq {
    text: String,
    path: String,
    target: String,
}

#[derive(Serialize)]
struct ExportResp {
    target: String,
    text: String,
}

async fn api_export(
    State(st): State<Arc<StudioState>>,
    Json(req): Json<ExportReq>,
) -> ApiResult<ExportResp> {
    check_size(&req.text)?;
    let repo = repo_of(&st).await;
    blocking(move || {
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        let text = hc_spec::gate::export(&req.text, &path, &repo, &req.target)?;
        Ok(ExportResp { target: req.target, text })
    })
    .await
}

#[derive(Serialize)]
struct ExportTarget {
    id: &'static str,
    label: &'static str,
    ext: &'static str,
}

async fn api_export_targets() -> ApiResult<Vec<ExportTarget>> {
    Ok(Json(
        hc_spec::gate::EXPORT_TARGETS
            .iter()
            .map(|(id, label, ext)| ExportTarget { id, label, ext })
            .collect(),
    ))
}

async fn api_templates(State(st): State<Arc<StudioState>>) -> ApiResult<Vec<SpecTemplate>> {
    let repo = repo_of(&st).await;
    blocking(move || Ok(hc_spec::workspace::templates(&repo))).await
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
        let path = hc_spec::workspace::validate_spec_rel(&req.path)?;
        let settings_rel = ".claude/settings.json";
        let existing = std::fs::read_to_string(repo.join(settings_rel)).ok();
        let Some(merged) = hc_spec::workspace::merge_claude_hooks(existing.as_deref(), &path)?
        else {
            return Ok(HooksResp { plan: None });
        };
        let title = tr_loc(
            locale,
            "meta-lang ゲートを Claude Code フックに配線",
            "Wire the meta-lang gate into Claude Code hooks",
        );
        let plan =
            with_locale(locale, || build_single_file_plan(&repo, settings_rel, merged, title))?;
        Ok(HooksResp { plan: Some(plan) })
    })
    .await
}

/// 編集契約の対象ファイル候補（ソースファイルのみ、最大 3000 件）。
async fn api_source_files(State(st): State<Arc<StudioState>>) -> ApiResult<Vec<String>> {
    let repo = repo_of(&st).await;
    blocking(move || {
        let mut out = Vec::new();
        let walker = ignore::WalkBuilder::new(&repo).hidden(false).build();
        for entry in walker.flatten() {
            if out.len() >= 3000 {
                break;
            }
            let p = entry.path();
            if !p.is_file() || p.components().any(|c| c.as_os_str() == ".git") {
                continue;
            }
            if let Ok(rel) = p.strip_prefix(&repo) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if meta_lang_is_source(&rel) {
                    out.push(rel);
                }
            }
        }
        out.sort();
        Ok(out)
    })
    .await
}

fn meta_lang_is_source(rel: &str) -> bool {
    const EXT: &[&str] = &[
        "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "c", "h", "cc", "cpp", "hpp",
        "java", "kt", "swift", "rb", "php", "cs", "scala",
    ];
    rel.rsplit_once('.').is_some_and(|(_, ext)| EXT.contains(&ext))
}
