//! PostScript glyph names and single-byte base encodings to Unicode.

/// Converts standard PostScript glyph names (e.g. `uni1780`, `uni17D2179A`, `u1780`, `space`)
/// into Unicode strings.
pub fn glyph_name_to_unicode(name: &str) -> Option<String> {
    // Strip OpenType feature suffixes like `uni1780.below` or `uni179A.pre`.
    let base = name.split('.').next().unwrap_or(name);

    if let Some(hex_body) = base.strip_prefix("uni") {
        if hex_body.len() >= 4 && hex_body.len() % 4 == 0 {
            let mut out = String::new();
            for chunk in hex_body.as_bytes().as_chunks::<4>().0 {
                let s = std::str::from_utf8(chunk).ok()?;
                let cp = u32::from_str_radix(s, 16).ok()?;
                out.push(char::from_u32(cp)?);
            }
            return Some(out);
        }
    }

    if let Some(hex_body) = base.strip_prefix('u') {
        if (4..=6).contains(&hex_body.len()) && hex_body.chars().all(|c| c.is_ascii_hexdigit()) {
            let cp = u32::from_str_radix(hex_body, 16).ok()?;
            return char::from_u32(cp).map(|c| c.to_string());
        }
    }

    match base {
        "space" => Some(" ".to_string()),
        "period" => Some(".".to_string()),
        "comma" => Some(",".to_string()),
        "colon" => Some(":".to_string()),
        "semicolon" => Some(";".to_string()),
        "hyphen" => Some("-".to_string()),
        "parenleft" => Some("(".to_string()),
        "parenright" => Some(")".to_string()),
        "slash" => Some("/".to_string()),
        "percent" => Some("%".to_string()),
        "zero" => Some("0".to_string()),
        "one" => Some("1".to_string()),
        "two" => Some("2".to_string()),
        "three" => Some("3".to_string()),
        "four" => Some("4".to_string()),
        "five" => Some("5".to_string()),
        "six" => Some("6".to_string()),
        "seven" => Some("7".to_string()),
        "eight" => Some("8".to_string()),
        "nine" => Some("9".to_string()),
        _ => None,
    }
}

pub(crate) fn decode_single_byte_encoding(code: u8, encoding: Option<&str>) -> Option<char> {
    if code < 0x80 {
        return (!code.is_ascii_control()).then_some(code as char);
    }
    match encoding {
        Some("MacRomanEncoding") => Some(crate::khmer::mac_roman_to_char(code)),
        _ => Some(match code {
            0x80 => '\u{20AC}',
            0x85 => '\u{2026}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            _ => code as char,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_glyph_names() {
        assert_eq!(glyph_name_to_unicode("uni1780").as_deref(), Some("ក"));
        assert_eq!(
            glyph_name_to_unicode("uni17D2179A.below").as_deref(),
            Some("្រ")
        );
    }
}
