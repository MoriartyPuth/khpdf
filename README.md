# khpdf (អក្សរ)

**Clean Khmer text out of PDFs that copy-paste mangles.** khpdf reads the fonts inside a PDF
and gives back correct Khmer Unicode as Markdown or JSON. It is a small Rust command-line tool
and library, and it also runs in your browser.

*អក្សរ* means "letters, script": what most PDF tools lose on the way out.

**Try it:** [moriartyputh.github.io/khpdf](https://moriartyputh.github.io/khpdf/). Drop in a
PDF; it is converted on your own computer and never uploaded.

**Docs:** [moriartyputh.github.io/khpdf/docs](https://moriartyputh.github.io/khpdf/docs/):
install, command line, Python and Rust usage, how it works, and every problem it fixes with
real examples.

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
pip install khmerpdf
```

Ready-built for macOS and Linux on Python 3.9+, nothing else needed. It gives you the `khpdf`
command and a Python library (`import khpdf`). On Windows, or to build from source, install
Rust ([rustup.rs](https://rustup.rs), 1.88+) first; then `pip install khmerpdf` compiles it,
or use the Rust tool directly:

```bash
cargo install --git https://github.com/MoriartyPuth/khpdf
```

## Use

```bash
khpdf report.pdf                      # Markdown in the terminal
khpdf report.pdf -o report.md         # save it; the format follows the file name
khpdf report.pdf -o report.txt        # plain text, no Markdown symbols
khpdf report.pdf -o report.json       # structured JSON
khpdf *.pdf -o out/                   # many PDFs into a folder
khpdf docs/ -o out/ -r                # a whole folder, subfolders too
khpdf report.pdf --pages 1-3,5        # only some pages
khpdf report.pdf -f json --words      # JSON with every word's box on the page
```

Each file gets a one-line summary, and scanned PDFs are pointed out:

```
$ khpdf pdfs/ -o out/
✓ pdfs/adb-outlook-2017.pdf → out/adb-outlook-2017.md  (3 pages, 3,085 Khmer characters)
✓ pdfs/moh-notice.pdf → out/moh-notice.md  (2 pages, 0 Khmer characters)
  note: this PDF is scanned images with no text layer; it needs OCR, which khpdf does not do
2 of 2 PDFs converted into out/
```

Markdown keeps headings, paragraphs, numbered lists and tables. Plain text drops the Markdown
symbols and separates table cells with tabs. JSON adds, per page, the size, whether it needs
OCR, every font with its encoding, and warnings:

```json
{"type": "paragraph", "text": "Public Disclosure Authorized  ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រងបរិស្ថាន និងសង្គម"}
```

With `--words`, each page also lists every word and its box in points, on the page as viewers
show it (origin top left, y down, `/Rotate` applied), the same space as `pdftotext -bbox`.
A word is text between spaces, so a Khmer "word" is often a phrase:

```json
{"text": "សម្រាប់", "x0": 258.23, "y0": 57.21, "x1": 291.96, "y1": 77.09}
```

Run `khpdf --help` for every option. `--inspect-fonts` shows which fonts a PDF uses and how
each one is decoded, which is the first thing to check when a document comes out wrong.

From Python:

```python
import khpdf

text = khpdf.extract("report.pdf")                     # plain text
md = khpdf.extract("report.pdf", format="markdown")    # headings, lists, tables
doc = khpdf.extract_document("report.pdf")             # pages, blocks, fonts, warnings
```

From Rust:

```toml
[dependencies]
khpdf = { git = "https://github.com/MoriartyPuth/khpdf" }
```

```rust
use khpdf::{extract_pdf, render_markdown, ExtractOptions}; // also render_text, render_json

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

1. **Trust the font, not the label.** Word writes a `/ToUnicode` map that often labels shared
   Khmer glyphs wrongly (the `្រ` glyph can become `ត្រ`). khpdf reads the
   embedded font's own tables instead: `cmap`, glyph names, and `GSUB` substitutions run
   backwards.
2. **Rebuild stripped fonts.** Subsets often lose those tables. khpdf restores Khmer OS fonts
   from the family's fixed glyph layout, recognizes glyphs of the open Content font (and Khmer
   OS Content) by their exact outlines, and infers the dropped `្` and `ា` glyphs from their
   role in ligatures.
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

Python package (`python/`, built with [maturin](https://www.maturin.rs)):

```bash
pip install maturin ziglang twine
./python/build-wheels.sh                          # macOS + Linux wheels and source into dist/
pip install dist/khmerpdf-*macosx*.whl && python -m unittest discover -s python/tests
twine upload dist/*                               # publish to PyPI
```

## Status

khpdf is feature-complete and in maintenance mode: no new features are planned, and changes
are fixes and support for new fonts as documents turn up. If a Khmer PDF comes out wrong, please
[open an issue](https://github.com/MoriartyPuth/khpdf/issues) with the file (or a link to it)
and the page number.

## License

[Apache-2.0](LICENSE)

khpdf recognizes glyphs of the Content font (Copyright (c) 2010, Danh Hong, Reserved Font Name
Content, [SIL Open Font License 1.1](https://openfontlicense.org)) through a table of outline
hashes and the text each glyph stands for, generated by `tools/gen_glyph_shapes.py`. No font
files or outlines are included.

For PDFs that use the standard fonts without embedding them, khpdf uses the advance widths
and ascender/descender of Helvetica and Times from Adobe's Core 14 AFM files (Copyright (c)
1985-1997 Adobe Systems Incorporated), generated by `tools/gen_standard_widths.py`; only
those numbers are included.
