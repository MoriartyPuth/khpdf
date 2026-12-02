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
    /// List every word with its position on the page (`Page::words`).
    pub words: bool,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            page_markers: false,
            normalize_khmer: true,
            decode_legacy_fonts: true,
            words: false,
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
    /// The span's words with their boxes, in the span's coordinates (origin bottom left,
    /// y up). Filled only when `ExtractOptions::words` is set.
    #[serde(skip)]
    pub words: Vec<Word>,
}

/// A word and the box its glyphs occupy, from the font's ascent to its descent.
///
/// In `Page::words` the box is in PDF points on the page as viewers display it, like
/// `pdftotext -bbox`: the crop box turned by the page's `/Rotate`, origin at the top-left
/// corner, y growing downwards; `x0`, `y0` is the box's top-left corner and `x1`, `y1` its
/// bottom-right. (`Page::width`/`height` are the page as khpdf reads it, which can differ
/// for a page it turned to read sideways text.) A word is text between spaces; Khmer is
/// often written without spaces between words, so a Khmer "word" may be a whole phrase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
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
    /// Every word in drawing order with its box on the displayed page (see `Word`), when
    /// `ExtractOptions::words` is set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

/// Top-level extracted PDF document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub page_count: u32,
    pub pages: Vec<Page>,
}
