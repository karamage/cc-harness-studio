//! 時間のかかる API の応答を、WebView の無応答タイムアウトで切らせないための中継。
//!
//! WKWebView の `fetch` は、一定時間データを受け取らないと `TypeError: Load failed` で打ち切る。
//! `claude -p` は数分かかることがあるため、処理が長引いたら先に 200 を返し、
//! 終わるまで JSON の前置きとして無視される空白を送り続ける。
//! 本来のステータスは後から変えられないので、最後に `{"status":…,"body":…}` で包んで渡す。

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use futures_util::stream;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::future::Future;
use std::time::Duration;

/// 要求側は「包んだ応答を読める」、応答側は「包んである」ことを示す。
pub(crate) const KEEP_ALIVE_HEADER: HeaderName = HeaderName::from_static("x-hc-keep-alive");
/// 無応答のまま待たせる上限。短い処理の応答は変えない。
pub(crate) const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);

pub(crate) async fn keep_alive(req: Request, next: Next) -> Response {
    if !req.headers().contains_key(KEEP_ALIVE_HEADER) {
        return next.run(req).await;
    }
    relay(next.run(req), KEEP_ALIVE_INTERVAL).await
}

/// 接続が切れると応答ストリームごと `work` も破棄されるため、実行中の `claude` も止まる。
async fn relay<F>(work: F, interval: Duration) -> Response
where
    F: Future<Output = Response> + Send + 'static,
{
    let mut work = Box::pin(work);
    if let Ok(res) = tokio::time::timeout(interval, &mut work).await {
        return res;
    }
    // 接続を開始した時点で応答を始めるため、最初の空白は待たずに送る
    let body = stream::unfold((Some(work), true), move |(work, first)| async move {
        let mut work = work?;
        if first {
            return Some((Ok::<_, Infallible>(Bytes::from_static(b" ")), (Some(work), false)));
        }
        match tokio::time::timeout(interval, &mut work).await {
            Err(_) => Some((Ok(Bytes::from_static(b" ")), (Some(work), false))),
            Ok(res) => Some((Ok(envelope(res).await), (None, false))),
        }
    });
    let mut res = Response::new(Body::from_stream(body));
    let headers = res.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(KEEP_ALIVE_HEADER, HeaderValue::from_static("1"));
    res
}

async fn envelope(res: Response) -> Bytes {
    let status = res.status().as_u16();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap_or_default();
    // JSON 以外（axum の抽出エラーなど）は、画面に出せるようエラー文として渡す
    let body: Value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "error": String::from_utf8_lossy(&bytes) }));
    Bytes::from(json!({ "status": status, "body": body }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const TICK: Duration = Duration::from_millis(20);

    async fn respond_after(delay: Duration) -> Response {
        tokio::time::sleep(delay).await;
        (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "失敗" }))).into_response()
    }

    #[tokio::test]
    async fn quick_response_is_unchanged() {
        let res = relay(respond_after(Duration::ZERO), TICK).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        assert!(!res.headers().contains_key(KEEP_ALIVE_HEADER));
    }

    #[tokio::test]
    async fn slow_response_sends_blanks_then_the_original_status_and_body() {
        let res = relay(respond_after(TICK * 6), TICK).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers().contains_key(KEEP_ALIVE_HEADER));
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        assert!(bytes.starts_with(b"  "), "空白が繰り返し送られていない");
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value, json!({ "status": 400, "body": { "error": "失敗" } }));
    }

    #[tokio::test]
    async fn dropping_the_response_cancels_the_work() {
        struct OnDrop(Arc<AtomicBool>);
        impl Drop for OnDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = OnDrop(dropped.clone());
        let res = relay(
            async move {
                let _guard = guard;
                respond_after(Duration::from_secs(60)).await
            },
            TICK,
        )
        .await;
        assert!(!dropped.load(Ordering::SeqCst));
        drop(res);
        assert!(dropped.load(Ordering::SeqCst));
    }
}
