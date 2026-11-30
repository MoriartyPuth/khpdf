# khpdf

Pure-Rust Khmer PDF-to-Markdown and JSON extractor designed for real-world Cambodian documents where standard PDF text extractors produce garbled output.

## What it handles

- **Broken or missing `/ToUnicode` CMaps:** Cross-checks suspicious `/ToUnicode` targets (`U+FFFD`, `NUL`, Private Use Area glyphs) against embedded TrueType/OpenType font tables (`cmap`, `post` glyph names, and reverse `GSUB` single/ligature substitutions via `read-fonts`).
- **Legacy Khmer fonts:** Detects and decodes legacy `Limon` (and flags `ABC`/`Khek`) encodings before normalizing to Unicode.
- **Visual-to-logical Khmer cluster reordering:** Reorders visually emitted pre-base vowels (`េ`, `ែ`, `ៃ`), `្រ`, split `េ` + cluster + `ា` (`ោ`), and intra-syllable registers/subscripts into canonical Unicode order.
- **Word-generated Khmer OS PDFs:** Trusts the embedded font over Word's faulty `/ToUnicode` (which labels shared glyphs like the pre-base `្រ` as `ត្រ`), infers subset-dropped glyphs such as `្` from the font's sequential Khmer layout, keeps marks drawn as separate zero-width or lowered fragments attached to their syllable, and rescues strings written in the wrong byte width (ASCII in a two-byte font, glyph IDs in a one-byte font).
- **Stripped font subsets:** Restores Khmer OS subsets that lost their `cmap`/`GSUB` tables from the family's fixed glyph layout (only after it agrees with the PDF's own mappings), maps one-byte symbolic TrueType subsets through their `U+F000` cmap, infers the dropped `្` and `ា` glyphs from their role in GSUB ligatures, and lets a subset with no Khmer mappings borrow from a sibling subset of the same font when their glyph widths match.
- **Layout artefacts:** Drops InDesign's zero-width ligature placeholders that would double a vowel (`កាារ`), and text drawn twice for outline/shadow effects.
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

## Code layout

Each file has one job; module docs at the top of each `mod.rs` describe the flow.

```
src/main.rs              CLI (clap)
src/lib.rs               public API: extract_pdf, extract_pdf_bytes, render_*
src/model.rs             Document / Page / Block / TextSpan types
src/pdf/
  extract.rs             per-page pipeline: resources -> spans -> cleanup -> layout
  content.rs             content-stream interpreter (text state, operators, XObjects)
  emit.rs                glyph runs -> positioned spans, stream-order joining
  overprint.rs           drops text drawn twice (outline/shadow effects)
  resources.rs           page/form resources, sibling font subsets
  font_dict.rs           PDF font dictionary -> ResolvedFont
  font.rs                ResolvedFont: code -> Unicode decoding priority
  tounicode.rs           /ToUnicode CMap parser
  embedded.rs            embedded TrueType/OpenType: cmap, post, widths
  gsub.rs                reverse GSUB, inferred ្ / ា glyphs
  glyph_names.rs         PostScript glyph names, single-byte encodings
  khmer_os_glyphs.rs     built-in Khmer OS glyph layout table
  objects.rs             lopdf helpers, matrices, xref object versions
src/khmer/
  chars.rs               Khmer character classes
  visual.rs              visual-order repairs (pre-base glyphs, below vowels)
  normalize.rs           canonical cluster ordering
  legacy.rs              legacy font detection and entry points
  limon.rs               Limon decoder and glyph table
  encodings.rs           WinAnsi / MacRoman byte tables
src/layout/
  mod.rs                 spans -> blocks
  lines.rs               line grouping and column cells
  classify.rs            heading and list heuristics
  table.rs               table detection
src/render/              Markdown and JSON output
```

## Development

```bash
cargo test
```

Regression tests against real documents read `wb-khmer.pdf` and `ilo-khmer.pdf` from the git-ignored `samples/` folder (or from `KHPDF_SAMPLE_DIR` when set) and are skipped when the files are missing.

Set `KHPDF_DEBUG_SPANS=1` to print every extracted text span (position, size, recovery methods, font) to stderr.
