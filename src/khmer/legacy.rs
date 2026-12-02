//! Legacy (pre-Unicode) Khmer font families: detection and decoding entry points.

use crate::khmer::encodings::win1252_byte_to_char;
use crate::khmer::limon::decode_limon;

/// Recognized legacy non-Unicode Khmer font families found in older PDFs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyFontFamily {
    Limon,
    Abc,
    Khek,
}

impl LegacyFontFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Limon => "limon",
            Self::Abc => "abc",
            Self::Khek => "khek",
        }
    }
}

/// Detects whether a PDF `/BaseFont` name belongs to a legacy Khmer encoding.
pub fn detect_legacy_font(base_font: &str) -> Option<LegacyFontFamily> {
    // PDF subsetted fonts often look like `ABCDEF+LimonS1` or `Limon-R1`.
    let clean = base_font
        .split('+')
        .next_back()
        .unwrap_or(base_font)
        .to_ascii_lowercase();

    if clean.contains("limon")
        || clean.contains("lmntt")
        || clean.starts_with("limn")
        || clean.starts_with("chhay")
    {
        // Matches: LimonS1, LimonR1, LmnTTFantBig, LmnTTOse, LmnTT*, LimnXxx…, and the
        // CHHAY fonts, which use the Limon layout (ILO's 2006 Khmer C169 translation).
        Some(LegacyFontFamily::Limon)
    } else if clean.starts_with("abc") || clean.contains("abc-") || clean.contains("abc_") {
        Some(LegacyFontFamily::Abc)
    } else if clean.contains("khek") {
        Some(LegacyFontFamily::Khek)
    } else {
        None
    }
}

/// Decodes raw PDF byte codes (interpreted as Windows-1252) from a legacy
/// Khmer font into canonical Unicode text.
pub fn decode_legacy_bytes(bytes: &[u8], family: LegacyFontFamily) -> String {
    let raw: String = bytes.iter().map(|&b| win1252_byte_to_char(b)).collect();
    decode_legacy_text(&raw, family)
}

/// Decodes legacy Latin-slot text (already resolved from PDF codes to the characters the legacy
/// font was designed around) into canonical Khmer Unicode.
pub fn decode_legacy_text(raw: &str, family: LegacyFontFamily) -> String {
    match family {
        LegacyFontFamily::Limon => decode_limon(raw),
        // Khek and ABC share many Latin-slot conventions; ABC has its own full table
        // to be expanded with sample ABC PDFs, falling back cleanly for now.
        LegacyFontFamily::Abc | LegacyFontFamily::Khek => decode_limon(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_legacy_font_names() {
        assert_eq!(
            detect_legacy_font("ABCDEF+LimonS1"),
            Some(LegacyFontFamily::Limon)
        );
        assert_eq!(
            detect_legacy_font("Limon-R1"),
            Some(LegacyFontFamily::Limon)
        );
        assert_eq!(
            detect_legacy_font("ABC-Text-01"),
            Some(LegacyFontFamily::Abc)
        );
        // The CHHAY fonts (CHHAYTEXT1, CHHAYROUND1, CHHAYSTYLE2) use the Limon layout.
        assert_eq!(
            detect_legacy_font("ILBFPC+CHHAYTEXT1"),
            Some(LegacyFontFamily::Limon)
        );
        assert_eq!(detect_legacy_font("KhmerOSBattambang"), None);
    }
}
