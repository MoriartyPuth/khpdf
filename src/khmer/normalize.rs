//! Canonical Khmer cluster ordering: base -> subscripts -> register shifter -> vowels -> signs.

use unicode_normalization::UnicodeNormalization;

use crate::khmer::chars::{
    is_base, is_consonant, is_dependent_vowel, is_khmer_char, is_pre_base_vowel,
    is_register_shifter, is_trailing_sign, is_zero_width,
};
use crate::khmer::visual::reattach_subscript_below_vowels;

/// Normalizes Khmer text extracted from PDFs:
/// 1. Strips stray BOM/zero-width joiners inside syllable clusters.
/// 2. Reorders visually-ordered pre-base vowels (`េ`, `ែ`, `ៃ`) and `្រ` (`្` + `រ`)
///    into canonical logical Unicode order after their base consonant/coeng cluster.
/// 3. Combines split visual `េ` + cluster + `ា` into `cluster + ោ` (`U+17C4`).
/// 4. Canonicalizes intra-syllable ordering: base -> coengs -> register shifter -> vowels -> signs.
pub fn normalize_khmer_text(input: &str) -> String {
    let chars: Vec<char> = input.nfc().filter(|&c| c != '\u{FEFF}').collect();
    if !chars.iter().copied().any(is_khmer_char) {
        return chars.into_iter().collect();
    }

    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let n = chars.len();

    while i < n {
        // Case 1: Visual pre-base vowel(s) or leading coeng-ro (`្រ`) before a base consonant.
        if is_pre_base_vowel(chars[i]) || is_coeng_ro(&chars, i) {
            let mut pre_vowels: Vec<char> = Vec::new();
            let mut has_leading_ro = false;
            let mut cursor = i;

            while cursor < n {
                if is_pre_base_vowel(chars[cursor]) {
                    pre_vowels.push(chars[cursor]);
                    cursor += 1;
                } else if is_coeng_ro(&chars, cursor) {
                    has_leading_ro = true;
                    cursor += 2;
                } else if is_zero_width(chars[cursor]) {
                    cursor += 1;
                } else {
                    break;
                }
            }

            if cursor < n && is_base(chars[cursor]) {
                let (mut cluster, next_idx) =
                    consume_cluster(&chars, cursor, !pre_vowels.is_empty());
                if has_leading_ro {
                    cluster.coengs.push(('\u{17D2}', '\u{179A}'));
                }
                for pv in pre_vowels {
                    cluster.vowels.push(pv);
                }
                emit_cluster(&mut cluster, &mut out);
                i = next_idx;
                continue;
            }
        }

        // Case 2: Standard base consonant / independent vowel starting a cluster.
        if is_base(chars[i]) {
            let (mut cluster, next_idx) = consume_cluster(&chars, i, false);
            emit_cluster(&mut cluster, &mut out);
            i = next_idx;
            continue;
        }

        // Drop stray zero-width chars immediately adjacent to Khmer clusters; keep others minimal.
        if is_zero_width(chars[i]) {
            i += 1;
            continue;
        }

        out.push(chars[i]);
        i += 1;
    }

    reattach_subscript_below_vowels(&out)
}

fn is_coeng_ro(chars: &[char], idx: usize) -> bool {
    idx + 1 < chars.len() && chars[idx] == '\u{17D2}' && chars[idx + 1] == '\u{179A}'
}

struct KhmerCluster {
    base: char,
    coengs: Vec<(char, char)>,
    registers: Vec<char>,
    vowels: Vec<char>,
    signs: Vec<char>,
}

fn consume_cluster(
    chars: &[char],
    start: usize,
    already_has_pre_vowel: bool,
) -> (KhmerCluster, usize) {
    let mut cluster = KhmerCluster {
        base: chars[start],
        coengs: Vec::new(),
        registers: Vec::new(),
        vowels: Vec::new(),
        signs: Vec::new(),
    };

    let mut i = start + 1;
    let n = chars.len();

    while i < n {
        let c = chars[i];
        if c == '\u{17D2}' && i + 1 < n && is_consonant(chars[i + 1]) {
            // A `្រ` after a vowel or sign is a visually pre-base `្រ` belonging to the next
            // syllable. Other subscripts drawn after the vowel (`សា្ថ`) belong to this one.
            if chars[i + 1] == '\u{179A}'
                && (!cluster.vowels.is_empty() || !cluster.signs.is_empty())
            {
                break;
            }
            cluster.coengs.push((c, chars[i + 1]));
            i += 2;
        } else if is_register_shifter(c) {
            cluster.registers.push(c);
            i += 1;
        } else if is_dependent_vowel(c) {
            if already_has_pre_vowel && is_pre_base_vowel(c) {
                break;
            }
            cluster.vowels.push(c);
            i += 1;
        } else if is_trailing_sign(c) {
            cluster.signs.push(c);
            i += 1;
        } else if is_zero_width(c)
            && i + 1 < n
            && (chars[i + 1] == '\u{17D2}'
                || is_dependent_vowel(chars[i + 1])
                || is_register_shifter(chars[i + 1])
                || is_trailing_sign(chars[i + 1]))
        {
            // Strip zero-width joiner/space breaking a single syllable cluster.
            i += 1;
        } else {
            break;
        }
    }

    (cluster, i)
}

fn emit_cluster(cluster: &mut KhmerCluster, out: &mut String) {
    // Combine split visual vowel េ (U+17C1) + ា (U+17B6) -> ោ (U+17C4).
    if let (Some(pos_e), Some(pos_aa)) = (
        cluster.vowels.iter().position(|&c| c == '\u{17C1}'),
        cluster.vowels.iter().position(|&c| c == '\u{17B6}'),
    ) {
        let (hi, lo) = if pos_e > pos_aa {
            (pos_e, pos_aa)
        } else {
            (pos_aa, pos_e)
        };
        cluster.vowels.remove(hi);
        cluster.vowels.remove(lo);
        cluster.vowels.push('\u{17C4}');
    }

    // ើ is drawn as a pre-base `េ` glyph plus the same top glyph as ី.
    if let (Some(pe), Some(pi)) = (
        cluster.vowels.iter().position(|&c| c == '\u{17C1}'),
        cluster.vowels.iter().position(|&c| c == '\u{17B8}'),
    ) {
        cluster.vowels[pe.min(pi)] = '\u{17BE}';
        cluster.vowels.remove(pe.max(pi));
    }

    // Fonts draw two-part vowels as a pre-base `េ` glyph plus a tail glyph that maps to the
    // full vowel (ើ ឿ ៀ ោ ៅ); the stray `េ` is redundant.
    if cluster.vowels.contains(&'\u{17C1}')
        && cluster.vowels.iter().any(|c| {
            matches!(
                c,
                '\u{17BE}' | '\u{17BF}' | '\u{17C0}' | '\u{17C4}' | '\u{17C5}'
            )
        })
    {
        cluster.vowels.retain(|&c| c != '\u{17C1}');
    }

    // Fonts draw the register shifters ៉/៊ with the same lowered glyph as ុ when a mark sits
    // above them: an upper vowel (`ស៊ី`) or the ំ of ាំ (`ស៊ាំ`), so they decode as ុ. A
    // syllable cannot carry ុ plus such a vowel, so restore the shifter: ៉ for the consonants
    // that take it, ៊ otherwise. (ុ with ំ alone is real: ខ្ញុំ. ុ after a bare ា is a below
    // vowel drawn late, which `reattach_subscript_below_vowels` moves back.)
    let upper_vowel = cluster.vowels.iter().any(|c| {
        matches!(
            c,
            '\u{17B7}' | '\u{17B8}' | '\u{17B9}' | '\u{17BA}' | '\u{17BE}'
        )
    });
    let aam = cluster.vowels.contains(&'\u{17B6}') && cluster.signs.contains(&'\u{17C6}');
    if cluster.registers.is_empty() && (upper_vowel || aam) {
        if let Some(pos) = cluster.vowels.iter().position(|&c| c == '\u{17BB}') {
            cluster.vowels.remove(pos);
            // The shifter belongs to the last consonant of the stack (`បន្ស៊ាំ`, `ម្យ៉ាង`).
            let last = cluster.coengs.last().map_or(cluster.base, |&(_, sub)| sub);
            let shifter = if matches!(last, 'ង' | 'ញ' | 'ន' | 'ម' | 'យ' | 'រ' | 'វ' | 'ប')
            {
                '\u{17C9}'
            } else {
                '\u{17CA}'
            };
            cluster.registers.push(shifter);
        }
    }

    out.push(cluster.base);
    for (coeng, sub) in &cluster.coengs {
        out.push(*coeng);
        out.push(*sub);
    }
    for &r in &cluster.registers {
        out.push(r);
    }
    for &v in &cluster.vowels {
        out.push(v);
    }
    for &s in &cluster.signs {
        out.push(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::khmer::visual::{resolve_visual_prebase, VISUAL_PREBASE_MARK};

    #[test]
    fn reorders_pre_base_vowel_and_coeng_ro() {
        assert_eq!(normalize_khmer_text("េក"), "កេ");
        assert_eq!(normalize_khmer_text("្រក"), "ក្រ");
        assert_eq!(normalize_khmer_text("េ្រក"), "ក្រេ");
        assert_eq!(normalize_khmer_text("ែខ្មរ"), "ខ្មែរ");
        assert_eq!(normalize_khmer_text("េកេកេក"), "កេកេកេ");
        assert_eq!(normalize_khmer_text("កេកេ"), "កេកេ");
    }

    #[test]
    fn combines_split_vowel_o() {
        assert_eq!(normalize_khmer_text("េកាះ"), "កោះ");
        assert_eq!(normalize_khmer_text("េសា"), "សោ");
    }

    #[test]
    fn resolves_marked_visual_prebase_glyphs() {
        let m = VISUAL_PREBASE_MARK;
        // ក្រ drawn as [្រ][ក]; ោ drawn as [េ][ក][ា]; ៀ drawn as [េ][រ][ៀ-tail].
        assert_eq!(
            normalize_khmer_text(&resolve_visual_prebase(&format!("ចំ{m}្រកប"))),
            "ចំក្រប"
        );
        assert_eq!(
            normalize_khmer_text(&resolve_visual_prebase(&format!("ការ{m}េរៀប"))),
            "ការរៀប"
        );
        assert_eq!(
            normalize_khmer_text(&resolve_visual_prebase(&format!("{m}េ{m}្រគាះ"))),
            "គ្រោះ"
        );
        assert_eq!(
            normalize_khmer_text(&resolve_visual_prebase(&format!("{m}ែខ្មរ"))),
            "ខ្មែរ"
        );
    }

    #[test]
    fn repairs_word_style_glyph_order() {
        // Subscript drawn after its vowel.
        assert_eq!(normalize_khmer_text("បរិសា្ថន"), "បរិស្ថាន");
        // Below vowel drawn after the following syllable.
        assert_eq!(normalize_khmer_text("កម្ពជាុ"), "កម្ពុជា");
        // Lowered register shifter decoded as ុ.
        assert_eq!(normalize_khmer_text("រុស្សុី"), "រុស្ស៊ី");
        // ... also under the ំ of ាំ (Content draws ស៊ាំ as សា + lowered ៊ + ំ).
        assert_eq!(normalize_khmer_text("សាុំខ្លួន"), "ស៊ាំខ្លួន");
        assert_eq!(normalize_khmer_text("ញាុំ"), "ញ៉ាំ");
        // The shifter goes by the last consonant of the stack.
        assert_eq!(normalize_khmer_text("បន្សាុំ"), "បន្ស៊ាំ");
        // ុ with ំ alone, or with ះ, is a real ុ.
        assert_eq!(normalize_khmer_text("ខ្ញុំ"), "ខ្ញុំ");
        assert_eq!(normalize_khmer_text("ពុះ"), "ពុះ");
        assert_eq!(normalize_khmer_text("ប៉ុន្តែ"), "ប៉ុន្តែ");
        // ើ drawn as េ + ី.
        assert_eq!(normalize_khmer_text("េកីត"), "កើត");
    }

    #[test]
    fn canonicalizes_intra_cluster_order() {
        // Vowel before coeng or register shifter before vowel
        assert_eq!(normalize_khmer_text("កេ្ម"), "ក្មេ");
        assert_eq!(normalize_khmer_text("សុ៉"), "ស៉ុ");
    }
}
