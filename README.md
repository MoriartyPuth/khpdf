# khpdf

Pure-Rust Khmer PDF-to-Markdown and JSON extractor designed for real-world Cambodian documents where standard PDF text extractors produce garbled output.

## What it handles

- **Broken or missing `/ToUnicode` CMaps:** Cross-checks suspicious `/ToUnicode` targets (`U+FFFD`, `NUL`, Private Use Area glyphs) against embedded TrueType/OpenType font tables (`cmap`, `post` glyph names, and reverse `GSUB` single/ligature substitutions via `read-fonts`).
- **Legacy Khmer fonts:** Detects and decodes legacy `Limon` (and flags `ABC`/`Khek`) encodings before normalizing to Unicode.
- **Visual-to-logical Khmer cluster reordering:** Reorders visually emitted pre-base vowels (`េ`, `ែ`, `ៃ`), `្រ`, split `េ` + cluster + `ា` (`ោ`), and intra-syllable registers/subscripts into canonical Unicode order.
- **Word-generated Khmer OS PDFs:** Trusts the embedded font over Word's faulty `/ToUnicode` (which labels shared glyphs like the pre-base `្រ` as `ត្រ`), infers subset-dropped glyphs such as `្` from the font's sequential Khmer layout, keeps marks drawn as separate zero-width or lowered fragments attached to their syllable, and rescues strings written in the wrong byte width (ASCII in a two-byte font, glyph IDs in a one-byte font).
- **Split legacy fonts:** Rejoins Limon text that PDF producers split across several font subsets, resolving each byte through the subset's `/ToUnicode` or its MacRoman/WinAnsi base encoding before decoding.
- **Spatial layout & tables:** Reconstructs headings, paragraphs, Khmer/Arabic numbered lists, and multi-column tables into Markdown or structured JSON, and flags image-only pages with `needs_ocr: true`.

## CLI Usage

```bash
# Extract clean Markdown
cargo run -- input.pdf --format md

# Extract structured JSON with font & recovery provenance
cargo run -- input.pdf --format json --pretty

# Inspect embedded fonts, CMaps, and legacy encoding detection
cargo run -- input.pdf --inspect-fonts

# Extract specific pages with page markers
cargo run -- input.pdf --pages 1-3,5 --page-markers -o out.md
```

## Development

```bash
cargo test
```

Regression tests against real documents read `wb-khmer.pdf` and `ilo-khmer.pdf` from the git-ignored `samples/` folder (or from `KHPDF_SAMPLE_DIR` when set) and are skipped when the files are missing.

Set `KHPDF_DEBUG_SPANS=1` to print every extracted text span (position, size, recovery methods, font) to stderr.
