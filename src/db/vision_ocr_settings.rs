//! The single row of `vision_ocr_settings`: server-wide vision-LLM OCR settings.

use anyhow::Result;
use sqlx::Row;

use super::sanitize::ToDb;
use super::Database;
use crate::ocr::vision_settings::{UpdateVisionOcrSettings, VisionOcrSettings};

/// Advisory lock held from reading the settings to committing their update.
/// `FOR UPDATE` would not do: there is no row to lock until the first save.
const UPDATE_LOCK: i64 = 7_901_000_002;

const COLUMNS: &str =
    "enabled, api_url, model, api_key, timeout_seconds, max_concurrent_requests, file_types, prompt, updated_at";

fn from_row(row: &sqlx::postgres::PgRow) -> VisionOcrSettings {
    VisionOcrSettings {
        enabled: row.get("enabled"),
        api_url: row.get("api_url"),
        model: row.get("model"),
        api_key: row.get("api_key"),
        timeout_seconds: row.get("timeout_seconds"),
        max_concurrent_requests: row.get("max_concurrent_requests"),
        file_types: row.get("file_types"),
        prompt: row.get("prompt"),
        updated_at: Some(row.get("updated_at")),
    }
}

async fn fetch(executor: impl sqlx::PgExecutor<'_>) -> Result<VisionOcrSettings> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM vision_ocr_settings WHERE id"))
        .fetch_optional(executor)
        .await?;
    Ok(row.as_ref().map(from_row).unwrap_or_default())
}

impl Database {
    /// The stored settings, or the defaults (disabled) when none were saved.
    pub async fn get_vision_ocr_settings(&self) -> Result<VisionOcrSettings> {
        fetch(&self.pool).await
    }

    /// Merge `update` over the stored settings and save it, one update at a
    /// time across replicas. The inner error says why the update was refused.
    pub async fn update_vision_ocr_settings(
        &self,
        update: UpdateVisionOcrSettings,
    ) -> Result<Result<VisionOcrSettings, String>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(UPDATE_LOCK).execute(&mut *tx).await?;
        let s = match fetch(&mut *tx).await?.apply_update(update) {
            Ok(merged) => merged,
            Err(refused) => return Ok(Err(refused)),
        };
        let row = sqlx::query(&format!(
            "INSERT INTO vision_ocr_settings (id, enabled, api_url, model, api_key, timeout_seconds,
                 max_concurrent_requests, file_types, prompt, updated_at)
             VALUES (TRUE, $1, $2, $3, $4, $5, $6, $7, $8, NOW())
             ON CONFLICT (id) DO UPDATE SET
                 enabled = EXCLUDED.enabled,
                 api_url = EXCLUDED.api_url,
                 model = EXCLUDED.model,
                 api_key = EXCLUDED.api_key,
                 timeout_seconds = EXCLUDED.timeout_seconds,
                 max_concurrent_requests = EXCLUDED.max_concurrent_requests,
                 file_types = EXCLUDED.file_types,
                 prompt = EXCLUDED.prompt,
                 updated_at = NOW()
             RETURNING {COLUMNS}"
        ))
        .bind(s.enabled)
        .bind(s.api_url.for_db())
        .bind(s.model.for_db())
        .bind(s.api_key.for_db())
        .bind(s.timeout_seconds)
        .bind(s.max_concurrent_requests)
        .bind(s.file_types.for_db())
        .bind(s.prompt.for_db())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Ok(from_row(&row)))
    }
}
