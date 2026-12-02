#!/usr/bin/env python3
"""Scores Khmer text extraction against hand-checked reference pages.

For every page in eval/pages.tsv that has a reference text in eval/reference/<id>.txt, it
runs khpdf and Poppler's pdftotext on that page and reports the character error rate (CER):

    CER = (substituted + missing + extra letters) / letters in the reference

Only Khmer characters (U+1780 to U+17FF) are compared; spaces, line breaks, punctuation,
Latin text and zero-width spaces are ignored, because word spacing and layout differ between
tools and are not what this measures. Reading order still counts: text in the wrong order is
an error. The overall figure is total edits divided by total reference letters.

Usage: python3 eval/score.py [--khpdf PATH] [--samples DIR] [--only 01,05] [--markdown]
"""

import argparse
import csv
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent


def normalize(text):
    """Khmer characters only, in order (drops the invisible U+17B4/U+17B5)."""
    return "".join(c for c in text if "ក" <= c <= "៿" and c not in "឴឵")


def edit_distance(a, b):
    """Levenshtein distance between two strings (substitutions, insertions, deletions)."""
    if len(a) < len(b):
        a, b = b, a
    previous = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        current = [i]
        for j, cb in enumerate(b, 1):
            current.append(min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + (ca != cb)))
        previous = current
    return previous[-1]


def page_text(tool, pdf, page, khpdf):
    if tool == "khpdf":
        cmd = [khpdf, str(pdf), "--pages", page, "-f", "txt"]
    else:
        cmd = ["pdftotext", "-f", page, "-l", page, str(pdf), "-"]
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--khpdf", default=str(ROOT.parent / "target/release/khpdf"))
    ap.add_argument("--samples", default=str(ROOT.parent / "samples"))
    ap.add_argument("--only", help="comma-separated page ids")
    ap.add_argument("--markdown", action="store_true", help="print a Markdown table")
    args = ap.parse_args()
    only = set(args.only.split(",")) if args.only else None
    rows = list(csv.DictReader(open(ROOT / "pages.tsv"), delimiter="\t"))
    tools = ["khpdf", "pdftotext"]
    totals = {t: 0 for t in tools}
    ref_total = 0
    lines = []
    for r in rows:
        ref_file = ROOT / "reference" / f"{r['id']}.txt"
        if (only and r["id"] not in only) or not ref_file.exists():
            continue
        ref = normalize(ref_file.read_text())
        if not ref:
            continue
        pdf = pathlib.Path(args.samples) / r["file"]
        cer = {}
        for t in tools:
            hyp = normalize(page_text(t, pdf, r["page"], args.khpdf))
            d = edit_distance(hyp, ref)
            totals[t] += d
            cer[t] = d / len(ref)
        ref_total += len(ref)
        lines.append((r["id"], f"{r['file']} p{r['page']}", r["made_with"], len(ref), cer["khpdf"], cer["pdftotext"]))
    if not lines:
        print("No reference pages found in eval/reference/.")
        return
    overall = {t: totals[t] / ref_total for t in tools}
    if args.markdown:
        print("| # | Page | Made with | Letters | khpdf CER | pdftotext CER |")
        print("|---|---|---|---:|---:|---:|")
        for pid, page, made, n, k, p in lines:
            print(f"| {pid} | {page} | {made} | {n:,} | {k:.1%} | {p:.1%} |")
        print(f"| | **All {len(lines)} pages** | | **{ref_total:,}** | **{overall['khpdf']:.1%}** | **{overall['pdftotext']:.1%}** |")
    else:
        print(f"{'id':3} {'page':34} {'letters':>7} {'khpdf':>7} {'pdftotext':>10}")
        for pid, page, made, n, k, p in lines:
            print(f"{pid:3} {page:34} {n:7,} {k:7.1%} {p:10.1%}")
        print(f"{'':3} {'ALL (' + str(len(lines)) + ' pages)':34} {ref_total:7,} {overall['khpdf']:7.1%} {overall['pdftotext']:10.1%}")


if __name__ == "__main__":
    main()
