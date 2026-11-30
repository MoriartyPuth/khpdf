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
            Operation::new("Tj", vec![Object::string_literal(vec![b'E', b'x', 0xB5, b'r'])]),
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
