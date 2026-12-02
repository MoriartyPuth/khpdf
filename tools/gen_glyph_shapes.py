#!/usr/bin/env python3
"""Generates src/pdf/glyph_shapes_table.rs: outline hash -> Unicode text for open Khmer fonts.

Some PDFs embed font subsets that keep only glyph outlines (no cmap, glyph names or GSUB)
and label the glyphs wrongly in /ToUnicode. When an embedded outline is point-for-point
identical to a glyph of a published font, the glyph's text can be learned from that font.
khpdf ships only the hashes and texts this script writes, never the fonts.

Usage: python3 tools/gen_glyph_shapes.py FONT.ttf [FONT.ttf ...] > src/pdf/glyph_shapes_table.rs

Requires fontTools and HarfBuzz's `hb-shape` on PATH.

How a glyph's text is learned. Fonts such as Content draw a whole cluster (`នៅ`, `ពេ`, `ម្រា`)
as one glyph plus empty zero-width placeholders, so the text of a glyph is what it draws, not
what the GSUB rule that produced it started from. Every Khmer syllable of a generated corpus
(base, up to two subscripts, register shifter, vowel, sign) is shaped with HarfBuzz. Glyphs in
the font's cmap read as their character. In a syllable where all inked glyphs but one have a
known text, that one glyph reads as the rest of the syllable (letters in logical order; `ោ`
and `ើ` may be split as `េ` + `ា` / `ី`, which khpdf rejoins). This repeats until nothing new
is learned. A glyph is kept only when every syllable that uses it agrees on its text, so a
shape that reads differently in different syllables is left out and the PDF's label decides
it. Readings that fonts always draw alike are folded first (`fold`: subscript ដ and ត). Only texts containing Khmer are kept and only simple (non-composite)
glyphs are hashed. When identical outlines read differently (in one font or across fonts),
the outline is left out (អ and ឣ), unless the readings differ only in a split vowel's tail
that is drawn as a vowel of its own (the ើ tail is the ី glyph): then it reads as that vowel.

The hash (must match `outline_hash` in src/pdf/glyph_shapes.rs) is 64-bit FNV-1a over:
units-per-em (u16), contour count (u16), each contour's last point index (u16), then each
point's x (i16), y (i16) and on-curve flag (u8); all little-endian.
"""

import os
import re
import struct
import subprocess
import sys
import tempfile
from collections import Counter

from fontTools.ttLib import TTFont

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x100000001B3

CONSONANTS = [chr(c) for c in range(0x1780, 0x17A3)]
INDEPENDENT_VOWELS = [chr(c) for c in range(0x17A3, 0x17B4)]
VOWELS = [chr(c) for c in range(0x17B6, 0x17C6)]
SHIFTERS = ["៉", "៊"]
SIGNS = ["ំ", "ះ", "់", "៌", "៍", "៎", "៏", "័", "៑", "៝"]
COENG = "្"
# Fonts draw these vowels as a pre-base េ (often fused into the consonant glyph) plus a tail;
# khpdf's normalizer rejoins the pieces (src/khmer/normalize.rs).
SPLITS = {
    "ោ": "េា",  # ោ = េ + ា
    "ើ": "េី",  # ើ = េ + ី
    "ៀ": "េៀ",  # ៀ = េ + tail
    "ឿ": "េឿ",  # ឿ = េ + tail
    "ៅ": "េៅ",  # ៅ = េ + tail
}
# Under an upper vowel the register shifters ៉ ៊ are drawn with the ុ shape; the normalizer
# restores them.
LOWERED_SHIFTERS = {"៉": "ុ", "៊": "ុ"}


def fnv1a(data: bytes) -> int:
    h = FNV_OFFSET
    for b in data:
        h ^= b
        h = (h * FNV_PRIME) & 0xFFFFFFFFFFFFFFFF
    return h


def outline_hash(upem, ends, points):
    buf = bytearray(struct.pack("<HH", upem, len(ends)))
    for e in ends:
        buf += struct.pack("<H", e)
    for x, y, on in points:
        buf += struct.pack("<hhB", x, y, 1 if on else 0)
    return fnv1a(bytes(buf))


def glyph_hashes(font):
    """Glyph ID -> outline hash, for simple glyphs with contours."""
    glyf = font["glyf"]
    upem = font["head"].unitsPerEm
    out = {}
    for gid, name in enumerate(font.getGlyphOrder()):
        g = glyf[name]
        if g.isComposite() or g.numberOfContours <= 0:
            continue
        coords, ends, flags = g.getCoordinates(glyf)
        pts = [(int(x), int(y), f & 1) for (x, y), f in zip(coords, flags)]
        out[gid] = outline_hash(upem, list(ends), pts)
    return out


def corpus():
    """Khmer syllables: a consonant with up to two subscripts, a register shifter, a vowel and
    signs; independent vowels alone or with a sign (they take no dependent vowel)."""
    for b in INDEPENDENT_VOWELS:
        yield b
        for sign in SIGNS:
            yield b + sign
    tails = [""] + VOWELS + SIGNS + [v + s for v in VOWELS for s in ("\u17C6", "\u17C7", "\u17CB")]
    for b in CONSONANTS:
        for t in tails:
            yield b + t
        for sh in SHIFTERS:
            for v in [""] + VOWELS:
                yield b + sh + v
        for c in CONSONANTS:
            for v in [""] + VOWELS + ["\u17C6", "\u17C7", "\u17CB"]:
                yield b + COENG + c + v
            for c2 in CONSONANTS:
                yield b + COENG + c + COENG + c2
            for v in VOWELS:
                yield b + COENG + c + COENG + "\u179A" + v


def shape_all(path, lines):
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
        name = f.name
    try:
        out = subprocess.run(
            ["hb-shape", path, "--text-file=" + name, "--no-glyph-names", "--no-positions",
             "--no-clusters"],
            check=True, capture_output=True, text=True,
        ).stdout.splitlines()
    finally:
        os.unlink(name)
    if len(out) != len(lines):
        sys.exit(f"hb-shape returned {len(out)} lines for {len(lines)}")
    return [[int(g) for g in re.findall(r"\d+", line)] for line in out]


def units(text):
    """Splits a syllable into units: each `្` + consonant pair, and every other letter."""
    out, i = [], 0
    while i < len(text):
        n = 2 if text[i] == COENG and i + 1 < len(text) else 1
        out.append(text[i : i + n])
        i += n
    return out


def remainder_of(candidate, known_parts):
    """`text` without the known parts, in order; None if they do not fit. Parts are taken out
    unit by unit, so `ក` removes the base and never the subscript `្ក`. A lone `្` glyph and a
    consonant glyph together take out a `្` + consonant unit (`្ឝ`, which has no subscript
    form); any other unit without an exact match may be taken from the start or end of one."""
    if True:
        rest = units(candidate)
        pending = []
        for part in known_parts:
            for u in units(part):
                if u in rest:
                    rest.remove(u)
                else:
                    pending.append(u)
        for c in [u for u in pending if u != COENG]:
            if COENG in pending and COENG + c in rest:
                rest.remove(COENG + c)
                pending.remove(COENG)
                pending.remove(c)
        fits = True
        for u in pending:
            for k, r in enumerate(rest):
                if len(r) > len(u) and (r.startswith(u) or r.endswith(u)):
                    rest[k] = r[len(u) :] if r.startswith(u) else r[: -len(u)]
                    break
            else:
                fits = False
                break
        if fits:
            return "".join(rest)
    return None


def variants_of(text):
    """The syllable as written, with split vowels as េ + their pieces (ោ = េ + ា), with split
    vowels as េ + a tail that keeps the vowel (Content's cmap glyph for ោ draws only the tail),
    and each of these with lowered shifters as ុ."""
    text = fold(text)
    variants = [
        text,
        "".join(SPLITS.get(c, c) for c in text),
        "".join("\u17C1" + c if c in SPLITS else c for c in text),
    ]
    return variants + ["".join(LOWERED_SHIFTERS.get(c, c) for c in v) for v in variants]


def explained(text, parts):
    parts = [fold(p) for p in parts]
    return any(remainder_of(v, parts) == "" for v in variants_of(text))


def readings(text, known_parts):
    """Every text the remaining glyph may stand for, over the syllable's `variants_of` (in
    that order of preference)."""
    out = []
    known_parts = [fold(p) for p in known_parts]
    for v in variants_of(text):
        r = remainder_of(v, known_parts)
        if r and fold(r) not in out:
            out.append(fold(r))
    return out


def glyph_texts(path, font, inked):
    """Glyph ID -> text learned by shaping; see the module docstring."""
    texts = {}
    gid_names = font.getGlyphOrder()
    gid_of = {n: i for i, n in enumerate(gid_names)}
    for cp, name in sorted(font.getBestCmap().items()):
        texts.setdefault(gid_of[name], chr(cp))
    lines = list(corpus())
    shaped = shape_all(path, lines)
    ambiguous = set()
    while True:
        votes = {}
        for text, glyphs in zip(lines, shaped):
            if 0 in glyphs:  # .notdef: the font cannot draw this syllable
                continue
            ink = [g for g in glyphs if g in inked]
            unknown = {g for g in ink if g not in texts}
            if len(unknown) != 1:
                continue
            (g,) = unknown
            if ink.count(g) != 1:
                continue
            options = readings(text, [texts[k] for k in ink if k != g])
            if options:
                votes.setdefault(g, []).append(options)
        learned = 0
        for g, option_lists in votes.items():
            if g in ambiguous:
                continue
            # The text that fits every syllable using the glyph, preferring the first syllable's
            # order (as written before split vowels).
            common = [o for o in option_lists[0] if all(o in opts for opts in option_lists)]
            if common:
                texts[g] = common[0]
                learned += 1
            else:
                ambiguous.add(g)
                if os.environ.get("GEN_DEBUG"):
                    seen = Counter(tuple(o) for o in option_lists)
                    print(gid_names[g], g, seen.most_common(4), file=sys.stderr)
        if not learned:
            break
    # Diagnostics: syllables whose inked glyphs are all known but do not add up to the text.
    unexplained = 0
    for text, glyphs in zip(lines, shaped):
        ink = [g for g in glyphs if g in inked]
        if 0 not in glyphs and ink and all(g in texts for g in ink) and not explained(text, [texts[g] for g in ink]):
            unexplained += 1
    print(f"{os.path.basename(path)}: {len(lines)} syllables, {len(texts)} glyphs read, "
          f"{len(ambiguous)} ambiguous, {unexplained} syllables not fully explained",
          file=sys.stderr)
    return texts


def is_khmer(ch):
    return 0x1780 <= ord(ch) <= 0x17FF or 0x19E0 <= ord(ch) <= 0x19FF


# A split vowel's tail drawn exactly like a vowel of its own reads as that vowel: the ើ tail is
# the ី glyph (ើ = េ + ី), and khpdf's normalizer rejoins េ + ី.
TAIL_AS_VOWEL = {"\u17BE": "\u17B8", "\u17C4": "\u17B6"}


def fold(text):
    """Readings that fonts draw identically: subscript ដ and ត (read as ្ត; khpdf lets a PDF
    label of ្ដ choose ្ដ), and the deprecated ឣ = អ and ឤ = អា."""
    for a, b in (("\u17D2\u178A", "\u17D2\u178F"), ("\u17A3", "\u17A2"), ("\u17A4", "\u17A2\u17B6")):
        text = text.replace(a, b)
    return text


def main(paths):
    readings_of = {}
    for path in paths:
        font = TTFont(path)
        hashes = glyph_hashes(font)
        texts = glyph_texts(path, font, set(hashes))
        for gid, h in hashes.items():
            text = texts.get(gid)
            if text is not None and any(is_khmer(c) for c in text):
                readings_of.setdefault(h, set()).add(fold(text))
    table = {}
    dropped = 0
    for h, texts in readings_of.items():
        if len(texts) > 1:
            texts = {"".join(TAIL_AS_VOWEL.get(c, c) for c in t) for t in texts}
        if len(texts) == 1:
            table[h] = texts.pop()
        else:
            dropped += 1
    print_table(paths, table, dropped)


def rust_str(text):
    return "".join(f"\\u{{{ord(c):04X}}}" for c in text)


def print_table(paths, table, dropped):
    names = ", ".join(p.rsplit("/", 1)[-1] for p in paths)
    print("// @generated by tools/gen_glyph_shapes.py from: " + names)
    print(f"// {len(table)} outlines; {dropped} shared by glyphs that read differently left out.")
    print("// Do not edit by hand.")
    print()
    print("/// `(outline hash, Unicode text)` sorted by hash; see `outline_hash`.")
    print("pub(crate) static GLYPH_SHAPES: &[(u64, &str)] = &[")
    for h in sorted(table):
        print(f'    (0x{h:016X}, "{rust_str(table[h])}"),')
    print("];")


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main(sys.argv[1:])
