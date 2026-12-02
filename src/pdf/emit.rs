//! Turns decoded glyph runs into positioned spans, joining fragments in stream order.

use crate::model::{RecoveryMethod, TextSpan, Word};
use crate::pdf::content::{SpanCollector, TextState};
use crate::pdf::font::ResolvedFont;
use crate::pdf::objects::{mul_matrix, transform_point};

impl SpanCollector<'_> {
    pub(crate) fn emit_text_bytes(
        &mut self,
        bytes: &[u8],
        font: Option<&ResolvedFont>,
        ctm: [f32; 6],
        ts: &mut TextState,
    ) {
        if bytes.is_empty() {
            return;
        }

        let tm_start = ts.tm;
        let start_matrix = mul_matrix(mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, ts.rise], ts.tm), ctm);
        let scale_h = ts.horiz_scale / 100.0;

        let mut methods: Vec<RecoveryMethod> = Vec::new();
        let mut total_advance = 0.0f32;
        // `(text, start, end)` along the baseline in text space. Producers often draw a
        // whole table row as one string, stretching spaces across the columns; a space
        // wider than this starts a new segment so each cell stays its own span.
        let column_gap = 1.2 * ts.font_size * scale_h;
        let mut segments: Vec<(String, f32, f32)> = vec![(String::new(), 0.0, 0.0)];
        // With `ExtractOptions::words`: each segment's words as `(text, start, end)` along the
        // baseline. A word ends at a whitespace glyph; zero-width marks join the word they
        // follow without widening it.
        let track_words = self.options.words;
        let mut segment_words: Vec<Vec<(String, f32, f32)>> = vec![Vec::new()];
        let mut in_word = false;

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
            let mut decoded = f.decode_bytes(bytes);
            // Inside a single-glyph marked-content sequence with `/ActualText`, the producer
            // has said what the glyph means.
            // Only a visible glyph the font itself could not name (decoded from the PDF's
            // label) is replaced; where the font knows the glyph, the font still wins.
            if let Some(actual) = self.marked_content.iter_mut().flatten().next() {
                for (i, (_, chunk, method, width)) in decoded.iter_mut().enumerate() {
                    if actual.whole_span {
                        *method = RecoveryMethod::ActualText;
                        if actual.emitted {
                            chunk.clear();
                        } else {
                            actual.emitted = true;
                            *chunk = actual.text.clone();
                        }
                        continue;
                    }
                    if !matches!(
                        *method,
                        RecoveryMethod::ToUnicode | RecoveryMethod::RawFallback
                    ) {
                        continue;
                    }
                    // Some producers put a whole cluster's text (`និ`) on its first glyph (`ន`)
                    // while the other glyphs keep their own labels; that extends the label
                    // rather than correcting it, and would double the marks.
                    let label = chunk.trim_start_matches(crate::khmer::VISUAL_PREBASE_MARK);
                    let starts_with_consonant = label
                        .chars()
                        .next()
                        .is_some_and(|c| matches!(c as u32, 0x1780..=0x17B3));
                    if starts_with_consonant && actual.text.starts_with(label) {
                        continue;
                    }
                    *method = RecoveryMethod::ActualText;
                    if i == 0 && !actual.emitted {
                        actual.emitted = true;
                        let mut text = actual.text.clone();
                        if *width > 0.0 && matches!(text.as_str(), "េ" | "ែ" | "ៃ" | "្រ")
                        {
                            text.insert(0, crate::khmer::VISUAL_PREBASE_MARK);
                        }
                        *chunk = text;
                    } else {
                        chunk.clear();
                    }
                }
            }
            for (code, chunk, method, width_1000) in decoded {
                // InDesign-style shaping replaces `ភ` + `ា` with a ligature glyph (`ភា`, `ទៅ`)
                // plus a zero-width placeholder (`nospace`) that `/ToUnicode` labels with the
                // absorbed vowel, sometimes after an intervening subscript and often in a
                // separate string. A zero-width vowel the current syllable already has adds
                // nothing.
                let redundant =
                    width_1000 == 0.0 && syllable_already_has_vowel(&self.syllable_text, &chunk);
                if !redundant {
                    let visible = chunk.trim_start_matches(crate::khmer::VISUAL_PREBASE_MARK);
                    let starts_syllable = visible
                        .chars()
                        .next()
                        .is_some_and(|c| matches!(c as u32, 0x1780..=0x17B3));
                    if starts_syllable
                        || !visible
                            .chars()
                            .next()
                            .is_some_and(crate::khmer::is_khmer_char)
                    {
                        self.syllable_text.clear();
                    }
                    self.syllable_text.push_str(visible);
                }
                if redundant {
                    continue;
                }
                if !methods.contains(&method) {
                    methods.push(method);
                }
                let word_extra = if code == 0x20 { ts.word_space } else { 0.0 };
                let dx =
                    ((width_1000 / 1000.0) * ts.font_size + ts.char_space + word_extra) * scale_h;
                let glyph_start = total_advance;
                total_advance += dx;
                let is_space = chunk.chars().all(char::is_whitespace);
                if track_words && !chunk.is_empty() {
                    let words = segment_words.last_mut().expect("at least one segment");
                    match (is_space, in_word, words.last_mut()) {
                        (true, _, _) => in_word = false,
                        (false, true, Some(word)) => {
                            word.0.push_str(&chunk);
                            word.2 = word.2.max(total_advance);
                        }
                        _ => {
                            words.push((chunk.clone(), glyph_start, total_advance));
                            in_word = true;
                        }
                    }
                }
                let current = segments.last_mut().expect("at least one segment");
                if dx > column_gap && is_space && !current.0.trim().is_empty() {
                    // Keep the space on the closing segment: if the segments are rejoined
                    // (a justified line, not a table), the word break survives.
                    current.0.push_str(&chunk);
                    segments.push((String::new(), total_advance, total_advance));
                    segment_words.push(Vec::new());
                } else {
                    current.0.push_str(&chunk);
                    current.2 = total_advance;
                }
            }
        } else {
            let fallback = String::from_utf8_lossy(bytes).into_owned();
            total_advance = (fallback.chars().count() as f32) * ts.font_size * 0.5 * scale_h;
            segment_words = vec![fallback
                .split_whitespace()
                .next()
                .map(|_| vec![(fallback.trim().to_string(), 0.0, total_advance)])
                .unwrap_or_default()];
            segments = vec![(fallback, 0.0, total_advance)];
            methods.push(RecoveryMethod::RawFallback);
        }

        ts.tm = mul_matrix([1.0, 0.0, 0.0, 1.0, total_advance, 0.0], ts.tm);
        let effective_size = (ts.font_size * start_matrix[3].hypot(start_matrix[2])).max(1.0);
        let text_chars: usize = segments.iter().map(|(t, _, _)| t.chars().count()).sum();
        if text_chars == 0 {
            return;
        }

        // Baseline direction in device space: 0 right, 1 up, 2 left, 3 down.
        let (dx, dy) = (start_matrix[0], start_matrix[1]);
        let direction = if dx.abs() >= dy.abs() {
            if dx >= 0.0 {
                0
            } else {
                2
            }
        } else if dy > 0.0 {
            1
        } else {
            3
        };
        self.direction_votes[direction] += text_chars;

        let legacy = font.and_then(|f| f.legacy_family);
        let at = |offset: f32| {
            let m = mul_matrix(
                mul_matrix([1.0, 0.0, 0.0, 1.0, offset, ts.rise], tm_start),
                ctm,
            );
            transform_point(m, 0.0, 0.0)
        };
        // A word's box: the four corners of its run from the font's descent to its ascent,
        // through the text and page matrices (so it also holds for rotated text).
        let (ascent, descent) = font.map_or((1000.0, -400.0), |f| (f.ascent, f.descent));
        let word_box = |(text, start, end): (String, f32, f32)| {
            let corner = |offset: f32, rise_1000: f32| {
                let rise = ts.rise + rise_1000 / 1000.0 * ts.font_size;
                let m = mul_matrix(
                    mul_matrix([1.0, 0.0, 0.0, 1.0, offset, rise], tm_start),
                    ctm,
                );
                transform_point(m, 0.0, 0.0)
            };
            let corners = [
                corner(start, descent),
                corner(start, ascent),
                corner(end, descent),
                corner(end, ascent),
            ];
            let xs = corners.map(|c| c[0]);
            let ys = corners.map(|c| c[1]);
            Word {
                text,
                x0: xs.iter().copied().fold(f32::INFINITY, f32::min),
                y0: ys.iter().copied().fold(f32::INFINITY, f32::min),
                x1: xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                y1: ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            }
        };
        for ((text, start, end), words) in segments.into_iter().zip(segment_words) {
            if text.is_empty() {
                continue;
            }
            let words: Vec<Word> = words.into_iter().map(word_box).collect();
            let [x0, y0] = at(start);
            let [x1, _] = at(end);
            let (lo, hi) = (x0.min(x1), x0.max(x1));
            if self.try_extend_span(&text, &words, legacy, lo, hi, y0, effective_size, &methods) {
                continue;
            }
            self.spans.push(TextSpan {
                text,
                x0: lo,
                y0,
                x1: hi,
                y1: y0 + effective_size,
                font_name: font.map(|f| f.base_font.clone()).unwrap_or_default(),
                font_size: effective_size,
                bold: font.is_some_and(|f| f.bold),
                recovery_methods: methods.clone(),
                legacy,
                words,
            });
        }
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
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_extend_span(
        &mut self,
        text: &str,
        words: &[Word],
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
        let y_tol = if marks_only && khmer_join {
            tol * 0.8
        } else {
            tol * 0.3
        };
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
        // The fragment's first word continues the span's last word unless a space separates
        // them (one the PDF drew, or the one just inserted for a gap).
        let mut words = words.iter();
        if !last.text.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace) {
            if let (Some(prev), Some(first)) = (last.words.last_mut(), words.as_slice().first()) {
                prev.text.push_str(&first.text);
                prev.x0 = prev.x0.min(first.x0);
                prev.y0 = prev.y0.min(first.y0);
                prev.x1 = prev.x1.max(first.x1);
                prev.y1 = prev.y1.max(first.y1);
                words.next();
            }
        }
        last.words.extend(words.cloned());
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

/// True when `glyph_text` is a single Khmer dependent vowel the syllable already contains,
/// directly or as part of a two-part vowel (`ា` inside `ោ`/`ៅ`, `ី` inside `ើ`).
pub(crate) fn syllable_already_has_vowel(syllable: &str, glyph_text: &str) -> bool {
    let mut chars = glyph_text.chars();
    let (Some(v), None) = (chars.next(), chars.next()) else {
        return false;
    };
    if !matches!(v as u32, 0x17B6..=0x17C5) {
        return false;
    }
    syllable.chars().any(|c| {
        c == v
            || (v == '\u{17B6}' && matches!(c, '\u{17C4}' | '\u{17C5}'))
            || (v == '\u{17B8}' && c == '\u{17BE}')
    })
}

/// A one-byte, non-legacy font whose string is an even-length run of
/// big-endian u16 values in the low glyph range (high byte 0..=3) containing control bytes,
/// which no one-byte text encoding would produce.
pub(crate) fn looks_like_misplaced_glyph_ids(font: &ResolvedFont, bytes: &[u8]) -> bool {
    !font.is_cid
        && font.legacy_family.is_none()
        && bytes.len() >= 2
        && bytes.len().is_multiple_of(2)
        && bytes.as_chunks::<2>().0.iter().all(|pair| pair[0] <= 0x03)
        && bytes.iter().any(|&b| b < 0x20)
}
