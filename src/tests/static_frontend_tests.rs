//! What a request gets when no route matched it: the frontend, or a JSON 404.
//!
//! These tests build the fallback service directly (no database, no server),
//! which is where the decision between "serve the app" and "report a missing
//! endpoint" is made.

use std::{convert::Infallible, path::PathBuf};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::Response,
    routing::get,
    Router,
};
use tower::ServiceExt;

use crate::routes::normalize_trailing_slashes;
use crate::routes::spa::{is_api_path, spa_fallback};

/// Call a service once and report its status, content type and body.
async fn call<S>(service: &S, uri: &str) -> (StatusCode, String, String)
where
    S: tower::Service<Request<Body>, Response = Response, Error = Infallible> + Clone,
{
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = service.clone().oneshot(request).await.unwrap();

    let status = response.status();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();

    (
        status,
        content_type,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

/// A two-file frontend on disk. The returned directory has to stay alive for as
/// long as the service reading from it.
fn frontend() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<html><body>SPA shell</body></html>",
    )
    .unwrap();
    std::fs::write(dir.path().join("app.js"), "console.log('hi')").unwrap();

    let root = dir.path().to_path_buf();
    let index = root.join("index.html");
    (dir, root, index)
}

#[test]
fn api_paths_are_recognised_by_prefix_and_nothing_else() {
    for path in [
        "/api",
        "/api/",
        "/api/search",
        "/api/search/",
        "/api/nonexistent",
    ] {
        assert!(is_api_path(path), "{path} is an API path");
    }

    // `/api-docs` only shares a prefix with the API, it is not part of it.
    for path in [
        "/",
        "/assets/app.js",
        "/api-docs/openapi.json",
        "/apix",
        "/dashboard",
    ] {
        assert!(!is_api_path(path), "{path} is not an API path");
    }
}

#[tokio::test]
async fn unmatched_api_path_gets_a_json_404_rather_than_the_spa() {
    let (_dir, root, index) = frontend();
    let service = spa_fallback(root, index);

    for uri in ["/api/nonexistent", "/api/nonexistent/", "/api"] {
        let (status, content_type, body) = call(&service, uri).await;

        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{uri} must not be served the app"
        );
        assert!(
            content_type.starts_with("application/json"),
            "{uri} answered {content_type}, so a client would try to parse HTML"
        );

        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["code"], "ROUTE_NOT_FOUND");
        assert_eq!(json["status"], 404);
        assert_eq!(json["error"], format!("No API route matches '{uri}'"));
    }
}

#[tokio::test]
async fn non_api_paths_still_get_the_frontend() {
    let (_dir, root, index) = frontend();
    let service = spa_fallback(root, index);

    // Client-side routes and the shell itself.
    for uri in ["/", "/dashboard/settings"] {
        let (status, content_type, body) = call(&service, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert!(
            content_type.starts_with("text/html"),
            "{uri} answered {content_type}"
        );
        assert!(
            body.contains("SPA shell"),
            "{uri} did not return the app shell"
        );
    }

    // Real files are served from disk, not replaced by the shell.
    let (status, _content_type, body) = call(&service, "/app.js").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "console.log('hi')");
}

#[tokio::test]
async fn a_trailing_slash_reaches_the_same_handler() {
    async fn search() -> &'static str {
        "search results"
    }

    let app = Router::new().nest("/api/search", Router::new().route("/", get(search)));
    let service = normalize_trailing_slashes(app);

    for uri in [
        "/api/search",
        "/api/search/",
        "/api/search/?query=x&limit=1",
    ] {
        let (status, _content_type, body) = call(&service, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(body, "search results", "{uri} did not reach its handler");
    }
}

/// The composition the server builds: routes, then the frontend as the fallback,
/// wrapped so trailing slashes are trimmed before the path is matched.
#[tokio::test]
async fn trimmed_paths_are_routed_and_the_rest_still_gets_the_frontend() {
    async fn search() -> &'static str {
        "search results"
    }

    let (_dir, root, index) = frontend();
    let app = Router::new()
        .nest("/api/search", Router::new().route("/", get(search)))
        .fallback_service(spa_fallback(root, index));
    let service = normalize_trailing_slashes(app);

    // An API route with a trailing slash reaches its handler.
    let (status, _content_type, body) = call(&service, "/api/search/?query=x").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "search results");

    // An API path that matches nothing is still a JSON 404, slash or no slash.
    for uri in ["/api/unknown", "/api/unknown/"] {
        let (status, content_type, body) = call(&service, uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(
            content_type.starts_with("application/json"),
            "{uri}: {content_type}"
        );
        assert!(body.contains("ROUTE_NOT_FOUND"), "{uri}");
    }

    // Client-side routes are unaffected.
    let (status, _content_type, body) = call(&service, "/settings/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("SPA shell"));
}
