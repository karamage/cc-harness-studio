//! Skill の選択を試す API（`/api/skill-lab/*`）。
//!
//! `/report` と `/edit` はキーワードの照合と内容の組み立てだけを行い、ディスクへは書かない。
//! `claude` は `/run` でだけ起動する。

use crate::editor_api::{MAX_BODY, blocking, expect_repo, ndjson};
use crate::server::{ApiError, ApiResult, err_resp, extract_locale};
use crate::state::StudioState;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use hc_core::i18n::tr_loc;
use hc_core::ir::{ModelChoice, TransactionPlan};
use hc_core::skill_trigger::{TestEdit, TriggerReport, build_report, edit_tests};
use hc_runtime::skill_trial::{Trial, run_trials};
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::mpsc;

/// 1 度に尋ねる回数の上限。
const MAX_TRIALS: usize = 1000;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new()
        .route("/api/skill-lab/report", post(api_report))
        .route("/api/skill-lab/edit", post(api_edit))
        .route("/api/skill-lab/run", post(api_run))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize)]
struct ReportReq {
    repo_root: String,
    /// 対象の `SKILL.md`。省略時は先頭の Skill
    skill: Option<String>,
    /// エディタの下書き。省略時は保存済みの内容だけを見る
    plan: Option<TransactionPlan>,
}

async fn api_report(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<ReportReq>,
) -> ApiResult<TriggerReport> {
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    blocking(&headers, move || build_report(&repo, req.skill.as_deref(), req.plan.as_ref())).await
}

#[derive(Deserialize)]
struct EditReq {
    content: String,
    skill: String,
    edit: TestEdit,
}

async fn api_edit(headers: HeaderMap, Json(req): Json<EditReq>) -> ApiResult<String> {
    blocking(&headers, move || edit_tests(&req.content, &req.skill, &req.edit)).await
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SideName {
    Before,
    After,
}

#[derive(Deserialize)]
struct Job {
    side: SideName,
    prompt: String,
    times: usize,
}

#[derive(Deserialize)]
struct RunReq {
    repo_root: String,
    skill: String,
    plan: Option<TransactionPlan>,
    /// 省略時は設定画面の `skill_lab` を使う
    model: Option<ModelChoice>,
    jobs: Vec<Job>,
}

async fn api_run(
    State(st): State<Arc<StudioState>>,
    headers: HeaderMap,
    Json(req): Json<RunReq>,
) -> Result<Response, (StatusCode, Json<ApiError>)> {
    let locale = extract_locale(&headers);
    let repo = expect_repo(&st, &headers, &req.repo_root).await?;
    let RunReq { skill, plan, jobs, .. } = req;
    let total = jobs.iter().fold(0usize, |n, j| n.saturating_add(j.times));
    if total == 0 || total > MAX_TRIALS || jobs.iter().any(|j| j.prompt.trim().is_empty()) {
        return Err(err_resp(StatusCode::BAD_REQUEST, format!("1–{MAX_TRIALS} trials")));
    }
    let model = match req.model {
        Some(m) => m,
        None => st.settings.read().await.models.skill_lab.clone(),
    };
    let Json(report) = blocking(&headers, move || build_report(&repo, Some(&skill), plan.as_ref())).await?;
    let lists = [(SideName::Before, report.before), (SideName::After, report.after)]
        .map(|(name, side)| (name, side.map(|s| (s.fingerprint, Arc::new(s.skills)))));
    // 途中で止めても依頼文ごとの回数が偏らないよう、1 回ずつ順に回す
    let rounds = jobs.iter().map(|j| j.times).max().unwrap_or_default();
    let mut trials = Vec::with_capacity(total);
    for round in 0..rounds {
        for j in jobs.iter().filter(|j| round < j.times) {
            let list = lists.iter().find(|(name, _)| *name == j.side).and_then(|(_, l)| l.as_ref());
            let Some((fingerprint, skills)) = list else {
                let msg = tr_loc(
                    locale,
                    "評価を始める前に内容が変わりました。もう一度実行してください",
                    "The content changed before the run started. Run it again",
                );
                return Err(err_resp(StatusCode::CONFLICT, msg));
            };
            trials.push(Trial {
                fingerprint: fingerprint.clone(),
                skills: skills.clone(),
                prompt: j.prompt.trim().to_string(),
            });
        }
    }
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move { run_trials(trials, model, &tx, locale).await });
    Ok(ndjson(rx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn 下書きを当てた結果を返し_ディスクは変えない() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = ".claude/skills/db/SKILL.md";
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        let saved = "---\nname: db\ndescription: old\n---\n";
        std::fs::write(root.join(path), saved).unwrap();
        let st = StudioState::new_for_test(root.clone());
        let edit = json!({ "content": "", "skill": "db", "edit": { "kind": "add", "prompt": "列を追加", "should_trigger": true } });
        let Json(tests) = api_edit(HeaderMap::new(), Json(serde_json::from_value(edit).unwrap())).await.unwrap();

        let changes = vec![
            (path.to_string(), saved.replace("old", "列の追加")),
            (".harness/skill-tests/db.yaml".to_string(), tests),
        ];
        let plan = hc_core::sandbox::build_transaction_plan(&root, "t", "", changes).unwrap();
        let body = |repo: &str, extra: serde_json::Value| {
            let mut v = json!({ "repo_root": repo, "skill": path, "plan": plan });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            v
        };
        let here = root.to_string_lossy().to_string();
        let ask = |v| api_report(State(st.clone()), HeaderMap::new(), Json(serde_json::from_value(v).unwrap()));
        let Json(r) = ask(body(&here, json!({}))).await.unwrap();
        assert!(r.before.unwrap().candidates[0].is_empty());
        assert_eq!(r.after.unwrap().candidates[0][0].name, "db");
        assert_eq!(std::fs::read_to_string(root.join(path)).unwrap(), saved);
        assert!(!root.join(".harness").exists());
        assert_eq!(ask(body("/elsewhere", json!({}))).await.err().unwrap().0, StatusCode::CONFLICT);

        // 多すぎる評価は、モデルを呼ぶ前に断る
        for times in [0, MAX_TRIALS + 1] {
            let v = body(&here, json!({ "jobs": [{ "side": "after", "prompt": "x", "times": times }] }));
            let req = Json(serde_json::from_value(v).unwrap());
            let e = api_run(State(st.clone()), HeaderMap::new(), req).await.err().unwrap();
            assert_eq!(e.0, StatusCode::BAD_REQUEST);
        }
    }
}
