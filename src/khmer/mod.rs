pub mod legacy;
pub mod normalize;

pub use legacy::{
    decode_legacy_bytes, decode_legacy_text, detect_legacy_font, legacy_byte_to_char,
    mac_roman_to_char, LegacyFontFamily,
};
pub use normalize::{
    is_khmer_char, normalize_khmer_text, resolve_visual_prebase, VISUAL_PREBASE_MARK,
};
