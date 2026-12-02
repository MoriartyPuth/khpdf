//! `ResolvedFont`: maps PDF character codes to Unicode using every source a font offers.

use std::collections::{BTreeMap, HashMap};

use crate::khmer::{is_khmer_char, legacy_byte_to_char, LegacyFontFamily, VISUAL_PREBASE_MARK};
use crate::model::RecoveryMethod;
use crate::pdf::glyph_names::{decode_single_byte_encoding, glyph_name_to_unicode};
use crate::pdf::tounicode::is_suspicious_to_unicode;

/// Resolved character-code mapping table for a single PDF font dictionary.
#[derive(Debug, Clone)]
pub struct ResolvedFont {
    pub resource_name: String,
    pub base_font: String,
    pub subtype: String,
    pub encoding_name: Option<String>,
    pub is_cid: bool,
    pub bold: bool,
    pub legacy_family: Option<LegacyFontFamily>,
    pub to_unicode: BTreeMap<u32, String>,
    pub has_embedded_font: bool,
    pub gid_to_unicode: HashMap<u16, (String, RecoveryMethod)>,
    pub differences: HashMap<u8, String>,
    /// Glyph widths in 1/1000 text space units, keyed by character code / CID.
    pub widths: HashMap<u32, f32>,
    pub default_width: f32,
    /// Advance widths by GID normalized to 1/1000 text space units.
    pub hmtx_widths: HashMap<u16, f32>,
    /// Explicit `/CIDToGIDMap` stream for Type0 fonts (absent means Identity).
    pub cid_to_gid: Option<Vec<u16>>,
    /// Glyph count of the embedded font program, when one was parsed.
    pub num_glyphs: Option<u16>,
    /// One-byte code -> glyph ID for symbolic simple TrueType fonts (Windows symbol cmap,
    /// `0xF000 + code`). Empty for CID fonts and non-symbolic fonts.
    pub symbol_code_to_gid: HashMap<u8, u16>,
    /// Raw embedded font program, kept so sibling subsets can be cross-checked.
    pub font_program: Option<std::sync::Arc<Vec<u8>>>,
    /// Height above and depth below the baseline in 1/1000 em (`Descent` is negative), from
    /// the font descriptor; used for word boxes.
    pub ascent: f32,
    pub descent: f32,
}

impl ResolvedFont {
    /// Decodes a raw PDF string byte slice into Unicode text and the recovery methods used.
    pub fn decode_bytes(&self, bytes: &[u8]) -> Vec<(u32, String, RecoveryMethod, f32)> {
        if let Some(family) = self.legacy_family {
            // Legacy fonts are returned as their raw Latin-slot characters; the caller decodes
            // them after joining adjacent fragments, because Limon syllables are often split
            // across several PDF font subsets (e.g. `esck` + `!` + `I`).
            let method = match family {
                LegacyFontFamily::Limon | LegacyFontFamily::Khek => RecoveryMethod::LegacyLimon,
                LegacyFontFamily::Abc => RecoveryMethod::LegacyAbc,
            };
            // Two-byte (Type0) legacy fonts carry glyph codes; their /ToUnicode yields the
            // Latin-slot character.
            return self
                .split_codes(bytes)
                .into_iter()
                .map(|code| {
                    let raw = self
                        .legacy_raw_char(code)
                        .map(String::from)
                        .unwrap_or_default();
                    (code, raw, method, self.char_width(code))
                })
                .collect();
        }

        let codes = self.split_codes(bytes);
        if self.is_misencoded_single_byte_ascii(bytes) {
            return bytes
                .iter()
                .map(|&b| {
                    (
                        b as u32,
                        (b as char).to_string(),
                        RecoveryMethod::PdfEncoding,
                        500.0,
                    )
                })
                .collect();
        }
        let mut out = Vec::with_capacity(codes.len());
        for code in codes {
            let (mut text, method) = self.decode_code(code);
            let width = self.char_width(code);
            // A glyph that on its own decodes to a pre-base vowel or `្រ` was drawn left of its
            // base: content streams are in visual order. Tag it so the reorder pass can move it
            // after the base consonant without guessing for text that was already logical.
            // Zero-width glyphs are excluded: InDesign's empty placeholders carry the absorbed
            // letter in logical position, right after the cluster glyph that drew it.
            if width > 0.0 && matches!(text.as_str(), "េ" | "ែ" | "ៃ" | "្រ") {
                text.insert(0, VISUAL_PREBASE_MARK);
            }
            out.push((code, text, method, width));
        }
        out
    }

    /// Resolves a legacy-font byte to the Latin character slot the legacy encoding was designed
    /// around: a single-character `/ToUnicode` target first (subset fonts remap codes), then the
    /// font's declared base encoding (MacRoman vs. WinAnsi place the same glyphs differently).
    fn legacy_raw_char(&self, code: u32) -> Option<char> {
        if let Some(mapped) = self.to_unicode.get(&code) {
            let mut it = mapped.chars();
            if let (Some(c), None) = (it.next(), it.next()) {
                if !is_suspicious_to_unicode(mapped) {
                    return Some(c);
                }
            }
        }
        let b = u8::try_from(code).ok()?;
        if self.is_cid {
            // A two-byte code with no /ToUnicode entry cannot be placed in the legacy layout.
            return None;
        }
        if let Some(glyph_name) = self.differences.get(&b) {
            if let Some(u) = glyph_name_to_unicode(glyph_name) {
                let mut it = u.chars();
                if let (Some(c), None) = (it.next(), it.next()) {
                    return Some(c);
                }
            }
        }
        Some(legacy_byte_to_char(b, self.encoding_name.as_deref()))
    }

    /// Some producers (e.g. Word TOC leader dots and page numbers) write plain one-byte ASCII
    /// into a two-byte Identity-H font. Every resulting code (`..` = 0x2E2E) lies past the end
    /// of the embedded font, so the string cannot be real glyph IDs; read it as ASCII instead.
    fn is_misencoded_single_byte_ascii(&self, bytes: &[u8]) -> bool {
        let Some(num_glyphs) = self.num_glyphs else {
            return false;
        };
        self.is_cid
            && self.cid_to_gid.is_none()
            && bytes.iter().all(|b| (0x20..=0x7E).contains(b))
            // An odd-length string leaves a trailing one-byte code; only the full pairs count.
            && bytes
                .as_chunks::<2>().0.iter()
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]) as u32)
                .all(|c| c >= num_glyphs as u32 && !self.to_unicode.contains_key(&c))
            && bytes.len() >= 2
    }

    fn glyph_id(&self, code: u32) -> Option<u16> {
        match &self.cid_to_gid {
            Some(map) => map.get(code as usize).copied(),
            None => u16::try_from(code).ok(),
        }
    }

    /// Splits raw bytes into 2-byte CIDs for Identity-H/V / Type0 fonts, or 1-byte codes otherwise.
    fn split_codes(&self, bytes: &[u8]) -> Vec<u32> {
        let two_byte = self.is_cid
            || self
                .encoding_name
                .as_deref()
                .is_some_and(|e| e.starts_with("Identity"));

        if two_byte && bytes.len() >= 2 {
            let mut codes = Vec::with_capacity(bytes.len() / 2);
            let mut i = 0;
            while i + 1 < bytes.len() {
                codes.push(u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32);
                i += 2;
            }
            if i < bytes.len() {
                codes.push(bytes[i] as u32);
            }
            codes
        } else {
            bytes.iter().map(|&b| b as u32).collect()
        }
    }

    fn decode_code(&self, code: u32) -> (String, RecoveryMethod) {
        // Dingbat fonts (Wingdings and the like) draw list bullets. Their glyphs are labelled
        // with private-use codes or not at all, and their one-byte slots are Latin letters
        // (`l` is Wingdings' round bullet), so anything without a real symbol label is a bullet.
        if self.is_dingbat_font() {
            return match self.to_unicode.get(&code) {
                Some(label) if is_real_symbol(label) => (label.clone(), RecoveryMethod::ToUnicode),
                _ => ("•".to_string(), RecoveryMethod::PdfEncoding),
            };
        }
        // Codes of simple (non-CID) fonts are not glyph IDs; they reach the embedded-font
        // tables only through a symbolic font's own code -> glyph cmap.
        let font_derived = if self.is_cid {
            self.glyph_id(code)
                .and_then(|gid| self.gid_to_unicode.get(&gid))
        } else {
            u8::try_from(code)
                .ok()
                .and_then(|b| self.symbol_code_to_gid.get(&b))
                .and_then(|gid| self.gid_to_unicode.get(gid))
        };

        // Word and other producers write `/ToUnicode` maps for Khmer fonts that often label
        // shared glyphs wrongly, differently in each file (e.g. the pre-base `្រ` glyph as
        // `ត្រ`). When the embedded font itself identifies a Khmer glyph, trust the font.
        if let Some((recovered, method)) = font_derived {
            if recovered.chars().any(is_khmer_char) {
                // Subscript ដ and ត are drawn alike, so an outline match reads both as ្ត;
                // a label that says ្ដ there decides.
                if *method == RecoveryMethod::GlyphShape {
                    if let Some(label) = self.to_unicode.get(&code) {
                        if differs_only_in_subscript_da(recovered, label) {
                            return (label.clone(), RecoveryMethod::ToUnicode);
                        }
                    }
                }
                return (recovered.clone(), *method);
            }
            // An empty zero-width placeholder in a font identified by its outlines: the
            // cluster glyph before it already reads as the vowel its label repeats.
            if recovered.is_empty()
                && *method == RecoveryMethod::GlyphShape
                && self
                    .to_unicode
                    .get(&code)
                    .is_none_or(|label| label.chars().any(is_khmer_char))
            {
                return (String::new(), *method);
            }
        }

        if let Some(mapped) = self.to_unicode.get(&code) {
            if !is_suspicious_to_unicode(mapped) {
                return (mapped.clone(), RecoveryMethod::ToUnicode);
            }
        }

        if let Some((recovered, method)) = font_derived {
            return (recovered.clone(), *method);
        }

        // One-byte encodings name characters; a two-byte code is a glyph number, so glyph 169
        // must not become `©`.
        if !self.is_cid && code <= u8::MAX as u32 {
            if let Some(glyph_name) = self.differences.get(&(code as u8)) {
                if let Some(u) = glyph_name_to_unicode(glyph_name) {
                    return (u, RecoveryMethod::PdfEncoding);
                }
            }
            if let Some(ch) = decode_single_byte_encoding(code as u8, self.encoding_name.as_deref())
            {
                return (ch.to_string(), RecoveryMethod::PdfEncoding);
            }
        }

        // Preserve valid /ToUnicode fallback if nothing better existed.
        if let Some(mapped) = self.to_unicode.get(&code) {
            return (mapped.clone(), RecoveryMethod::ToUnicode);
        }

        // A two-byte code is a glyph number, not a character: printing it as one (U+0288 for
        // glyph 648) would put plausible-looking but wrong letters in the text.
        if self.is_cid {
            ("\u{FFFD}".to_string(), RecoveryMethod::RawFallback)
        } else if let Some(ch) = char::from_u32(code).filter(|c| !c.is_control()) {
            (ch.to_string(), RecoveryMethod::RawFallback)
        } else {
            ("\u{FFFD}".to_string(), RecoveryMethod::RawFallback)
        }
    }

    /// Fonts that hold pictures (bullets, arrows, check marks) rather than letters.
    fn is_dingbat_font(&self) -> bool {
        let name = self
            .base_font
            .rsplit('+')
            .next()
            .unwrap_or(&self.base_font)
            .to_ascii_lowercase()
            .replace([' ', '-', '_'], "");
        [
            "wingdings",
            "webdings",
            "zapfdingbats",
            "dingbats",
            "monotypesorts",
        ]
        .iter()
        .any(|d| name.starts_with(d))
    }

    pub fn char_width(&self, code: u32) -> f32 {
        if let Some(&w) = self.widths.get(&code) {
            return w;
        }
        if code <= u16::MAX as u32 {
            if let Some(&w) = self.hmtx_widths.get(&(code as u16)) {
                return w;
            }
        }
        self.default_width
    }

    /// True when the font knows any Khmer glyph from its own tables.
    pub fn has_khmer_glyphs(&self) -> bool {
        self.gid_to_unicode
            .values()
            .any(|(t, _)| t.chars().any(is_khmer_char))
    }

    pub fn has_to_unicode(&self) -> bool {
        !self.to_unicode.is_empty()
    }

    pub fn legacy_family_name(&self) -> Option<String> {
        self.legacy_family.map(|f| f.as_str().to_string())
    }
}

/// True when `label` is `shape_text` with some subscript ត (`្ត`) written as subscript ដ (`្ដ`).
fn differs_only_in_subscript_da(shape_text: &str, label: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (shape_text.chars().collect(), label.chars().collect());
    a.len() == b.len()
        && a != b
        && a.iter().zip(&b).enumerate().all(|(i, (&x, &y))| {
            x == y || (x == '\u{178F}' && y == '\u{178A}' && i > 0 && a[i - 1] == '\u{17D2}')
        })
}

/// A label that names an actual symbol (`▪`, `✓`, `➢`): not empty, not private-use, not a
/// letter or digit (a dingbat glyph labelled `l` is not the letter l).
fn is_real_symbol(label: &str) -> bool {
    !label.is_empty()
        && !is_suspicious_to_unicode(label)
        && label
            .chars()
            .all(|c| !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control())
}

#[cfg(test)]
mod tests {
    use super::differs_only_in_subscript_da;

    #[test]
    fn subscript_da_label_may_replace_ta() {
        assert!(differs_only_in_subscript_da("ណ្តា", "ណ្ដា"));
        assert!(!differs_only_in_subscript_da("ណ្តា", "ណ្តា"));
        // A base ត is not a subscript; other letters must agree.
        assert!(!differs_only_in_subscript_da("តា", "ដា"));
        assert!(!differs_only_in_subscript_da("ណ្តា", "ណ្ដ"));
        assert!(!differs_only_in_subscript_da("្ត", "ះ"));
    }
}
