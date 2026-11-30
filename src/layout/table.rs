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
    let columns = column_intervals(rows_lines);
    let num_cols = columns.len().max(1);

    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows_lines.len());
    for line in rows_lines {
        let mut row = vec![String::new(); num_cols];
        for &(x0, x1, ref text) in &line.cells {
            let col_idx = best_column(&columns, x0, x1);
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

/// Derives column extents from the horizontal span of every cell. Columns are matched by
/// overlap, not by left edge, because headers are usually centred while data is left- or
/// right-aligned. The first row (typically the header) is placed last so the data rows
/// define the columns. A cell that overlaps several columns (a spanning header) joins none
/// of them, so it cannot merge neighbouring columns.
fn column_intervals(rows_lines: &[VisualLine]) -> Vec<(f32, f32)> {
    let mut columns: Vec<(f32, f32)> = Vec::new();
    let order = (1..rows_lines.len()).chain(std::iter::once(0));
    for (row, line) in order.map(|i| (i, &rows_lines[i])) {
        for &(x0, x1, _) in &line.cells {
            let hits: Vec<usize> = columns
                .iter()
                .enumerate()
                .filter(|(_, &(c0, c1))| overlap(c0, c1, x0, x1) > 0.0)
                .map(|(i, _)| i)
                .collect();
            match hits.as_slice() {
                // A header that overlaps no data column (centred far from short,
                // left-aligned values) joins the nearest column instead of adding one.
                [] if row == 0 && !columns.is_empty() => {}
                [] => columns.push((x0, x1)),
                [only] => {
                    let c = &mut columns[*only];
                    *c = (c.0.min(x0), c.1.max(x1));
                }
                _ => {}
            }
        }
    }
    columns.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Widening can make two columns touch; fold those together.
    let mut merged: Vec<(f32, f32)> = Vec::with_capacity(columns.len());
    for c in columns {
        match merged.last_mut() {
            Some(last) if overlap(last.0, last.1, c.0, c.1) > 0.0 => last.1 = last.1.max(c.1),
            _ => merged.push(c),
        }
    }
    merged
}

/// The column a cell overlaps most, or the nearest one by centre if it overlaps none.
fn best_column(columns: &[(f32, f32)], x0: f32, x1: f32) -> usize {
    let centre = (x0 + x1) / 2.0;
    columns
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            let (oa, ob) = (overlap(a.0, a.1, x0, x1), overlap(b.0, b.1, x0, x1));
            oa.total_cmp(&ob).then_with(|| {
                let da = ((a.0 + a.1) / 2.0 - centre).abs();
                let db = ((b.0 + b.1) / 2.0 - centre).abs();
                db.total_cmp(&da)
            })
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}
