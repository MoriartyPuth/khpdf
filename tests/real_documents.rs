//! Regression tests against real-world Khmer PDFs.
//!
//! The PDFs are not checked in (size and licensing). They are read from `samples/` in the
//! crate root, or from `KHPDF_SAMPLE_DIR` when set: `wb-khmer.pdf` (World Bank SEA DRM ESMF,
//! Khmer), `ilo-khmer.pdf` (ILO equality and non-discrimination training manual, Khmer), and
//! Khmer translations published by ADB and UNDP (`adb-*.pdf`, `undp-hdr-2024.pdf`).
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
    let Some(pdf) = sample("wb-khmer.pdf") else {
        return;
    };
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
    let Some(pdf) = sample("wb-khmer.pdf") else {
        return;
    };
    let toc = markdown(&pdf, &[3]);
    assert!(
        toc.contains("..... 14"),
        "TOC leaders/page number lost:\n{toc}"
    );
    let body = markdown(&pdf, &[10]);
    // Footnote URLs: repeated adjacent letters must survive overprint detection.
    assert!(
        body.contains("http://pdf.usaid.gov"),
        "footnote URL damaged:\n{body}"
    );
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
    let Some(pdf) = sample("wb-khmer.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[]);
    assert_eq!(
        md.matches('\u{FFFD}').count(),
        0,
        "replacement characters in output"
    );
    assert_eq!(md.matches("ក្នង").count(), 0, "detached ុ in ក្នុង");
    assert!(md.matches("ក្នុង").count() > 300);
}

/// Limon split across font subsets with MacRoman encoding and per-subset `/ToUnicode`.
#[test]
fn ilo_table_of_contents() {
    let Some(pdf) = sample("ilo-khmer.pdf") else {
        return;
    };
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

/// Word subset of Khmer OS with no cmap/GSUB at all: decoded through the built-in Khmer OS
/// glyph layout instead of Word's faulty /ToUnicode.
#[test]
fn adb_digital_economy_khmer_os_template() {
    let Some(pdf) = sample("adb-digital-economy.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[1, 2]);
    assert_contains_all(
        &md,
        &[
            "ការបង្កើតមជ្ឈដ្ឋានអំណោយផលសម្រាប់សេដ្ឋកិច្ចឌីជីថល",
            "ការបង្កើតវគ្គសិក្សាតាមប្រព័ន្ធអេឡិចត្រូនិក",
            "តារាងមាតិកា",
            "ព្រឹត្តិការណ៍សំខាន់ទី១",
        ],
    );
}

/// InDesign ligatures (`ភា`, `ទៅ`) followed by zero-width placeholders labelled with the
/// absorbed vowel must not double it.
#[test]
fn undp_hdr_no_doubled_vowels() {
    let Some(pdf) = sample("undp-hdr-2024.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[2, 3]);
    assert_contains_all(
        &md,
        &[
            "ទិដ្ឋភាពទូទៅ",
            "ការអភិវឌ្ឍមនុស្ស គឺការផ្តោតលើមនុស្ស",
            "ក្លាយជារឿងនិទាន",
            "វិសមភាពនៅតែចាក់ឬសយ៉ាងជ្រៅ",
        ],
    );
    assert!(!md.contains("ាា"), "doubled ា in:\n{md}");
}

/// Symbolic one-byte TrueType subsets of Khmer OS (codes reach glyphs via U+F000 + code).
#[test]
fn adb_ado_2017_symbolic_simple_fonts() {
    let Some(pdf) = sample("adb-ado-2017.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[]);
    assert_contains_all(&md, &["ធនាគារអភិវឌ្ឍន៍អាស៊ីព្យាករថាកំណើនសេដ្ឋកិច្ច", "(០៦ មេសា ២០១៧)"]);
    assert_eq!(md.matches('\u{FFFD}').count(), 0);
}

/// Khmer MEF1 subsets that dropped `្`, `ា`, `ឆ` and the `ៅ` tail from the cmap (inferred from GSUB
/// roles and agreeing ligature labels). A fake-bold letter set in another copy of the font inside
/// `q ... Q` must not change the font of the text after it.
#[test]
fn adb_cds_2014_inferred_coeng_and_aa() {
    let Some(pdf) = sample("adb-cds-nr-2014.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[]);
    assert_contains_all(
        &md,
        &[
            "ប្រទេសកម្ពុជាចាំបាច់ត្រូវពង្រីកមូលដ្ឋានសេដ្ឋ",
            "លោកស្រី Cyn-Young",
            "បានប្រកាសផ្សព្វផ្សាយ",
            "មានភាពរឹងមាំ",
            // Drawn after a fake-bold glyph set in another font inside `q ... Q`.
            "ផ្ដោតសំខាន់លើការផលិតទំនិញ",
            "ដើម្បីបង្កលក្ខណៈឱ្យប្រទេសនេះ",
            // `ឆ` and the right half of `ៅ` were dropped from the font; named from the agreeing
            // labels of the ligatures they build.
            "ពេលជាច្រើនឆ្នាំ",
            "ប្រទេសកម្ពុជានៅតែជាប្រទេស",
            "ផ្សាយនៅថ្ងៃនេះ",
        ],
    );
    assert!(
        !md.chars().any(|c| matches!(c as u32, 0x0100..=0x024F)),
        "raw glyph numbers leaked as Latin Extended letters:\n{md}"
    );
}

/// Outline + fill drawing of the same line must be extracted once.
#[test]
fn adb_20yrs_book_no_overprinted_duplicates() {
    let Some(pdf) = sample("adb-20yrs-book.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[4]);
    assert_contains_all(
        &md,
        &["@២០១២ ធនាគារអភិវឌ្ឍន៍អាស៊ី", "រក្សាសិទ្ធិគ្រប់យ៉ាង។ ចេញផ្សាយនៅឆ្នាំ២០១២"],
    );
    assert!(!md.contains("អាស៊ី២០១២"), "duplicated line in:\n{md}");
}

#[test]
fn adb_cps_2011_baseline() {
    let Some(pdf) = sample("adb-cps-2011-ssa.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[]);
    assert!(md.contains("ការទទួលបានការផ្គត់ផ្គង់ទឹកស្អាត"));
}

/// LICADHO 2004 prison report (Khmer): five Limon variants, each split into one-byte and
/// two-byte subsets, with Greek `μ` in /ToUnicode and `:` typed as a quotation mark.
#[test]
fn licadho_2004_limon_variants() {
    let Some(pdf) = sample("licadho-prisons-2004-kh.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[]);
    assert_contains_all(
        &md,
        &[
            "សិទ្ធិមនុស្ស និងពន្ធនាគារកម្ពុជា",
            "ស្ថានភាពពន្ធនាគារឆ្នាំ ២០០៤",
            "សម្ព័ន្ធខ្មែរជំរឿននិងការពារសិទ្ធិមនុស្ស",
            "ចែងថា  \"កុមារអាយុក្រោម ៦ ឆ្នាំ",
        ],
    );
    assert!(!md.contains("ខែរជំរឿន"), "lost ្ម in ខ្មែរ");
    // The only unreadable glyphs are unlabelled Wingdings bullets; no Khmer is lost.
    let chars: Vec<char> = md.chars().collect();
    let khmer_gap = chars.windows(2).any(|w| {
        (w[0] == '\u{FFFD}' && khpdf_is_khmer(w[1])) || (w[1] == '\u{FFFD}' && khpdf_is_khmer(w[0]))
    });
    assert!(!khmer_gap, "unreadable glyph inside Khmer text");
}

fn khpdf_is_khmer(c: char) -> bool {
    matches!(c as u32, 0x1780..=0x17FF)
}

/// Sideways diagram pages (text running vertically in user space) are read along the text.
/// ILO's landscape table pages carry `/Rotate 90` but upright text, and must stay untouched.
#[test]
fn sideways_pages_read_along_text() {
    if let Some(pdf) = sample("adb-cps-2011-ssa.pdf") {
        let md = markdown(&pdf, &[7]);
        assert_contains_all(&md, &["ខ្វះថវិកាសម្រាប់ការវនិយោគ និងប្រតិបត្តិការ", "ពុំមានផែនការត្រឹមត្រូវ"]);
    }
    if let Some(pdf) = sample("adb-20yrs-book.pdf") {
        let md = markdown(&pdf, &[78]);
        assert!(md.contains("ក្របខ័ណ្ឌយុទ្ធសាស្ត្រកម្មវិធីប្រចាំប្រទេស"), "{md}");
    }
    if let Some(pdf) = sample("ilo-khmer.pdf") {
        let md = markdown(&pdf, &[400]);
        assert!(md.contains("សៀវភៅណែនាំអំពីសមភាព"), "{md}");
    }
}

/// Tables drawn as one stretched string per row (LICADHO), centred headers over
/// left-aligned data, and header-only columns (World Bank acronyms).
#[test]
fn table_columns_line_up() {
    if let Some(pdf) = sample("licadho-prisons-2004-kh.pdf") {
        let md = markdown(&pdf, &[17, 37]);
        assert_contains_all(
            &md,
            &[
                "| ពន្ធនាគារ | ២០០២ | ២០០៣ | ២០០៤ | សរុប |",
                "| ម១ | ១៧ | ១៣ | ២២ | ៥២ |",
                "| ប្រភេទម្ហូបអាហារ | បរិមាណ |",
                "| អង្ករ | ៥៥០ ក្រាម |",
            ],
        );
        // Justified paragraphs keep their word breaks.
        assert!(markdown(&pdf, &[11]).contains("ឆ្នាំ ២០០៤ របស់លីកាដូ"));
    }
    if let Some(pdf) = sample("wb-khmer.pdf") {
        let md = markdown(&pdf, &[4]);
        assert!(
            md.contains("| ADB | Asian Development Bank | ធនាគារអភិវឌ្ឍន៍អាស៊ី |"),
            "{md}"
        );
    }
}

/// Word for Microsoft 365 (UN Human Rights Council, 2025) extracts cleanly, and scanned
/// government announcements (iLovePDF) are flagged as needing OCR instead of yielding junk.
#[test]
fn modern_word_and_scanned_announcements() {
    if let Some(pdf) = sample("un-hrc-2025.pdf") {
        let md = markdown(&pdf, &[]);
        assert_eq!(md.matches('\u{FFFD}').count(), 0);
        assert!(
            md.chars()
                .filter(|c| ('\u{1780}'..='\u{17FF}').contains(c))
                .count()
                > 40_000
        );
    }
    if let Some(pdf) = sample("gov-moh.pdf") {
        let doc = extract_pdf_bytes(&pdf, &ExtractOptions::default()).expect("extract");
        assert!(doc.pages.iter().all(|p| p.needs_ocr));
    }
}

/// InDesign's empty placeholder glyphs are in logical order and must not be moved like
/// visual pre-base glyphs (Peace Corps 2025 cover: ប្រចាំ, not បច្រាំ).
#[test]
fn indesign_placeholders_stay_in_place() {
    let Some(pdf) = sample("peacecorps-2025.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[1]);
    assert!(md.contains("របាយការណ៍ប្រចាំ"), "{md}");
}

/// InDesign labels a pre-base vowel placeholder `្` and gives the real vowel in a
/// single-glyph `/ActualText`.
#[test]
fn unicef_2017_actual_text_prebase_vowels() {
    let Some(pdf) = sample("unicef-cp-2017.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[4]);
    assert_contains_all(&md, &["ការមានផ្ទៃពោះរបស់ក្មេងជំទង់", "ប្រព័ន្ធការពារកុមារ", "សេចក្តីផ្តើម"]);
}

/// InDesign with AKbalthom Naga: labels describe whole clusters, the font knows no Khmer of its
/// own, and the page's `/ActualText` is consistently well formed.
#[test]
fn wb_ceu_2023_reliable_actual_text() {
    let Some(pdf) = sample("wb-ceu-2023.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[8]);
    assert_contains_all(&md, &["សេចក្តីថ្លែងអំណរគុណ", "បច្ចុប្បន្នភាពសេដ្ឋកិច្ចកម្ពុជា"]);
    assert!(!md.contains('©'), "glyph numbers leaked as Latin-1:\n{md}");
}

/// InDesign subsets of Content keep only glyph outlines and label them wrongly; the glyphs are
/// identified by their exact outline (`pdf::glyph_shapes`). Content draws whole clusters
/// (`នៅ`, `ពេ`) as one glyph plus an empty placeholder that must not add a vowel.
#[test]
fn peacecorps_2025_content_outlines() {
    let Some(pdf) = sample("peacecorps-2025.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[18]);
    assert_contains_all(
        &md,
        &[
            "ការបណ្តុះបណ្តាលក្នុងពេលបម្រើការងារ",
            "សម្រាប់ ក្រុម K១៦ នៅខែមករា ឆ្នាំ ២០២៥",
            "អ្នកស្ម័គ្រចិត្ត ដោយ ផ្តល់",
            "បន្ថែម ផ្នែក ភាសា បច្ចេកទេស និង វប្បធម៌",
            "ការប្តេជ្ញាចិត្តចំពោះការបម្រើ",
            "ទូទាំង ប្រទេសកម្ពុជា",
        ],
    );
    assert!(!md.contains('\u{FFFD}'), "replacement characters in:\n{md}");
}

/// Khmer OS Content subsets in an InDesign CS6 report match the Content outlines too.
#[test]
fn licadho_2014_khmer_os_content_outlines() {
    let Some(pdf) = sample("licadho-hrd-2014.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[2, 16]);
    assert_contains_all(
        &md,
        &[
            "របាយការណ៍សង្ខេបចេញផ្សាយ ខែធ្នូ ឆ្នាំ២០១៥",
            "ប្រព័ន្ធផ្សព្វផ្សាយ",
            "ព្រះសង្ឃ",
            "ប្រធានអង្គការ",
        ],
    );
}

fn words(pdf: &[u8], page: u32) -> Vec<khpdf::Word> {
    let options = ExtractOptions {
        pages: vec![page],
        words: true,
        ..ExtractOptions::default()
    };
    let doc = extract_pdf_bytes(pdf, &options).expect("extraction succeeds");
    doc.pages.into_iter().next().expect("page").words
}

/// Asserts that a word with `text` has the box `(x0, y0, x1, y1)` within 0.2 pt (values
/// from `pdftotext -bbox`, which uses the same page space).
fn assert_word_box(words: &[khpdf::Word], text: &str, expected: (f32, f32, f32, f32)) {
    let found = words.iter().find(|w| w.text == text);
    let Some(w) = found else {
        panic!(
            "no word {text:?} in {:?}",
            words.iter().map(|w| &w.text).collect::<Vec<_>>()
        );
    };
    let got = (w.x0, w.y0, w.x1, w.y1);
    let close = |a: f32, b: f32| (a - b).abs() <= 0.2;
    assert!(
        close(got.0, expected.0)
            && close(got.1, expected.1)
            && close(got.2, expected.2)
            && close(got.3, expected.3),
        "{text}: got {got:?}, expected {expected:?}"
    );
}

/// Word boxes: Khmer from an InDesign Content subset, rotated Helvetica set without /Widths
/// (standard font metrics), and a `/Rotate 90` page read sideways. Expected boxes are
/// pdftotext's.
#[test]
fn word_boxes_match_pdftotext() {
    if let Some(pdf) = sample("peacecorps-2025.pdf") {
        let w = words(&pdf, 18);
        assert_word_box(
            &w,
            "ការបណ្តុះបណ្តាលក្នុងពេលបម្រើការងារ(IST)",
            (56.69, 57.21, 255.18, 77.09),
        );
    }
    if let Some(pdf) = sample("wb-khmer.pdf") {
        let w = words(&pdf, 1);
        assert_word_box(&w, "Authorized", (8.82, 22.74, 18.07, 70.54));
    }
    if let Some(pdf) = sample("unfpa-srh-2016.pdf") {
        let w = words(&pdf, 58);
        assert_word_box(&w, "DHS", (587.28, 87.15, 608.87, 107.82));
    }
}

/// Without `ExtractOptions::words`, pages carry no words and the JSON has no `words` key.
#[test]
fn words_only_when_asked() {
    let Some(pdf) = sample("wb-khmer.pdf") else {
        return;
    };
    let options = ExtractOptions {
        pages: vec![1],
        ..ExtractOptions::default()
    };
    let doc = extract_pdf_bytes(&pdf, &options).expect("extraction succeeds");
    assert!(doc.pages[0].words.is_empty());
    let json = khpdf::render_json(&doc, false).expect("json");
    assert!(!json.contains("\"words\""));
}

/// QuarkXPress with CHHAY fonts, which use the Limon layout: decoded as Limon.
#[test]
fn ilo_c169_chhay_fonts() {
    let Some(pdf) = sample("ilo-c169.pdf") else {
        return;
    };
    let md = markdown(&pdf, &[2, 5]);
    assert_contains_all(
        &md,
        &[
            "អនុសញ្ញាលេខ ១៦៩",
            "ជនជាតិដើមភាគតិច",
            "នៅក្នុងរដ្ឋឯករាជ្យ",
            "គោលនយោបាយទូទៅ",
            "វប្បធម៌ និងសេដ្ឋកិច្ចរបស់គេ",
        ],
    );
    assert!(!md.contains("enAkñúg"), "undecoded Limon in:\n{md}");
}
