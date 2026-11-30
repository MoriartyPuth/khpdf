//! Line classification heuristics: headings and list items.

use crate::layout::lines::VisualLine;

pub(crate) fn infer_heading_level(line: &VisualLine, body_size: f32, text: &str) -> Option<u8> {
    if text.chars().count() > 140 || line.cells.len() > 1 {
        return None;
    }
    let ratio = line.font_size / body_size;
    if ratio >= 1.45 {
        Some(1)
    } else if ratio >= 1.28 {
        Some(2)
    } else if ratio >= 1.15 || (line.bold && ratio >= 1.0 && text.chars().count() <= 80) {
        Some(3)
    } else {
        None
    }
}

pub(crate) fn split_list_item(text: &str) -> Option<(String, String)> {
    let bullets = ['•', '▪', '◦', '-', '*'];
    let mut chars = text.chars();
    if let Some(first) = chars.next() {
        if bullets.contains(&first) {
            let rest = chars.as_str().trim();
            if !rest.is_empty() {
                return Some((first.to_string(), rest.to_string()));
            }
        }
    }

    // Match Khmer/Arabic numbered bullets like `១.` or `1)` or `ក.`.
    if let Some(dot_idx) = text.find(['.', ')']) {
        let prefix = &text[..dot_idx];
        let char_count = prefix.chars().count();
        if (1..=3).contains(&char_count)
            && prefix
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c as u32, 0x17E0..=0x17E9 | 0x1780..=0x17A2))
        {
            let rest = text[dot_idx + 1..].trim();
            if !rest.is_empty() {
                let marker = text[..=dot_idx].to_string();
                return Some((marker, rest.to_string()));
            }
        }
    }

    None
}
