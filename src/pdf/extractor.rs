use std::collections::{BTreeMap, HashMap};

use lopdf::content::Content;
use lopdf::{Dictionary, Document as LopdfDoc, Object, ObjectId};

use crate::error::Result;
use crate::khmer::{decode_legacy_text, detect_legacy_font, resolve_visual_prebase};
use crate::layout::reconstruct_blocks;
use crate::model::{Document, ExtractOptions, FontReport, Page, RecoveryMethod, TextSpan};
use crate::pdf::cmap::{inspect_embedded_font, parse_to_unicode_cmap, ResolvedFont};

/// Extracts structured pages, layout blocks, and font provenance from raw PDF bytes.
pub fn extract_pdf_bytes(bytes: &[u8], options: &ExtractOptions) -> Result<Document> {
    let mut pdf = LopdfDoc::load_mem(bytes)?;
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

fn extract_single_page(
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
    };
    collector.interpret_stream(&content_bytes, &fonts, &xobjects, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0);

    let rescued = collector.rescued_glyph_strings;
    let mut spans = collector.spans;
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

#[derive(Clone, Copy)]
struct TextState {
    tm: [f32; 6],
    tlm: [f32; 6],
    font_size: f32,
    char_space: f32,
    word_space: f32,
    horiz_scale: f32,
    leading: f32,
    rise: f32,
}

impl Default for TextState {
    fn default() -> Self {
        Self {
            tm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            tlm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            font_size: 12.0,
            char_space: 0.0,
            word_space: 0.0,
            horiz_scale: 100.0,
            leading: 0.0,
            rise: 0.0,
        }
    }
}

struct SpanCollector<'a> {
    pdf: &'a LopdfDoc,
    options: &'a ExtractOptions,
    font_cache: &'a mut HashMap<ObjectId, ResolvedFont>,
    spans: Vec<TextSpan>,
    image_draws: usize,
    warnings: &'a mut Vec<String>,
    /// Most recently selected two-byte (Type0) font with an embedded program, used to rescue
    /// glyph-ID strings mistakenly written with a one-byte font.
    last_cid_font: Option<ResolvedFont>,
    rescued_glyph_strings: usize,
}

impl<'a> SpanCollector<'a> {
    fn interpret_stream(
        &mut self,
        stream_bytes: &[u8],
        fonts: &HashMap<String, ResolvedFont>,
        xobjects: &HashMap<String, ObjectId>,
        initial_ctm: [f32; 6],
        depth: usize,
    ) {
        if depth > 8 {
            return;
        }
        let Ok(content) = Content::decode(stream_bytes) else {
            self.warnings
                .push("Content stream could not be decoded cleanly.".to_string());
            return;
        };

        let mut ctm = initial_ctm;
        let mut ctm_stack: Vec<[f32; 6]> = Vec::new();
        let mut ts = TextState::default();
        let mut in_text = false;
        let mut current_font_key: Option<String> = None;

        for op in content.operations {
            match op.operator.as_str() {
                "q" => ctm_stack.push(ctm),
                "Q" => {
                    if let Some(prev) = ctm_stack.pop() {
                        ctm = prev;
                    }
                }
                "cm" if op.operands.len() >= 6 => {
                    if let Some(m) = parse_matrix(&op.operands[..6]) {
                        ctm = mul_matrix(m, ctm);
                    }
                }
                "BT" => {
                    in_text = true;
                    ts.tm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                    ts.tlm = ts.tm;
                }
                "ET" => {
                    in_text = false;
                }
                "Tf" if op.operands.len() >= 2 => {
                    if let Some(name) = as_name(&op.operands[0]) {
                        current_font_key = Some(name);
                    }
                    if let Some(size) = as_f32(&op.operands[1]) {
                        ts.font_size = size.abs().max(1.0);
                    }
                    if let Some(f) = current_font_key.as_deref().and_then(|k| fonts.get(k)) {
                        if f.is_cid && f.has_embedded_font {
                            self.last_cid_font = Some(f.clone());
                        }
                    }
                }
                "Tc" if !op.operands.is_empty() => {
                    if let Some(v) = as_f32(&op.operands[0]) {
                        ts.char_space = v;
                    }
                }
                "Tw" if !op.operands.is_empty() => {
                    if let Some(v) = as_f32(&op.operands[0]) {
                        ts.word_space = v;
                    }
                }
                "Tz" if !op.operands.is_empty() => {
                    if let Some(v) = as_f32(&op.operands[0]) {
                        ts.horiz_scale = v;
                    }
                }
                "TL" if !op.operands.is_empty() => {
                    if let Some(v) = as_f32(&op.operands[0]) {
                        ts.leading = v;
                    }
                }
                "Ts" if !op.operands.is_empty() => {
                    if let Some(v) = as_f32(&op.operands[0]) {
                        ts.rise = v;
                    }
                }
                "Td" if op.operands.len() >= 2 => {
                    let tx = as_f32(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f32(&op.operands[1]).unwrap_or(0.0);
                    ts.tlm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, ty], ts.tlm);
                    ts.tm = ts.tlm;
                }
                "TD" if op.operands.len() >= 2 => {
                    let tx = as_f32(&op.operands[0]).unwrap_or(0.0);
                    let ty = as_f32(&op.operands[1]).unwrap_or(0.0);
                    ts.leading = -ty;
                    ts.tlm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, ty], ts.tlm);
                    ts.tm = ts.tlm;
                }
                "Tm" if op.operands.len() >= 6 => {
                    if let Some(m) = parse_matrix(&op.operands[..6]) {
                        ts.tlm = m;
                        ts.tm = m;
                    }
                }
                "T*" => {
                    ts.tlm = mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, -ts.leading], ts.tlm);
                    ts.tm = ts.tlm;
                }
                "Tj" if in_text && !op.operands.is_empty() => {
                    if let Some(raw) = as_bytes(&op.operands[0]) {
                        let font = current_font_key.as_deref().and_then(|k| fonts.get(k));
                        self.emit_text_bytes(raw, font, ctm, &mut ts);
                    }
                }
                "'" if in_text && !op.operands.is_empty() => {
                    ts.tlm = mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, -ts.leading], ts.tlm);
                    ts.tm = ts.tlm;
                    if let Some(raw) = as_bytes(&op.operands[0]) {
                        let font = current_font_key.as_deref().and_then(|k| fonts.get(k));
                        self.emit_text_bytes(raw, font, ctm, &mut ts);
                    }
                }
                "\"" if in_text && op.operands.len() >= 3 => {
                    ts.word_space = as_f32(&op.operands[0]).unwrap_or(ts.word_space);
                    ts.char_space = as_f32(&op.operands[1]).unwrap_or(ts.char_space);
                    ts.tlm = mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, -ts.leading], ts.tlm);
                    ts.tm = ts.tlm;
                    if let Some(raw) = as_bytes(&op.operands[2]) {
                        let font = current_font_key.as_deref().and_then(|k| fonts.get(k));
                        self.emit_text_bytes(raw, font, ctm, &mut ts);
                    }
                }
                "TJ" if in_text && !op.operands.is_empty() => {
                    if let Ok(items) = op.operands[0].as_array() {
                        let font = current_font_key.as_deref().and_then(|k| fonts.get(k));
                        for item in items {
                            match item {
                                Object::String(bytes, _) => {
                                    self.emit_text_bytes(bytes, font, ctm, &mut ts);
                                }
                                Object::Integer(tj) => {
                                    self.apply_tj_adjustment(*tj as f32, &mut ts);
                                }
                                Object::Real(tj) => {
                                    self.apply_tj_adjustment(*tj, &mut ts);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                "Do" if !op.operands.is_empty() => {
                    if let Some(name) = as_name(&op.operands[0]) {
                        if let Some(&xobj_id) = xobjects.get(&name) {
                            self.handle_xobject(xobj_id, ctm, depth);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_xobject(&mut self, xobj_id: ObjectId, ctm: [f32; 6], depth: usize) {
        let Ok(obj) = self.pdf.get_object(xobj_id) else {
            return;
        };
        let Ok(stream) = obj.as_stream() else {
            return;
        };
        let subtype = stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned());

        match subtype.as_deref() {
            Some("Image") => {
                self.image_draws += 1;
            }
            Some("Form") => {
                let form_matrix = stream
                    .dict
                    .get(b"Matrix")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .filter(|arr| arr.len() >= 6)
                    .and_then(|arr| parse_matrix(&arr[..6]))
                    .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                let next_ctm = mul_matrix(form_matrix, ctm);

                let (mut form_fonts, mut form_xobjs) = (HashMap::new(), HashMap::new());
                if let Ok(res_obj) = stream.dict.get(b"Resources") {
                    if let Ok((_, resolved)) = self.pdf.dereference(res_obj) {
                        if let Ok(res_dict) = resolved.as_dict() {
                            (form_fonts, form_xobjs) = extract_resources_from_dict(
                                self.pdf,
                                res_dict,
                                self.options,
                                self.font_cache,
                            );
                        }
                    }
                }
                if let Some(decompressed) = read_stream_bytes(stream) {
                    self.interpret_stream(
                        &decompressed,
                        &form_fonts,
                        &form_xobjs,
                        next_ctm,
                        depth + 1,
                    );
                }
            }
            _ => {}
        }
    }

    fn apply_tj_adjustment(&mut self, tj: f32, ts: &mut TextState) {
        let scale = ts.horiz_scale / 100.0;
        let tx = -(tj / 1000.0) * ts.font_size * scale;
        // Large negative TJ spacing (> ~250/1000 em) represents a visual word space.
        if tj <= -250.0 {
            let [x0, y0] = transform_point(mul_matrix(ts.tm, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), 0.0, 0.0);
            let effective_size = (ts.font_size * ts.tm[3].hypot(ts.tm[2])).max(1.0);
            // Word positions Khmer subscripts by stepping back under the base and then forward
            // again; that forward step only returns to text already drawn, so it is no space.
            if let Some(last) = self.spans.last() {
                let same_line = (last.y0 - y0).abs() <= effective_size * 0.3;
                let returns_to_drawn = x0 + tx.abs() <= last.x1 + effective_size * 0.15;
                if same_line && (returns_to_drawn || last.legacy.is_some()) {
                    ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, 0.0], ts.tm);
                    return;
                }
            }
            if self.try_extend_span(" ", None, x0, x0 + tx.abs(), y0, effective_size, &[]) {
                ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, 0.0], ts.tm);
                return;
            }
            self.spans.push(TextSpan {
                text: " ".to_string(),
                x0,
                y0,
                x1: x0 + tx.abs(),
                y1: y0 + effective_size,
                font_name: String::new(),
                font_size: effective_size,
                bold: false,
                recovery_methods: vec![RecoveryMethod::PdfEncoding],
                legacy: None,
            });
        }
        ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, 0.0], ts.tm);
    }

    fn emit_text_bytes(
        &mut self,
        bytes: &[u8],
        font: Option<&ResolvedFont>,
        ctm: [f32; 6],
        ts: &mut TextState,
    ) {
        if bytes.is_empty() {
            return;
        }

        let start_matrix = mul_matrix(
            mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, ts.rise], ts.tm),
            ctm,
        );
        let [x0, y0] = transform_point(start_matrix, 0.0, 0.0);
        let scale_h = ts.horiz_scale / 100.0;

        let mut text = String::new();
        let mut methods: Vec<RecoveryMethod> = Vec::new();
        let mut total_advance = 0.0f32;

        // Word occasionally switches footnotes and tables to a one-byte font (non-embedded
        // Arial, or a one-byte Khmer OS subset) while still writing two-byte Khmer glyph IDs (`01 cb 02 45 …`); every viewer
        // draws garbage there. Such strings are recognizable by their high bytes, so decode
        // them with the Type0 font they were shaped for.
        let rescue_font;
        let font = match font {
            Some(f) if looks_like_misplaced_glyph_ids(f, bytes) && self.last_cid_font.is_some() => {
                self.rescued_glyph_strings += 1;
                rescue_font = self.last_cid_font.clone();
                rescue_font.as_ref()
            }
            other => other,
        };

        if let Some(f) = font {
            let decoded = f.decode_bytes(bytes);
            for (code, chunk, method, width_1000) in decoded {
                text.push_str(&chunk);
                if !methods.contains(&method) {
                    methods.push(method);
                }
                let word_extra = if code == 0x20 { ts.word_space } else { 0.0 };
                let dx = ((width_1000 / 1000.0) * ts.font_size + ts.char_space + word_extra) * scale_h;
                total_advance += dx;
            }
        } else {
            let fallback = String::from_utf8_lossy(bytes).into_owned();
            total_advance = (fallback.chars().count() as f32) * ts.font_size * 0.5 * scale_h;
            text.push_str(&fallback);
            methods.push(RecoveryMethod::RawFallback);
        }

        ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, total_advance, 0.0], ts.tm);
        let end_matrix = mul_matrix(ts.tm, ctm);
        let [x1, _] = transform_point(end_matrix, 0.0, 0.0);
        let effective_size = (ts.font_size * start_matrix[3].hypot(start_matrix[2])).max(1.0);

        if text.is_empty() {
            return;
        }

        let legacy = font.and_then(|f| f.legacy_family);
        let (lo, hi) = (x0.min(x1), x0.max(x1));
        if self.try_extend_span(&text, legacy, lo, hi, y0, effective_size, &methods) {
            return;
        }

        self.spans.push(TextSpan {
            text,
            x0: x0.min(x1),
            y0,
            x1: x0.max(x1),
            y1: y0 + effective_size,
            font_name: font.map(|f| f.base_font.clone()).unwrap_or_default(),
            font_size: effective_size,
            bold: font.is_some_and(|f| f.bold),
            recovery_methods: methods,
            legacy,
        });
    }

    /// Appends a fragment to the previous span when it continues the same run of text on the
    /// same line, keeping content-stream order.
    ///
    /// - Word-style Khmer PDFs draw combining marks (`ិ`, `ុ`, coeng forms) as separate
    ///   zero-width fragments positioned over their base; sorting those by x-position later
    ///   would detach them, while stream order is the drawing (visual) order.
    /// - Legacy Khmer fonts are often split into several PDF font subsets, so one syllable can
    ///   arrive as `esck` (subset A) + `!` (subset B) + `I` (subset A); Limon reordering only
    ///   works once the pieces are joined again.
    ///
    /// Legacy and Unicode text never mix in one span; whitespace-only fragments join either.
    #[allow(clippy::too_many_arguments)]
    fn try_extend_span(
        &mut self,
        text: &str,
        legacy: Option<crate::khmer::LegacyFontFamily>,
        x0: f32,
        x1: f32,
        y0: f32,
        size: f32,
        methods: &[RecoveryMethod],
    ) -> bool {
        let Some(last) = self.spans.last_mut() else {
            return false;
        };
        let whitespace_only = text.chars().all(char::is_whitespace);
        if !(legacy == last.legacy || (legacy.is_none() && whitespace_only)) {
            return false;
        }
        let tol = size.max(last.font_size);
        if (size - last.font_size).abs() > tol * 0.2 {
            return false;
        }
        // Khmer separates words with explicit space glyphs, not positioning, and per-glyph
        // placement often leaves small gaps inside a word; never infer a space between two
        // Khmer characters.
        let khmer_join = last
            .text
            .chars()
            .rev()
            .find(|&c| c != crate::khmer::VISUAL_PREBASE_MARK)
            .is_some_and(crate::khmer::is_khmer_char)
            && text
                .chars()
                .find(|&c| c != crate::khmer::VISUAL_PREBASE_MARK)
                .is_some_and(crate::khmer::is_khmer_char);
        // Below vowels and subscripts are often drawn as their own fragment shifted down by
        // half an em; give mark-only fragments more vertical slack.
        let marks_only = text
            .chars()
            .filter(|&c| c != crate::khmer::VISUAL_PREBASE_MARK)
            .all(|c| matches!(c as u32, 0x17B6..=0x17D3 | 0x17DD));
        let y_tol = if marks_only && khmer_join { tol * 0.8 } else { tol * 0.3 };
        let same_line = (last.y0 - y0).abs() <= y_tol;
        let gap = x0 - last.x1;
        let max_gap = if khmer_join { tol } else { tol * 0.6 };
        let adjacent = gap >= -tol * 0.6 && gap <= max_gap;
        if !(same_line && adjacent) {
            return false;
        }
        // Legacy-font text carries its real spaces as bytes; justified-line gaps are not words.
        if gap >= (tol * 0.22).max(2.0)
            && !whitespace_only
            && !khmer_join
            && last.legacy.is_none()
            && !last.text.ends_with(char::is_whitespace)
        {
            last.text.push(' ');
        }
        last.text.push_str(text);
        last.x1 = last.x1.max(x1);
        for m in methods {
            if !last.recovery_methods.contains(m) {
                last.recovery_methods.push(*m);
            }
        }
        true
    }
}

/// A one-byte, non-legacy font whose string is an even-length run of
/// big-endian u16 values in the low glyph range (high byte 0..=3) containing control bytes,
/// which no one-byte text encoding would produce.
fn looks_like_misplaced_glyph_ids(font: &ResolvedFont, bytes: &[u8]) -> bool {
    !font.is_cid
        && font.legacy_family.is_none()
        && bytes.len() >= 2
        && bytes.len().is_multiple_of(2)
        && bytes.chunks_exact(2).all(|pair| pair[0] <= 0x03)
        && bytes.iter().any(|&b| b < 0x20)
}

fn resolve_page_dimensions(pdf: &LopdfDoc, page_id: ObjectId) -> (f32, f32) {
    if let Ok(page_dict) = pdf.get_dictionary(page_id) {
        for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
            if let Ok(obj) = page_dict.get(key) {
                if let Ok((_, resolved)) = pdf.dereference(obj) {
                    if let Ok(arr) = resolved.as_array() {
                        if arr.len() >= 4 {
                            let x0 = as_f32(&arr[0]).unwrap_or(0.0);
                            let y0 = as_f32(&arr[1]).unwrap_or(0.0);
                            let x1 = as_f32(&arr[2]).unwrap_or(595.0);
                            let y1 = as_f32(&arr[3]).unwrap_or(842.0);
                            return ((x1 - x0).abs(), (y1 - y0).abs());
                        }
                    }
                }
            }
        }
    }
    (595.0, 842.0)
}

fn collect_page_resources(
    pdf: &LopdfDoc,
    page_id: ObjectId,
    options: &ExtractOptions,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) -> (HashMap<String, ResolvedFont>, HashMap<String, ObjectId>) {
    let mut fonts = HashMap::new();
    let mut xobjects = HashMap::new();

    if let Ok((maybe_dict, inherited_ids)) = pdf.get_page_resources(page_id) {
        for id in inherited_ids {
            if let Ok(dict) = pdf.get_dictionary(id) {
                let (f, x) = extract_resources_from_dict(pdf, dict, options, font_cache);
                fonts.extend(f);
                xobjects.extend(x);
            }
        }
        if let Some(dict) = maybe_dict {
            let (f, x) = extract_resources_from_dict(pdf, dict, options, font_cache);
            fonts.extend(f);
            xobjects.extend(x);
        }
    }

    (fonts, xobjects)
}

fn extract_resources_from_dict(
    pdf: &LopdfDoc,
    res_dict: &Dictionary,
    options: &ExtractOptions,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) -> (HashMap<String, ResolvedFont>, HashMap<String, ObjectId>) {
    let mut fonts = HashMap::new();
    let mut xobjects = HashMap::new();

    if let Ok(font_entry) = res_dict.get(b"Font") {
        if let Ok((_, resolved)) = pdf.dereference(font_entry) {
            if let Ok(font_dict) = resolved.as_dict() {
                for (name_bytes, val) in font_dict.iter() {
                    let res_name = String::from_utf8_lossy(name_bytes).into_owned();
                    if let Ok((maybe_id, font_obj)) = pdf.dereference(val) {
                        if let Ok(dict) = font_obj.as_dict() {
                            let resolved_font = if let Some(id) = maybe_id {
                                if let Some(cached) = font_cache.get(&id) {
                                    let mut cloned = cached.clone();
                                    cloned.resource_name = res_name.clone();
                                    cloned
                                } else {
                                    let built = build_resolved_font(
                                        pdf,
                                        res_name.clone(),
                                        dict,
                                        options,
                                    );
                                    font_cache.insert(id, built.clone());
                                    built
                                }
                            } else {
                                build_resolved_font(pdf, res_name.clone(), dict, options)
                            };
                            fonts.insert(res_name, resolved_font);
                        }
                    }
                }
            }
        }
    }

    if let Ok(xobj_entry) = res_dict.get(b"XObject") {
        if let Ok((_, resolved)) = pdf.dereference(xobj_entry) {
            if let Ok(xobj_dict) = resolved.as_dict() {
                for (name_bytes, val) in xobj_dict.iter() {
                    let name = String::from_utf8_lossy(name_bytes).into_owned();
                    if let Ok(id) = val.as_reference() {
                        xobjects.insert(name, id);
                    }
                }
            }
        }
    }

    (fonts, xobjects)
}

fn build_resolved_font(
    pdf: &LopdfDoc,
    resource_name: String,
    dict: &Dictionary,
    options: &ExtractOptions,
) -> ResolvedFont {
    let base_font = dict
        .get(b"BaseFont")
        .ok()
        .and_then(|o| pdf.dereference(o).ok())
        .and_then(|(_, o)| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_else(|| resource_name.clone());

    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default();

    let is_cid = subtype == "Type0";
    let bold = base_font.to_ascii_lowercase().contains("bold")
        || base_font.to_ascii_lowercase().contains("muol");

    let (encoding_name, differences) = parse_encoding(pdf, dict);

    let to_unicode: BTreeMap<u32, String> = dict
        .get(b"ToUnicode")
        .ok()
        .and_then(|o| pdf.dereference(o).ok())
        .and_then(|(_, o)| o.as_stream().ok())
        .and_then(read_stream_bytes)
        .map(|bytes| parse_to_unicode_cmap(&bytes))
        .unwrap_or_default();

    let mut widths = parse_simple_widths(pdf, dict);
    let mut default_width = 500.0f32;
    let mut cid_to_gid: Option<Vec<u16>> = None;

    // Resolve font descriptor (directly or via DescendantFonts for Type0 CID fonts).
    let mut descriptor_dict: Option<&Dictionary> = None;
    if let Ok(fd_obj) = dict.get(b"FontDescriptor") {
        if let Ok((_, resolved)) = pdf.dereference(fd_obj) {
            descriptor_dict = resolved.as_dict().ok();
        }
    }

    if is_cid {
        if let Ok(desc_arr_obj) = dict.get(b"DescendantFonts") {
            if let Ok((_, resolved)) = pdf.dereference(desc_arr_obj) {
                if let Ok(arr) = resolved.as_array() {
                    if let Some(first) = arr.first() {
                        if let Ok((_, cid_obj)) = pdf.dereference(first) {
                            if let Ok(cid_dict) = cid_obj.as_dict() {
                                if let Some(dw) = cid_dict.get(b"DW").ok().and_then(as_f32) {
                                    default_width = dw;
                                }
                                widths.extend(parse_cid_widths(pdf, cid_dict));
                                cid_to_gid = parse_cid_to_gid_map(pdf, cid_dict);
                                if descriptor_dict.is_none() {
                                    if let Ok(fd_obj) = cid_dict.get(b"FontDescriptor") {
                                        if let Ok((_, resolved_fd)) = pdf.dereference(fd_obj) {
                                            descriptor_dict = resolved_fd.as_dict().ok();
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut has_embedded_font = false;
    let mut gid_to_unicode = HashMap::new();
    let mut hmtx_widths = HashMap::new();
    let mut num_glyphs = None;

    if let Some(fd) = descriptor_dict {
        for key in [b"FontFile2".as_slice(), b"FontFile3".as_slice(), b"FontFile".as_slice()] {
            if let Ok(ff_obj) = fd.get(key) {
                if let Ok((_, resolved_ff)) = pdf.dereference(ff_obj) {
                    if let Ok(stream) = resolved_ff.as_stream() {
                        if let Some(font_bytes) = read_stream_bytes(stream) {
                            has_embedded_font = true;
                            let info = inspect_embedded_font(&font_bytes);
                            gid_to_unicode = info.gid_map;
                            hmtx_widths = info.widths;
                            num_glyphs = info.num_glyphs;
                            break;
                        }
                    }
                }
            }
        }
    }

    let legacy_family = if options.decode_legacy_fonts {
        detect_legacy_font(&base_font)
    } else {
        None
    };

    ResolvedFont {
        resource_name,
        base_font,
        subtype,
        encoding_name,
        is_cid,
        bold,
        legacy_family,
        to_unicode,
        has_embedded_font,
        gid_to_unicode,
        differences,
        widths,
        default_width,
        hmtx_widths,
        cid_to_gid,
        num_glyphs,
    }
}

/// Reads an explicit `/CIDToGIDMap` stream (big-endian u16 GID per CID). `/Identity` or a
/// missing entry yields `None`, meaning CID == GID.
fn parse_cid_to_gid_map(pdf: &LopdfDoc, cid_dict: &Dictionary) -> Option<Vec<u16>> {
    let obj = cid_dict.get(b"CIDToGIDMap").ok()?;
    let (_, resolved) = pdf.dereference(obj).ok()?;
    let stream = resolved.as_stream().ok()?;
    let bytes = read_stream_bytes(stream)?;
    Some(
        bytes
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect(),
    )
}

fn parse_encoding(pdf: &LopdfDoc, dict: &Dictionary) -> (Option<String>, HashMap<u8, String>) {
    let mut enc_name = None;
    let mut differences = HashMap::new();

    let Ok(enc_obj) = dict.get(b"Encoding") else {
        return (enc_name, differences);
    };
    let Ok((_, resolved)) = pdf.dereference(enc_obj) else {
        return (enc_name, differences);
    };

    match resolved {
        Object::Name(n) => {
            enc_name = Some(String::from_utf8_lossy(n).into_owned());
        }
        Object::Dictionary(enc_dict) => {
            enc_name = enc_dict
                .get(b"BaseEncoding")
                .ok()
                .and_then(|o| o.as_name().ok())
                .map(|n| String::from_utf8_lossy(n).into_owned());

            if let Ok(diff_obj) = enc_dict.get(b"Differences") {
                if let Ok((_, diff_res)) = pdf.dereference(diff_obj) {
                    if let Ok(arr) = diff_res.as_array() {
                        let mut cur_code: u32 = 0;
                        for item in arr {
                            match item {
                                Object::Integer(n) => {
                                    cur_code = (*n).max(0) as u32;
                                }
                                Object::Name(glyph) => {
                                    if cur_code <= u8::MAX as u32 {
                                        differences.insert(
                                            cur_code as u8,
                                            String::from_utf8_lossy(glyph).into_owned(),
                                        );
                                    }
                                    cur_code = cur_code.saturating_add(1);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    (enc_name, differences)
}

fn parse_simple_widths(pdf: &LopdfDoc, dict: &Dictionary) -> HashMap<u32, f32> {
    let mut map = HashMap::new();
    let first_char = dict
        .get(b"FirstChar")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .max(0) as u32;

    if let Ok(w_obj) = dict.get(b"Widths") {
        if let Ok((_, resolved)) = pdf.dereference(w_obj) {
            if let Ok(arr) = resolved.as_array() {
                for (offset, item) in arr.iter().enumerate() {
                    if let Some(w) = as_f32(item) {
                        map.insert(first_char + offset as u32, w);
                    }
                }
            }
        }
    }
    map
}

fn parse_cid_widths(pdf: &LopdfDoc, cid_dict: &Dictionary) -> HashMap<u32, f32> {
    let mut map = HashMap::new();
    let Ok(w_obj) = cid_dict.get(b"W") else {
        return map;
    };
    let Ok((_, resolved)) = pdf.dereference(w_obj) else {
        return map;
    };
    let Ok(arr) = resolved.as_array() else {
        return map;
    };

    let mut i = 0;
    while i + 1 < arr.len() {
        let Some(start) = arr[i].as_i64().ok().map(|v| v.max(0) as u32) else {
            i += 1;
            continue;
        };
        match &arr[i + 1] {
            Object::Array(widths) => {
                for (idx, item) in widths.iter().enumerate() {
                    if let Some(w) = as_f32(item) {
                        map.insert(start + idx as u32, w);
                    }
                }
                i += 2;
            }
            Object::Integer(end_val) if i + 2 < arr.len() => {
                let end = (*end_val).max(0) as u32;
                if let Some(w) = as_f32(&arr[i + 2]) {
                    if end >= start && end - start <= 10_000 {
                        for code in start..=end {
                            map.insert(code, w);
                        }
                    }
                }
                i += 3;
            }
            _ => {
                i += 1;
            }
        }
    }

    map
}

fn read_stream_bytes(stream: &lopdf::Stream) -> Option<Vec<u8>> {
    if stream.dict.get(b"Filter").is_ok() {
        stream
            .decompressed_content()
            .ok()
            .or_else(|| (!stream.content.is_empty()).then(|| stream.content.clone()))
    } else {
        Some(stream.content.clone())
    }
}

fn as_name(obj: &Object) -> Option<String> {
    obj.as_name()
        .ok()
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

fn as_bytes(obj: &Object) -> Option<&[u8]> {
    match obj {
        Object::String(bytes, _) => Some(bytes),
        _ => None,
    }
}

fn as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Integer(i) => Some(*i as f32),
        Object::Real(f) => Some(*f),
        _ => None,
    }
}

fn parse_matrix(ops: &[Object]) -> Option<[f32; 6]> {
    if ops.len() < 6 {
        return None;
    }
    Some([
        as_f32(&ops[0])?,
        as_f32(&ops[1])?,
        as_f32(&ops[2])?,
        as_f32(&ops[3])?,
        as_f32(&ops[4])?,
        as_f32(&ops[5])?,
    ])
}

fn mul_matrix(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn transform_point(m: [f32; 6], x: f32, y: f32) -> [f32; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}
