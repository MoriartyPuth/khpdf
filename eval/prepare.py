#!/usr/bin/env python3
"""Prepares the evaluation pages listed in eval/pages.tsv.

For each page it writes, under eval/work/ (git-ignored):
  <id>.png            the page rendered by Poppler, to read the true text from
  <id>.khpdf.txt      khpdf's plain-text output for the page
  <id>.pdftotext.txt  Poppler's pdftotext output for the page
and eval/work/review.html, which shows each page image next to khpdf's text with every
stretch where khpdf and pdftotext disagree highlighted.

It also writes eval/reference/<id>.draft.txt (git-ignored) from khpdf's text. A checked
page is saved as eval/reference/<id>.txt; only those are scored, so an unchecked draft can
never count in khpdf's favour.

Usage: python3 eval/prepare.py [--khpdf PATH] [--samples DIR]
Needs: pdftoppm and pdftotext (Poppler) on PATH.
"""

import argparse
import csv
import difflib
import html
import pathlib
import subprocess

from score import normalize

ROOT = pathlib.Path(__file__).resolve().parent
WORK = ROOT / "work"
REFERENCE = ROOT / "reference"


def run(cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def highlighted(text, other):
    """`text` as HTML, marking the characters whose Khmer letters differ from `other`."""
    a, b = normalize(text), normalize(other)
    differs = [False] * len(a)
    for tag, i1, i2, _, _ in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        if tag != "equal":
            for i in range(i1, max(i2, i1 + 1)):
                if i < len(differs):
                    differs[i] = True
    out, k = [], 0
    for ch in text:
        kept = normalize(ch) != ""
        mark = kept and k < len(differs) and differs[k]
        piece = html.escape(ch)
        out.append(f"<mark>{piece}</mark>" if mark else piece)
        k += kept
    return "".join(out).replace("</mark><mark>", "")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--khpdf", default=str(ROOT.parent / "target/release/khpdf"))
    ap.add_argument("--samples", default=str(ROOT.parent / "samples"))
    args = ap.parse_args()
    WORK.mkdir(exist_ok=True)
    REFERENCE.mkdir(exist_ok=True)
    rows = list(csv.DictReader(open(ROOT / "pages.tsv"), delimiter="\t"))
    sections = []
    for r in rows:
        pdf = pathlib.Path(args.samples) / r["file"]
        pid, page = r["id"], r["page"]
        run(["pdftoppm", "-f", page, "-l", page, "-r", "160", "-png", "-singlefile", str(pdf), str(WORK / pid)])
        kh = run([args.khpdf, str(pdf), "--pages", page, "-f", "txt"])
        pt = run(["pdftotext", "-f", page, "-l", page, str(pdf), "-"])
        (WORK / f"{pid}.khpdf.txt").write_text(kh)
        (WORK / f"{pid}.pdftotext.txt").write_text(pt)
        # Drafts never count: a page is scored only once its checked text is saved as <id>.txt.
        (REFERENCE / f"{pid}.draft.txt").write_text(kh)
        sections.append(
            f"""<section id="p{pid}"><h2>{pid}. {html.escape(r['file'])}, page {page}
<small>{html.escape(r['made_with'])} · {html.escape(r['main_fonts'])} · correct <code>eval/reference/{pid}.draft.txt</code>, save as <code>{pid}.txt</code></small></h2>
<div class="row"><div class="imgbox"><img src="{pid}.png" alt="Page image"></div><div class="txt">{highlighted(kh, pt)}</div></div></section>"""
        )
    nav = " ".join(f'<a href="#p{r["id"]}">{r["id"]}</a>' for r in rows)
    (WORK / "review.html").write_text(f"""<!doctype html><html lang="en"><head><meta charset="utf-8">
<title>khpdf evaluation pages</title>
<link href="https://fonts.googleapis.com/css2?family=Noto+Sans+Khmer&display=swap" rel="stylesheet">
<style>
body{{font:15px system-ui,sans-serif;margin:0;background:#f4f3ef;color:#16181d}}
header{{position:sticky;top:0;background:#fff;border-bottom:1px solid #ddd;padding:10px 16px;z-index:1}}
header a{{margin-right:6px}} section{{padding:16px;border-bottom:1px solid #ddd}}
h2{{font-size:16px;margin:0 0 10px}} h2 small{{display:block;font-weight:400;color:#666}}
.row{{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:16px;align-items:start}}
.imgbox{{max-height:85vh;overflow:auto;border:1px solid #ccc;background:#fff;position:sticky;top:60px}}
img{{display:block;width:auto;max-width:none}}
.txt{{white-space:pre-wrap;font:18px/1.9 'Noto Sans Khmer',sans-serif;background:#fff;border:1px solid #ccc;padding:10px;position:sticky;top:60px;max-height:85vh;overflow:auto}}
mark{{background:#ffd54f}}
@media (max-width:800px){{.row{{grid-template-columns:1fr}}}}
</style></head><body>
<header><b>khpdf evaluation</b>: page image left, khpdf's text right. <mark>Yellow</mark> = khpdf and pdftotext disagree there (check closely; either may be wrong). Pages: {nav}</header>
{''.join(sections)}
</body></html>""")
    print(f"Prepared {len(rows)} pages in {WORK}. Review: {WORK / 'review.html'}")


if __name__ == "__main__":
    main()
