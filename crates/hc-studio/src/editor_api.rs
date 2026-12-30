//! エディタ画面と AI パネルの API（`/api/files/*`・`/api/refactor*`・`/api/composer/*`・`/api/ui-state`）。
//!
//! ファイルの変更は `TransactionPlan` を返すだけで、書き込みは `/api/transactions/apply` に任せる。

use crate::keep_alive::KEEP_ALIVE_INTERVAL;
use crate::server::{ApiError, ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use hc_core::files::{
    FileListing, FileWrite, SearchOptions, SearchResult, build_file_ops_plan, list_files, search_files,
};
use hc_core::i18n::{tr_loc, with_locale};
use hc_core::ir::TransactionPlan;
use hc_core::refactor::{self, Action, Options, Refactoring, Target};
use hc_core::sandbox::sha256_hex;
use hc_core::scan::scan_repository;
use hc_doctor::EvidenceFileView;
use hc_runtime::composer::{ComposerEvent, ComposerRequest, run_composer};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc;

/// 下書きと添付ファイルをまとめて受け取るため、既定の 2 MiB より広げる。
pub(crate) const MAX_BODY: usize = 16 * 1024 * 1024;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/files", get(api_list_files))
        .route("/api/files/read", post(api_read_file))
        .route("/api/files/plan", post(api_plan_files))
        .route("/api/files/search", post(api_search_files))
        .route("/api/refactor/options", post(api_refactor_options))
        .route("/api/refactor/plan", post(api_refactor_plan))
        .route("/api/composer/run", post(api_composer_run))
        .route("/api/ui-state", get(api_get_ui_state).put(api_put_ui_state))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

pub(crate) async fn blocking<T, F>(headers: &HeaderMap, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    let locale = extract_locale(headers);
    tokio::task::spawn_blocking(move || with_locale(locale, f))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(Json)
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("{e:#}")))
}

async fn api_list_files(State(st): State<Arc<StudioState>>, headers: HeaderMap) -> ApiResult<FileListing> {
    let repo = st.repo_root.read().await.clone();
    blocking(&headers, move || list_files(&repo)).await
}

#[derive(Deserialize)]
struct ReadReq {
    path: String,
}

async fn api_read_file(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<ReadReq>,
) -> ApiResult<EvidenceFileView> {
    let repo = st.repo_root.read().await.clone();
    blocking(&headers, move || hc_doctor::inspector::read_evidence_file(&repo, &req.path)).await
}

#[derive(Deserialize)]
struct PlanReq {
    /// 計画を作る対象。切り替え直後に別のリポジトリへ当てないための照合に使う
    repo_root: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    writes: Vec<FileWrite>,
    #[serde(default)]
    deletes: Vec<String>,
}

async fn api_plan_files(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<PlanReq>,
) -> ApiResult<TransactionPlan> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    blocking(&headers, move || {
        build_file_ops_plan(&repo, &req.title, &req.description, &req.writes, &req.deletes)
    })
    .await
}

/// 切り替え直後に、別のリポジトリ向けの案を作らない。
pub(crate) async fn expect_repo(
    st: &StudioState,
    headers: &HeaderMap,
    asked: &str,
) -> Result<PathBuf, (StatusCode, Json<ApiError>)> {
    let repo = st.repo_root.read().await.clone();
    if Path::new(asked) == repo {
        return Ok(repo);
    }
    let msg = tr_loc(extract_locale(headers), "開いているフォルダが切り替わりました", "The open folder has changed");
    Err(err_resp(StatusCode::CONFLICT, msg))
}

#[derive(Deserialize)]
struct RefactorOptionsReq {
    repo_root: String,
    target: Target,
}

async fn api_refactor_options(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RefactorOptionsReq>,
) -> ApiResult<Options> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    blocking(&headers, move || refactor::options(&repo, &req.target)).await
}

#[derive(Deserialize)]
struct RefactorReq {
    repo_root: String,
    target: Target,
    action: Action,
}

async fn api_refactor_plan(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RefactorReq>,
) -> ApiResult<Refactoring> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    blocking(&headers, move || refactor::refactor(&repo, &req.target, &req.action)).await
}

async fn api_search_files(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(opts): Json<SearchOptions>,
) -> ApiResult<SearchResult> {
    let repo = st.repo_root.read().await.clone();
    blocking(&headers, move || search_files(&repo, &opts)).await
}

/// 応答を 1 行 1 JSON で流す。接続が切れたら（停止ボタン・画面を閉じたとき）`claude` も止まる。
async fn api_composer_run(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<ComposerRequest>,
) -> Result<Response, (StatusCode, Json<ApiError>)> {
    let locale = extract_locale(&headers);
    let repo = st.repo_root.read().await.clone();
    let model = match &req.model {
        Some(m) => m.clone(),
        None => st.settings.read().await.models.composer.clone(),
    };
    let repo_scan = repo.clone();
    let Json((graph, listing)) = blocking(&headers, move || {
        Ok((scan_repository(&repo_scan)?, list_files(&repo_scan)?))
    })
    .await?;

    let (tx, rx) = mpsc::channel::<ComposerEvent>(64);
    tokio::spawn(async move {
        run_composer(&repo, &graph, &listing, &req, &model, &tx, locale).await;
    });
    Ok(ndjson(rx))
}

/// イベントを 1 行 1 JSON で返す。
pub(crate) fn ndjson<T: Serialize + Send + 'static>(rx: mpsc::Receiver<T>) -> Response {
    let body = Body::from_stream(stream::unfold(rx, |mut rx| async move {
        // AI が考えている間も、WebView に無応答とみなされないよう空行を送る（画面側は読み飛ばす）
        let mut line = match tokio::time::timeout(KEEP_ALIVE_INTERVAL, rx.recv()).await {
            Ok(ev) => serde_json::to_vec(&ev?).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        line.push(b'\n');
        Some((Ok::<_, Infallible>(Bytes::from(line)), rx))
    }));
    ([(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-store")], body).into_response()
}

#[derive(Deserialize)]
struct UiStateQuery {
    /// 省略時は画面全体の配置。指定時はそのリポジトリのタブ・下書き・会話
    repo_root: Option<String>,
}

/// 画面の状態の保存先。最近開いたフォルダ以外のパスは受け付けない。
async fn ui_state_path(
    st: &StudioState,
    q: &UiStateQuery,
) -> Result<Option<PathBuf>, (StatusCode, Json<ApiError>)> {
    let Some(dir) = st.data_dir().await else { return Ok(None) };
    let Some(repo) = &q.repo_root else {
        return Ok(Some(dir.join("layout.json")));
    };
    let known = *st.repo_root.read().await == Path::new(repo)
        || st.recent_repos.read().await.iter().any(|r| r == repo);
    if !known {
        return Err(err_resp(StatusCode::BAD_REQUEST, "unknown repository"));
    }
    Ok(Some(dir.join("workspaces").join(format!("{}.json", &sha256_hex(repo.as_bytes())[..16]))))
}

async fn api_get_ui_state(
    State(st): State<Arc<StudioState>>,
    Query(q): Query<UiStateQuery>,
) -> ApiResult<Value> {
    let path = ui_state_path(&st, &q).await?;
    // 壊れた状態ファイルで画面が開けなくなるより、初期状態に戻す方を選ぶ
    let value = path
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    Ok(Json(value))
}

async fn api_put_ui_state(
    State(st): State<Arc<StudioState>>,
    Query(q): Query<UiStateQuery>,
    Json(value): Json<Value>,
) -> ApiResult<Value> {
    let Some(path) = ui_state_path(&st, &q).await? else { return Ok(Json(Value::Null)) };
    let _guard = st.ui_state_lock.lock().await;
    write_private(&path, &value).map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(Value::Null))
}

/// 下書きを含むため本人だけが読める権限にし、書き込み途中のファイルを残さないよう rename する。
fn write_private(path: &Path, value: &Value) -> anyhow::Result<()> {
    let parent = path.parent().ok_or_else(|| anyhow::anyhow!("invalid path"))?;
    std::fs::create_dir_all(parent)?;
    let tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::fs::write(tmp.path(), serde_json::to_vec(value)?)?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::i18n::Locale;

    fn state() -> (tempfile::TempDir, Arc<StudioState>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "# a\n").unwrap();
        let st = StudioState::new_for_test(dir.path().canonicalize().unwrap());
        (dir, st)
    }

    #[tokio::test]
    async fn 計画は別のリポジトリ向けなら作らない() {
        let (_d, st) = state();
        let req = |root: String| PlanReq {
            repo_root: root,
            title: "t".into(),
            description: String::new(),
            writes: vec![FileWrite { path: "AGENTS.md".into(), content: "# b\n".into(), base: None }],
            deletes: vec![],
        };
        let root = st.repo_root.read().await.to_string_lossy().to_string();
        let bad = api_plan_files(State(st.clone()), HeaderMap::new(), Json(req("/elsewhere".into()))).await;
        assert_eq!(bad.err().unwrap().0, StatusCode::CONFLICT);
        let Json(plan) = api_plan_files(State(st), HeaderMap::new(), Json(req(root))).await.unwrap();
        assert_eq!(plan.changes.len(), 1);
    }

    #[tokio::test]
    async fn 切り出しは案を返すだけで書き込まない() {
        let (dir, st) = state();
        let root = st.repo_root.read().await.to_string_lossy().to_string();
        let ask = |root: &str| {
            serde_json::from_value::<RefactorReq>(serde_json::json!({
                "repo_root": root,
                "target": { "path": "AGENTS.md", "content": "# a\n", "from_line": 1, "to_line": 1 },
                "action": { "kind": "extract_skill", "name": "a", "description": "d" },
            }))
            .unwrap()
        };
        let bad = api_refactor_plan(State(st.clone()), HeaderMap::new(), Json(ask("/elsewhere"))).await;
        assert_eq!(bad.err().unwrap().0, StatusCode::CONFLICT);
        let Json(r) = api_refactor_plan(State(st), HeaderMap::new(), Json(ask(&root))).await.unwrap();
        assert_eq!(r.plan.changes.len(), 2);
        assert!(!dir.path().join(".claude").exists());
    }

    #[tokio::test]
    async fn 知らないリポジトリの画面状態は扱わない() {
        let dir = tempfile::tempdir().unwrap();
        let (_d, st) = state();
        st.set_data_dir_for_test(dir.path().to_path_buf()).await;
        let root = st.repo_root.read().await.to_string_lossy().to_string();
        let q = |r: &str| Query(UiStateQuery { repo_root: Some(r.into()) });
        let v = serde_json::json!({"tabs": ["AGENTS.md"]});
        let _ = api_put_ui_state(State(st.clone()), q(&root), Json(v.clone())).await.unwrap();
        let Json(got) = api_get_ui_state(State(st.clone()), q(&root)).await.unwrap();
        assert_eq!(got, v);
        assert!(api_get_ui_state(State(st), q("/etc")).await.is_err());
        assert_eq!(Locale::Ja, extract_locale(&HeaderMap::new()));
    }
}
