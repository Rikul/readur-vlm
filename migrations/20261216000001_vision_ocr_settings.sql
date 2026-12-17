-- Server-wide settings for OCR through a vision LLM, edited by admins under
-- Settings > Vision model. Replaces the LLM_OCR* environment variables.
-- A single row: `id` is always TRUE.
CREATE TABLE IF NOT EXISTS vision_ocr_settings (
    id BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (id),
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    api_url TEXT NOT NULL DEFAULT '',
    model TEXT NOT NULL DEFAULT '',
    api_key TEXT,
    timeout_seconds INTEGER NOT NULL DEFAULT 120 CHECK (timeout_seconds > 0),
    max_concurrent_requests INTEGER NOT NULL DEFAULT 2 CHECK (max_concurrent_requests > 0),
    file_types TEXT NOT NULL DEFAULT 'all' CHECK (file_types IN ('all', 'images')),
    prompt TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
