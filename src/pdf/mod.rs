//! PDF parsing: fonts, content streams, and text-span extraction.
//!
//! Flow: `extract` drives each page -> `resources` + `font_dict` build fonts (with `font`,
//! `tounicode`, `embedded`, `gsub`, `glyph_names`, `glyph_shapes`, `khmer_os_glyphs`,
//! `standard_widths`) -> `content` interprets operators -> `emit` builds spans (and words)
//! -> `overprint` cleans duplicates.

mod content;
mod embedded;
mod emit;
mod extract;
mod font;
mod font_dict;
mod glyph_names;
mod glyph_shapes;
mod gsub;
pub mod khmer_os_glyphs;
mod objects;
mod overprint;
mod resources;
mod standard_widths;
mod tounicode;

pub use extract::extract_pdf_bytes;
pub use font::ResolvedFont;
pub use tounicode::parse_to_unicode_cmap;
