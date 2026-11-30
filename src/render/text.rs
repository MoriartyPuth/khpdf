use crate::model::{Block, Document, ExtractOptions};

/// Renders an extracted `Document` as plain text: no Markdown symbols, one blank line
/// between blocks, table cells separated by tabs. Handy for search indexes and NLP.
pub fn render_text(doc: &Document, options: &ExtractOptions) -> String {
    let mut out = String::new();
    for (idx, page) in doc.pages.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        if options.page_markers {
            out.push_str(&format!("[Page {}]\n\n", page.number));
        }
        if page.needs_ocr {
            out.push_str(&format!(
                "[Page {} is a scanned image; no text layer to extract]",
                page.number
            ));
            continue;
        }
        let blocks: Vec<String> = page
            .blocks
            .iter()
            .map(|block| match block {
                Block::Heading { text, .. } | Block::Paragraph { text } => text.clone(),
                Block::ListItem { marker, text } => format!("{marker} {text}"),
                Block::Table { headers, rows } => std::iter::once(headers)
                    .chain(rows)
                    .map(|row| row.join("\t").trim_end().to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            })
            .collect();
        out.push_str(&blocks.join("\n\n"));
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}
