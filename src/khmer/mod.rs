//! Khmer text handling: character classes, visual-order repair, normalization, legacy fonts.

mod chars;
mod encodings;
mod legacy;
mod limon;
mod normalize;
mod visual;

pub use chars::is_khmer_char;
pub use encodings::{legacy_byte_to_char, mac_roman_to_char};
pub use legacy::{decode_legacy_bytes, decode_legacy_text, detect_legacy_font, LegacyFontFamily};
pub use limon::decode_limon;
pub use normalize::normalize_khmer_text;
pub use visual::{resolve_visual_prebase, VISUAL_PREBASE_MARK};
