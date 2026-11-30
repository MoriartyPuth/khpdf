use thiserror::Error;

/// Errors produced during PDF parsing, font recovery, or document extraction.
#[derive(Debug, Error)]
pub enum KhpdfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("PDF parsing error: {0}")]
    Pdf(#[from] lopdf::Error),

    #[error("Invalid page specification '{0}'")]
    InvalidPageRange(String),

    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, KhpdfError>;
