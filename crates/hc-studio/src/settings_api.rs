//! ユーザー設定 API（`/api/settings`）。

use crate::server::{ApiResult, err_resp};
use crate::settings::StudioSettings;
use crate::state::StudioState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::Value;
use std::sync::Arc;

pub fn routes() -> Router<Arc<StudioState>> {
    Router::new().route("/api/settings", get(api_get_settings).put(api_put_settings))
}

async fn api_get_settings(State(st): State<Arc<StudioState>>) -> ApiResult<StudioSettings> {
    Ok(Json(st.settings.read().await.clone()))
}

/// 設定全体を受け取って保存する。
/// 不正なモデル ID などは axum 既定の 422（本文がプレーンテキスト）ではなく、
/// UI がそのまま表示できる 400 + `{ error }` で返すため、いったん `Value` で受ける。
async fn api_put_settings(
    State(st): State<Arc<StudioState>>,
    Json(body): Json<Value>,
) -> ApiResult<StudioSettings> {
    let next: StudioSettings =
        serde_json::from_value(body).map_err(|e| err_resp(StatusCode::BAD_REQUEST, e))?;
    st.update_settings(next)
        .await
        .map(Json)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsLocale;
    use crate::state::WsEvent;
    use hc_core::ir::ModelChoice;
    use serde_json::json;

    fn test_state() -> (tempfile::TempDir, Arc<StudioState>) {
        let dir = tempfile::tempdir().unwrap();
        let st = StudioState::new_for_test(dir.path().canonicalize().unwrap());
        (dir, st)
    }

    #[tokio::test]
    async fn get_returns_defaults() {
        let (_dir, st) = test_state();
        let Json(s) = api_get_settings(State(st)).await.unwrap();
        assert_eq!(s, StudioSettings::default());
    }

    #[tokio::test]
    async fn put_updates_state_and_broadcasts() {
        let (_dir, st) = test_state();
        let mut rx = st.ws_tx.subscribe();
        let body = json!({
            "version": 1,
            "locale": "en",
            "models": {
                "exec_lab": "opus",
                "pr_review_deep": "claude-opus-5-5",
                "pr_review_plan": "haiku",
                "doctor_fix": "opus"
            }
        });
        let Json(saved) = api_put_settings(State(st.clone()), Json(body)).await.unwrap();
        assert_eq!(saved.locale, Some(SettingsLocale::En));
        assert_eq!(saved.models.pr_review_deep, ModelChoice::Custom("claude-opus-5-5".into()));
        assert_eq!(saved.models.doctor_fix, ModelChoice::Opus);

        let Json(got) = api_get_settings(State(st.clone())).await.unwrap();
        assert_eq!(got, saved);

        // 他のイベントが先に流れていても SettingsChanged が届くこと
        loop {
            match rx.recv().await.unwrap() {
                WsEvent::SettingsChanged { settings } => {
                    assert_eq!(settings, saved);
                    break;
                }
                _ => continue,
            }
        }
    }

    #[tokio::test]
    async fn put_rejects_unsafe_model_id_with_400() {
        let (_dir, st) = test_state();
        let body = json!({
            "version": 1,
            "locale": null,
            "models": { "exec_lab": "--dangerously-skip-permissions", "pr_review_deep": "sonnet", "pr_review_plan": "sonnet" }
        });
        let err = api_put_settings(State(st.clone()), Json(body)).await.err().unwrap();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        // 失敗時は現在値を変えない
        let Json(got) = api_get_settings(State(st)).await.unwrap();
        assert_eq!(got, StudioSettings::default());
    }
}
