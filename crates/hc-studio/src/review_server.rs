//! PRレビュー診断専用の独立ループバック静的サーバー。
//!
//! 通常の `StudioState`・リポジトリ解決・最近使ったフォルダ履歴 (`recent.json`)・
//! ファイル監視・`/api/*`・`/ws` をいっさい起動せず、`review.html` とそれが参照する
//! 静的アセットだけを `127.0.0.1` 上で読み取り専用配信する。

use crate::server::{get_ui_asset, is_local_request, local_requests};
use anyhow::Result;
use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;

const REVIEW_ENTRY: &str = "review.html";

/// 外部通信・API/WebSocket・埋め込みをブラウザ側でも遮断する厳格な CSP。
const REVIEW_CSP: &str = "default-src 'self'; connect-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Clone)]
struct ReviewServerConfig {
    allowed_assets: Arc<HashSet<String>>,
}

/// `review.html` から `src="/..."` / `href="/..."` として参照される静的アセットと、
/// そこからさらに相対 import される `assets/*.js` のみを抽出する。
fn collect_review_assets(html: &str) -> HashSet<String> {
    let mut allowed = HashSet::new();
    let mut queue = Vec::new();
    for attr in ["src=\"/", "href=\"/"] {
        let mut rest = html;
        while let Some(idx) = rest.find(attr) {
            let after = &rest[idx + attr.len()..];
            let Some(end) = after.find('"') else {
                break;
            };
            let candidate = after[..end].trim();
            if is_safe_review_asset(candidate)
                && get_ui_asset(candidate).is_some()
                && allowed.insert(candidate.to_string())
            {
                queue.push(candidate.to_string());
            }
            rest = &after[end + 1..];
        }
    }

    while let Some(asset) = queue.pop() {
        if !asset.starts_with("assets/") || !asset.ends_with(".js") {
            continue;
        }
        let Some(file) = get_ui_asset(&asset) else {
            continue;
        };
        let Ok(src) = std::str::from_utf8(file.data.as_ref()) else {
            continue;
        };
        for (prefix, quote) in [
            ("from\"./", '"'),
            ("from './", '\''),
            ("import\"./", '"'),
            ("import './", '\''),
        ] {
            let mut rest = src;
            while let Some(idx) = rest.find(prefix) {
                let after = &rest[idx + prefix.len()..];
                let Some(end) = after.find(quote) else {
                    break;
                };
                let rel = after[..end].trim();
                let candidate = format!("assets/{rel}");
                if is_safe_review_asset(&candidate)
                    && get_ui_asset(&candidate).is_some()
                    && allowed.insert(candidate.clone())
                {
                    queue.push(candidate);
                }
                rest = &after[end + 1..];
            }
        }
    }
    allowed
}

fn is_safe_review_asset(path: &str) -> bool {
    if path.is_empty()
        || path.contains("..")
        || path.contains('\\')
        || path == "index.html"
        || path.starts_with("api/")
        || path == "ws"
    {
        return false;
    }
    path == "favicon.png" || path.starts_with("assets/")
}

/// PRレビュー診断専用の独立ルーターを構築する。
/// リポジトリパスや `StudioState` を受け取らず、`/api/*` も `/ws` も公開しない。
pub fn build_review_router() -> Router {
    let allowed_assets = get_ui_asset(REVIEW_ENTRY)
        .and_then(|file| std::str::from_utf8(file.data.as_ref()).ok().map(collect_review_assets))
        .unwrap_or_default();

    let cfg = ReviewServerConfig {
        allowed_assets: Arc::new(allowed_assets),
    };

    Router::new()
        .fallback(serve_review_asset)
        .layer(axum::middleware::from_fn(local_requests))
        .with_state(cfg)
}

pub async fn run_review_server(port: u16, open_browser: bool) -> Result<()> {
    let app = build_review_router();
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr).await?;
    let bound_port = listener.local_addr()?.port();
    let url = format!("http://127.0.0.1:{bound_port}");
    println!("CC Harness Studio — PRレビュー診断 running at {url}");
    println!("Mode: standalone diagnosis only (no repository, no API/WebSocket, no auto-save)");
    if open_browser {
        let _ = open::that(&url);
    }
    axum::serve(listener, app).await?;
    Ok(())
}

fn apply_privacy_headers(resp: &mut Response) {
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(REVIEW_CSP),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
}

async fn serve_review_asset(
    State(cfg): State<ReviewServerConfig>,
    headers: HeaderMap,
    method: Method,
    uri: Uri,
) -> Response {
    if !is_local_request(&headers) {
        let mut resp = StatusCode::FORBIDDEN.into_response();
        apply_privacy_headers(&mut resp);
        return resp;
    }

    if method != Method::GET && method != Method::HEAD {
        let mut resp = StatusCode::METHOD_NOT_ALLOWED.into_response();
        apply_privacy_headers(&mut resp);
        return resp;
    }

    let raw_path = uri.path().trim_start_matches('/');
    let resolved = match raw_path {
        "" | "review" | "review/" | "review.html" => Some(REVIEW_ENTRY),
        p if cfg.allowed_assets.contains(p) => Some(p),
        _ => None,
    };

    let mut resp = match resolved.and_then(|p| get_ui_asset(p).map(|asset| (p, asset))) {
        Some((path, content)) => {
            let body = if method == Method::HEAD {
                axum::body::Body::empty()
            } else {
                axum::body::Body::from(content.data.into_owned())
            };
            let mut r = Response::new(body);
            let content_type = if path.ends_with(".html") {
                "text/html; charset=utf-8".to_string()
            } else {
                mime_guess::from_path(path).first_or_octet_stream().to_string()
            };
            if let Ok(hv) = HeaderValue::from_str(&content_type) {
                r.headers_mut().insert(header::CONTENT_TYPE, hv);
            }
            r
        }
        None => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    };

    apply_privacy_headers(&mut resp);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_config() -> ReviewServerConfig {
        let allowed_assets = get_ui_asset(REVIEW_ENTRY)
            .and_then(|file| {
                std::str::from_utf8(file.data.as_ref())
                    .ok()
                    .map(collect_review_assets)
            })
            .unwrap_or_default();
        ReviewServerConfig {
            allowed_assets: Arc::new(allowed_assets),
        }
    }

    fn local_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:4174"));
        headers
    }

    #[tokio::test]
    async fn review_server_isolates_static_assets_and_blocks_studio_routes() {
        let cfg = build_test_config();
        // ルーター構築自体がリポジトリ・StudioState なしで成功することも確認
        let _router = build_review_router();

        // 1. ルート / で review.html が返り、厳格な CSP と no-store が付く
        let root_resp = serve_review_asset(
            State(cfg.clone()),
            local_headers(),
            Method::GET,
            "/".parse().unwrap(),
        )
        .await;
        assert_eq!(root_resp.status(), StatusCode::OK);
        assert!(
            root_resp
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("connect-src 'none'"))
        );
        assert_eq!(
            root_resp.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store"))
        );
        let root_body = axum::body::to_bytes(root_resp.into_body(), 1024 * 1024)
            .await
            .expect("body");
        let root_html = String::from_utf8_lossy(&root_body);
        assert!(root_html.contains("PRレビュー診断"));

        // 2. review.html が参照するすべての静的アセットが 200 OK で取得できる
        let referenced = collect_review_assets(&root_html);
        assert!(!referenced.is_empty(), "review.html should reference JS/CSS assets");
        for asset_path in &referenced {
            let resp = serve_review_asset(
                State(cfg.clone()),
                local_headers(),
                Method::GET,
                format!("/{asset_path}").parse().unwrap(),
            )
            .await;
            assert_eq!(
                resp.status(),
                StatusCode::OK,
                "expected 200 for /{asset_path}"
            );
        }

        // 3. 通常 Studio の HTML・main バンドル・API・WebSocket はすべて 404 で遮断される
        let mut forbidden = vec![
            "/index.html".to_string(),
            "/api/graph".to_string(),
            "/api/projects".to_string(),
            "/ws".to_string(),
        ];
        if let Some(index_file) = get_ui_asset("index.html") {
            if let Ok(index_html) = std::str::from_utf8(index_file.data.as_ref()) {
                for asset in collect_review_assets(index_html) {
                    if !referenced.contains(&asset) {
                        forbidden.push(format!("/{asset}"));
                    }
                }
            }
        }
        assert!(
            forbidden.len() > 4,
            "index.html should have main-only assets that are excluded from review mode"
        );
        for forbidden_path in &forbidden {
            let resp = serve_review_asset(
                State(cfg.clone()),
                local_headers(),
                Method::GET,
                forbidden_path.parse().unwrap(),
            )
            .await;
            assert_eq!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "expected 404 for {forbidden_path}"
            );
        }

        // 4. GET/HEAD 以外のメソッドは 405
        let post_resp = serve_review_asset(
            State(cfg.clone()),
            local_headers(),
            Method::POST,
            "/".parse().unwrap(),
        )
        .await;
        assert_eq!(post_resp.status(), StatusCode::METHOD_NOT_ALLOWED);

        // 5. ローカル以外の Host / 異なる Origin は 403
        let mut bad_host_headers = HeaderMap::new();
        bad_host_headers.insert(header::HOST, HeaderValue::from_static("example.com"));
        let bad_host = serve_review_asset(
            State(cfg.clone()),
            bad_host_headers,
            Method::GET,
            "/".parse().unwrap(),
        )
        .await;
        assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

        let mut bad_origin_headers = local_headers();
        bad_origin_headers.insert(header::ORIGIN, HeaderValue::from_static("http://evil.example"));
        let bad_origin = serve_review_asset(
            State(cfg),
            bad_origin_headers,
            Method::GET,
            "/".parse().unwrap(),
        )
        .await;
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);
    }
}
