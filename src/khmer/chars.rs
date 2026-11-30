//! Khmer character classes used by normalization and reordering.



/// Returns true if `c` belongs to the Khmer or Khmer Symbols Unicode block.
#[inline]
pub fn is_khmer_char(c: char) -> bool {
    matches!(c as u32, 0x1780..=0x17FF | 0x19E0..=0x19FF)
}

#[inline]
pub(crate) fn is_consonant(c: char) -> bool {
    matches!(c as u32, 0x1780..=0x17A2)
}

#[inline]
pub(crate) fn is_independent_vowel(c: char) -> bool {
    matches!(c as u32, 0x17A3..=0x17B3)
}

#[inline]
pub(crate) fn is_base(c: char) -> bool {
    is_consonant(c) || is_independent_vowel(c)
}

#[inline]
pub(crate) fn is_pre_base_vowel(c: char) -> bool {
    matches!(c, '\u{17C1}' | '\u{17C2}' | '\u{17C3}') // េ, ែ, ៃ
}

#[inline]
pub(crate) fn is_dependent_vowel(c: char) -> bool {
    matches!(c as u32, 0x17B6..=0x17C5)
}

#[inline]
pub(crate) fn is_register_shifter(c: char) -> bool {
    matches!(c, '\u{17C9}' | '\u{17CA}') // ៉, ៊
}

#[inline]
pub(crate) fn is_trailing_sign(c: char) -> bool {
    matches!(c as u32, 0x17C6..=0x17C8 | 0x17CB..=0x17D1 | 0x17DD)
}

#[inline]
pub(crate) fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}')
}
