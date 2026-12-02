//! Content-stream interpreter: tracks graphics/text state and dispatches text operators.

use std::collections::HashMap;

use lopdf::content::Content;
use lopdf::{Document as LopdfDoc, Object, ObjectId};

use crate::model::{ExtractOptions, RecoveryMethod, TextSpan};
use crate::pdf::font::ResolvedFont;
use crate::pdf::objects::{
    as_bytes, as_f32, as_name, mul_matrix, parse_matrix, read_stream_bytes, transform_point,
};
use crate::pdf::resources::extract_resources_from_dict;

#[derive(Clone, Copy)]
pub(crate) struct TextState {
    pub(crate) tm: [f32; 6],
    pub(crate) tlm: [f32; 6],
    pub(crate) font_size: f32,
    pub(crate) char_space: f32,
    pub(crate) word_space: f32,
    pub(crate) horiz_scale: f32,
    pub(crate) leading: f32,
    pub(crate) rise: f32,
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

pub(crate) struct SpanCollector<'a> {
    pub(crate) pdf: &'a LopdfDoc,
    pub(crate) options: &'a ExtractOptions,
    pub(crate) font_cache: &'a mut HashMap<ObjectId, ResolvedFont>,
    pub(crate) spans: Vec<TextSpan>,
    pub(crate) image_draws: usize,
    pub(crate) warnings: &'a mut Vec<String>,
    /// Most recently selected two-byte (Type0) font with an embedded program, used to rescue
    /// glyph-ID strings mistakenly written with a one-byte font.
    pub(crate) last_cid_font: Option<ResolvedFont>,
    pub(crate) rescued_glyph_strings: usize,
    /// Text decoded since the last base consonant, across string boundaries.
    pub(crate) syllable_text: String,
    /// Characters drawn per baseline direction: right, up, left, down.
    pub(crate) direction_votes: [usize; 4],
    /// Open marked-content sequences (`BMC`/`BDC` ... `EMC`); `Some` for those carrying an
    /// `/ActualText` replacement. The outermost one applies to every glyph inside it.
    pub(crate) marked_content: Vec<Option<ActualText>>,
}

/// An `/ActualText` replacement for the glyphs of one marked-content sequence. The text is
/// emitted once, in place of the first glyph drawn; the remaining glyphs only advance.
pub(crate) struct ActualText {
    pub(crate) text: String,
    pub(crate) emitted: bool,
    /// Replace every glyph in the sequence, whatever its own decoding. Only on pages whose
    /// `/ActualText` is consistently well formed; elsewhere a single glyph decoded from its
    /// label is corrected and the font keeps the final say.
    pub(crate) whole_span: bool,
}

impl<'a> SpanCollector<'a> {
    pub(crate) fn new(
        pdf: &'a LopdfDoc,
        options: &'a ExtractOptions,
        font_cache: &'a mut HashMap<ObjectId, ResolvedFont>,
        warnings: &'a mut Vec<String>,
    ) -> Self {
        Self {
            pdf,
            options,
            font_cache,
            spans: Vec::new(),
            image_draws: 0,
            warnings,
            last_cid_font: None,
            rescued_glyph_strings: 0,
            syllable_text: String::new(),
            direction_votes: [0; 4],
            marked_content: Vec::new(),
        }
    }

    /// Clockwise quarter turns that make most of the page's text run left to right, if most
    /// of it does not already.
    pub(crate) fn dominant_quarter_turns(&self) -> u8 {
        let total: usize = self.direction_votes.iter().sum();
        let (best, &count) = self
            .direction_votes
            .iter()
            .enumerate()
            .max_by_key(|&(_, &n)| n)
            .unwrap_or((0, &0));
        if best == 0 || total < 20 || count * 10 < total * 6 {
            0
        } else {
            best as u8
        }
    }

    pub(crate) fn interpret_stream(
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
        // `q`/`Q` save and restore the whole graphics state, which includes the text font and
        // the text parameters (size, spacing, scaling, leading, rise), not only the CTM. Word
        // sets a fake-bold font inside `q ... Q` and relies on `Q` to switch back.
        let mut gs_stack: Vec<([f32; 6], Option<String>, TextState)> = Vec::new();
        let mut ts = TextState::default();
        let mut in_text = false;
        let mut current_font_key: Option<String> = None;

        let ops = &content.operations;
        let trust_whole_spans = actual_text_is_reliable(ops);
        for (idx, op) in ops.iter().enumerate() {
            match op.operator.as_str() {
                "q" => gs_stack.push((ctm, current_font_key.clone(), ts)),
                "Q" => {
                    if let Some((prev_ctm, prev_font, prev_ts)) = gs_stack.pop() {
                        ctm = prev_ctm;
                        if prev_font != current_font_key {
                            if let Some(f) = prev_font.as_deref().and_then(|k| fonts.get(k)) {
                                if f.is_cid && f.has_embedded_font {
                                    self.last_cid_font = Some(f.clone());
                                }
                            }
                        }
                        current_font_key = prev_font;
                        // The text matrices belong to the text object, not the graphics state.
                        ts = TextState {
                            tm: ts.tm,
                            tlm: ts.tlm,
                            ..prev_ts
                        };
                    }
                }
                "cm" if op.operands.len() >= 6 => {
                    if let Some(m) = parse_matrix(&op.operands[..6]) {
                        ctm = mul_matrix(m, ctm);
                    }
                }
                "BMC" => self.marked_content.push(None),
                "BDC" => {
                    let actual = op
                        .operands
                        .get(1)
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|d| d.get(b"ActualText").ok())
                        .and_then(as_bytes)
                        .map(decode_text_string)
                        .filter(|t| is_trustworthy_actual_text(t))
                        .and_then(|text| {
                            let font = current_font_key.as_deref().and_then(|k| fonts.get(k));
                            let rest = &ops[idx + 1..];
                            // Whole-span replacement only for fonts that know no Khmer from
                            // their own tables (only labels), and only where the labels spell
                            // something else; where the font knows Khmer, the font wins.
                            let whole_span = trust_whole_spans
                                && font.is_some_and(|f| {
                                    !f.has_khmer_glyphs() && !labels_agree(f, rest, &text)
                                });
                            (whole_span || shows_single_glyph(rest, font)).then_some(ActualText {
                                text,
                                emitted: false,
                                whole_span,
                            })
                        });
                    self.marked_content.push(actual);
                }
                "EMC" => {
                    self.marked_content.pop();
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

    pub(crate) fn handle_xobject(&mut self, xobj_id: ObjectId, ctm: [f32; 6], depth: usize) {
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

    pub(crate) fn apply_tj_adjustment(&mut self, tj: f32, ts: &mut TextState) {
        let scale = ts.horiz_scale / 100.0;
        let tx = -(tj / 1000.0) * ts.font_size * scale;
        // Large negative TJ spacing (> ~250/1000 em) represents a visual word space.
        if tj <= -250.0 {
            let [x0, y0] =
                transform_point(mul_matrix(ts.tm, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), 0.0, 0.0);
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
            if self.try_extend_span(" ", &[], None, x0, x0 + tx.abs(), y0, effective_size, &[]) {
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
                words: Vec::new(),
            });
        }
        ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, 0.0], ts.tm);
    }
}

/// Decodes a PDF text string: UTF-16BE with a byte-order mark, otherwise PDFDocEncoding
/// (Latin-1 for the characters that matter here).
pub(crate) fn decode_text_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_be_bytes(*p))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        bytes.iter().map(|&b| b as char).collect()
    }
}

/// Some producers write `/ActualText` that is itself broken: replacement characters, control
/// codes or the same mark twice in a row (seen in InDesign exports). Only Khmer replacements
/// that are well formed are used; anything else leaves the glyphs to be decoded as usual.
pub(crate) fn is_trustworthy_actual_text(text: &str) -> bool {
    let is_mark = |c: char| matches!(c as u32, 0x17B4..=0x17D3 | 0x17DD);
    text.chars().any(crate::khmer::is_khmer_char)
        && !text.chars().any(|c| c == '\u{FFFD}' || c.is_control())
        && !text
            .chars()
            .zip(text.chars().skip(1))
            .any(|(a, b)| a == b && is_mark(a))
}

/// True when the marked-content sequence starting at `ops` (up to its `EMC`) shows exactly one
/// glyph with one font. `/ActualText` is used only there: a single glyph is unambiguous,
/// while producers' multi-glyph replacements overlap khpdf's own cluster handling.
fn shows_single_glyph(ops: &[lopdf::content::Operation], font: Option<&ResolvedFont>) -> bool {
    let two_byte = font.is_some_and(|f| f.is_cid);
    let mut bytes = 0usize;
    let mut depth = 0usize;
    for op in ops {
        match op.operator.as_str() {
            "BMC" | "BDC" => depth += 1,
            "EMC" if depth == 0 => return bytes == if two_byte { 2 } else { 1 },
            "EMC" => depth -= 1,
            "Tf" | "Do" => return false,
            "Tj" | "'" => bytes += op.operands.last().and_then(as_bytes).map_or(0, <[u8]>::len),
            "\"" => bytes += op.operands.get(2).and_then(as_bytes).map_or(0, <[u8]>::len),
            "TJ" => {
                if let Some(Ok(items)) = op.operands.first().map(|o| o.as_array()) {
                    bytes += items
                        .iter()
                        .filter_map(as_bytes)
                        .map(<[u8]>::len)
                        .sum::<usize>();
                }
            }
            _ => {}
        }
    }
    false
}

/// A content stream's `/ActualText` is reliable when at least 90% of its Khmer entries (and
/// at least 20 of them) are well formed. Some producers write it consistently (World Bank,
/// UNICEF); others leave a third of it broken (UNDP, Peace Corps), and there only
/// single-glyph corrections are used.
fn actual_text_is_reliable(ops: &[lopdf::content::Operation]) -> bool {
    let (mut good, mut khmer) = (0usize, 0usize);
    for op in ops.iter().filter(|op| op.operator == "BDC") {
        let Some(text) = op
            .operands
            .get(1)
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"ActualText").ok())
            .and_then(as_bytes)
            .map(decode_text_string)
        else {
            continue;
        };
        if text.chars().any(crate::khmer::is_khmer_char) {
            khmer += 1;
            if is_trustworthy_actual_text(&text) {
                good += 1;
            }
        }
    }
    khmer >= 20 && good * 10 >= khmer * 9
}

/// The bytes a marked-content sequence shows with the current font, up to its `EMC`; `None`
/// when it nests, changes font or draws an XObject.
fn span_bytes(ops: &[lopdf::content::Operation]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for op in ops {
        match op.operator.as_str() {
            "EMC" => return Some(bytes),
            "BMC" | "BDC" | "Tf" | "Do" => return None,
            "Tj" | "'" => bytes.extend_from_slice(op.operands.last().and_then(as_bytes)?),
            "\"" => bytes.extend_from_slice(op.operands.get(2).and_then(as_bytes)?),
            "TJ" => {
                for item in op.operands.first()?.as_array().ok()? {
                    if let Some(b) = as_bytes(item) {
                        bytes.extend_from_slice(b);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// True when the glyphs of the span, decoded as usual, already spell the same letters as the
/// `/ActualText` (in any order, since glyphs are in drawing order): nothing to correct.
fn labels_agree(font: &ResolvedFont, ops: &[lopdf::content::Operation], actual: &str) -> bool {
    let Some(bytes) = span_bytes(ops) else {
        return false;
    };
    let mut decoded: Vec<char> = font
        .decode_bytes(&bytes)
        .iter()
        .flat_map(|(_, text, _, _)| text.chars())
        .filter(|&c| c != crate::khmer::VISUAL_PREBASE_MARK)
        .collect();
    let mut wanted: Vec<char> = actual.chars().collect();
    decoded.sort_unstable();
    wanted.sort_unstable();
    decoded == wanted
}
