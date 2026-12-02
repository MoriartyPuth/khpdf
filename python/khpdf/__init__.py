"""Clean Khmer text out of PDFs that copy-paste mangles.

>>> import khpdf
>>> text = khpdf.extract("report.pdf")                    # plain text
>>> md = khpdf.extract("report.pdf", format="markdown")   # headings, lists, tables
>>> doc = khpdf.extract_document("report.pdf")            # dict with pages, blocks, fonts

khpdf needs PDFs with a text layer; scanned pages are reported as needing OCR.
"""

from __future__ import annotations

import json
import os
from typing import Any, Iterable, Optional, Union

from ._khpdf import __version__, extract_bytes, run_cli

__all__ = ["extract", "extract_document", "__version__"]

Source = Union[str, "os.PathLike[str]", bytes, bytearray]


def _read(source: Source) -> bytes:
    if isinstance(source, (bytes, bytearray)):
        return bytes(source)
    with open(os.fspath(source), "rb") as f:
        return f.read()


def extract(
    source: Source,
    *,
    format: str = "text",
    pages: Optional[Iterable[int]] = None,
    page_markers: bool = False,
) -> str:
    """Return the Khmer text of a PDF.

    source: a file path or the PDF's bytes.
    format: "text" (default), "markdown" or "json".
    pages: 1-based page numbers to keep, e.g. range(1, 4); all pages by default.
    page_markers: mark where each page starts.
    """
    return extract_bytes(
        _read(source),
        format,
        list(pages) if pages is not None else None,
        page_markers,
    )


def extract_document(
    source: Source, *, pages: Optional[Iterable[int]] = None, words: bool = False
) -> dict[str, Any]:
    """Return the structured document: pages with blocks (headings, paragraphs, lists,
    tables), fonts, whether each page needs OCR, and warnings.

    words: also list every word with its box on the page, under each page's "words":
    {"text", "x0", "y0", "x1", "y1"} in points, origin at the top-left corner.
    """
    data = extract_bytes(
        _read(source), "json", list(pages) if pages is not None else None, False, words
    )
    return json.loads(data)
