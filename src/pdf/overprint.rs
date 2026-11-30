//! Removes text drawn twice for outline, shadow or fake-bold effects.

use crate::model::TextSpan;

/// Removes spans that repeat an earlier span's text at (almost) the same place: outline +
/// fill or shadow effects draw a line twice, once glyph by glyph and once as a whole string,
/// so only the assembled spans can be compared. Returns how many were dropped.
pub(crate) fn drop_overprinted_spans(spans: &mut Vec<TextSpan>) -> usize {
    let before = spans.len();
    let mut kept: Vec<TextSpan> = Vec::with_capacity(spans.len());
    for span in spans.drain(..) {
        let tol = (span.font_size * 0.12).max(2.5);
        let duplicate = !span.text.trim().is_empty()
            && kept.iter().rev().take(400).any(|k| {
                k.text == span.text
                    && (k.x0 - span.x0).abs() <= tol
                    && (k.x1 - span.x1).abs() <= tol
                    && (k.y0 - span.y0).abs() <= tol
            });
        if !duplicate {
            kept.push(span);
        }
    }
    *spans = kept;
    before - spans.len()
}
