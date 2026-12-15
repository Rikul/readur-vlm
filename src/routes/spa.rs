//! Everything the router does not handle itself: static files, the SPA shell,
//! and the answer an unmatched API path gets.
//!
//! The frontend is a single-page app, so a path that matches no route has to
//! answer with `index.html` and let client-side routing take over. API paths are
//! the exception. A client asking for an endpoint that does not exist is talking
//! to an API, not to the app: it has to receive a 404 it can parse, never an
//! HTML document served with a 200.

use std::{convert::Infallible, path::PathBuf};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::{IntoResponse, Json, Response},
};
use serde_json::json;
use tower::Service;
use tower_http::services::{ServeDir, ServeFile};

/// Whether `path` belongs to the HTTP API.
///
/// Only `/api` and its children qualify. A neighbouring path that merely shares
/// the prefix, such as `/api-docs/openapi.json`, is not an API path.
pub fn is_api_path(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

/// The JSON body for an API path that matched no route.
pub fn api_not_found(path: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "error": format!("No API route matches '{path}'"),
            "code": "ROUTE_NOT_FOUND",
            "status": StatusCode::NOT_FOUND.as_u16(),
        })),
    )
        .into_response()
}

/// The fallback service for the finished application.
///
/// Requests reach `ServeDir` (with `index.html` as its own fallback) unless the
/// path is an API path, which is answered with [`api_not_found`] instead.
///
/// `Future: Send` is spelled out because `Router::fallback_service` requires it
/// of the future while an `impl Trait` return hides the concrete one.
pub fn spa_fallback(
    static_dir: PathBuf,
    index_file: PathBuf,
) -> impl Service<Request<Body>, Response = Response, Error = Infallible, Future: Send>
       + Clone
       + Send
       + Sync
       + 'static {
    let files = ServeDir::new(static_dir)
        .precompressed_gzip()
        .precompressed_br()
        .fallback(ServeFile::new(index_file));

    tower::service_fn(move |req: Request<Body>| {
        let mut files = files.clone();
        async move {
            let path = req.uri().path().to_owned();
            if is_api_path(&path) {
                Ok(api_not_found(&path))
            } else {
                // `ServeDir` answers with its own body type; `IntoResponse`
                // (the conversion the router itself would apply) makes the two
                // arms one type.
                files.call(req).await.map(IntoResponse::into_response)
            }
        }
    })
}
