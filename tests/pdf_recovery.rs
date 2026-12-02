use khpdf::{extract_pdf_bytes, render_markdown, Block, ExtractOptions};
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document as LopdfDoc, Object, Stream};

/// Builds a synthetic in-memory PDF with:
/// - F1: Legacy `LimonS1` font emitting `Exµr` ("ខ្មែរ")
/// - F2: Type0 font with a `/ToUnicode` CMap emitting visually-ordered Khmer (`េ` + `ក` -> `កេ`)
fn build_synthetic_khmer_pdf() -> Vec<u8> {
    let mut doc = LopdfDoc::with_version("1.4");
    let pages_id = doc.new_object_id();

    let limon_font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "TrueType",
        "BaseFont" => "ABCDEF+LimonS1",
        "Encoding" => "WinAnsiEncoding",
    });

    let cmap_bytes = br#"
/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
2 beginbfchar
<0001> <17C1>
<0002> <1780>
endbfchar
endcmap
"#;
    let cmap_id = doc.add_object(Stream::new(dictionary! {}, cmap_bytes.to_vec()));

    let unicode_font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "KhmerOSBattambang",
        "Encoding" => "Identity-H",
        "ToUnicode" => cmap_id,
    });

    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! {
            "F1" => limon_font_id,
            "F2" => unicode_font_id,
        }
    });

    let content = Content {
        operations: vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 18.into()]),
            Operation::new("Td", vec![72.into(), 750.into()]),
            // WinAnsi byte 0xB5 = 'µ' in Limon encoding
            Operation::new(
                "Tj",
                vec![Object::string_literal(vec![b'E', b'x', 0xB5, b'r'])],
            ),
            Operation::new("Tf", vec!["F2".into(), 12.into()]),
            Operation::new("Td", vec![0.into(), (-30).into()]),
            // Visually ordered <0001><0002> = េ + ក -> normalized to កេ (multiple clusters so body weight > title)
            Operation::new(
                "Tj",
                vec![Object::string_literal(vec![
                    0x00, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x02,
                ])],
            ),
            Operation::new("ET", vec![]),
        ],
    };
    let content_bytes = content.encode().expect("encode content");
    let content_id = doc.add_object(Stream::new(dictionary! {}, content_bytes));

    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => resources_id,
        "Contents" => content_id,
    });

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => vec![page_id.into()],
        "Count" => 1,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);

    let mut out = Vec::new();
    doc.save_to(&mut out).expect("save synthetic pdf");
    out
}

#[test]
fn extracts_legacy_limon_and_reorders_visual_khmer_from_pdf() {
    let pdf_bytes = build_synthetic_khmer_pdf();
    let opts = ExtractOptions::default();
    let doc = extract_pdf_bytes(&pdf_bytes, &opts).expect("extract pdf");

    assert_eq!(doc.page_count, 1);
    assert_eq!(doc.pages.len(), 1);
    let page = &doc.pages[0];
    assert!(!page.needs_ocr);
    assert_eq!(page.fonts.len(), 2);

    assert_eq!(
        page.blocks,
        vec![
            Block::Heading {
                level: 1,
                text: "ខ្មែរ".to_string(),
            },
            Block::Paragraph {
                text: "កេកេកេ".to_string(),
            },
        ]
    );

    let md = render_markdown(&doc, &opts);
    assert_eq!(md, "# ខ្មែរ\n\nកេកេកេ\n");
}

/// Builds a one-page PDF whose text runs upwards in user space (a landscape page stored
/// portrait), one `Tj` per glyph the way Word draws positioned Khmer, using a Limon font.
fn build_sideways_limon_pdf(rotate: i64) -> Vec<u8> {
    let mut doc = LopdfDoc::with_version("1.4");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "TrueType",
        "BaseFont" => "LimonS1",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });

    // Two lines: x = 100 (first) and x = 80 (second, below it once turned upright).
    let lines: [(i64, &[u8]); 2] = [(100, b"karBarsiT\xa7imnusS"), (80, b"RbeTskm<\xfaCa")];
    let mut ops = vec![Operation::new("BT", vec![])];
    for (x, text) in lines {
        let mut y = 100.0f32;
        for &b in text {
            ops.push(Operation::new(
                "Tm",
                vec![
                    0.into(),
                    12.into(),
                    (-12).into(),
                    0.into(),
                    x.into(),
                    y.into(),
                ],
            ));
            ops.push(Operation::new("Tf", vec!["F1".into(), 1.into()]));
            ops.push(Operation::new("Tj", vec![Object::string_literal(vec![b])]));
            y += 6.0;
        }
    }
    ops.push(Operation::new("ET", vec![]));
    let content = Content { operations: ops };
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        content.encode().expect("encode content"),
    ));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Rotate" => rotate,
        "Resources" => resources_id,
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("save synthetic pdf");
    out
}

/// Sideways text is read in its own direction whatever `/Rotate` says: lines stay whole
/// instead of being cut into per-glyph table cells.
#[test]
fn reads_sideways_text_along_its_baseline() {
    for rotate in [0, 90] {
        let opts = ExtractOptions::default();
        let doc = extract_pdf_bytes(&build_sideways_limon_pdf(rotate), &opts).expect("extract");
        let md = render_markdown(&doc, &opts);
        assert!(md.contains("ការពារសិទ្ធិមនុស្ស"), "rotate={rotate}:\n{md}");
        assert!(md.contains("ប្រទេសកម្ពុជា"), "rotate={rotate}:\n{md}");
        assert!(
            !md.contains('|'),
            "sideways text became a table (rotate={rotate}):\n{md}"
        );
        let page = &doc.pages[0];
        assert!(page.warnings.iter().any(|w| w.contains("sideways")));
        assert!(page.width > page.height, "page should be read in landscape");
    }
}

/// `Q` restores the font that was current before `q`. Word draws a single fake-bold glyph
/// with another font inside `q ... Q` and goes on with the previous font after `Q`.
#[test]
fn restores_font_after_graphics_state_pop() {
    let mut doc = LopdfDoc::with_version("1.4");
    let pages_id = doc.new_object_id();
    let font = |doc: &mut LopdfDoc, target: &str| {
        let cmap = format!(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n1 beginbfchar\n<0001> <{target}>\nendbfchar\nendcmap\n"
        );
        let cmap_id = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
        doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "KhmerOSBattambang",
            "Encoding" => "Identity-H",
            "ToUnicode" => cmap_id,
        })
    };
    let ka = font(&mut doc, "1780"); // ក
    let kha = font(&mut doc, "1781"); // ខ
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => ka, "F2" => kha },
    });
    let glyphs = |n: usize| Object::string_literal([0x00, 0x01].repeat(n));
    let content = Content {
        operations: vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 700.into()]),
            Operation::new("Tj", vec![glyphs(3)]),
            Operation::new("ET", vec![]),
            Operation::new("q", vec![]),
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F2".into(), 12.into()]),
            Operation::new("Td", vec![200.into(), 700.into()]),
            Operation::new("Tj", vec![glyphs(1)]),
            Operation::new("ET", vec![]),
            Operation::new("Q", vec![]),
            Operation::new("BT", vec![]),
            Operation::new("Td", vec![72.into(), 650.into()]),
            Operation::new("Tj", vec![glyphs(3)]),
            Operation::new("ET", vec![]),
        ],
    };
    let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => resources_id,
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 },
        ),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut pdf = Vec::new();
    doc.save_to(&mut pdf).unwrap();

    let opts = ExtractOptions::default();
    let md = render_markdown(&extract_pdf_bytes(&pdf, &opts).unwrap(), &opts);
    assert_eq!(
        md.matches('ខ').count(),
        1,
        "only the glyph inside q ... Q uses F2:\n{md}"
    );
    assert_eq!(md.matches('ក').count(), 6, "F1 is back after Q:\n{md}");
}

/// Builds a one-page PDF with a single Type0 font whose `/ToUnicode` maps code 1 to `target`,
/// drawing the given content operations.
fn one_font_pdf(target: &str, operations: Vec<Operation>) -> Vec<u8> {
    let mut doc = LopdfDoc::with_version("1.4");
    let pages_id = doc.new_object_id();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n2 beginbfchar\n<0001> <{target}>\n<0002> <1780>\nendbfchar\nendcmap\n"
    );
    let cmap_id = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
    let font = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "Battambang",
        "Encoding" => "Identity-H",
        "ToUnicode" => cmap_id,
    });
    let resources_id = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations }.encode().unwrap(),
    ));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => resources_id,
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 },
        ),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut pdf = Vec::new();
    doc.save_to(&mut pdf).unwrap();
    pdf
}

fn text_of(pdf: &[u8]) -> String {
    let opts = ExtractOptions::default();
    render_markdown(&extract_pdf_bytes(pdf, &opts).unwrap(), &opts)
}

/// `/ActualText` on a single glyph corrects a wrong label (InDesign labels a pre-base vowel
/// placeholder `្`); on several glyphs, or when it is malformed, it is ignored.
#[test]
fn actual_text_corrects_a_single_mislabelled_glyph() {
    let span = |text: &[u8], glyphs: &[u8]| {
        let mut props = lopdf::Dictionary::new();
        props.set(
            "ActualText",
            Object::String(text.to_vec(), lopdf::StringFormat::Hexadecimal),
        );
        vec![
            Operation::new("BDC", vec!["Span".into(), Object::Dictionary(props)]),
            Operation::new("Tj", vec![Object::string_literal(glyphs.to_vec())]),
            Operation::new("EMC", vec![]),
        ]
    };
    let page = |inner: Vec<Operation>| {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 700.into()]),
            Operation::new("Tj", vec![Object::string_literal(vec![0, 2])]),
        ];
        ops.extend(inner);
        ops.push(Operation::new("ET", vec![]));
        ops
    };
    // Code 1 is labelled `្`; ActualText says `ា`.
    let fixed = text_of(&one_font_pdf(
        "17D2",
        page(span(&[0xFE, 0xFF, 0x17, 0xB6], &[0, 1])),
    ));
    assert!(fixed.contains("កា"), "{fixed}");
    // Two glyphs under one ActualText: ignored, labels used.
    let multi = text_of(&one_font_pdf(
        "17B6",
        page(span(&[0xFE, 0xFF, 0x17, 0xC1], &[0, 1, 0, 1])),
    ));
    assert!(multi.contains("កាា") && !multi.contains('េ'), "{multi}");
    // Malformed ActualText (a replacement character): ignored.
    let broken = text_of(&one_font_pdf(
        "17B6",
        page(span(&[0xFE, 0xFF, 0xFF, 0xFD], &[0, 1])),
    ));
    assert!(
        broken.contains("កា") && !broken.contains('\u{FFFD}'),
        "{broken}"
    );
}

/// A two-byte code with no label and no font knowledge is a glyph number, not a character.
#[test]
fn unknown_two_byte_glyphs_become_replacement_characters() {
    let ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new(
            "Tj",
            vec![Object::string_literal(vec![0, 2, 0x02, 0x88, 0, 2])],
        ),
        Operation::new("ET", vec![]),
    ];
    let text = text_of(&one_font_pdf("17B6", ops));
    assert!(
        text.contains('\u{FFFD}') && !text.contains('\u{0288}'),
        "{text}"
    );
}

/// On a page whose `/ActualText` is consistently well formed, a multi-glyph span replaces the
/// labels of a font that knows no Khmer of its own (World Bank 2023, AKbalthom Naga).
#[test]
fn reliable_actual_text_replaces_multi_glyph_spans() {
    let mut ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
    ];
    for _ in 0..20 {
        let mut props = lopdf::Dictionary::new();
        // Glyphs labelled `ក` and `ា` (code 1 = ា, code 2 = ក); ActualText says `គោ`.
        props.set(
            "ActualText",
            Object::String(
                vec![0xFE, 0xFF, 0x17, 0x82, 0x17, 0xC4],
                lopdf::StringFormat::Hexadecimal,
            ),
        );
        ops.push(Operation::new(
            "BDC",
            vec!["Span".into(), Object::Dictionary(props)],
        ));
        ops.push(Operation::new(
            "Tj",
            vec![Object::string_literal(vec![0, 2, 0, 1])],
        ));
        ops.push(Operation::new("EMC", vec![]));
        ops.push(Operation::new(
            "Tj",
            vec![Object::string_literal(vec![0, 3])],
        ));
    }
    ops.push(Operation::new("ET", vec![]));
    let text = text_of(&one_font_pdf("17B6", ops));
    assert_eq!(text.matches("គោ").count(), 20, "{text}");
    assert!(!text.contains("កា"), "{text}");
}

/// A two-byte code is a glyph number: with an unusable label it is U+FFFD, not the character
/// that byte would be in a one-byte encoding (glyph 169 is not `©`).
#[test]
fn two_byte_codes_never_use_one_byte_encodings() {
    let ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new(
            "Tj",
            vec![Object::string_literal(vec![0, 2, 0, 0xA9, 0, 2])],
        ),
        Operation::new("ET", vec![]),
    ];
    let text = text_of(&one_font_pdf("17B6", ops));
    assert!(!text.contains('©') && text.contains('\u{FFFD}'), "{text}");
}

/// Wingdings draws its round bullet in the `l` slot and labels glyphs with private-use codes;
/// without a real symbol label a dingbat glyph is a bullet, and the line becomes a list item.
#[test]
fn dingbat_glyphs_become_bullets() {
    let mut doc = LopdfDoc::with_version("1.4");
    let pages_id = doc.new_object_id();
    let wingdings = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "TrueType",
        "BaseFont" => "ABCDEF+Wingdings-Regular",
        "Encoding" => "WinAnsiEncoding",
    });
    let cmap = b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n1 beginbfchar\n<0001> <1780>\nendbfchar\nendcmap\n".to_vec();
    let cmap_id = doc.add_object(Stream::new(dictionary! {}, cmap));
    let khmer = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => "Battambang",
        "Encoding" => "Identity-H",
        "ToUnicode" => cmap_id,
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => wingdings, "F2" => khmer },
    });
    let ops = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 700.into()]),
        Operation::new("Tj", vec![Object::string_literal(b"l".to_vec())]),
        Operation::new("Tf", vec!["F2".into(), 12.into()]),
        Operation::new("Td", vec![12.into(), 0.into()]),
        Operation::new("Tj", vec![Object::string_literal(vec![0, 1, 0, 1])]),
        Operation::new("ET", vec![]),
    ];
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        Content { operations: ops }.encode().unwrap(),
    ));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => resources_id,
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 },
        ),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut pdf = Vec::new();
    doc.save_to(&mut pdf).unwrap();
    let text = text_of(&pdf);
    assert!(text.contains("• កក") || text.contains("- កក"), "{text}");
    assert!(!text.contains('l'), "{text}");
}
