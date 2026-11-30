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
/// right-aligned. See the comments inside for the order cells are placed in.
fn column_intervals(rows_lines: &[VisualLine]) -> Vec<(f32, f32)> {
    // Data cells define the columns, narrowest first: they show where columns really are,
    // so a wide cell (two cells drawn close together, or a spanning title) met later
    // overlaps several columns and joins none instead of fusing them.
    let mut data: Vec<(f32, f32)> = rows_lines
        .iter()
        .skip(1)
        .flat_map(|line| line.cells.iter().map(|&(x0, x1, _)| (x0, x1)))
        .collect();
    data.sort_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));

    let mut columns: Vec<(f32, f32)> = Vec::new();
    for (x0, x1) in data {
        match overlapping(&columns, x0, x1).as_slice() {
            [] => columns.push((x0, x1)),
            [only] => widen(&mut columns[*only], x0, x1),
            _ => {}
        }
    }

    // Header cells: those overlapping a column claim it first. A header that overlaps none
    // (centred far from short, left-aligned values) then joins the nearest unclaimed
    // column, or adds its own if that one is taken.
    let header: Vec<(f32, f32)> = rows_lines
        .first()
        .map(|line| line.cells.iter().map(|&(x0, x1, _)| (x0, x1)).collect())
        .unwrap_or_default();
    let mut claimed = std::collections::HashSet::new();
    let mut loose = Vec::new();
    for &(x0, x1) in &header {
        match overlapping(&columns, x0, x1).as_slice() {
            [] => loose.push((x0, x1)),
            [only] => {
                claimed.insert(*only);
                widen(&mut columns[*only], x0, x1);
            }
            _ => {}
        }
    }
    for (x0, x1) in loose {
        if columns.is_empty() {
            columns.push((x0, x1));
            continue;
        }
        let nearest = best_column(&columns, x0, x1);
        if !claimed.insert(nearest) {
            columns.push((x0, x1));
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

fn overlapping(columns: &[(f32, f32)], x0: f32, x1: f32) -> Vec<usize> {
    columns
        .iter()
        .enumerate()
        .filter(|(_, &(c0, c1))| overlap(c0, c1, x0, x1) > 0.0)
        .map(|(i, _)| i)
        .collect()
}

fn widen(column: &mut (f32, f32), x0: f32, x1: f32) {
    *column = (column.0.min(x0), column.1.max(x1));
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(y: f32, cells: &[(f32, f32, &str)]) -> VisualLine {
        VisualLine {
            y,
            font_size: 12.0,
            bold: false,
            cells: cells
                .iter()
                .map(|&(a, b, t)| (a, b, t.to_string()))
                .collect(),
            full_text: String::new(),
        }
    }

    fn table(rows: &[VisualLine]) -> (Vec<String>, Vec<Vec<String>>) {
        match build_table(rows) {
            Block::Table { headers, rows } => (headers, rows),
            other => panic!("not a table: {other:?}"),
        }
    }

    /// Centred headers over left-aligned data (LICADHO 2004, page 37).
    #[test]
    fn centred_headers_join_left_aligned_columns() {
        let (h, r) = table(&[
            row(
                100.0,
                &[(160.0, 260.0, "ប្រភេទម្ហូបអាហារ"), (400.0, 440.0, "បរិមាណ")],
            ),
            row(85.0, &[(120.0, 150.0, "អង្ករ"), (330.0, 380.0, "៥៥០ ក្រាម")]),
            row(
                70.0,
                &[
                    (120.0, 260.0, "ត្រីសាប ឫត្រីប្រៃ ឫ សាច់"),
                    (330.0, 380.0, "១៥០ ក្រាម"),
                ],
            ),
        ]);
        assert_eq!(h, ["ប្រភេទម្ហូបអាហារ", "បរិមាណ"]);
        assert_eq!(r[0], ["អង្ករ", "៥៥០ ក្រាម"]);
    }

    /// A column that only the header fills must not swallow its neighbour (World Bank
    /// acronyms: ADB | Asian Development Bank | Khmer).
    #[test]
    fn header_only_column_stays_separate() {
        let (h, r) = table(&[
            row(
                100.0,
                &[
                    (72.0, 94.0, "ADB"),
                    (126.0, 232.0, "Asian Development Bank"),
                    (300.0, 380.0, "ធនាគារ"),
                ],
            ),
            row(85.0, &[(72.0, 94.0, "CBO"), (300.0, 380.0, "សហគមន៍")]),
        ]);
        assert_eq!(h, ["ADB", "Asian Development Bank", "ធនាគារ"]);
        assert_eq!(r[0], ["CBO", "", "សហគមន៍"]);
    }

    /// A wide cell spanning two columns does not fuse them.
    #[test]
    fn spanning_cell_does_not_merge_columns() {
        let (_, r) = table(&[
            row(100.0, &[(72.0, 90.0, "A"), (150.0, 200.0, "B")]),
            row(85.0, &[(72.0, 90.0, "1"), (150.0, 200.0, "2")]),
            row(70.0, &[(72.0, 210.0, "a long cell across both")]),
        ]);
        assert_eq!(r[0], ["1", "2"]);
        assert_eq!(r[1].len(), 2);
    }
}
