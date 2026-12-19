//! Server-wide settings for vision-LLM OCR, edited by admins under
//! Settings > Vision model and stored in `vision_ocr_settings`.
//!
//! The API key is write-only: responses only say whether one is stored, and an
//! update that omits it keeps the stored key, but only while the API URL is
//! unchanged, so a stored key cannot be redirected to another server.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::llm::{
    LlmOcrConfig, LlmOcrFileTypes, DEFAULT_LLM_OCR_MAX_CONCURRENT_REQUESTS, DEFAULT_LLM_OCR_PROMPT,
    DEFAULT_LLM_OCR_TIMEOUT_SECONDS,
};
use crate::models::normalize_endpoint_for_comparison;

pub const MAX_TIMEOUT_SECONDS: i32 = 3600;
pub const MAX_CONCURRENT_REQUESTS: i32 = 32;
const MAX_TEXT_LEN: usize = 2048;
const MAX_PROMPT_LEN: usize = 10_000;

/// The stored settings.
#[derive(Clone, PartialEq, Eq)]
pub struct VisionOcrSettings {
    pub enabled: bool,
    pub api_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub timeout_seconds: i32,
    pub max_concurrent_requests: i32,
    /// `all` or `images`, see [`LlmOcrFileTypes`].
    pub file_types: String,
    /// `None` uses [`DEFAULT_LLM_OCR_PROMPT`].
    pub prompt: Option<String>,
    /// When the row was last saved; `None` for defaults that were never saved.
    pub updated_at: Option<DateTime<Utc>>,
}

impl std::fmt::Debug for VisionOcrSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VisionOcrSettings")
            .field("enabled", &self.enabled)
            .field("api_url", &self.api_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "***"))
            .field("timeout_seconds", &self.timeout_seconds)
            .field("max_concurrent_requests", &self.max_concurrent_requests)
            .field("file_types", &self.file_types)
            .field("prompt", &self.prompt)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl Default for VisionOcrSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            api_url: String::new(),
            model: String::new(),
            api_key: None,
            timeout_seconds: DEFAULT_LLM_OCR_TIMEOUT_SECONDS as i32,
            max_concurrent_requests: DEFAULT_LLM_OCR_MAX_CONCURRENT_REQUESTS as i32,
            file_types: LlmOcrFileTypes::default().as_str().to_string(),
            prompt: None,
            updated_at: None,
        }
    }
}

impl VisionOcrSettings {
    /// The client configuration, or `None` when LLM OCR is off or the stored
    /// row is incomplete (then documents use Tesseract only).
    pub fn to_llm_config(&self) -> Option<LlmOcrConfig> {
        if !self.enabled || self.api_url.trim().is_empty() || self.model.trim().is_empty() {
            return None;
        }
        Some(LlmOcrConfig {
            api_url: self.api_url.clone(),
            model: self.model.clone(),
            api_key: self.api_key.clone().filter(|k| !k.is_empty()),
            timeout_seconds: self.timeout_seconds.max(1) as u64,
            max_concurrent_requests: self.max_concurrent_requests.max(1) as usize,
            file_types: LlmOcrFileTypes::parse(&self.file_types).unwrap_or_default(),
            prompt: self.prompt.clone().unwrap_or_else(|| DEFAULT_LLM_OCR_PROMPT.to_string()),
        })
    }

    /// Validate `update` and merge it over these (stored) settings.
    pub fn apply_update(&self, update: UpdateVisionOcrSettings) -> Result<Self, String> {
        let api_url = update.api_url.trim().to_string();
        let model = update.model.trim().to_string();
        if api_url.len() > MAX_TEXT_LEN || model.len() > MAX_TEXT_LEN {
            return Err(format!("API URL and model must be at most {MAX_TEXT_LEN} characters"));
        }
        if !api_url.is_empty() {
            let parsed = url::Url::parse(&api_url).map_err(|_| "API URL is not a valid URL".to_string())?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err("API URL must start with http:// or https://".to_string());
            }
        }
        if update.enabled && api_url.is_empty() {
            return Err("Enter the API URL to turn on vision model OCR".to_string());
        }
        if update.enabled && model.is_empty() {
            return Err("Enter the model to turn on vision model OCR".to_string());
        }
        if !(1..=MAX_TIMEOUT_SECONDS).contains(&update.timeout_seconds) {
            return Err(format!("Timeout must be from 1 to {MAX_TIMEOUT_SECONDS} seconds"));
        }
        if !(1..=MAX_CONCURRENT_REQUESTS).contains(&update.max_concurrent_requests) {
            return Err(format!("Concurrent requests must be from 1 to {MAX_CONCURRENT_REQUESTS}"));
        }
        let file_types = LlmOcrFileTypes::parse(&update.file_types)
            .ok_or_else(|| "File types must be 'all' or 'images'".to_string())?;
        let prompt = update.prompt.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        if prompt.as_ref().is_some_and(|p| p.len() > MAX_PROMPT_LEN) {
            return Err(format!("Prompt must be at most {MAX_PROMPT_LEN} characters"));
        }

        let api_key = match update.api_key {
            Some(key) if !key.trim().is_empty() => {
                if key.len() > MAX_TEXT_LEN {
                    return Err(format!("API key must be at most {MAX_TEXT_LEN} characters"));
                }
                Some(key.trim().to_string())
            }
            // An empty key clears the stored one.
            Some(_) => None,
            None => match &self.api_key {
                Some(_)
                    if normalize_endpoint_for_comparison(&api_url)
                        != normalize_endpoint_for_comparison(&self.api_url) =>
                {
                    return Err("Re-enter the API key when changing the API URL".to_string());
                }
                stored => stored.clone(),
            },
        };

        Ok(Self {
            enabled: update.enabled,
            api_url,
            model,
            api_key,
            timeout_seconds: update.timeout_seconds,
            max_concurrent_requests: update.max_concurrent_requests,
            file_types: file_types.as_str().to_string(),
            prompt,
            updated_at: self.updated_at,
        })
    }
}

/// `GET /api/settings/vision`. The API key itself is never returned.
#[derive(Debug, Serialize, utoipa::ToSchema, TS)]
#[ts(export)]
pub struct VisionOcrSettingsResponse {
    pub enabled: bool,
    pub api_url: String,
    pub model: String,
    pub api_key_set: bool,
    pub timeout_seconds: i32,
    pub max_concurrent_requests: i32,
    /// `all` (images and PDFs) or `images`.
    pub file_types: String,
    /// `null` when the built-in prompt is used.
    pub prompt: Option<String>,
    pub default_prompt: String,
}

impl From<&VisionOcrSettings> for VisionOcrSettingsResponse {
    fn from(s: &VisionOcrSettings) -> Self {
        Self {
            enabled: s.enabled,
            api_url: s.api_url.clone(),
            model: s.model.clone(),
            api_key_set: s.api_key.as_ref().is_some_and(|k| !k.is_empty()),
            timeout_seconds: s.timeout_seconds,
            max_concurrent_requests: s.max_concurrent_requests,
            file_types: s.file_types.clone(),
            prompt: s.prompt.clone(),
            default_prompt: DEFAULT_LLM_OCR_PROMPT.to_string(),
        }
    }
}

/// `PUT /api/settings/vision`: the complete settings.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema, TS)]
#[ts(export)]
pub struct UpdateVisionOcrSettings {
    pub enabled: bool,
    pub api_url: String,
    pub model: String,
    /// Omitted or `null` keeps the stored key (only while the API URL is
    /// unchanged); an empty string removes it.
    #[serde(default)]
    #[ts(optional)]
    pub api_key: Option<String>,
    pub timeout_seconds: i32,
    pub max_concurrent_requests: i32,
    pub file_types: String,
    /// `null` or blank uses the built-in prompt.
    #[serde(default)]
    pub prompt: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update() -> UpdateVisionOcrSettings {
        UpdateVisionOcrSettings {
            enabled: true,
            api_url: " http://ollama:11434/v1 ".to_string(),
            model: "qwen2.5vl:7b".to_string(),
            api_key: None,
            timeout_seconds: 120,
            max_concurrent_requests: 2,
            file_types: "images".to_string(),
            prompt: Some("  ".to_string()),
        }
    }

    fn stored_with_key() -> VisionOcrSettings {
        VisionOcrSettings {
            enabled: true,
            api_url: "http://ollama:11434/v1".to_string(),
            model: "m".to_string(),
            api_key: Some("secret".to_string()),
            ..VisionOcrSettings::default()
        }
    }

    #[test]
    fn defaults_are_disabled() {
        assert!(VisionOcrSettings::default().to_llm_config().is_none());
    }

    #[test]
    fn valid_update_is_normalized_into_a_config() {
        let s = VisionOcrSettings::default().apply_update(update()).unwrap();
        assert_eq!(s.api_url, "http://ollama:11434/v1");
        assert_eq!(s.prompt, None);
        let c = s.to_llm_config().unwrap();
        assert_eq!(c.file_types, LlmOcrFileTypes::Images);
        assert_eq!(c.prompt, DEFAULT_LLM_OCR_PROMPT);
        assert_eq!(c.api_key, None);
    }

    #[test]
    fn enabling_requires_url_and_model() {
        let base = VisionOcrSettings::default();
        assert!(base.apply_update(UpdateVisionOcrSettings { api_url: "".into(), ..update() }).is_err());
        assert!(base.apply_update(UpdateVisionOcrSettings { model: " ".into(), ..update() }).is_err());
        // Disabled settings may be incomplete.
        let off = UpdateVisionOcrSettings { enabled: false, api_url: "".into(), model: "".into(), ..update() };
        assert!(base.apply_update(off).is_ok());
    }

    #[test]
    fn rejects_bad_values() {
        let base = VisionOcrSettings::default();
        assert!(base.apply_update(UpdateVisionOcrSettings { api_url: "ftp://h".into(), ..update() }).is_err());
        assert!(base.apply_update(UpdateVisionOcrSettings { api_url: "not a url".into(), ..update() }).is_err());
        assert!(base.apply_update(UpdateVisionOcrSettings { timeout_seconds: 0, ..update() }).is_err());
        assert!(base.apply_update(UpdateVisionOcrSettings { max_concurrent_requests: 33, ..update() }).is_err());
        assert!(base.apply_update(UpdateVisionOcrSettings { file_types: "pdf".into(), ..update() }).is_err());
    }

    #[test]
    fn omitted_key_is_kept_for_the_same_url_only() {
        let stored = stored_with_key();
        let kept = stored.apply_update(update()).unwrap();
        assert_eq!(kept.api_key.as_deref(), Some("secret"));
        let moved = UpdateVisionOcrSettings { api_url: "https://evil.example/v1".into(), ..update() };
        assert!(stored.apply_update(moved).is_err());
        let moved_with_key = UpdateVisionOcrSettings {
            api_url: "https://other.example/v1".into(),
            api_key: Some("new".into()),
            ..update()
        };
        assert_eq!(stored.apply_update(moved_with_key).unwrap().api_key.as_deref(), Some("new"));
    }

    #[test]
    fn empty_key_clears_it_and_response_hides_it() {
        let cleared = stored_with_key()
            .apply_update(UpdateVisionOcrSettings { api_key: Some(String::new()), ..update() })
            .unwrap();
        assert_eq!(cleared.api_key, None);
        let response = VisionOcrSettingsResponse::from(&stored_with_key());
        assert!(response.api_key_set);
        assert!(!serde_json::to_string(&response).unwrap().contains("secret"));
    }
}
