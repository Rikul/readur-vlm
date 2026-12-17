# --- Frontend build stage ---
FROM node:24-bookworm AS frontend-builder

WORKDIR /frontend
COPY frontend/package*.json ./
RUN npm install
COPY frontend ./
RUN npm run build

# --- Backend build stages ---
# cargo-chef splits the build: dependencies compile in a layer keyed only on
# Cargo.toml/Cargo.lock (recipe.json), so a change to src/ reuses it from the
# layer cache and recompiles just this crate.
FROM rust:1.99-bookworm AS chef

# Only what the build links against: tesseract and leptonica headers for the
# OCR bindings, and clang for bindgen. The OCR programs and language data are
# runtime dependencies, installed in the runtime stage.
RUN apt-get update && apt-get install -y --no-install-recommends \
    libtesseract-dev \
    libleptonica-dev \
    pkg-config \
    libclang-dev \
    clang \
    && rm -rf /var/lib/apt/lists/*
RUN cargo install cargo-chef --locked --version 0.1.78

WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS backend-builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --bin readur --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release --bin readur

# --- Runtime stage ---
FROM debian:bookworm-slim

# Install runtime dependencies:
#   - tesseract-ocr + language packs for OCR engine
#   - ghostscript + python3-pip for installing ocrmypdf from PyPI (latest)
#   - poppler-utils for pdftotext
#   - unpaper + pngquant for ocrmypdf optional image preprocessing
RUN apt-get update && apt-get install -y \
    tesseract-ocr \
    tesseract-ocr-all \
    ca-certificates \
    poppler-utils \
    ghostscript \
    unpaper \
    pngquant \
    python3 \
    python3-pip \
    curl \
    # Legacy DOC file support (lightweight tools)
    antiword \
    catdoc \
    && pip3 install --no-cache-dir --break-system-packages ocrmypdf \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy backend binary
COPY --from=backend-builder /app/target/release/readur /app/readur

# Copy migrations directory
COPY --from=backend-builder /app/migrations /app/migrations

# Create necessary directories
RUN mkdir -p /app/uploads /app/watch /app/frontend

# Set permissions for watch folder to handle various mount scenarios
RUN chmod 755 /app/watch

# Copy built frontend from frontend-builder
COPY --from=frontend-builder /frontend/dist /app/frontend/dist

EXPOSE 8000

CMD ["./readur"]
