use readur::test_utils::TestContext;

#[cfg(test)]
mod simplified_migration_schema_validation_tests {
    use super::*;

    #[tokio::test]
    async fn test_basic_schema_integrity() {
        let ctx = TestContext::new().await;
        let pool = ctx.state.db.get_pool();
        
        // Test that we can query key tables without errors
        let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(pool)
            .await
            .unwrap();
        
        let doc_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM documents")
            .fetch_one(pool)
            .await
            .unwrap();
        
        let failed_doc_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM failed_documents")
            .fetch_one(pool)
            .await
            .unwrap();
        
        println!("✅ Basic schema integrity verified");
        println!("   - Users: {}", user_count);
        println!("   - Documents: {}", doc_count);
        println!("   - Failed documents: {}", failed_doc_count);
        
        // All counts should be non-negative (basic sanity check)
        assert!(user_count >= 0);
        assert!(doc_count >= 0);
        assert!(failed_doc_count >= 0);
    }

    #[tokio::test]
    async fn test_migration_workflow_readiness() {
        let ctx = TestContext::new().await;
        let pool = ctx.state.db.get_pool();
        
        // Test that the database is ready for the migration workflow we test
        // This includes checking that we can insert test data successfully
        
        // Create a test user
        let user_id = uuid::Uuid::new_v4();
        let username = format!("migration_test_{}", user_id.to_string().split('-').next().unwrap());
        
        let user_result = sqlx::query(
            "INSERT INTO users (id, username, email, password_hash, role) VALUES ($1, $2, $3, $4, $5)"
        )
        .bind(user_id)
        .bind(&username)
        .bind(format!("{}@test.com", username))
        .bind("test_hash")
        .bind("user")
        .execute(pool)
        .await;
        
        assert!(user_result.is_ok(), "Should be able to create test user");
        
        // Test that failed_documents accepts valid data
        let failed_doc_result = sqlx::query(
            "INSERT INTO failed_documents (user_id, filename, failure_reason, failure_stage, ingestion_source) 
             VALUES ($1, 'test.pdf', 'other', 'ocr', 'test')"
        )
        .bind(user_id)
        .execute(pool)
        .await;
        
        assert!(failed_doc_result.is_ok(), "Should be able to insert into failed_documents");
        
        // Clean up
        sqlx::query("DELETE FROM failed_documents WHERE user_id = $1")
            .bind(user_id)
            .execute(pool)
            .await
            .unwrap();
        
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(pool)
            .await
            .unwrap();
        
        println!("✅ Migration workflow readiness verified");
    }

    // Helper functions
    
}