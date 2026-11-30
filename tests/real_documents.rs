//! Regression tests against real-world Khmer PDFs.
//!
//! The PDFs are not checked in (size and licensing). They are read from `samples/` in the
//! crate root, or from `KHPDF_SAMPLE_DIR` when set: `wb-khmer.pdf` (World Bank SEA DRM ESMF,
//! Khmer) and `ilo-khmer.pdf` (ILO equality and non-discrimination training manual, Khmer).
//! Tests whose file is missing are skipped.

use std::path::PathBuf;

use khpdf::{extract_pdf_bytes, render_markdown, ExtractOptions};

fn sample(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("KHPDF_SAMPLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples"));
    let path = dir.join(name);
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(_) => {
            eprintln!("skipping: {} not found", path.display());
            None
        }
    }
}

fn markdown(bytes: &[u8], pages: &[u32]) -> String {
    let options = ExtractOptions {
        pages: pages.to_vec(),
        ..ExtractOptions::default()
    };
    let doc = extract_pdf_bytes(bytes, &options).expect("extraction succeeds");
    render_markdown(&doc, &options)
}

fn assert_contains_all(text: &str, expected: &[&str]) {
    let missing: Vec<&&str> = expected.iter().filter(|e| !text.contains(**e)).collect();
    assert!(missing.is_empty(), "missing {missing:?} in:\n{text}");
}

/// Word-generated Khmer OS fonts: broken `/ToUnicode`, visual glyph order, lowered marks.
#[test]
fn world_bank_cover_page() {
    let Some(pdf) = sample("wb-khmer.pdf") else { return };
    let md = markdown(&pdf, &[1]);
    assert_contains_all(
        &md,
        &[
            "ការរៀបចំក្របខ័ណ្ឌគ្រប់គ្រងបរិស្ថាន និងសង្គម",
            "សម្រាប់គម្រោងគ្រប់គ្រងហានិភ័យគ្រោះមហន្តរាយ",
            "នៅអាស៊ីអាគ្នេយ៍",
            "សម្រាប់កម្ពុជា",
            "ការវាយតម្លៃបរិស្ថាន និងសង្គមដំបូង",
            "អង្គភាពគ្រប់គ្រងគម្រោង ក្រសួងអភិវឌ្ឍន៍ជនបទ",
            "ព្រះរាជាណាចក្រកម្ពុជា",
            "ខែកក្កដា ឆ្នាំ 2016",
        ],
    );
}

/// ASCII written into a two-byte font (TOC leaders) and glyph IDs written into a one-byte
/// font (footnotes) must both come out readable.
#[test]
fn world_bank_misencoded_strings() {
    let Some(pdf) = sample("wb-khmer.pdf") else { return };
    let toc = markdown(&pdf, &[3]);
    assert!(toc.contains("..... 14"), "TOC leaders/page number lost:\n{toc}");
    let body = markdown(&pdf, &[10]);
    assert_contains_all(
        &body,
        &[
            "ឆ្នាំដែលមានទឹកជំនន់ខ្ពស់",
            "ដែនជម្រកសត្វព្រៃកែវសីមា",
            "ក្នុងខេត្តក្រចេះ គឺឆ្នាំ 1961",
        ],
    );
}

#[test]
fn world_bank_whole_document_is_clean() {
    let Some(pdf) = sample("wb-khmer.pdf") else { return };
    let md = markdown(&pdf, &[]);
    assert_eq!(md.matches('\u{FFFD}').count(), 0, "replacement characters in output");
    assert_eq!(md.matches("ក្នង").count(), 0, "detached ុ in ក្នុង");
    assert!(md.matches("ក្នុង").count() > 300);
}

/// Limon split across font subsets with MacRoman encoding and per-subset `/ToUnicode`.
#[test]
fn ilo_table_of_contents() {
    let Some(pdf) = sample("ilo-khmer.pdf") else { return };
    let md = markdown(&pdf, &[5, 7]);
    assert_contains_all(
        &md,
        &[
            "អារម្ភកថា",
            "សេចក្តីថ្លែងអំណរគុណ",
            "ផ្នែកទី I. សមភាព និងការមិនរើសអើង",
            "ប្រវត្តិនៃការរើសអើង",
            "ក្របខ័ណ្ឌច្បាប់របស់ប្រទេសកម្ពុជាស្តីពីការមិនរើសអើងនៅកន្លែងធ្វើការ",
            "និយមន័យនៃការរើសអើង",
            "អនុសញ្ញាលេខ ១១១",
            "សមធម៌នៃប្រាក់ឈ្នួល",
            "ការបញ្ចប់ការងារ",
            "ការបញ្ឈប់ការងារនៅពេលមានផ្ទៃពោះ",
        ],
    );
}
