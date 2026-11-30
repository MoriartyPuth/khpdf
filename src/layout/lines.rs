//! Groups spans into visual lines and splits lines into column cells.

use crate::khmer::{is_khmer_char, normalize_khmer_text};
use crate::model::TextSpan;

#[derive(Debug, Clone)]
pub(crate) struct LineSpan {
    text: String,
    x0: f32,
    x1: f32,
    y: f32,
    font_size: f32,
    bold: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct VisualLine {
    pub(crate) y: f32,
    pub(crate) font_size: f32,
    pub(crate) bold: bool,
    pub(crate) cells: Vec<(f32, f32, String)>,
    pub(crate) full_text: String,
}

pub(crate) fn group_into_lines(spans: &[TextSpan], normalize_khmer: bool) -> Vec<VisualLine> {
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
    items.sort_by(|a, b| b.y.total_cmp(&a.y).then_with(|| a.x0.total_cmp(&b.x0)));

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
                    if gap >= cell_gap_threshold
                        && !ctext.trim().is_empty()
                        && !span.text.trim().is_empty()
                    {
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

pub(crate) fn median_font_size(lines: &[VisualLine]) -> f32 {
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
