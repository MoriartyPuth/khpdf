use crate::model::{Block, Document, ExtractOptions};

/// Renders an extracted `Document` as clean Markdown.
pub fn render_markdown(doc: &Document, options: &ExtractOptions) -> String {
    let mut out = String::new();

    for (idx, page) in doc.pages.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        if options.page_markers {
            out.push_str(&format!("<!-- Page {} -->\n\n", page.number));
        }
        if page.needs_ocr {
            out.push_str(&format!(
                "> *[Page {} appears to be image-only / scanned; OCR required]*",
                page.number
            ));
            continue;
        }

        for (b_idx, block) in page.blocks.iter().enumerate() {
            if b_idx > 0 {
                out.push_str("\n\n");
            }
            match block {
                Block::Heading { level, text } => {
                    let hashes = "#".repeat((*level).clamp(1, 6) as usize);
                    out.push_str(&format!("{hashes} {text}"));
                }
                Block::Paragraph { text } => {
                    out.push_str(text);
                }
                Block::ListItem { marker, text } => {
                    let md_marker = if marker.chars().all(|c| !c.is_alphanumeric()) {
                        "-"
                    } else {
                        marker.as_str()
                    };
                    out.push_str(&format!("{md_marker} {text}"));
                }
                Block::Table { headers, rows } => {
                    out.push_str(&render_table(headers, rows));
                }
            }
        }
    }

    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn render_table(headers: &[String], rows: &[Vec<String>]) -> String {
    let cols = headers.len().max(1);
    let mut out = String::new();

    out.push('|');
    for h in headers {
        out.push_str(&format!(" {} |", escape_pipes(h)));
    }
    out.push('\n');

    out.push('|');
    for _ in 0..cols {
        out.push_str(" --- |");
    }

    for row in rows {
        out.push('\n');
        out.push('|');
        for idx in 0..cols {
            let cell = row.get(idx).map(String::as_str).unwrap_or("");
            out.push_str(&format!(" {} |", escape_pipes(cell)));
        }
    }

    out
}

fn escape_pipes(s: &str) -> String {
    s.replace('|', "\\|")
}
