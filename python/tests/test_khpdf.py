"""Tests for the khmerpdf Python package. Run after installing the wheel:
    python -m unittest discover -s python/tests
Tests that need sample PDFs skip themselves when ../samples is missing."""

import pathlib
import subprocess
import sys
import unittest

import khpdf

SAMPLES = pathlib.Path(__file__).resolve().parents[2] / "samples"


def sample(name):
    path = SAMPLES / name
    if not path.exists():
        raise unittest.SkipTest(f"{name} not available")
    return path


class ApiTest(unittest.TestCase):
    def test_version(self):
        self.assertRegex(khpdf.__version__, r"^\d+\.\d+\.\d+")

    def test_errors(self):
        with self.assertRaises(FileNotFoundError):
            khpdf.extract("no-such-file.pdf")
        with self.assertRaises(ValueError):
            khpdf.extract(b"not a pdf")

    def test_text_markdown_json(self):
        pdf = sample("adb-ado-2017.pdf")
        self.assertIn("ធនាគារអភិវឌ្ឍន៍អាស៊ី", khpdf.extract(pdf))
        self.assertTrue(khpdf.extract(pdf, format="markdown").startswith("# "))
        doc = khpdf.extract_document(pdf.read_bytes(), pages=[1])
        self.assertEqual([p["number"] for p in doc["pages"]], [1])

    def test_words(self):
        pdf = sample("adb-ado-2017.pdf")
        page = khpdf.extract_document(pdf, pages=[1], words=True)["pages"][0]
        self.assertTrue(page["words"])
        word = page["words"][0]
        self.assertLess(word["x0"], word["x1"])
        self.assertLess(word["y0"], word["y1"])
        plain = khpdf.extract_document(pdf, pages=[1])["pages"][0]
        self.assertNotIn("words", plain)

    def test_scans_are_reported(self):
        doc = khpdf.extract_document(sample("gov-moh.pdf"))
        self.assertTrue(all(p["needs_ocr"] for p in doc["pages"]))


class CommandTest(unittest.TestCase):
    def test_module_runs_the_cli(self):
        out = subprocess.run([sys.executable, "-m", "khpdf", "--version"], capture_output=True, text=True)
        self.assertEqual(out.returncode, 0)
        self.assertIn("khpdf", out.stdout)


if __name__ == "__main__":
    unittest.main()
