use crate::khmer::{is_khmer_char, normalize_khmer_text};
use crate::model::{Block, TextSpan};

#[derive(Debug, Clone)]
struct LineSpan {
    text: String,
    x0: f32,
    x1: f32,
    y: f32,
    font_size: f32,
    bold: bool,
}

#[derive(Debug, Clone)]
struct VisualLine {
    y: f32,
    font_size: f32,
    bold: bool,
    cells: Vec<(f32, f32, String)>,
    full_text: String,
}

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
            blocks.push(Block::ListItem {
                marker,
                text: rest,
            });
            i += 1;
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

fn group_into_lines(spans: &[TextSpan], normalize_khmer: bool) -> Vec<VisualLine> {
    let mut items: Vec<LineSpan> = spans
        .iter()
        .filter(|s| !s.text.is_empty())
        .map(|s| LineSpan {
            text: s.text.clone(),
            x0: s.x0,
            x1: s.x1,
            y: s.y0,
            font_size: s.font_size.max(1.0),
            bold: s.bold,
        })
        .collect();

    // Sort top-to-bottom (higher PDF Y first), then left-to-right.
    items.sort_by(|a, b| {
        b.y.total_cmp(&a.y)
            .then_with(|| a.x0.total_cmp(&b.x0))
    });

    let mut raw_lines: Vec<Vec<LineSpan>> = Vec::new();
    for item in items {
        let tol = (item.font_size * 0.45).max(2.5);
        if let Some(last_line) = raw_lines.last_mut() {
            let line_y = last_line[0].y;
            if (item.y - line_y).abs() <= tol {
                last_line.push(item);
                continue;
            }
        }
        raw_lines.push(vec![item]);
    }

    raw_lines
        .into_iter()
        .filter_map(|mut line| {
            line.sort_by(|a, b| a.x0.total_cmp(&b.x0));

            let avg_y = line.iter().map(|s| s.y).sum::<f32>() / line.len() as f32;
            let avg_size = line.iter().map(|s| s.font_size).sum::<f32>() / line.len() as f32;
            let bold = line.iter().all(|s| s.bold || s.text.trim().is_empty());

            // Split into horizontal cells whenever there is a large column gap.
            let cell_gap_threshold = (avg_size * 1.4).max(14.0);
            let word_gap_threshold = (avg_size * 0.22).max(2.0);

            let mut cells: Vec<(f32, f32, String)> = Vec::new();
            for span in line {
                if let Some((_cx0, cx1, ctext)) = cells.last_mut() {
                    let gap = span.x0 - *cx1;
                    if gap >= cell_gap_threshold && !ctext.trim().is_empty() && !span.text.trim().is_empty() {
                        cells.push((span.x0, span.x1, span.text));
                    } else {
                        // Khmer marks word breaks with explicit spaces, not positioning.
                        let khmer_join = ctext.chars().last().is_some_and(is_khmer_char)
                            && span.text.chars().next().is_some_and(is_khmer_char)
                            && gap < avg_size;
                        if gap >= word_gap_threshold
                            && !khmer_join
                            && !ctext.ends_with(' ')
                            && !span.text.starts_with(' ')
                        {
                            ctext.push(' ');
                        }
                        ctext.push_str(&span.text);
                        *cx1 = cx1.max(span.x1);
                    }
                } else {
                    cells.push((span.x0, span.x1, span.text));
                }
            }

            let cleaned_cells: Vec<(f32, f32, String)> = cells
                .into_iter()
                .map(|(x0, x1, txt)| {
                    let norm = if normalize_khmer {
                        normalize_khmer_text(txt.trim())
                    } else {
                        txt.trim().to_string()
                    };
                    (x0, x1, norm)
                })
                .filter(|(_, _, t)| !t.is_empty())
                .collect();

            if cleaned_cells.is_empty() {
                return None;
            }

            let full_text = cleaned_cells
                .iter()
                .map(|(_, _, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("  ");

            Some(VisualLine {
                y: avg_y,
                font_size: avg_size,
                bold,
                cells: cleaned_cells,
                full_text,
            })
        })
        .collect()
}

fn median_font_size(lines: &[VisualLine]) -> f32 {
    // Character-weighted median so short display titles do not skew body font size.
    let mut entries: Vec<(f32, usize)> = lines
        .iter()
        .map(|l| (l.font_size, l.full_text.chars().count().max(1)))
        .collect();
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));

    let total_weight: usize = entries.iter().map(|(_, w)| *w).sum();
    let target = total_weight / 2;
    let mut acc = 0usize;
    for (size, w) in entries {
        acc += w;
        if acc >= target {
            return size.max(1.0);
        }
    }
    12.0
}

fn infer_heading_level(line: &VisualLine, body_size: f32, text: &str) -> Option<u8> {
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

fn split_list_item(text: &str) -> Option<(String, String)> {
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

fn find_table_run(lines: &[VisualLine], start: usize) -> usize {
    let mut end = start + 1;
    while end < lines.len() {
        if lines[end].cells.len() < 2 {
            break;
        }
        let gap = (lines[end - 1].y - lines[end].y).abs();
        if gap > lines[end].font_size * 3.0 {
            break;
        }
        end += 1;
    }
    end
}

fn build_table(rows_lines: &[VisualLine]) -> Block {
    // Cluster column X-anchors across all rows so sparse cells stay aligned.
    let mut anchors: Vec<f32> = Vec::new();
    for line in rows_lines {
        for (x0, _, _) in &line.cells {
            if !anchors.iter().any(|&a| (a - x0).abs() <= 18.0) {
                anchors.push(*x0);
            }
        }
    }
    anchors.sort_by(|a, b| a.total_cmp(b));
    let num_cols = anchors.len().max(1);

    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows_lines.len());
    for line in rows_lines {
        let mut row = vec![String::new(); num_cols];
        for (x0, _, text) in &line.cells {
            let col_idx = anchors
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| (*a - x0).abs().total_cmp(&(*b - x0).abs()))
                .map(|(idx, _)| idx)
                .unwrap_or(0);
            if !row[col_idx].is_empty() {
                row[col_idx].push(' ');
            }
            row[col_idx].push_str(text);
        }
        grid.push(row);
    }

    let headers = grid.remove(0);
    Block::Table { headers, rows: grid }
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
}
