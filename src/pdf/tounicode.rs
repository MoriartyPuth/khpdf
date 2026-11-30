//! Parser for PDF `/ToUnicode` CMaps and a sanity check for their targets.

use std::collections::BTreeMap;

/// Checks whether a `/ToUnicode` target looks corrupted (replacement char, NUL, or PUA).
pub fn is_suspicious_to_unicode(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    s.chars()
        .any(|c| c == '\u{FFFD}' || c == '\0' || matches!(c as u32, 0xE000..=0xF8FF))
}

/// Parses a PDF `/ToUnicode` CMap stream into a code -> Unicode string map.
pub fn parse_to_unicode_cmap(data: &[u8]) -> BTreeMap<u32, String> {
    let text = String::from_utf8_lossy(data);
    let tokens = tokenize_cmap(&text);
    let mut map = BTreeMap::new();
    let mut i = 0;

    while i < tokens.len() {
        match tokens[i].as_str() {
            "beginbfchar" => {
                i += 1;
                while i < tokens.len() && tokens[i] != "endbfchar" {
                    if i + 1 < tokens.len() {
                        if let (Some(src), Some(dst)) = (
                            parse_hex_code(&tokens[i]),
                            parse_hex_utf16_string(&tokens[i + 1]),
                        ) {
                            map.insert(src, dst);
                        }
                        i += 2;
                    } else {
                        break;
                    }
                }
            }
            "beginbfrange" => {
                i += 1;
                while i < tokens.len() && tokens[i] != "endbfrange" {
                    if i + 2 < tokens.len() {
                        let lo = parse_hex_code(&tokens[i]);
                        let hi = parse_hex_code(&tokens[i + 1]);
                        if tokens[i + 2] == "[" {
                            i += 3;
                            if let (Some(lo_code), Some(hi_code)) = (lo, hi) {
                                let mut cur = lo_code;
                                while i < tokens.len() && tokens[i] != "]" {
                                    if cur <= hi_code {
                                        if let Some(dst) = parse_hex_utf16_string(&tokens[i]) {
                                            map.insert(cur, dst);
                                        }
                                        cur += 1;
                                    }
                                    i += 1;
                                }
                            } else {
                                while i < tokens.len() && tokens[i] != "]" {
                                    i += 1;
                                }
                            }
                            if i < tokens.len() && tokens[i] == "]" {
                                i += 1;
                            }
                        } else {
                            if let (Some(lo_code), Some(hi_code), Some(base_dst)) =
                                (lo, hi, parse_hex_utf16_units(&tokens[i + 2]))
                            {
                                if !base_dst.is_empty()
                                    && hi_code >= lo_code
                                    && hi_code - lo_code <= 4096
                                {
                                    for offset in 0..=(hi_code - lo_code) {
                                        let mut units = base_dst.clone();
                                        if let Some(last) = units.last_mut() {
                                            *last = last.wrapping_add(offset as u16);
                                        }
                                        let decoded = String::from_utf16_lossy(&units);
                                        map.insert(lo_code + offset, decoded);
                                    }
                                }
                            }
                            i += 3;
                        }
                    } else {
                        break;
                    }
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    map
}

pub(crate) fn tokenize_cmap(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'<' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                tokens.push("<<".to_string());
                i += 2;
            } else {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'>' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                tokens.push(text[start..i].to_string());
            }
            continue;
        }
        if b == b'>' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                tokens.push(">>".to_string());
                i += 2;
            } else {
                tokens.push(">".to_string());
                i += 1;
            }
            continue;
        }
        if b == b'[' || b == b']' {
            tokens.push((b as char).to_string());
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'<' | b'>' | b'[' | b']' | b'%')
        {
            i += 1;
        }
        tokens.push(text[start..i].to_string());
    }

    tokens
}

pub(crate) fn strip_angle_hex(token: &str) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.starts_with('<') && trimmed.ends_with('>') && !trimmed.starts_with("<<") {
        let hex: String = trimmed[1..trimmed.len() - 1]
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        if !hex.is_empty() {
            return Some(hex);
        }
    }
    None
}

pub(crate) fn parse_hex_code(token: &str) -> Option<u32> {
    let hex = strip_angle_hex(token)?;
    u32::from_str_radix(&hex, 16).ok()
}

pub(crate) fn parse_hex_utf16_units(token: &str) -> Option<Vec<u16>> {
    let hex = strip_angle_hex(token)?;
    if hex.len() == 2 {
        let val = u16::from_str_radix(&hex, 16).ok()?;
        return Some(vec![val]);
    }
    if hex.len() % 4 != 0 {
        return None;
    }
    let mut units = Vec::with_capacity(hex.len() / 4);
    let bytes = hex.as_bytes();
    for chunk in bytes.as_chunks::<4>().0 {
        let s = std::str::from_utf8(chunk).ok()?;
        units.push(u16::from_str_radix(s, 16).ok()?);
    }
    Some(units)
}

pub(crate) fn parse_hex_utf16_string(token: &str) -> Option<String> {
    let units = parse_hex_utf16_units(token)?;
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bfchar_and_bfrange_cmaps() {
        let cmap = br#"
/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
2 beginbfchar
<0003> <1780>
<0004> <17D2179A>
endbfchar
1 beginbfrange
<0010> <0012> <17E0>
endbfrange
endcmap
"#;
        let parsed = parse_to_unicode_cmap(cmap);
        assert_eq!(parsed.get(&0x0003).map(String::as_str), Some("ក"));
        assert_eq!(parsed.get(&0x0004).map(String::as_str), Some("្រ"));
        assert_eq!(parsed.get(&0x0010).map(String::as_str), Some("០"));
        assert_eq!(parsed.get(&0x0011).map(String::as_str), Some("១"));
        assert_eq!(parsed.get(&0x0012).map(String::as_str), Some("២"));
    }

    #[test]
    fn detects_suspicious_to_unicode() {
        assert!(is_suspicious_to_unicode("\u{FFFD}"));
        assert!(is_suspicious_to_unicode("\u{E001}"));
        assert!(!is_suspicious_to_unicode("ក"));
    }
}
