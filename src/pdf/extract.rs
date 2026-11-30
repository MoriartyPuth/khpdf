//! Page-level pipeline: resources -> content-stream spans -> cleanup -> layout blocks.

use std::collections::HashMap;

use lopdf::{Document as LopdfDoc, ObjectId};

use crate::error::Result;
use crate::khmer::{decode_legacy_text, resolve_visual_prebase};
use crate::layout::reconstruct_blocks;
use crate::model::{Document, ExtractOptions, FontReport, Page};
use crate::pdf::content::SpanCollector;
use crate::pdf::font::ResolvedFont;
use crate::pdf::objects::{prefer_xref_object_versions, resolve_page_dimensions};
use crate::pdf::overprint::drop_overprinted_spans;
use crate::pdf::resources::collect_page_resources;

/// Extracts structured pages, layout blocks, and font provenance from raw PDF bytes.
pub fn extract_pdf_bytes(bytes: &[u8], options: &ExtractOptions) -> Result<Document> {
    let mut pdf = LopdfDoc::load_mem(bytes)?;
    prefer_xref_object_versions(&mut pdf);
    if pdf.is_encrypted() {
        let _ = pdf.decrypt("");
    }
    let page_map = pdf.get_pages();
    let total_pages = page_map.len() as u32;
    let mut font_cache: HashMap<ObjectId, ResolvedFont> = HashMap::new();

    let mut pages = Vec::new();
    for (page_num, page_id) in page_map {
        if !options.pages.is_empty() && !options.pages.contains(&page_num) {
            continue;
        }
        pages.push(extract_single_page(
            &pdf,
            page_num,
            page_id,
            options,
            &mut font_cache,
        )?);
    }

    Ok(Document {
        page_count: total_pages,
        pages,
    })
}

pub(crate) fn extract_single_page(
    pdf: &LopdfDoc,
    page_num: u32,
    page_id: ObjectId,
    options: &ExtractOptions,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) -> Result<Page> {
    let (width, height) = resolve_page_dimensions(pdf, page_id);
    let mut warnings = Vec::new();

    let (fonts, xobjects) = collect_page_resources(pdf, page_id, options, font_cache);
    let mut font_reports: Vec<FontReport> = fonts
        .values()
        .map(|f| FontReport {
            resource_name: f.resource_name.clone(),
            base_font: f.base_font.clone(),
            subtype: f.subtype.clone(),
            encoding: f.encoding_name.clone(),
            has_to_unicode: f.has_to_unicode(),
            has_embedded_font: f.has_embedded_font,
            detected_legacy_family: f.legacy_family_name(),
        })
        .collect();
    font_reports.sort_by(|a, b| a.resource_name.cmp(&b.resource_name));

    for report in &font_reports {
        if !report.has_to_unicode && report.detected_legacy_family.is_none() && !report.has_embedded_font {
            warnings.push(format!(
                "Font '{}' ({}) has neither /ToUnicode nor an embedded font stream; fallback encoding used.",
                report.resource_name, report.base_font
            ));
        }
    }

    let content_bytes = match pdf.get_page_content(page_id) {
        Ok(b) => b,
        Err(err) => {
            warnings.push(format!("Failed to decode page content stream: {err}"));
            return Ok(Page {
                number: page_num,
                width,
                height,
                needs_ocr: false,
                blocks: Vec::new(),
                fonts: font_reports,
                warnings,
            });
        }
    };

    let mut collector = SpanCollector {
        pdf,
        options,
        font_cache,
        spans: Vec::new(),
        image_draws: 0,
        warnings: &mut warnings,
        last_cid_font: None,
        rescued_glyph_strings: 0,
        syllable_text: String::new(),
    };
    collector.interpret_stream(&content_bytes, &fonts, &xobjects, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0);

    let rescued = collector.rescued_glyph_strings;
    let mut spans = collector.spans;
    let overprints = drop_overprinted_spans(&mut spans);
    if std::env::var_os("KHPDF_DEBUG_SPANS").is_some() {
        for s in &spans {
            eprintln!("{:8.2} {:8.2}-{:8.2} {:5.1} {:?} {:?} {}", s.y0, s.x0, s.x1, s.font_size, s.text, s.recovery_methods, s.font_name);
        }
    }
    for span in &mut spans {
        span.text = match span.legacy.take() {
            Some(family) => decode_legacy_text(&span.text, family),
            None => resolve_visual_prebase(&span.text),
        };
    }
    let image_draws = collector.image_draws;
    if overprints > 0 {
        warnings.push(format!(
            "{overprints} overprinted duplicate text fragment(s) (shadow/fake-bold) dropped."
        ));
    }
    if rescued > 0 {
        warnings.push(format!(
            "{rescued} text string(s) held two-byte glyph IDs under a one-byte font; decoded with the preceding Type0 font."
        ));
    }
    let needs_ocr = spans.is_empty() && image_draws > 0;
    if needs_ocr {
        warnings.push(
            "Page contains image XObjects with no extractable vector text (likely scanned; OCR needed)."
                .to_string(),
        );
    }

    let blocks = reconstruct_blocks(&spans, options.normalize_khmer);

    Ok(Page {
        number: page_num,
        width,
        height,
        needs_ocr,
        blocks,
        fonts: font_reports,
        warnings,
    })
}
