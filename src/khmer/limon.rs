//! Limon legacy font decoder: visual reordering of Latin-slot text, then the Limon glyph table.

use crate::khmer::chars::is_khmer_char;
use crate::khmer::normalize::normalize_khmer_text;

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
/// Some producers label Limon glyphs in `/ToUnicode` with a lookalike of the Latin-1 slot
/// character (Greek `μ` U+03BC for the micro sign `µ` U+00B5, which Limon draws as `្ម`).
fn fold_lookalike(c: char) -> char {
    match c {
        '\u{03BC}' => '\u{00B5}',
        other => other,
    }
}

pub fn decode_limon(input: &str) -> String {
    let mut chars: Vec<char> = input.chars().map(fold_lookalike).collect();

    // `:` is the register sign ៉, which always follows a consonant. After a space or at the
    // start it is the author typing a quotation mark (`Ecgfa  :kumar` = ចែងថា "កុមារ).
    for k in 0..chars.len() {
        if chars[k] == ':' && (k == 0 || chars[k - 1].is_whitespace()) {
            chars[k] = '"';
        }
    }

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
        // Greek mu in place of the micro sign (LICADHO 2004 report).
        assert_eq!(decode_limon("Exμr"), "ខ្មែរ");
        // `:` after a space is a quotation mark, after a consonant it is ៉.
        assert_eq!(decode_limon("Ecgfa :kumar"), "ចែងថា \"កុមារ");
        assert_eq!(decode_limon("b:uN"), "ប៉ុណ");
    }
}
