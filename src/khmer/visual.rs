//! Visual-order repairs: marked pre-base glyphs and below vowels drawn after the next syllable.

use crate::khmer::chars::{
    is_base, is_consonant, is_dependent_vowel, is_pre_base_vowel, is_zero_width,
};

/// Internal marker placed before a glyph known to be a visually pre-base form (`េ`, `ែ`, `ៃ`,
/// `្រ`) that was drawn before its base consonant. Removed by [`resolve_visual_prebase`].
pub const VISUAL_PREBASE_MARK: char = '\u{F0001}';

/// Moves marked visual pre-base glyphs after the base consonant (and its subscripts) they
/// belong to, then strips the markers. `្រ` is placed after other coengs, pre-base vowels
/// after the whole consonant stack, matching Unicode logical order.
pub fn resolve_visual_prebase(input: &str) -> String {
    if !input.contains(VISUAL_PREBASE_MARK) {
        return input.to_string();
    }
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < n {
        if chars[i] != VISUAL_PREBASE_MARK {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // Collect the run of marked pre-base items.
        let mut has_ro = false;
        let mut pre_vowels: Vec<char> = Vec::new();
        let mut cursor = i;
        while cursor < n && chars[cursor] == VISUAL_PREBASE_MARK {
            cursor += 1;
            if cursor + 1 < n && chars[cursor] == '\u{17D2}' && chars[cursor + 1] == '\u{179A}' {
                has_ro = true;
                cursor += 2;
            } else if cursor < n && is_pre_base_vowel(chars[cursor]) {
                pre_vowels.push(chars[cursor]);
                cursor += 1;
            }
        }
        // Skip zero-width noise between the pre-base glyphs and the base.
        while cursor < n && is_zero_width(chars[cursor]) {
            cursor += 1;
        }
        if cursor < n && is_base(chars[cursor]) {
            out.push(chars[cursor]);
            cursor += 1;
            while cursor + 1 < n && chars[cursor] == '\u{17D2}' && is_consonant(chars[cursor + 1]) {
                out.push(chars[cursor]);
                out.push(chars[cursor + 1]);
                cursor += 2;
            }
            if has_ro {
                out.push_str("\u{17D2}\u{179A}");
            }
            out.extend(pre_vowels);
        } else {
            // No base follows: keep the glyphs where they were.
            if has_ro {
                out.push_str("\u{17D2}\u{179A}");
            }
            out.extend(pre_vowels);
        }
        i = cursor;
    }
    out
}

/// Below vowels (`ុ` `ូ` `ួ`) hang under a subscript, so fonts draw them after the next
/// syllable when that syllable is short: `ម្ព` + `ជា` + `ុ` for `កម្ពុជា`. A syllable that
/// already has a vowel cannot take a second one, so move the below vowel back onto the
/// preceding subscript-bearing syllable when it has no vowel of its own.
pub(crate) fn reattach_subscript_below_vowels(input: &str) -> String {
    let mut chars: Vec<char> = input.chars().collect();
    let mut k = 4;
    while k < chars.len() {
        let below = matches!(chars[k], '\u{17BB}' | '\u{17BC}' | '\u{17BD}');
        if below
            && is_dependent_vowel(chars[k - 1])
            && !matches!(chars[k - 1], '\u{17BB}' | '\u{17BC}' | '\u{17BD}')
            && is_base(chars[k - 2])
            && is_consonant(chars[k - 3])
            && chars[k - 4] == '\u{17D2}'
        {
            let v = chars.remove(k);
            chars.insert(k - 2, v);
        }
        k += 1;
    }
    chars.into_iter().collect()
}
