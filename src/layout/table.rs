//! Table detection and column alignment.

use crate::layout::lines::VisualLine;
use crate::model::Block;

pub(crate) fn find_table_run(lines: &[VisualLine], start: usize) -> usize {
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

pub(crate) fn build_table(rows_lines: &[VisualLine]) -> Block {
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
    Block::Table {
        headers,
        rows: grid,
    }
}
