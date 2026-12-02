//! Layout reconstruction: spans -> lines -> headings, paragraphs, lists, and tables.

mod classify;
mod lines;
mod table;

use crate::khmer::normalize_khmer_text;
use crate::layout::classify::{infer_heading_level, split_list_item};
use crate::layout::lines::{group_into_lines, median_font_size};
use crate::layout::table::{build_table, find_table_run};
use crate::model::{Block, TextSpan};

/// Reconstructs structured `Block`s (headings, paragraphs, lists, tables) from positioned spans.
pub fn reconstruct_blocks(spans: &[TextSpan], normalize_khmer: bool) -> Vec<Block> {
    if spans.is_empty() {
        return Vec::new();
    }

    let lines = group_into_lines(spans, normalize_khmer);
    if lines.is_empty() {
        return Vec::new();
    }

    let body_size = median_font_size(&lines);
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Check for a contiguous multi-column table (2+ rows with >=2 aligned cells).
        if lines[i].cells.len() >= 2 {
            let table_end = find_table_run(&lines, i);
            if table_end - i >= 2 {
                blocks.push(build_table(&lines[i..table_end]));
                i = table_end;
                continue;
            }
        }

        let line = &lines[i];
        let trimmed = line.full_text.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Heading heuristic: larger font size than body text (and reasonably concise).
        if let Some(level) = infer_heading_level(line, body_size, trimmed) {
            blocks.push(Block::Heading {
                level,
                text: trimmed.to_string(),
            });
            i += 1;
            continue;
        }

        // List item heuristic: bullet or Khmer/Arabic numeral marker.
        if let Some((marker, rest)) = split_list_item(trimmed) {
            // A long bulleted item wraps onto lines indented past its bullet; keep them with it.
            // Only after symbol bullets: numbered markers also start section headings
            // (`១. ២ ...`), whose next line is a new paragraph.
            let marker_x = line_left(line);
            let bullet = matches!(marker.as_str(), "•" | "▪" | "◦");
            let mut text = rest;
            let mut prev_y = line.y;
            let mut j = i + 1;
            while bullet && j < lines.len() {
                let next = &lines[j];
                let next_trimmed = next.full_text.trim();
                // No heading test here: a line indented past the marker and set close below
                // it continues the item, even when its size differs from the page's median
                // (small bullets pull that median down in Limon documents set at 22pt).
                if next_trimmed.is_empty()
                    || next.cells.len() >= 2
                    || split_list_item(next_trimmed).is_some()
                    || (prev_y - next.y).abs() > body_size.max(next.font_size) * 1.85
                    || line_left(next) < marker_x + body_size * 0.5
                    // just past the bullet, not a line of the next column
                    || line_left(next) > marker_x + body_size * 3.0
                {
                    break;
                }
                if !text.ends_with(' ') {
                    text.push(' ');
                }
                text.push_str(next_trimmed);
                prev_y = next.y;
                j += 1;
            }
            let text = if normalize_khmer {
                normalize_khmer_text(&text)
            } else {
                text
            };
            blocks.push(Block::ListItem { marker, text });
            i = j;
            continue;
        }

        // Group consecutive body lines into a single paragraph when line spacing is tight.
        let mut para = trimmed.to_string();
        let mut prev_y = line.y;
        let mut j = i + 1;
        while j < lines.len() {
            let next = &lines[j];
            let next_trimmed = next.full_text.trim();
            if next_trimmed.is_empty()
                || next.cells.len() >= 2
                || infer_heading_level(next, body_size, next_trimmed).is_some()
                || split_list_item(next_trimmed).is_some()
            {
                break;
            }
            let gap = (prev_y - next.y).abs();
            if gap > body_size * 1.85 {
                break;
            }
            // Khmer does not always insert ASCII spaces between words, but lines broken at
            // margins between separate words should be joined cleanly.
            if !para.ends_with(' ') && !next_trimmed.starts_with(' ') {
                para.push(' ');
            }
            para.push_str(next_trimmed);
            prev_y = next.y;
            j += 1;
        }

        let final_para = if normalize_khmer {
            normalize_khmer_text(&para)
        } else {
            para
        };
        blocks.push(Block::Paragraph { text: final_para });
        i = j;
    }

    blocks
}

/// Left edge of a line's text.
fn line_left(line: &crate::layout::lines::VisualLine) -> f32 {
    line.cells.iter().map(|c| c.0).fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RecoveryMethod;

    fn span(text: &str, x0: f32, x1: f32, y: f32, size: f32) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            x0,
            y0: y,
            x1,
            y1: y + size,
            font_name: "KhmerOS".to_string(),
            font_size: size,
            bold: false,
            recovery_methods: vec![RecoveryMethod::ToUnicode],
            legacy: None,
            words: Vec::new(),
        }
    }

    #[test]
    fn merges_split_khmer_clusters_across_spans_and_detects_table() {
        let spans = vec![
            span("សេចក្តីជូនដំណឹង", 72.0, 220.0, 760.0, 18.0),
            // Split pre-base vowel `េ` + `ក` in two adjacent spans
            span("េ", 72.0, 77.0, 720.0, 12.0),
            span("ក", 77.0, 84.0, 720.0, 12.0),
            // 2x2 table
            span("ល.រ", 72.0, 100.0, 680.0, 12.0),
            span("ឈ្មោះ", 200.0, 250.0, 680.0, 12.0),
            span("១", 72.0, 82.0, 660.0, 12.0),
            span("ភ្នំពេញ", 200.0, 260.0, 660.0, 12.0),
        ];

        let blocks = reconstruct_blocks(&spans, true);
        assert_eq!(blocks.len(), 3);
        assert!(matches!(&blocks[0], Block::Heading { level: 1, .. }));
        assert_eq!(
            blocks[1],
            Block::Paragraph {
                text: "កេ".to_string()
            }
        );
        assert_eq!(
            blocks[2],
            Block::Table {
                headers: vec!["ល.រ".to_string(), "ឈ្មោះ".to_string()],
                rows: vec![vec!["១".to_string(), "ភ្នំពេញ".to_string()]],
            }
        );
    }

    /// A bulleted item that wraps keeps its indented lines; a numbered section heading does
    /// not swallow the paragraph after it, and a line far to the right is another column.
    #[test]
    fn bulleted_items_keep_their_wrapped_lines() {
        let spans = vec![
            span("• ការពារ", 100.0, 300.0, 700.0, 12.0),
            span("សិទ្ធិមនុស្ស។", 118.0, 300.0, 684.0, 12.0),
            span("• ការអប់រំ", 100.0, 300.0, 668.0, 12.0),
            span("១. ២ គម្រោង", 100.0, 300.0, 640.0, 12.0),
            span("គម្រោងមានគោលបំណង", 118.0, 300.0, 624.0, 12.0),
        ];
        let blocks = reconstruct_blocks(&spans, true);
        assert_eq!(
            blocks[0],
            Block::ListItem {
                marker: "•".to_string(),
                text: "ការពារ សិទ្ធិមនុស្ស។".to_string()
            }
        );
        assert_eq!(
            blocks[1],
            Block::ListItem {
                marker: "•".to_string(),
                text: "ការអប់រំ".to_string()
            }
        );
        assert!(matches!(&blocks[2], Block::ListItem { marker, .. } if marker == "១."));
        assert_eq!(
            blocks[3],
            Block::Paragraph {
                text: "គម្រោងមានគោលបំណង".to_string()
            }
        );
    }
}
