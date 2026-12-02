pub mod cli;
pub mod error;
pub mod khmer;
pub mod layout;
pub mod model;
pub mod pdf;
pub mod render;

use std::fs;
use std::path::Path;

pub use error::{KhpdfError, Result};
pub use model::{
    Block, Document, ExtractOptions, FontReport, OutputFormat, Page, RecoveryMethod, Word,
};
pub use render::{render_json, render_markdown, render_text};

/// Reads a PDF file from disk and extracts its structured Khmer document representation.
pub fn extract_pdf(path: impl AsRef<Path>, options: &ExtractOptions) -> Result<Document> {
    let bytes = fs::read(path)?;
    extract_pdf_bytes(&bytes, options)
}

/// Extracts a structured Khmer document representation from raw PDF bytes.
pub fn extract_pdf_bytes(bytes: &[u8], options: &ExtractOptions) -> Result<Document> {
    pdf::extract_pdf_bytes(bytes, options)
}
