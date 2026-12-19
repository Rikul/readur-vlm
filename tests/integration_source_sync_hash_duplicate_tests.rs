use anyhow::Result;
use chrono::Utc;
use std::sync::Arc;
use uuid::Uuid;
use sha2::{Sha256, Digest};

use readur::{
    AppState,
    db::Database,
    models::Document,
    test_helpers::create_test_config_with_db,
};

// Helper function to calculate file hash
fn calculate_file_hash(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let result = hasher.finalize();
    format!("{:x}", result)
}

// Helper function to create test document
fn create_test_document(user_id: Uuid, filename: &str, file_hash: String) -> Document {
    Document {
        id: Uuid::new_v4(),
        filename: filename.to_string(),
        original_filename: filename.to_string(),
        file_path: format!("/tmp/{}", filename),
        file_size: 1024,
        mime_type: "application/pdf".to_string(),
        content: None,
        ocr_text: None,
        ocr_confidence: None,
        ocr_word_count: None,
        ocr_processing_time_ms: None,
        ocr_status: Some("pending".to_string()),
        ocr_error: None,
        ocr_completed_at: None,
        ocr_retry_count: None,
        ocr_failure_reason: None,
        tags: Vec::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        user_id,
        file_hash: Some(file_hash),
        original_created_at: None,
        original_modified_at: None,
        source_path: None,
        source_type: None,
        source_id: None,
        file_permissions: None,
        file_owner: None,
        file_group: None,
        source_metadata: None,
    }
}

// Helper function to create a test user with unique identifier
async fn create_test_user(db: &Database, username: &str) -> Result<Uuid> {
    use readur::models::{CreateUser, UserRole};
    let unique_suffix = Uuid::new_v4().simple();
    let user = CreateUser {
        username: format!("{}_{}", username, unique_suffix),
        email: format!("{}_{}@example.com", username, unique_suffix),
        password: "password123".to_string(),
        role: Some(UserRole::User),
    };
    let created_user = db.create_user(user).await?;
    Ok(created_user.id)
}

async fn create_test_app_state() -> Result<Arc<AppState>> {
    let database_url = readur::test_db::TestDatabase::from_template().await.url().to_string();

    let mut config = create_test_config_with_db(&database_url);
    config.server_address = "127.0.0.1:8000".to_string();
    config.jwt_secret = "test-secret".to_string();
    config.upload_path = "./test-uploads".to_string();
    config.watch_folder = "./test-watch".to_string();
    let db = Database::new(&config.database_url).await?;
    
    // Create file service
    let storage_config = readur::storage::StorageConfig::Local { upload_path: config.upload_path.clone() };
    let storage_backend = readur::storage::factory::create_storage_backend(storage_config).await?;
    let file_service = std::sync::Arc::new(readur::services::file_service::FileService::with_storage(config.upload_path.clone(), storage_backend));
    
    let queue_service = std::sync::Arc::new(
        readur::ocr::queue::OcrQueueService::new(db.clone(), db.get_pool().clone(), 1, file_service.clone(), 100, 100, 300)
    );
    
    Ok(Arc::new(AppState {
        db: db.clone(),
        config,
        file_service,
        webdav_scheduler: None,
        source_scheduler: None,
        queue_service,
        oidc_client: None,
        sync_progress_tracker: std::sync::Arc::new(readur::services::sync_progress_tracker::SyncProgressTracker::new()),
        user_watch_service: None,
        webdav_metrics_collector: None,
        rate_limiters: readur::rate_limit::RateLimiters::new(),
    }))
}

#[tokio::test]
async fn test_source_sync_hash_calculation_consistency() -> Result<()> {
    let test_content = b"Test content for hash consistency in source sync";
    
    // Calculate hash multiple times
    let hash1 = calculate_file_hash(test_content);
    let hash2 = calculate_file_hash(test_content);
    let hash3 = calculate_file_hash(test_content);
    
    // All hashes should be identical
    assert_eq!(hash1, hash2);
    assert_eq!(hash2, hash3);
    
    // Hash should be 64 characters (SHA256 hex)
    assert_eq!(hash1.len(), 64);
    
    // Should be valid hex
    assert!(hash1.chars().all(|c| c.is_ascii_hexdigit()));

    Ok(())
}

#[tokio::test]
async fn test_source_sync_duplicate_detection_performance() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Create multiple documents with different hashes
    let mut created_hashes = Vec::new();
    
    for i in 0..10 {
        let content = format!("Test content number {}", i);
        let hash = calculate_file_hash(content.as_bytes());
        created_hashes.push(hash.clone());
        
        let doc = create_test_document(user_id, &format!("test{}.pdf", i), hash);
        state.db.create_document(doc).await?;
    }
    
    // Test lookup performance - should be fast even with multiple documents
    let start = std::time::Instant::now();
    
    for hash in &created_hashes {
        let result = state.db.get_document_by_user_and_hash(user_id, hash).await?;
        assert!(result.is_some(), "Should find document with hash: {}", hash);
    }
    
    let duration = start.elapsed();
    assert!(duration.as_millis() < 1000, "Hash lookups should be fast: {:?}", duration);

    Ok(())
}

#[tokio::test]
async fn test_source_sync_file_modification_detection() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Original content
    let original_content = b"Original file content";
    let original_hash = calculate_file_hash(original_content);
    
    // Modified content (same file, different content)
    let modified_content = b"Modified file content";
    let modified_hash = calculate_file_hash(modified_content);
    
    // Create document with original content
    let original_doc = create_test_document(user_id, "test.pdf", original_hash.clone());
    state.db.create_document(original_doc).await?;
    
    // Check original content is found
    let original_check = state.db.get_document_by_user_and_hash(user_id, &original_hash).await?;
    assert!(original_check.is_some(), "Should find document with original hash");
    
    // Check modified content is not found (different hash)
    let modified_check = state.db.get_document_by_user_and_hash(user_id, &modified_hash).await?;
    assert!(modified_check.is_none(), "Should not find document with modified hash");
    
    // Verify hashes are actually different
    assert_ne!(original_hash, modified_hash, "Original and modified content should have different hashes");

    Ok(())
}

#[tokio::test]
async fn test_source_sync_edge_case_empty_files() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Empty file content
    let empty_content = b"";
    let empty_hash = calculate_file_hash(empty_content);
    
    // Create document with empty content
    let empty_doc = create_test_document(user_id, "empty.pdf", empty_hash.clone());
    state.db.create_document(empty_doc).await?;
    
    // Check empty file is found
    let empty_check = state.db.get_document_by_user_and_hash(user_id, &empty_hash).await?;
    assert!(empty_check.is_some(), "Should find document with empty content hash");
    
    // Verify empty hash is the known SHA256 empty string hash
    assert_eq!(empty_hash, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");

    Ok(())
}

#[tokio::test]
async fn test_source_sync_large_file_hash_consistency() -> Result<()> {
    // Simulate large file content
    let large_content = vec![b'A'; 10_000_000]; // 10MB of 'A' characters
    
    // Calculate hash
    let hash = calculate_file_hash(&large_content);
    
    // Hash should still be 64 characters
    assert_eq!(hash.len(), 64);
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    
    // Calculate same hash again to ensure consistency
    let hash2 = calculate_file_hash(&large_content);
    assert_eq!(hash, hash2);

    Ok(())
}

#[tokio::test]
async fn test_source_sync_binary_file_handling() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Binary content (PDF header + some binary data)
    let mut binary_content = b"%PDF-1.4\n".to_vec();
    binary_content.extend_from_slice(&[0u8, 1u8, 2u8, 3u8, 255u8, 254u8, 253u8]);
    
    let binary_hash = calculate_file_hash(&binary_content);
    
    // Create document with binary content
    let binary_doc = create_test_document(user_id, "binary.pdf", binary_hash.clone());
    state.db.create_document(binary_doc).await?;
    
    // Check binary file is found
    let binary_check = state.db.get_document_by_user_and_hash(user_id, &binary_hash).await?;
    assert!(binary_check.is_some(), "Should find document with binary content hash");

    Ok(())
}

#[tokio::test]
async fn test_source_sync_unicode_filename_handling() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Unicode content and filename
    let unicode_content = "Test content with unicode: 测试内容 🚀 café".as_bytes();
    let unicode_hash = calculate_file_hash(unicode_content);
    
    // Create document with unicode filename
    let unicode_doc = create_test_document(user_id, "测试文档🚀.pdf", unicode_hash.clone());
    state.db.create_document(unicode_doc).await?;
    
    // Check unicode file is found
    let unicode_check = state.db.get_document_by_user_and_hash(user_id, &unicode_hash).await?;
    assert!(unicode_check.is_some(), "Should find document with unicode content hash");
    
    let found_doc = unicode_check.unwrap();
    assert_eq!(found_doc.filename, "测试文档🚀.pdf");

    Ok(())
}

#[tokio::test]
async fn test_source_sync_concurrent_hash_operations() -> Result<()> {
    let state = create_test_app_state().await?;
    let user_id = create_test_user(&state.db, "source_sync_test").await?;
    
    // Create multiple concurrent hash lookup operations
    let mut handles = Vec::new();
    
    for i in 0..20 {
        let state_clone = state.clone();
        let hash = format!("{}test_hash_concurrent_{}", "a".repeat(40), i);
        
        let handle = tokio::spawn(async move {
            state_clone.db.get_document_by_user_and_hash(user_id, &hash).await
        });
        
        handles.push(handle);
    }
    
    // Wait for all concurrent operations
    let mut results = Vec::new();
    for handle in handles {
        let result = handle.await??;
        results.push(result);
    }
    
    // All should return None (no documents exist with these hashes)
    for (i, result) in results.iter().enumerate() {
        assert!(result.is_none(), "Concurrent operation {} should return None", i);
    }

    Ok(())
}
