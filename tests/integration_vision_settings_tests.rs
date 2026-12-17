//! `GET`/`PUT /api/settings/vision`: admin-only vision model settings with a
//! write-only API key, applied to the OCR worker without a restart.

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use readur::test_utils::TestContext;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(ctx: &TestContext, method: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri("/api/settings/vision")
        .header("Authorization", format!("Bearer {}", token));
    let body = match body {
        Some(b) => {
            builder = builder.header("Content-Type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let response = ctx.app.clone().oneshot(builder.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn admin_token(ctx: &TestContext) -> String {
    let admin = ctx.auth_helper().create_admin_user().await;
    ctx.auth_helper().login_user(&admin.username, &admin.password).await
}

fn settings(api_url: &str, api_key: Option<&str>) -> Value {
    let mut body = json!({
        "enabled": true,
        "api_url": api_url,
        "model": "qwen2.5vl:7b",
        "timeout_seconds": 90,
        "max_concurrent_requests": 3,
        "file_types": "images",
        "prompt": null,
    });
    if let Some(key) = api_key {
        body["api_key"] = json!(key);
    }
    body
}

#[tokio::test]
async fn defaults_are_disabled() {
    let ctx = TestContext::new().await;
    let token = admin_token(&ctx).await;
    let (status, body) = call(&ctx, "GET", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["enabled"], false);
    assert_eq!(body["api_key_set"], false);
    assert_eq!(body["file_types"], "all");
    assert!(body["default_prompt"].as_str().is_some_and(|p| !p.is_empty()));
    assert!(ctx.state().queue_service.llm_ocr().current().is_none());
}

#[tokio::test]
async fn non_admins_are_refused() {
    let ctx = TestContext::new().await;
    let user = ctx.auth_helper().create_test_user().await;
    let token = ctx.auth_helper().login_user(&user.username, "password123").await;
    assert_eq!(call(&ctx, "GET", &token, None).await.0, StatusCode::FORBIDDEN);
    let (status, _) = call(&ctx, "PUT", &token, Some(settings("http://127.0.0.1:11434/v1", None))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn saving_applies_to_the_worker_and_hides_the_key() {
    let ctx = TestContext::new().await;
    let token = admin_token(&ctx).await;

    let (status, body) = call(&ctx, "PUT", &token, Some(settings("http://127.0.0.1:11434/v1", Some("sk-secret")))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["api_key_set"], true);
    assert_eq!(body["timeout_seconds"], 90);
    assert!(!body.to_string().contains("sk-secret"));
    let client = ctx.state().queue_service.llm_ocr().current().expect("LLM OCR should be on");
    assert_eq!(client.model(), "qwen2.5vl:7b");
    assert!(client.handles("image/png"));
    assert!(!client.handles("application/pdf"));

    // Omitting the key keeps it for the same URL.
    let (status, body) = call(&ctx, "PUT", &token, Some(settings("http://127.0.0.1:11434/v1/", None))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["api_key_set"], true);
    let stored = ctx.state().db.get_vision_ocr_settings().await.unwrap();
    assert_eq!(stored.api_key.as_deref(), Some("sk-secret"));

    // ...but not for another server.
    let (status, _) = call(&ctx, "PUT", &token, Some(settings("http://127.0.0.2:11434/v1", None))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Turning it off disables the worker's client.
    let mut off = settings("http://127.0.0.1:11434/v1", None);
    off["enabled"] = json!(false);
    let (status, body) = call(&ctx, "PUT", &token, Some(off)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(ctx.state().queue_service.llm_ocr().current().is_none());
}

#[tokio::test]
async fn invalid_settings_are_rejected() {
    let ctx = TestContext::new().await;
    let token = admin_token(&ctx).await;

    let mut no_model = settings("http://127.0.0.1:11434/v1", None);
    no_model["model"] = json!("");
    let (status, body) = call(&ctx, "PUT", &token, Some(no_model)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().is_some_and(|e| e.contains("model")), "{body}");

    let (status, _) = call(&ctx, "PUT", &token, Some(settings("ftp://127.0.0.1/v1", None))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Cloud metadata addresses are refused like for other configured servers.
    let (status, _) = call(&ctx, "PUT", &token, Some(settings("http://169.254.169.254/v1", None))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    assert!(!ctx.state().db.get_vision_ocr_settings().await.unwrap().enabled);
}
