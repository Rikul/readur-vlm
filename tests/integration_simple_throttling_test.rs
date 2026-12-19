/*!
 * The OCR worker under a backlog larger than its concurrency limit: it must not
 * claim more jobs than it can run, and every document must end up with its own
 * text (an exhausted DB pool used to leave documents completed but empty).
 */

use std::sync::Arc;
use std::time::Duration;
use sqlx::postgres::PgPoolOptions;
use tempfile::TempDir;
use uuid::Uuid;

use readur::{
    db::Database,
    ocr::queue::OcrQueueService,
    services::file_service::FileService,
    storage::{factory::create_storage_backend, StorageConfig},
};

const MAX_CONCURRENT_JOBS: usize = 15;
const DOCUMENTS: usize = 50;
const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

/// Text files are processed in microseconds, so hold each job briefly as it
/// completes, and record how many jobs were claimed at the same time. A job completes
/// by updating its document, which deletes the queue row, so that is where it is held.
const OBSERVE_CONCURRENCY_SQL: &str = r#"
CREATE TABLE observed_concurrency (running BIGINT NOT NULL);

CREATE FUNCTION record_claim() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO observed_concurrency SELECT COUNT(*) FROM ocr_queue WHERE status = 'processing';
    RETURN NULL;
END $$;
CREATE TRIGGER record_claim AFTER UPDATE ON ocr_queue
    FOR EACH ROW WHEN (OLD.status = 'pending' AND NEW.status = 'processing')
    EXECUTE FUNCTION record_claim();
CREATE FUNCTION hold_job() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_sleep(0.2);
    RETURN NEW;
END $$;
CREATE TRIGGER hold_job BEFORE UPDATE ON documents
    FOR EACH ROW WHEN (NEW.ocr_status = 'completed')
    EXECUTE FUNCTION hold_job();
"#;
#[tokio::test]
async fn test_throttling_with_50_documents() {
    let test_db = readur::test_db::TestDatabase::from_template().await;
    let url = test_db.url().to_string();
    let pool = PgPoolOptions::new().max_connections(20).connect(&url).await.unwrap();
    // The triggers only exist in this test's own database.
    sqlx::raw_sql(OBSERVE_CONCURRENCY_SQL).execute(&pool).await.unwrap();
    let dir = TempDir::new().unwrap();
    let upload_path = dir.path().to_string_lossy().to_string();
    let storage = create_storage_backend(StorageConfig::Local { upload_path: upload_path.clone() })
        .await
        .unwrap();
    let queue = Arc::new(OcrQueueService::new(
        Database::new(&url).await.unwrap(),
        pool.clone(),
        MAX_CONCURRENT_JOBS,
        Arc::new(FileService::with_storage(upload_path, storage)),
        100,
        100,
        300,
    ));
    let user_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, email, password_hash, role) VALUES ($1, 'throttle', 'throttle@example.com', 'test_hash', 'user')")
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
    let mut expected = Vec::new();
    for i in 0..DOCUMENTS {
        let id = Uuid::new_v4();
        let text = format!("Throttle test document number {i} has the unique marker {id}");
        let path = dir.path().join(format!("{id}.txt"));
        std::fs::write(&path, &text).unwrap();

        sqlx::query(
            "INSERT INTO documents (id, filename, original_filename, file_path, file_size, mime_type, user_id, ocr_status)
             VALUES ($1, $2, $2, $3, $4, 'text/plain', $5, 'pending')",
        )
        .bind(id)
        .bind(format!("throttle_{i}.txt"))
        .bind(path.to_string_lossy().as_ref())
        .bind(text.len() as i64)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap();
        queue.enqueue_document(id, 10 - (i % 5) as i32, text.len() as i64).await.unwrap();
        expected.push((id, text));
    }

    // start_worker holds the semaphore and the throttler; process_item alone has neither.
    let worker = tokio::spawn(queue.clone().start_worker());
    let drained = tokio::time::timeout(DRAIN_TIMEOUT, async {
        loop {
            let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ocr_queue WHERE status IN ('pending', 'processing')")
                .fetch_one(&pool)
                .await
                .unwrap();
            if left == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    worker.abort();
    drained.expect("the worker did not drain the queue");

    for (id, text) in expected {
        let (status, ocr_text): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT ocr_status, ocr_text FROM documents WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status.as_deref(), Some("completed"), "document {id}");
        assert_eq!(ocr_text.as_deref(), Some(text.as_str()), "document {id} has the wrong text");
    }

    let peak: i64 = sqlx::query_scalar("SELECT MAX(running) FROM observed_concurrency")
        .fetch_one(&pool)
        .await
        .unwrap();
    // The worker claims one job ahead while it waits for a free permit, so a serial
    // worker peaks at 2 and a working one at the limit + 1.
    assert!(
        peak > 2 && peak <= MAX_CONCURRENT_JOBS as i64 + 1,
        "{peak} jobs were claimed at once with a limit of {MAX_CONCURRENT_JOBS}"
    );
}
