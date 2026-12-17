//! Vision model (LLM OCR) settings for the OCR queue.
//!
//! The worker's `EnhancedOcrService` reads the client from `llm_ocr` when each
//! document starts. Saving the settings through the API applies them at once
//! ([`OcrQueueService::apply_llm_ocr_settings`]); the worker also re-reads the
//! row every [`REFRESH_INTERVAL`] so a change saved on another replica is
//! picked up. `llm_ocr_applied` holds the `updated_at` last applied
//! (`Some(None)` for never-saved defaults, `None` before the first load), so
//! the client, with its concurrency slots and circuit breaker, is only rebuilt
//! when the settings actually change.

use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use tokio::time::{sleep, Duration};
use tracing::{error, warn};

use super::OcrQueueService;
use crate::ocr::vision_settings::VisionOcrSettings;

const REFRESH_INTERVAL: Duration = Duration::from_secs(30);

impl OcrQueueService {
    /// The handle the worker reads the LLM client from.
    pub fn llm_ocr(&self) -> &crate::ocr::llm::LlmOcrHandle {
        &self.llm_ocr
    }

    /// Load the vision model settings and use them if they changed since the
    /// last load.
    pub async fn refresh_llm_ocr_settings(&self) -> Result<()> {
        let settings = self.db.get_vision_ocr_settings().await?;
        let mut applied = self.llm_ocr_applied.lock().await;
        if applied.as_ref() == Some(&settings.updated_at) {
            return Ok(());
        }
        self.apply_llm_ocr_locked(&settings, &mut applied)
    }

    /// Use settings this process just saved.
    pub async fn apply_llm_ocr_settings(&self, settings: &VisionOcrSettings) -> Result<()> {
        let mut applied = self.llm_ocr_applied.lock().await;
        self.apply_llm_ocr_locked(settings, &mut applied)
    }

    fn apply_llm_ocr_locked(
        &self,
        settings: &VisionOcrSettings,
        applied: &mut Option<Option<DateTime<Utc>>>,
    ) -> Result<()> {
        // Record the version even when the client cannot be built, so a bad
        // row is reported once rather than on every refresh.
        *applied = Some(settings.updated_at);
        if let Err(e) = self.llm_ocr.apply(settings.to_llm_config()) {
            self.llm_ocr.replace(None);
            return Err(e.context("LLM OCR disabled, using Tesseract only"));
        }
        Ok(())
    }

    /// Load the settings now, then keep re-reading them in the background.
    pub(super) async fn start_llm_ocr_settings_refresh(self: &Arc<Self>) {
        if let Err(e) = self.refresh_llm_ocr_settings().await {
            error!("Failed to load vision model settings: {:#}", e);
        }
        let queue = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                sleep(REFRESH_INTERVAL).await;
                if let Err(e) = queue.refresh_llm_ocr_settings().await {
                    warn!("Failed to refresh vision model settings: {:#}", e);
                }
            }
        });
    }
}
