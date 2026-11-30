use unicode_normalization::UnicodeNormalization;

/// Returns true if `c` belongs to the Khmer or Khmer Symbols Unicode block.
#[inline]
pub fn is_khmer_char(c: char) -> bool {
    matches!(c as u32, 0x1780..=0x17FF | 0x19E0..=0x19FF)
}

#[inline]
fn is_consonant(c: char) -> bool {
    matches!(c as u32, 0x1780..=0x17A2)
}

#[inline]
fn is_independent_vowel(c: char) -> bool {
    matches!(c as u32, 0x17A3..=0x17B3)
}

#[inline]
fn is_base(c: char) -> bool {
    is_consonant(c) || is_independent_vowel(c)
}

#[inline]
fn is_pre_base_vowel(c: char) -> bool {
    matches!(c, '\u{17C1}' | '\u{17C2}' | '\u{17C3}') // េ, ែ, ៃ
}

#[inline]
fn is_dependent_vowel(c: char) -> bool {
    matches!(c as u32, 0x17B6..=0x17C5)
}

#[inline]
fn is_register_shifter(c: char) -> bool {
    matches!(c, '\u{17C9}' | '\u{17CA}') // ៉, ៊
}

#[inline]
fn is_trailing_sign(c: char) -> bool {
    matches!(c as u32, 0x17C6..=0x17C8 | 0x17CB..=0x17D1 | 0x17DD)
}

#[inline]
fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}')
}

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

/// Below vowels (`ុ` `ូ` `ួ`) hang under a subscript, so fonts draw them after the next
/// syllable when that syllable is short: `ម្ព` + `ជា` + `ុ` for `កម្ពុជា`. A syllable that
/// already has a vowel cannot take a second one, so move the below vowel back onto the
/// preceding subscript-bearing syllable when it has no vowel of its own.
fn reattach_subscript_below_vowels(input: &str) -> String {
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
            if chars[i + 1] == '\u{179A}' && (!cluster.vowels.is_empty() || !cluster.signs.is_empty()) {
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
        } else if is_zero_width(c) && i + 1 < n && (chars[i + 1] == '\u{17D2}' || is_dependent_vowel(chars[i + 1]) || is_register_shifter(chars[i + 1]) || is_trailing_sign(chars[i + 1])) {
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
        let (hi, lo) = if pos_e > pos_aa { (pos_e, pos_aa) } else { (pos_aa, pos_e) };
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
        && cluster
            .vowels
            .iter()
            .any(|c| matches!(c, '\u{17BE}' | '\u{17BF}' | '\u{17C0}' | '\u{17C4}' | '\u{17C5}'))
    {
        cluster.vowels.retain(|&c| c != '\u{17C1}');
    }

    // Fonts draw the register shifters ៉/៊ with the same lowered glyph as ុ when an upper
    // vowel sits above, so they decode as ុ. A syllable cannot carry ុ plus an upper vowel,
    // so restore the shifter: ៉ for the consonants that take it, ៊ otherwise.
    if cluster.registers.is_empty()
        && cluster
            .vowels
            .iter()
            .any(|c| matches!(c, '\u{17B7}' | '\u{17B8}' | '\u{17B9}' | '\u{17BA}' | '\u{17BE}'))
    {
        if let Some(pos) = cluster.vowels.iter().position(|&c| c == '\u{17BB}') {
            cluster.vowels.remove(pos);
            let shifter = if matches!(
                cluster.base,
                'ង' | 'ញ' | 'ន' | 'ម' | 'យ' | 'រ' | 'វ' | 'ប'
            ) {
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
        assert_eq!(normalize_khmer_text(&resolve_visual_prebase(&format!("ចំ{m}្រកប"))), "ចំក្រប");
        assert_eq!(normalize_khmer_text(&resolve_visual_prebase(&format!("ការ{m}េរៀប"))), "ការរៀប");
        assert_eq!(normalize_khmer_text(&resolve_visual_prebase(&format!("{m}េ{m}្រគាះ"))), "គ្រោះ");
        assert_eq!(normalize_khmer_text(&resolve_visual_prebase(&format!("{m}ែខ្មរ"))), "ខ្មែរ");
    }

    #[test]
    fn repairs_word_style_glyph_order() {
        // Subscript drawn after its vowel.
        assert_eq!(normalize_khmer_text("បរិសា្ថន"), "បរិស្ថាន");
        // Below vowel drawn after the following syllable.
        assert_eq!(normalize_khmer_text("កម្ពជាុ"), "កម្ពុជា");
        // Lowered register shifter decoded as ុ.
        assert_eq!(normalize_khmer_text("រុស្សុី"), "រុស្ស៊ី");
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
