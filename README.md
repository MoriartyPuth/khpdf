# khpdf (អក្សរ)

**Clean Khmer text out of PDFs that copy-paste mangles.** khpdf reads the fonts inside a PDF
and gives back correct Khmer Unicode as Markdown or JSON. It is a small Rust command-line tool
and library, and it also runs in your browser.

*អក្សរ* means "letters, script": what most PDF tools lose on the way out.

**Try it:** [moriartyputh.github.io/khpdf](https://moriartyputh.github.io/khpdf/). Drop in a
PDF; it is converted on your own computer and never uploaded.

| Same page, two tools | Standard extraction (`pdftotext`) | khpdf |
| --- | --- | --- |
| World Bank 2016 (Word) | ការររៀបចំត្រកបខ័ណឌត្ររប់ត្ររង | ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រង |
| UNDP 2024 (InDesign) | កាារអភិិវឌ្ឍឍមនុុស្សស | ការអភិវឌ្ឍមនុស្ស |
| ILO manual (Limon font) | `esckþIEføgGMNrKuN` | សេចក្តីថ្លែងអំណរគុណ |
| ADB 2014 (stripped font) | ប្រពេសពនេះ អាតទញប្រពោជន៍ | ប្រទេសនេះ អាចទាញប្រយោជន៍ |

Every row is real output from a public document. Each problem khpdf fixes was found in a
real Cambodian PDF and has a regression test.

## Install

```bash
cargo install --git https://github.com/MoriartyPuth/khpdf
```

Needs Rust 1.88 or newer ([rustup.rs](https://rustup.rs)). One small binary, no system
libraries, works offline.

## Use

```bash
khpdf report.pdf                          # Markdown to the terminal
khpdf report.pdf -o report.md             # ... or to a file
khpdf report.pdf --format json --pretty   # structured JSON
khpdf report.pdf --pages 1-3,5 --page-markers
khpdf report.pdf --inspect-fonts          # what fonts are inside, and how each is decoded
```

Markdown keeps headings, paragraphs, numbered lists and tables. JSON adds, per page, the
size, whether it needs OCR, every font with its encoding, and warnings:

```json
{"type": "paragraph", "text": "Public Disclosure Authorized  ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រងបរិស្ថាន និងសង្គម"}
```

As a library:

```toml
[dependencies]
khpdf = { git = "https://github.com/MoriartyPuth/khpdf" }
```

```rust
use khpdf::{extract_pdf, render_markdown, ExtractOptions};

let options = ExtractOptions::default();
let doc = extract_pdf("report.pdf", &options)?;
println!("{}", render_markdown(&doc, &options));
```

## What it works on

khpdf needs a PDF with a **text layer**: one made on a computer, not a scan. If you can
select the text in a PDF viewer (even if it pastes as garbage), khpdf can read it.

| Works well | Examples tested |
| --- | --- |
| Word, including Microsoft 365, with Khmer OS fonts | World Bank, ADB, UN Human Rights Council 2025 |
| Limon legacy fonts (roughly 1995–2012) | ILO manual, LICADHO 2004 report |
| InDesign with complete fonts (Kantumruy Pro, …) | UNDP 2024 |
| Tables, numbered lists, mixed Khmer and English, sideways pages | LICADHO statistics tables, ADB diagrams |

| Not yet | |
| --- | --- |
| Scanned PDFs (most ministry announcements) | detected and flagged `needs_ocr`; khpdf does no OCR |
| InDesign files whose fonts were cut down to bare glyphs | partly readable |
| ABC and Khek legacy fonts | detected, decoded with the Limon table |

## How it works

1. **Trust the font, not the label.** Word writes a `/ToUnicode` map that labels shared
   glyphs with the first word it met them in (the `្រ` glyph becomes `ត្រ`). khpdf reads the
   embedded font's own tables instead: `cmap`, glyph names, and `GSUB` substitutions run
   backwards.
2. **Rebuild stripped fonts.** Subsets often lose those tables. khpdf restores Khmer OS fonts
   from the family's fixed glyph layout, infers the dropped `្` and `ា` glyphs from their role
   in ligatures, and borrows mappings from a sibling subset of the same font.
3. **Visual to logical order.** PDFs store `េ ែ ៃ ្រ` where they are drawn, before the
   consonant. khpdf moves them back into Unicode order and rejoins split vowels such as `ើ`.
4. **Legacy fonts.** Limon text is Latin letters that only look Khmer. khpdf rejoins it
   across font copies and decodes it, honouring MacRoman and WinAnsi encodings.
5. **Layout.** Fragments are joined in drawing order, sideways pages are turned by text
   direction, text drawn twice (outline or shadow effects) is dropped, and table columns are
   matched by overlap so centred headers line up with their data.

## Browser demo

`web/` compiles khpdf to WebAssembly (about 790 KB) and wraps it in the project site
(`web/www`), published on GitHub Pages from the `gh-pages` branch.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # must match Cargo.lock
./web/build.sh                                     # build into web/www
python3 -m http.server -d web/www 8080             # try it at http://localhost:8080
./web/publish.sh                                   # publish to GitHub Pages
```

## Development

```bash
cargo test
```

Before pushing, run the full check:

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo build -p khpdf-web --target wasm32-unknown-unknown && cargo test --workspace
```

Tests against real documents read PDFs from the git-ignored `samples/` folder (or
`KHPDF_SAMPLE_DIR`) and skip themselves when a file is missing. `KHPDF_DEBUG_SPANS=1` prints
every extracted text fragment with its position, font and recovery method.

<details>
<summary>Code layout</summary>

```
src/main.rs              CLI
src/lib.rs               public API: extract_pdf, extract_pdf_bytes, render_*
src/model.rs             Document / Page / Block / TextSpan types
src/pdf/
  extract.rs             per-page pipeline: resources -> spans -> cleanup -> layout
  content.rs             content-stream interpreter (text state, operators, XObjects)
  emit.rs                glyph runs -> positioned spans, stream-order joining
  overprint.rs           drops text drawn twice
  resources.rs           page/form resources, sibling font subsets
  font_dict.rs           PDF font dictionary -> ResolvedFont
  font.rs                ResolvedFont: code -> Unicode decoding priority
  tounicode.rs           /ToUnicode CMap parser
  embedded.rs            embedded TrueType/OpenType: cmap, post, widths
  gsub.rs                reverse GSUB, inferred ្ / ា glyphs
  glyph_names.rs         PostScript glyph names, single-byte encodings
  khmer_os_glyphs.rs     built-in Khmer OS glyph layout
  objects.rs             lopdf helpers, matrices, page geometry
src/khmer/               character classes, visual-order repair, normalization, Limon
src/layout/              lines, headings and lists, tables
src/render/              Markdown and JSON output
web/                     WebAssembly crate and the project site
```

</details>

## License

[Apache-2.0](LICENSE)
