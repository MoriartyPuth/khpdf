# Evaluation: character error rate on hand-checked pages

This folder measures how accurately khpdf extracts Khmer, against text a person has checked
on the page itself, and compares it with Poppler's `pdftotext`.

- `pages.tsv`: the 20 pages, one from each of 20 sample PDFs, chosen to cover Word, InDesign,
  Illustrator, Distiller and Print-to-PDF files with Khmer OS, Limon, Kantumruy, Battambang,
  AKbalthom, Leelawadee and NiDA fonts.
- `prepare.py`: renders each page and writes khpdf's and pdftotext's text to `work/`, builds
  `work/review.html`, and starts each reference text in `reference/` from khpdf's output.
- `score.py`: reports the character error rate per page and overall.

`work/` and `reference/` are git-ignored, like `samples/`: they hold copies of other
publishers' documents.

## Checking a page

1. Run `python3 eval/prepare.py`, then open `eval/work/review.html` in a browser. Each page
   shows the image on the left and khpdf's text on the right. Yellow marks where khpdf and
   pdftotext disagree: look there first, but either tool may be wrong anywhere.
2. Open `eval/reference/<id>.draft.txt` (khpdf's text) and correct it until its Khmer
   matches the page exactly, then save it as `eval/reference/<id>.txt`. Only `<id>.txt`
   files are scored, so a page you have not checked never counts.
   - Include all Khmer text on the page, headings and footers too, in reading order.
   - Only Khmer letters, signs and digits are scored. Spaces, line breaks, punctuation and
     Latin text do not matter, so leave them as they are.
   - Keep khpdf's order unless it is clearly wrong.

## Scoring

```
python3 eval/score.py              # table per page and overall
python3 eval/score.py --markdown   # the same as a Markdown table
```

CER = (wrong + missing + extra Khmer characters) / Khmer characters in the reference.
Lower is better; 0% is perfect.
