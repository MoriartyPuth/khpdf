use crate::khmer::normalize::{is_khmer_char, normalize_khmer_text};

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

    if clean.contains("limon") || clean.contains("lmntt") || clean.starts_with("limn") {
        // Matches: LimonS1, LimonR1, LmnTTFantBig, LmnTTOse, LmnTT*, LimnXxx…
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

/// Maps a single-byte code from a legacy font to the Latin-1 character slot whose glyph it
/// draws, honoring the PDF base encoding. Legacy Khmer fonts are designed on Windows code
/// points, so a MacRoman-encoded byte (common in PDFs made on macOS) must be translated through
/// the Mac glyph it names: byte 0x85 is `Ö` in MacRoman, which Limon draws as `្ភ`.
pub fn legacy_byte_to_char(b: u8, encoding: Option<&str>) -> char {
    match encoding {
        Some("MacRomanEncoding") => mac_roman_to_char(b),
        _ => win1252_byte_to_char(b),
    }
}

/// Converts a Mac OS Roman byte to its Unicode character.
pub fn mac_roman_to_char(b: u8) -> char {
    const HIGH: [char; 128] = [
        'Ä', 'Å', 'Ç', 'É', 'Ñ', 'Ö', 'Ü', 'á', 'à', 'â', 'ä', 'ã', 'å', 'ç', 'é', 'è', //
        'ê', 'ë', 'í', 'ì', 'î', 'ï', 'ñ', 'ó', 'ò', 'ô', 'ö', 'õ', 'ú', 'ù', 'û', 'ü', //
        '†', '°', '¢', '£', '§', '•', '¶', 'ß', '®', '©', '™', '´', '¨', '≠', 'Æ', 'Ø', //
        '∞', '±', '≤', '≥', '¥', 'µ', '∂', '∑', '∏', 'π', '∫', 'ª', 'º', 'Ω', 'æ', 'ø', //
        '¿', '¡', '¬', '√', 'ƒ', '≈', '∆', '«', '»', '…', '\u{A0}', 'À', 'Ã', 'Õ', 'Œ', 'œ', //
        '–', '—', '“', '”', '‘', '’', '÷', '◊', 'ÿ', 'Ÿ', '⁄', '€', '‹', '›', 'ﬁ', 'ﬂ', //
        '‡', '·', '‚', '„', '‰', 'Â', 'Ê', 'Á', 'Ë', 'È', 'Í', 'Î', 'Ï', 'Ì', 'Ó', 'Ô', //
        '\u{F8FF}', 'Ò', 'Ú', 'Û', 'Ù', 'ı', 'ˆ', '˜', '¯', '˘', '˙', '˚', '¸', '˝', '˛', 'ˇ',
    ];
    if b < 0x80 {
        b as char
    } else {
        HIGH[(b - 0x80) as usize]
    }
}

/// Maps Windows-1252 byte values (0x80..=0x9F) that Limon uses for glyphs like `®`, `‘`, `’`, `«`, `»`, `…`.
pub fn win1252_byte_to_char(b: u8) -> char {
    match b {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        _ => b as char,
    }
}

#[inline]
fn is_limon_left_vowel(c: char) -> bool {
    matches!(c, 'e' | 'E' | 'é')
}

#[inline]
fn is_limon_coeng_ro(c: char) -> bool {
    matches!(c, '®' | 'R')
}

#[inline]
fn is_limon_consonant(c: char) -> bool {
    matches!(
        c,
        'k' | 'x'
            | 'K'
            | 'X'
            | 'g'
            | 'c'
            | 'q'
            | 'C'
            | 'Q'
            | 'j'
            | 'd'
            | 'z'
            | 'D'
            | 'Z'
            | 'N'
            | 't'
            | 'f'
            | 'T'
            | 'F'
            | 'n'
            | 'b'
            | 'p'
            | 'B'
            | 'P'
            | 'm'
            | 'y'
            | 'r'
            | 'l'
            | 'v'
            | 's'
            | 'h'
            | 'L'
            | 'G'
            | ')'
    )
}

#[inline]
fn is_limon_subscript(c: char) -> bool {
    matches!(
        c,
        'á' | 'ç'
            | 'Á'
            | 'Ç'
            | '¶'
            | '©'
            | 'ä'
            | '¢'
            | 'Ä'
            | 'Ø'
            | 'þ'
            | 'æ'
            | 'Ð'
            | 'Æ'
            | 'Ñ'
            | 'ß'
            | 'Þ'
            | '§'
            | 'ñ'
            | ','
            | 'ö'
            | '<'
            | 'Ö'
            | 'µ'
            | 'ü'
            | 'ø'
            | 'V'
            | 'S'
            | 'ð'
            | '¥'
    )
}

#[inline]
fn is_limon_shifter(c: char) -> bool {
    matches!(c, ':' | '\u{2018}') // ':' or '‘'
}

/// Decodes a Limon-encoded string into normalized Khmer Unicode.
pub fn decode_limon(input: &str) -> String {
    let mut chars: Vec<char> = input.chars().collect();

    // Step 0: Limon has no short ញ glyph; before a subscript it is drawn as `B` + `a`
    // (`Ba©b;` = បញ្ចប់, `GnusBaØa` = អនុសញ្ញា). Collapse it to the regular ញ key `j`.
    let mut k = 0;
    while k + 2 < chars.len() {
        if chars[k] == 'B' && chars[k + 1] == 'a' && is_limon_subscript(chars[k + 2]) {
            chars.splice(k..k + 2, ['j']);
        }
        k += 1;
    }
    let n = chars.len();

    // Step 1: Move visual coeng-ro (`®`/`R`) after its single base consonant.
    let mut i = 0;
    while i + 1 < n {
        if is_limon_coeng_ro(chars[i]) && is_limon_consonant(chars[i + 1]) {
            chars.swap(i, i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Step 2: Move visual left vowels (`e`, `E`, `é`) after their single base consonant.
    let mut i = 0;
    while i + 1 < n {
        if is_limon_left_vowel(chars[i]) && is_limon_consonant(chars[i + 1]) {
            chars.swap(i, i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Step 3: Move left vowels and coeng-ro past subscripts and register shifters of the same cluster.
    let mut i = 0;
    while i + 1 < n {
        if is_limon_left_vowel(chars[i]) || is_limon_coeng_ro(chars[i]) {
            let mut cur = i;
            while cur + 1 < n
                && (is_limon_subscript(chars[cur + 1]) || is_limon_shifter(chars[cur + 1]))
            {
                chars.swap(cur, cur + 1);
                cur += 1;
            }
            i = cur + 1;
        } else {
            i += 1;
        }
    }

    // Step 4: Ensure `e`/`E`/`é` comes after `®`/`R` so split vowels (`eI`, `ea`, ...) stay contiguous.
    let mut i = 0;
    while i + 1 < n {
        if is_limon_left_vowel(chars[i]) && is_limon_coeng_ro(chars[i + 1]) {
            chars.swap(i, i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Step 5: Map multi-character and single-character Limon tokens to Khmer Unicode.
    let mut out = String::with_capacity(chars.len() * 3);
    let mut idx = 0;
    while idx < chars.len() {
        if idx + 1 < chars.len() {
            let digram = (chars[idx], chars[idx + 1]);
            let mapped = match digram {
                ('e', 'I') => Some("ើ"),
                ('e', 'O') => Some("ឿ"),
                ('e', 'o') => Some("ៀ"),
                ('e', 'a') => Some("ោ"),
                ('e', 'A') => Some("ៅ"),
                ('b', '¤') => Some("ឫ"),
                ('b', '£') => Some("ឬ"),
                ('B', '¤') => Some("ឭ"),
                ('B', '£') => Some("ឮ"),
                ('B', '§') => Some("ឰ"),
                _ => None,
            };
            if let Some(u) = mapped {
                out.push_str(u);
                idx += 2;
                continue;
            }
        }

        let c = chars[idx];
        let mapped = map_limon_char(c);
        if mapped.is_empty() && is_khmer_char(c) {
            // Some converters already emit real Khmer through /ToUnicode; keep it.
            out.push(c);
        } else {
            out.push_str(mapped);
        }
        idx += 1;
    }

    normalize_khmer_text(&out)
}

fn map_limon_char(c: char) -> &'static str {
    match c {
        // Subscripts
        'á' => "្ក",
        'ç' => "្ខ",
        'Á' => "្គ",
        'Ç' => "្ឃ",
        '¶' => "្ង",
        '©' => "្ច",
        'ä' => "្ឆ",
        '¢' => "្ជ",
        'Ä' => "្ឈ",
        'Ø' => "្ញ",
        'þ' => "្ត", // note: Limon shares glyph slot for ្ដ/្ត; context/spellcheck resolves ្ដ
        'æ' => "្ឋ",
        'Ð' => "្ឌ",
        'Æ' => "្ឍ",
        'Ñ' => "្ណ",
        'ß' => "្ថ",
        'Þ' => "្ទ",
        '§' => "្ធ",
        'ñ' => "្ន",
        ',' => "្ប",
        'ö' => "្ផ",
        '<' => "្ព",
        'Ö' => "្ភ",
        'µ' => "្ម",
        'ü' => "្យ",
        '®' | 'R' => "្រ",
        'ø' => "្ល",
        'V' => "្វ",
        'S' => "្ស",
        'ð' => "្ហ",
        '¥' => "្អ",

        // Numerals
        '0' => "០",
        '1' => "១",
        '2' => "២",
        '3' => "៣",
        '4' => "៤",
        '5' => "៥",
        '6' => "៦",
        '7' => "៧",
        '8' => "៨",
        '9' => "៩",

        // Consonants
        'k' => "ក",
        'x' => "ខ",
        'K' => "គ",
        'X' => "ឃ",
        'g' => "ង",
        'c' => "ច",
        'q' => "ឆ",
        'C' => "ជ",
        'Q' => "ឈ",
        'j' => "ញ",
        'd' => "ដ",
        'z' => "ឋ",
        'D' => "ឌ",
        'Z' => "ឍ",
        'N' => "ណ",
        't' => "ត",
        'f' => "ថ",
        'T' => "ទ",
        'F' => "ធ",
        'n' => "ន",
        'b' | ')' => "ប",
        'p' => "ផ",
        'B' => "ព",
        'P' => "ភ",
        'm' => "ម",
        'y' => "យ",
        'r' => "រ",
        'l' => "ល",
        'v' => "វ",
        's' => "ស",
        'h' => "ហ",
        'L' => "ឡ",
        'G' => "អ",

        // Dependent vowels
        'a' => "ា",
        'i' => "ិ",
        'I' => "ី",
        'w' => "ឹ",
        'W' => "ឺ",
        'u' | 'ú' => "ុ",
        'U' | 'Ú' => "ូ",
        'Y' | 'Ü' => "ួ",
        'e' => "េ",
        'E' => "ែ",
        'é' => "ៃ",

        // Independent vowels
        '\\' => "ឥ",
        '|' => "ឦ",
        ']' => "ឧ",
        '«' => "ឪ",
        'É' => "ឯ",
        '»' => "ឱ",
        '[' => "ឲ",

        // Signs & punctuation
        'M' => "ំ",
        'H' => "ះ",
        '³' => "ៈ",
        ':' => "៉",
        '\u{2018}' => "៊",
        ';' => "់",
        '\u{2019}' => "៌",
        '_' => "៍",
        '¾' => "៏",
        '½' => "័",
        '.' => "។",
        '²' => "ៗ",
        '`' => "៛",
        '>' => ".",
        '°' => "%",
        '´' => "ខ្ញុំ",
        '¬' => "(",
        '¦' => ")",

        // Common ASCII passthroughs
        ' ' => " ",
        '\t' => "\t",
        '\n' => "\n",
        '-' => "-",
        '=' => "=",
        '/' => "/",
        '+' => "+",
        '*' => "*",
        '?' => "?",
        '!' => "!",
        '\'' => "'",
        '"' => "\"",
        _ => {
            // Unmapped single character: leak-free static fallback handled below if needed.
            ""
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_legacy_font_names() {
        assert_eq!(detect_legacy_font("ABCDEF+LimonS1"), Some(LegacyFontFamily::Limon));
        assert_eq!(detect_legacy_font("Limon-R1"), Some(LegacyFontFamily::Limon));
        assert_eq!(detect_legacy_font("ABC-Text-01"), Some(LegacyFontFamily::Abc));
        assert_eq!(detect_legacy_font("KhmerOSBattambang"), None);
    }

    #[test]
    fn decodes_limon_sample_sentence() {
        let limon = "-eRbgsMagcMnYn 83>460lIRt\t=326>013>000`";
        let decoded = decode_limon(limon);
        assert_eq!(decoded, "-ប្រេងសាំងចំនួន ៨៣.៤៦០លីត្រ\t=៣២៦.០១៣.០០០៛");
    }

    #[test]
    fn decodes_limon_split_vowels_and_coengs() {
        assert_eq!(decode_limon("ekI"), "កើ");
        assert_eq!(decode_limon("eka"), "កោ");
        assert_eq!(decode_limon("ekA"), "កៅ");
        assert_eq!(decode_limon("Exµr"), "ខ្មែរ");
    }

    #[test]
    fn decodes_limon_short_nyo_and_low_ua() {
        // Strings taken from the ILO Khmer training manual.
        assert_eq!(decode_limon("karbBa©b;kargar"), "ការបញ្ចប់ការងារ");
        assert_eq!(decode_limon("GnusBaØaelx"), "អនុសញ្ញាលេខ");
        assert_eq!(decode_limon("R)ak;QñÜl"), "ប្រាក់ឈ្នួល");
    }
}
