//! The khpdf command line: one PDF, many PDFs, or whole folders to Markdown, text or JSON.
//! Lives in the library so the Python package can run the same tool.

use std::ffi::OsString;
use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use crate::{
    extract_pdf, render_json, render_markdown, render_text, Document, ExtractOptions, KhpdfError,
};
use clap::{Parser, ValueEnum};

const EXAMPLES: &str = "\
Examples:
  khpdf report.pdf                      Print Markdown to the terminal
  khpdf report.pdf -o report.md         Save it (the format follows the file name)
  khpdf report.pdf -o report.txt        Plain text, no Markdown symbols
  khpdf report.pdf -o report.json       Structured JSON with fonts and warnings
  khpdf *.pdf -o out/                   Convert many PDFs into a folder
  khpdf docs/ -o out/ -r                Convert a whole folder, including subfolders
  khpdf report.pdf --pages 1-3,5        Only some pages
  khpdf report.pdf --inspect-fonts      Show the fonts inside and how each is decoded

khpdf needs PDFs with a text layer. Scanned pages are reported as needing OCR.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// Markdown: headings, lists and tables.
    #[value(alias = "markdown")]
    Md,
    /// Plain text, tables as tab-separated lines.
    #[value(alias = "text")]
    Txt,
    /// Structured JSON with per-page fonts and warnings.
    Json,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Format::Md => "md",
            Format::Txt => "txt",
            Format::Json => "json",
        }
    }

    fn from_path(path: &Path) -> Option<Format> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Format::Md),
            "txt" | "text" => Some(Format::Txt),
            "json" => Some(Format::Json),
            _ => None,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "khpdf",
    version,
    about = "Extract clean Khmer text from PDFs as Markdown, plain text or JSON.",
    after_help = EXAMPLES
)]
struct Cli {
    /// PDF files or folders to convert.
    #[arg(required = true, value_name = "PDF_OR_FOLDER")]
    inputs: Vec<PathBuf>,

    /// Output file, or a folder when converting several PDFs. Without it, the result is
    /// printed (one PDF) or you are asked for a folder (several).
    #[arg(short, long, value_name = "PATH")]
    output: Option<PathBuf>,

    /// Output format. Defaults to the output file's extension, else Markdown.
    #[arg(short, long, value_enum)]
    format: Option<Format>,

    /// Only these pages, e.g. "1,3-5".
    #[arg(short, long, value_name = "PAGES")]
    pages: Option<String>,

    /// Look for PDFs in subfolders too.
    #[arg(short, long)]
    recursive: bool,

    /// Mark where each page starts.
    #[arg(long)]
    page_markers: bool,

    /// Indent JSON for reading.
    #[arg(long)]
    pretty: bool,

    /// In JSON, list every word with its box on the page (points, origin top left).
    #[arg(long)]
    words: bool,

    /// Print only errors.
    #[arg(short, long)]
    quiet: bool,

    /// Show the fonts inside each PDF and how they are decoded, instead of the text.
    #[arg(long)]
    inspect_fonts: bool,

    /// Keep glyphs in the order the PDF stores them (no Khmer reordering).
    #[arg(long, hide_short_help = true)]
    no_normalize: bool,

    /// Do not decode legacy Limon fonts.
    #[arg(long, hide_short_help = true)]
    no_legacy: bool,
}

/// Runs the command line with the given arguments (the first is the program name) and
/// returns the process exit code: 0 on success, 1 if anything failed, 2 for usage errors.
pub fn run<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(err) => {
            let _ = err.print();
            return err.exit_code();
        }
    };
    match run_cli(&cli) {
        Ok(0) => 0,
        Ok(_) => 1,
        Err(message) => {
            eprintln!("khpdf: {message}");
            1
        }
    }
}

/// Converts every input; returns how many PDFs failed.
fn run_cli(cli: &Cli) -> Result<usize, String> {
    let pages = match cli.pages.as_deref() {
        Some(spec) => parse_page_spec(spec).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let options = ExtractOptions {
        pages,
        page_markers: cli.page_markers,
        normalize_khmer: !cli.no_normalize,
        decode_legacy_fonts: !cli.no_legacy,
        words: cli.words,
    };

    let pdfs = collect_pdfs(&cli.inputs, cli.recursive)?;
    let batch = pdfs.len() > 1 || cli.inputs.iter().any(|p| p.is_dir());
    let format = cli
        .format
        .or_else(|| cli.output.as_deref().and_then(Format::from_path))
        .unwrap_or(Format::Md);

    // Where results go: stdout, one file, or a folder.
    let out_dir = match (&cli.output, batch) {
        (None, true) if !cli.inspect_fonts => {
            return Err(format!(
                "{} PDFs found. Choose a folder for the results, e.g. `-o out/`.",
                pdfs.len()
            ));
        }
        (Some(out), true) => {
            if out.is_file() {
                return Err(format!(
                    "`{}` is a file; give a folder when converting several PDFs.",
                    out.display()
                ));
            }
            fs::create_dir_all(out)
                .map_err(|e| format!("cannot create folder `{}`: {e}", out.display()))?;
            Some(out.clone())
        }
        (Some(out), false) if out.is_dir() || ends_with_separator(out) => {
            fs::create_dir_all(out)
                .map_err(|e| format!("cannot create folder `{}`: {e}", out.display()))?;
            Some(out.clone())
        }
        _ => None,
    };
    let to_terminal = cli.output.is_none();

    let mut failed = 0;
    for (pdf, rel) in &pdfs {
        let doc = match extract_pdf(pdf, &options) {
            Ok(doc) => doc,
            Err(err) => {
                eprintln!("✗ {}: {}", pdf.display(), explain(&err));
                failed += 1;
                continue;
            }
        };

        let rendered = if cli.inspect_fonts {
            inspect_fonts(&doc)
        } else {
            match format {
                Format::Md => render_markdown(&doc, &options),
                Format::Txt => render_text(&doc, &options),
                Format::Json => match render_json(&doc, cli.pretty) {
                    Ok(json) => json + "\n",
                    Err(err) => {
                        eprintln!("✗ {}: {err}", pdf.display());
                        failed += 1;
                        continue;
                    }
                },
            }
        };

        let target = match (&out_dir, &cli.output) {
            (Some(dir), _) => {
                let path = dir.join(rel).with_extension(format.extension());
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                Some(path)
            }
            (None, Some(file)) => Some(file.clone()),
            (None, None) => None,
        };

        match &target {
            Some(path) => {
                if let Err(err) = fs::write(path, &rendered) {
                    eprintln!(
                        "✗ {}: cannot write `{}`: {err}",
                        pdf.display(),
                        path.display()
                    );
                    failed += 1;
                    continue;
                }
            }
            None => {
                if batch {
                    println!("==> {} <==", pdf.display());
                }
                let mut stdout = std::io::stdout().lock();
                let _ = stdout.write_all(rendered.as_bytes());
            }
        }

        if !cli.quiet && !(to_terminal && !cli.inspect_fonts && std::io::stdout().is_terminal()) {
            eprintln!("{}", summary(pdf, target.as_deref(), &doc));
        } else if !cli.quiet && to_terminal {
            // Printing to a terminal: only mention problems, after the text.
            if let Some(note) = scan_note(&doc) {
                eprintln!("note: {note}");
            }
        }
    }

    if batch && !cli.quiet && pdfs.len() > 1 {
        eprintln!(
            "{} of {} PDFs converted{}",
            pdfs.len() - failed,
            pdfs.len(),
            out_dir
                .as_deref()
                .map(|d| format!(" into {}", d.display()))
                .unwrap_or_default()
        );
    }
    Ok(failed)
}

/// Expands folders into the PDFs they contain (sorted), keeping files as given. Each PDF
/// comes with its output name relative to the output folder: subfolders are mirrored so
/// same-named PDFs in different folders don't overwrite each other.
fn collect_pdfs(inputs: &[PathBuf], recursive: bool) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut pdfs = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut found = Vec::new();
            walk(input, recursive, &mut found)
                .map_err(|e| format!("cannot read folder `{}`: {e}", input.display()))?;
            if found.is_empty() {
                return Err(format!(
                    "no PDFs in `{}`{}",
                    input.display(),
                    if recursive {
                        ""
                    } else {
                        " (use -r to look in subfolders)"
                    }
                ));
            }
            for pdf in found {
                let rel = pdf.strip_prefix(input).unwrap_or(&pdf).with_extension("");
                pdfs.push((pdf, rel));
            }
        } else if input.exists() {
            let rel = PathBuf::from(input.file_stem().unwrap_or_default());
            pdfs.push((input.clone(), rel));
        } else {
            return Err(format!("`{}` does not exist", input.display()));
        }
    }
    Ok(pdfs)
}

fn walk(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if recursive {
                walk(&path, recursive, out)?;
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn ends_with_separator(path: &Path) -> bool {
    path.as_os_str()
        .to_string_lossy()
        .ends_with(std::path::MAIN_SEPARATOR)
        || path.as_os_str().to_string_lossy().ends_with('/')
}

/// One line per PDF: where it went, how much Khmer came out, and anything to know.
fn summary(pdf: &Path, target: Option<&Path>, doc: &Document) -> String {
    let khmer: usize = doc
        .pages
        .iter()
        .flat_map(|p| &p.blocks)
        .map(|b| {
            block_text(b)
                .chars()
                .filter(|c| crate::khmer::is_khmer_char(*c))
                .count()
        })
        .sum();
    let mut line = format!("✓ {}", pdf.display());
    if let Some(t) = target {
        line.push_str(&format!(" → {}", t.display()));
    }
    line.push_str(&format!(
        "  ({} page{}, {} Khmer characters)",
        doc.pages.len(),
        if doc.pages.len() == 1 { "" } else { "s" },
        group_thousands(khmer)
    ));
    if let Some(note) = scan_note(doc) {
        line.push_str(&format!("\n  note: {note}"));
    }
    line
}

fn scan_note(doc: &Document) -> Option<String> {
    let scanned: Vec<u32> = doc
        .pages
        .iter()
        .filter(|p| p.needs_ocr)
        .map(|p| p.number)
        .collect();
    if scanned.is_empty() {
        return None;
    }
    Some(if scanned.len() == doc.pages.len() {
        "this PDF is scanned images with no text layer; it needs OCR, which khpdf does not do"
            .to_string()
    } else {
        format!(
            "page{} {} {} scanned and need{} OCR",
            if scanned.len() == 1 { "" } else { "s" },
            scanned
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            if scanned.len() == 1 { "is" } else { "are" },
            if scanned.len() == 1 { "s" } else { "" }
        )
    })
}

fn block_text(block: &crate::Block) -> String {
    match block {
        crate::Block::Heading { text, .. }
        | crate::Block::Paragraph { text }
        | crate::Block::ListItem { text, .. } => text.clone(),
        crate::Block::Table { headers, rows } => std::iter::once(headers)
            .chain(rows)
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn explain(err: &KhpdfError) -> String {
    match err {
        KhpdfError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => "file not found".into(),
        KhpdfError::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            "permission denied".into()
        }
        KhpdfError::Pdf(e) => format!("not a readable PDF ({e})"),
        other => other.to_string(),
    }
}

fn inspect_fonts(doc: &Document) -> String {
    let mut lines = Vec::new();
    for page in &doc.pages {
        lines.push(format!(
            "Page {} ({:.0}x{:.0}, needs_ocr={}):",
            page.number, page.width, page.height, page.needs_ocr
        ));
        for f in &page.fonts {
            lines.push(format!(
                "  - {} | BaseFont={} | Subtype={} | Enc={} | ToUnicode={} | Embedded={} | Legacy={}",
                f.resource_name,
                f.base_font,
                f.subtype,
                f.encoding.as_deref().unwrap_or("-"),
                f.has_to_unicode,
                f.has_embedded_font,
                f.detected_legacy_family.as_deref().unwrap_or("-")
            ));
        }
        for w in &page.warnings {
            lines.push(format!("  ! warning: {w}"));
        }
    }
    format!("{}\n", lines.join("\n"))
}

fn parse_page_spec(spec: &str) -> Result<Vec<u32>, KhpdfError> {
    let bad = || KhpdfError::InvalidPageRange(spec.to_string());
    let mut pages = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some((a, b)) = part.split_once('-') {
            let start: u32 = a.trim().parse().map_err(|_| bad())?;
            let end: u32 = b.trim().parse().map_err(|_| bad())?;
            if start == 0 || end < start {
                return Err(bad());
            }
            pages.extend(start..=end);
        } else {
            let p: u32 = part.parse().map_err(|_| bad())?;
            if p == 0 {
                return Err(bad());
            }
            pages.push(p);
        }
    }
    Ok(pages)
}
