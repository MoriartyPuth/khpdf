//! Page-level pipeline: resources -> content-stream spans -> cleanup -> layout blocks.

use std::collections::HashMap;

use lopdf::{Document as LopdfDoc, ObjectId};

use crate::error::Result;
use crate::khmer::{decode_legacy_text, normalize_khmer_text, resolve_visual_prebase};
use crate::layout::reconstruct_blocks;
use crate::model::{Document, ExtractOptions, FontReport, Page, TextSpan, Word};
use crate::pdf::content::SpanCollector;
use crate::pdf::font::ResolvedFont;
use crate::pdf::objects::{page_geometry, prefer_xref_object_versions, DisplayMap};
use crate::pdf::overprint::drop_overprinted_spans;
use crate::pdf::resources::collect_page_resources;

/// Largest decompressed content stream read for one page (the largest sample page is ~3 MB).
const MAX_PAGE_CONTENT_BYTES: usize = 512 * 1024 * 1024;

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
    let upright = page_geometry(pdf, page_id, 0);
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
        if !report.has_to_unicode
            && report.detected_legacy_family.is_none()
            && !report.has_embedded_font
        {
            warnings.push(format!(
                "Font '{}' ({}) has neither /ToUnicode nor an embedded font stream; fallback encoding used.",
                report.resource_name, report.base_font
            ));
        }
    }

    // Bounded so that a small compressed stream cannot inflate without limit.
    let content_bytes = match pdf.get_page_content_with_limit(page_id, MAX_PAGE_CONTENT_BYTES) {
        Ok(b) => b,
        Err(err) => {
            warnings.push(format!("Failed to decode page content stream: {err}"));
            return Ok(Page {
                number: page_num,
                width: upright.width,
                height: upright.height,
                needs_ocr: false,
                blocks: Vec::new(),
                fonts: font_reports,
                warnings,
                words: Vec::new(),
            });
        }
    };

    // First pass in user space. If most text runs vertically or upside down (sideways
    // landscape pages), read the page again turned so that text is horizontal.
    let mut pass_warnings = Vec::new();
    let mut collector = SpanCollector::new(pdf, options, font_cache, &mut pass_warnings);
    collector.interpret_stream(&content_bytes, &fonts, &xobjects, upright.ctm, 0);
    let mut geometry = upright;
    let turns = collector.dominant_quarter_turns();
    if turns != 0 {
        drop(collector);
        pass_warnings.clear();
        geometry = page_geometry(pdf, page_id, turns);
        collector = SpanCollector::new(pdf, options, font_cache, &mut pass_warnings);
        collector.interpret_stream(&content_bytes, &fonts, &xobjects, geometry.ctm, 0);
    }
    let (width, height) = (geometry.width, geometry.height);

    let rescued = collector.rescued_glyph_strings;
    let image_draws = collector.image_draws;
    let mut spans = collector.spans;
    warnings.append(&mut pass_warnings);
    let overprints = drop_overprinted_spans(&mut spans);
    if std::env::var_os("KHPDF_DEBUG_SPANS").is_some() {
        for s in &spans {
            eprintln!(
                "{:8.2} {:8.2}-{:8.2} {:5.1} {:?} {:?} {}",
                s.y0, s.x0, s.x1, s.font_size, s.text, s.recovery_methods, s.font_name
            );
        }
    }
    for span in &mut spans {
        let legacy = span.legacy.take();
        let decode = |text: &str| match legacy {
            Some(family) => decode_legacy_text(text, family),
            None => resolve_visual_prebase(text),
        };
        span.text = decode(&span.text);
        for word in &mut span.words {
            word.text = decode(&word.text);
        }
    }
    if turns != 0 {
        warnings.push(format!(
            "Text runs sideways on this page; read it rotated {} degrees.",
            u16::from(turns) * 90
        ));
    }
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
    let words = if options.words {
        let display = DisplayMap::new(pdf, page_id, turns);
        page_words(&spans, &display, options.normalize_khmer)
    } else {
        Vec::new()
    };

    Ok(Page {
        number: page_num,
        width,
        height,
        needs_ocr,
        blocks,
        fonts: font_reports,
        warnings,
        words,
    })
}

/// The spans' words in drawing order, with boxes on the page as displayed (see `DisplayMap`),
/// rounded to 0.01 pt.
fn page_words(spans: &[TextSpan], display: &DisplayMap, normalize: bool) -> Vec<Word> {
    let round = |v: f32| (v * 100.0).round() / 100.0;
    spans
        .iter()
        .flat_map(|s| &s.words)
        .filter_map(|w| {
            let text = w.text.trim();
            let text = if normalize {
                normalize_khmer_text(text)
            } else {
                text.to_string()
            };
            let corners = [
                display.point(w.x0, w.y0),
                display.point(w.x0, w.y1),
                display.point(w.x1, w.y0),
                display.point(w.x1, w.y1),
            ];
            let xs = corners.map(|c| c[0]);
            let ys = corners.map(|c| c[1]);
            (!text.trim().is_empty()).then(|| Word {
                text,
                x0: round(xs.iter().copied().fold(f32::INFINITY, f32::min)),
                y0: round(ys.iter().copied().fold(f32::INFINITY, f32::min)),
                x1: round(xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)),
                y1: round(ys.iter().copied().fold(f32::NEG_INFINITY, f32::max)),
            })
        })
        .collect()
}
