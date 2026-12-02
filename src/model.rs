use serde::{Deserialize, Serialize};

use crate::khmer::LegacyFontFamily;

/// Output serialization format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    #[default]
    Markdown,
    Json,
}

/// Options controlling PDF extraction and layout reconstruction.
#[derive(Debug, Clone)]
pub struct ExtractOptions {
    /// 1-based page numbers to process; empty means all pages.
    pub pages: Vec<u32>,
    /// Include page separator comments/headings in Markdown output.
    pub page_markers: bool,
    /// Normalize and reorder Khmer clusters from visual to logical order.
    pub normalize_khmer: bool,
    /// Attempt legacy Limon/ABC decoding when font metadata or heuristics match.
    pub decode_legacy_fonts: bool,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            page_markers: false,
            normalize_khmer: true,
            decode_legacy_fonts: true,
        }
    }
}

/// Provenance describing how character codes in a span were mapped to Unicode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryMethod {
    ToUnicode,
    FontCmap,
    PostGlyphName,
    GsubReverse,
    /// Built-in glyph layout of the Khmer OS font family.
    KhmerOsTemplate,
    /// Glyph outline identical to one of a published open font (see `pdf::glyph_shapes`).
    GlyphShape,
    PdfEncoding,
    LegacyLimon,
    LegacyAbc,
    RawFallback,
    /// Text the producer attached to the glyphs with a marked-content `/ActualText` entry.
    ActualText,
}

/// Metadata summarizing a font dictionary encountered on a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontReport {
    pub resource_name: String,
    pub base_font: String,
    pub subtype: String,
    pub encoding: Option<String>,
    pub has_to_unicode: bool,
    pub has_embedded_font: bool,
    pub detected_legacy_family: Option<String>,
}

/// A positioned text fragment extracted from a PDF content stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub font_name: String,
    pub font_size: f32,
    pub bold: bool,
    pub recovery_methods: Vec<RecoveryMethod>,
    /// Set while `text` still holds raw legacy Latin-slot characters awaiting decoding.
    #[serde(skip)]
    pub legacy: Option<LegacyFontFamily>,
}

/// Structured content blocks reconstructed from spatial spans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    ListItem {
        marker: String,
        text: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

/// Extracted representation of a single PDF page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub number: u32,
    pub width: f32,
    pub height: f32,
    pub needs_ocr: bool,
    pub blocks: Vec<Block>,
    pub fonts: Vec<FontReport>,
    pub warnings: Vec<String>,
}

/// Top-level extracted PDF document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub page_count: u32,
    pub pages: Vec<Page>,
}
