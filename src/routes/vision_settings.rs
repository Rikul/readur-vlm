//! `GET`/`PUT /api/settings/vision`: the server-wide vision model (LLM OCR)
//! settings. Admins only; the API key is write-only.

use std::sync::Arc;

use axum::{extract::State, response::Json};
use tracing::{error, info};

use crate::{
    auth::AdminUser,
    errors::ApiError,
    ocr::vision_settings::{UpdateVisionOcrSettings, VisionOcrSettingsResponse},
    utils::outbound::validate_outbound_url_for_config,
    AppState,
};

fn internal(context: &str, e: impl std::fmt::Display) -> ApiError {
    error!("{}: {}", context, e);
    ApiError::InternalServerError { message: context.to_string() }
}

#[utoipa::path(
    get,
    path = "/api/settings/vision",
    tag = "settings",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Vision model settings", body = VisionOcrSettingsResponse),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Admin access required")
    )
)]
pub async fn get_vision_settings(
    _admin: AdminUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<VisionOcrSettingsResponse>, ApiError> {
    let settings = state
        .db
        .get_vision_ocr_settings()
        .await
        .map_err(|e| internal("Failed to load vision model settings", e))?;
    Ok(Json((&settings).into()))
}

#[utoipa::path(
    put,
    path = "/api/settings/vision",
    tag = "settings",
    security(("bearer_auth" = [])),
    request_body = UpdateVisionOcrSettings,
    responses(
        (status = 200, description = "Saved vision model settings", body = VisionOcrSettingsResponse),
        (status = 400, description = "Invalid settings"),
        (status = 401, description = "Unauthorized"),
        (status = 403, description = "Admin access required")
    )
)]
pub async fn update_vision_settings(
    admin: AdminUser,
    State(state): State<Arc<AppState>>,
    Json(update): Json<UpdateVisionOcrSettings>,
) -> Result<Json<VisionOcrSettingsResponse>, ApiError> {
    let stored = state
        .db
        .get_vision_ocr_settings()
        .await
        .map_err(|e| internal("Failed to load vision model settings", e))?;
    let next = stored.apply_update(update).map_err(|message| ApiError::BadRequest { message })?;

    if !next.api_url.is_empty() {
        validate_outbound_url_for_config(&next.api_url)
            .await
            .map_err(|e| ApiError::BadRequest { message: format!("API URL: {}", e) })?;
    }

    let saved = state
        .db
        .save_vision_ocr_settings(&next)
        .await
        .map_err(|e| internal("Failed to save vision model settings", e))?;
    info!(
        "Vision model settings updated by {} (enabled: {}, model '{}')",
        admin.user.username, saved.enabled, saved.model
    );

    // The row is saved either way; a client that cannot be built is logged and
    // leaves OCR on Tesseract.
    if let Err(e) = state.queue_service.apply_llm_ocr_settings(&saved).await {
        error!("{:#}", e);
    }
    Ok(Json((&saved).into()))
}
