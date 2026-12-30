//! ハーネスの単体テストの API（`/api/harness-tests*`）。
//!
//! 一覧の取得は設定の照合だけを行う。Hook のコマンドは `/run` でだけ起動する。

use crate::server::{ApiError, ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_core::harness_test::{
    Expect, Given, Outcome, TestCase, TestReport, build_add_case_plan, build_report, hook_reference,
};
use hc_core::i18n::{tr_loc, with_locale};
use hc_core::ir::TransactionPlan;
use hc_runtime::harness_test::execute;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/harness-tests", get(api_list))
        .route("/api/harness-tests/run", post(api_run))
        .route("/api/harness-tests/plan", post(api_plan))
}

type Failure = (StatusCode, Json<ApiError>);

/// 切り替え直後に、別のリポジトリの Hook を起動したり書き込み案を作ったりしない。
async fn expect_repo(st: &StudioState, headers: &HeaderMap, asked: &str) -> Result<PathBuf, Failure> {
    let repo = st.repo_root.read().await.clone();
    if Path::new(asked) == repo {
        return Ok(repo);
    }
    let msg = tr_loc(extract_locale(headers), "開いているフォルダが切り替わりました", "The open folder has changed");
    Err(err_resp(StatusCode::CONFLICT, msg))
}

async fn blocking<T: Send + 'static>(
    headers: &HeaderMap,
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    let locale = extract_locale(headers);
    tokio::task::spawn_blocking(move || with_locale(locale, f))
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map_err(|e| err_resp(StatusCode::BAD_REQUEST, format!("{e:#}")))
}

async fn api_list(State(st): State<Arc<StudioState>>, headers: HeaderMap) -> ApiResult<TestReport> {
    let repo = st.repo_root.read().await.clone();
    blocking(&headers, move || build_report(&repo)).await.map(Json)
}

#[derive(Deserialize)]
struct RunReq {
    repo_root: String,
    /// 省略時は全件
    ids: Option<Vec<String>>,
}

async fn api_run(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RunReq>,
) -> ApiResult<TestReport> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    let mut report = blocking(&headers, move || build_report(&repo)).await?;
    execute(&mut report, req.ids.as_deref(), Some(&st.trace_tx), extract_locale(&headers)).await;
    Ok(Json(report))
}

#[derive(Deserialize)]
struct PlanReq {
    repo_root: String,
    name: String,
    given: Given,
    /// テストベンチで試したコマンド。テストにはスクリプトのパスとして残す
    hook_command: String,
    result: Outcome,
}

async fn api_plan(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<PlanReq>,
) -> ApiResult<TransactionPlan> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    blocking(&headers, move || {
        let hook = Some(hook_reference(&repo, &req.hook_command));
        let case = TestCase { name: req.name, given: req.given, expect: Expect { hook, result: req.result } };
        build_add_case_plan(&repo, &case)
    })
    .await
    .map(Json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::harness_test::CaseStatus;
    use hc_core::sandbox::apply_transaction;

    #[tokio::test]
    async fn 保存したテストは一覧では起動せず_実行で合否が決まる() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for (p, c) in [
            (".harness/hooks/guard.sh", "touch ran\necho no >&2\nexit 2\n"),
            (
                ".claude/settings.json",
                r#"{"hooks":{"PreToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"sh .harness/hooks/guard.sh"}]}]}}"#,
            ),
        ] {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), c).unwrap();
        }
        let st = StudioState::new_for_test(root.clone());
        let plan_req = |repo_root: &str| {
            Json(
                serde_json::from_value(serde_json::json!({
                    "repo_root": repo_root,
                    "name": "Write を拒否する",
                    "given": { "stage": "PreToolUse", "tool": "Write", "target": "a.sql" },
                    "hook_command": "sh .harness/hooks/guard.sh",
                    "result": "blocked",
                }))
                .unwrap(),
            )
        };
        let bad = api_plan(State(st.clone()), HeaderMap::new(), plan_req("/elsewhere")).await;
        assert_eq!(bad.err().unwrap().0, StatusCode::CONFLICT);

        let here = root.to_string_lossy().to_string();
        let Json(plan) = api_plan(State(st.clone()), HeaderMap::new(), plan_req(&here)).await.unwrap();
        assert!(plan.changes[0].new_content.contains("hook: .harness/hooks/guard.sh"));
        apply_transaction(&root, &plan, None).unwrap();

        let Json(listed) = api_list(State(st.clone()), HeaderMap::new()).await.unwrap();
        assert_eq!(listed.cases[0].status, CaseStatus::NotRun);
        assert!(!root.join("ran").exists());

        let run = Json(RunReq { repo_root: here, ids: None });
        let Json(ran) = api_run(State(st), HeaderMap::new(), run).await.unwrap();
        assert_eq!(ran.cases[0].status, CaseStatus::Passed);
        assert_eq!(ran.fingerprint, listed.fingerprint);
    }
}
