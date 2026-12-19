//! `GET`/`PUT /api/settings/vision`: admin-only vision model settings with a
//! write-only API key, applied to the OCR worker without a restart.

use std::{future::Future, time::Duration};

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use readur::test_utils::TestContext;
use serde_json::{json, Value};
use tower::ServiceExt;

const URL: &str = "http://127.0.0.1:11434/v1";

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
    let token = ctx.auth_helper().login_user(&user.username, &user.password).await;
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

/// Returns once a statement on this test's database is waiting for a lock.
async fn wait_for_lock_wait(ctx: &TestContext) {
    for _ in 0..500 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock')",
        )
        .fetch_one(&ctx.state().db.pool)
        .await
        .unwrap();
        if waiting {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing waited for a lock");
}

/// Runs `held` until it waits on advisory lock 1, starts `overtaking`, and only
/// then releases the lock. Unless the code orders the two, `overtaking`
/// finishes first and `held` finishes last with what it read earlier.
async fn overtake<A: Future, B: Future>(ctx: &TestContext, held: A, overtaking: B) -> (A::Output, B::Output) {
    let mut gate = ctx.state().db.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(1)").execute(&mut *gate).await.unwrap();

    let overtaking = async {
        wait_for_lock_wait(ctx).await;
        overtaking.await
    };
    let release = async {
        wait_for_lock_wait(ctx).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        gate.commit().await.unwrap();
    };
    let (a, b, ()) = tokio::join!(held, overtaking, release);
    (a, b)
}

/// Sends `change` while a save that omits the key is held between its read and its write.
async fn change_during_save_without_key(ctx: &TestContext, token: &str, change: Value) {
    for sql in [
        "CREATE FUNCTION hold_write() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN PERFORM pg_advisory_xact_lock_shared(1); RETURN NEW; END $$",
        "CREATE TRIGGER hold_write BEFORE INSERT ON vision_ocr_settings
         FOR EACH ROW WHEN (NEW.model = 'held') EXECUTE FUNCTION hold_write()",
    ] {
        sqlx::query(sql).execute(&ctx.state().db.pool).await.unwrap();
    }
    let mut without_key = settings(URL, None);
    without_key["model"] = json!("held");

    let (held, changed) =
        overtake(ctx, call(ctx, "PUT", token, Some(without_key)), call(ctx, "PUT", token, Some(change))).await;
    assert_eq!(held.0, StatusCode::OK, "{}", held.1);
    assert_eq!(changed.0, StatusCode::OK, "{}", changed.1);
}

#[tokio::test]
async fn overlapping_first_saves_keep_the_key() {
    let ctx = TestContext::new().await;
    let token = admin_token(&ctx).await;

    // No row exists yet, so a row lock would have nothing to lock.
    change_during_save_without_key(&ctx, &token, settings(URL, Some("sk-first"))).await;

    let stored = ctx.state().db.get_vision_ocr_settings().await.unwrap();
    assert_eq!(stored.api_key.as_deref(), Some("sk-first"));
}

#[tokio::test]
async fn overlapping_save_cannot_restore_a_removed_key() {
    let ctx = TestContext::new().await;
    let token = admin_token(&ctx).await;
    assert_eq!(call(&ctx, "PUT", &token, Some(settings(URL, Some("sk-revoked")))).await.0, StatusCode::OK);

    change_during_save_without_key(&ctx, &token, settings(URL, Some(""))).await;

    assert_eq!(ctx.state().db.get_vision_ocr_settings().await.unwrap().api_key, None);
}

#[tokio::test]
async fn slow_refresh_cannot_overwrite_newer_settings() {
    let ctx = TestContext::new().await;
    let pool = &ctx.state().db.pool;
    // A view in place of the table holds up a read of the old row after its snapshot is taken.
    for sql in [
        "INSERT INTO vision_ocr_settings (id, enabled, api_url, model) VALUES (TRUE, TRUE, 'http://127.0.0.1:11434/v1', 'old')",
        "ALTER TABLE vision_ocr_settings RENAME TO vision_rows",
        "CREATE VIEW vision_ocr_settings AS SELECT * FROM vision_rows
         WHERE CASE WHEN model = 'old' THEN pg_advisory_xact_lock_shared(1)::text IS NOT NULL ELSE TRUE END",
    ] {
        sqlx::query(sql).execute(pool).await.unwrap();
    }

    let queue = &ctx.state().queue_service;
    let newer = async {
        sqlx::query("UPDATE vision_rows SET model = 'new', updated_at = clock_timestamp()").execute(pool).await.unwrap();
        queue.refresh_llm_ocr_settings().await
    };
    let (older, newer) = overtake(&ctx, queue.refresh_llm_ocr_settings(), newer).await;
    older.unwrap();
    newer.unwrap();

    assert_eq!(queue.llm_ocr().current().expect("LLM OCR should be on").model(), "new");
}
