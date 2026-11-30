//! End-to-end tests of the `khpdf` command line, on a tiny synthetic Limon PDF.

use std::path::{Path, PathBuf};
use std::process::Command;

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

fn khpdf() -> Command {
    Command::new(env!("CARGO_BIN_EXE_khpdf"))
}

/// A one-page PDF whose Limon text `Exµr` decodes to ខ្មែរ.
fn write_pdf(path: &Path) {
    let mut doc = Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "LimonS1",
        "Encoding" => "WinAnsiEncoding",
    });
    let content = Content {
        operations: vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 18.into()]),
            Operation::new("Td", vec![72.into(), 750.into()]),
            Operation::new(
                "Tj",
                vec![Object::string_literal(vec![b'E', b'x', 0xB5, b'r'])],
            ),
            Operation::new("ET", vec![]),
        ],
    };
    let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 },
        ),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("khpdf-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn prints_markdown_for_one_pdf() {
    let dir = scratch("one");
    write_pdf(&dir.join("a.pdf"));
    let out = khpdf().arg(dir.join("a.pdf")).output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8(out.stdout).unwrap().contains("ខ្មែរ"));
}

#[test]
fn output_format_follows_file_name() {
    let dir = scratch("format");
    write_pdf(&dir.join("a.pdf"));
    for (name, check) in [
        ("a.json", "\"page_count\""),
        ("a.txt", "ខ្មែរ"),
        ("a.md", "ខ្មែរ"),
    ] {
        let target = dir.join(name);
        let st = khpdf()
            .arg(dir.join("a.pdf"))
            .arg("-o")
            .arg(&target)
            .status()
            .unwrap();
        assert!(st.success());
        assert!(
            std::fs::read_to_string(&target).unwrap().contains(check),
            "{name}"
        );
    }
}

#[test]
fn converts_a_folder_and_mirrors_subfolders() {
    let dir = scratch("folder");
    std::fs::create_dir_all(dir.join("in/sub")).unwrap();
    write_pdf(&dir.join("in/a.pdf"));
    write_pdf(&dir.join("in/sub/a.pdf"));
    let st = khpdf()
        .arg(dir.join("in"))
        .args(["-r", "-q", "-o"])
        .arg(dir.join("out"))
        .status()
        .unwrap();
    assert!(st.success());
    assert!(dir.join("out/a.md").exists());
    assert!(dir.join("out/sub/a.md").exists());
}

#[test]
fn explains_mistakes() {
    let dir = scratch("errors");
    write_pdf(&dir.join("a.pdf"));
    write_pdf(&dir.join("b.pdf"));

    let missing = khpdf().arg(dir.join("nope.pdf")).output().unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("does not exist"));

    let many = khpdf()
        .arg(dir.join("a.pdf"))
        .arg(dir.join("b.pdf"))
        .output()
        .unwrap();
    assert!(!many.status.success());
    assert!(String::from_utf8_lossy(&many.stderr).contains("-o out/"));

    let pages = khpdf()
        .arg(dir.join("a.pdf"))
        .args(["--pages", "3-1"])
        .output()
        .unwrap();
    assert!(!pages.status.success());
    assert!(String::from_utf8_lossy(&pages.stderr).contains("invalid pages"));
}
