//! Python bindings: `khpdf._khpdf`, wrapped by the pure-Python `khpdf` package.

use pyo3::exceptions::{PyFileNotFoundError, PyValueError};
use pyo3::prelude::*;

use khpdf::{
    extract_pdf_bytes, render_json, render_markdown, render_text, ExtractOptions, KhpdfError,
};

fn to_py_err(err: KhpdfError) -> PyErr {
    match err {
        KhpdfError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
            PyFileNotFoundError::new_err(e.to_string())
        }
        other => PyValueError::new_err(other.to_string()),
    }
}

/// Converts PDF bytes to "text", "markdown" or "json".
#[pyfunction]
#[pyo3(signature = (data, format, pages=None, page_markers=false, words=false))]
fn extract_bytes(
    py: Python<'_>,
    data: Vec<u8>,
    format: &str,
    pages: Option<Vec<u32>>,
    page_markers: bool,
    words: bool,
) -> PyResult<String> {
    let options = ExtractOptions {
        pages: pages.unwrap_or_default(),
        page_markers,
        words,
        ..ExtractOptions::default()
    };
    let format = format.to_ascii_lowercase();
    // The extraction is pure Rust: let other Python threads run meanwhile.
    py.detach(move || {
        let doc = extract_pdf_bytes(&data, &options).map_err(to_py_err)?;
        match format.as_str() {
            "text" | "txt" => Ok(render_text(&doc, &options)),
            "markdown" | "md" => Ok(render_markdown(&doc, &options)),
            "json" => render_json(&doc, false).map_err(to_py_err),
            other => Err(PyValueError::new_err(format!(
                "unknown format {other:?}; use \"text\", \"markdown\" or \"json\""
            ))),
        }
    })
}

/// Runs the `khpdf` command line with `argv` and returns its exit code.
#[pyfunction]
fn run_cli(py: Python<'_>, argv: Vec<String>) -> i32 {
    py.detach(move || khpdf::cli::run(argv))
}

#[pymodule]
fn _khpdf(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(extract_bytes, m)?)?;
    m.add_function(wrap_pyfunction!(run_cli, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
