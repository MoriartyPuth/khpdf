//! WebAssembly entry point for the khpdf browser demo. The PDF bytes never leave the page:
//! everything below runs inside the user's browser.

use khpdf::{extract_pdf_bytes, render_json, render_markdown, ExtractOptions};
use wasm_bindgen::prelude::*;

/// Converts a PDF to Markdown and JSON.
///
/// Returns a JSON string:
/// `{"markdown": "...", "json": "...", "pages": n, "sideways": n, "needs_ocr": [..], "warnings": n}`.
#[wasm_bindgen]
pub fn convert(bytes: &[u8], page_markers: bool) -> Result<String, JsError> {
    let options = ExtractOptions {
        page_markers,
        ..ExtractOptions::default()
    };
    let doc = extract_pdf_bytes(bytes, &options).map_err(|e| JsError::new(&e.to_string()))?;
    let markdown = render_markdown(&doc, &options);
    let json = render_json(&doc, true).map_err(|e| JsError::new(&e.to_string()))?;
    let needs_ocr: Vec<u32> = doc
        .pages
        .iter()
        .filter(|p| p.needs_ocr)
        .map(|p| p.number)
        .collect();
    let sideways = doc
        .pages
        .iter()
        .filter(|p| p.warnings.iter().any(|w| w.contains("sideways")))
        .count();
    let warnings: usize = doc.pages.iter().map(|p| p.warnings.len()).sum();
    Ok(serde_json::json!({
        "markdown": markdown,
        "json": json,
        "pages": doc.page_count,
        "extracted_pages": doc.pages.len(),
        "sideways": sideways,
        "needs_ocr": needs_ocr,
        "warnings": warnings,
    })
    .to_string())
}

/// khpdf version, shown in the page footer.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
