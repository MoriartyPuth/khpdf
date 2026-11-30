use std::fs;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use khpdf::{
    extract_pdf, render_json, render_markdown, ExtractOptions, KhpdfError, OutputFormat, Result,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliFormat {
    Md,
    Markdown,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "khpdf",
    version,
    about = "Pure-Rust Khmer PDF-to-Markdown/JSON extractor with legacy-font and broken-CMap recovery"
)]
struct Cli {
    /// Path to the input PDF file.
    input: PathBuf,

    /// Output format: md/markdown or json.
    #[arg(short, long, value_enum, default_value_t = CliFormat::Md)]
    format: CliFormat,

    /// Write output to a file instead of stdout.
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Comma-separated 1-based pages or ranges (e.g. "1,3-5").
    #[arg(short, long)]
    pages: Option<String>,

    /// Include <!-- Page N --> markers in Markdown output.
    #[arg(long)]
    page_markers: bool,

    /// Disable Khmer visual-to-logical reordering and Unicode normalization.
    #[arg(long)]
    no_normalize: bool,

    /// Disable automatic Limon/ABC legacy font decoding.
    #[arg(long)]
    no_legacy: bool,

    /// Pretty-print JSON output.
    #[arg(long)]
    pretty: bool,

    /// Print font inventory and CMap/legacy diagnostics instead of document text.
    #[arg(long)]
    inspect_fonts: bool,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let pages = match cli.pages.as_deref() {
        Some(spec) => parse_page_spec(spec)?,
        None => Vec::new(),
    };

    let options = ExtractOptions {
        pages,
        page_markers: cli.page_markers,
        normalize_khmer: !cli.no_normalize,
        decode_legacy_fonts: !cli.no_legacy,
    };

    let doc = extract_pdf(&cli.input, &options)?;

    let rendered = if cli.inspect_fonts {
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
    } else {
        let format = match cli.format {
            CliFormat::Md | CliFormat::Markdown => OutputFormat::Markdown,
            CliFormat::Json => OutputFormat::Json,
        };
        match format {
            OutputFormat::Markdown => render_markdown(&doc, &options),
            OutputFormat::Json => {
                let mut s = render_json(&doc, cli.pretty)?;
                s.push('\n');
                s
            }
        }
    };

    if let Some(out_path) = cli.output {
        fs::write(out_path, rendered)?;
    } else {
        print!("{rendered}");
    }

    Ok(())
}

fn parse_page_spec(spec: &str) -> Result<Vec<u32>> {
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((start_s, end_s)) = trimmed.split_once('-') {
            let start: u32 = start_s
                .trim()
                .parse()
                .map_err(|_| KhpdfError::InvalidPageRange(spec.to_string()))?;
            let end: u32 = end_s
                .trim()
                .parse()
                .map_err(|_| KhpdfError::InvalidPageRange(spec.to_string()))?;
            if start == 0 || end < start {
                return Err(KhpdfError::InvalidPageRange(spec.to_string()));
            }
            pages.extend(start..=end);
        } else {
            let p: u32 = trimmed
                .parse()
                .map_err(|_| KhpdfError::InvalidPageRange(spec.to_string()))?;
            if p == 0 {
                return Err(KhpdfError::InvalidPageRange(spec.to_string()));
            }
            pages.push(p);
        }
    }
    Ok(pages)
}
