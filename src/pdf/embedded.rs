//! Recovers glyph -> Unicode mappings and widths from embedded TrueType/OpenType programs.

use std::collections::HashMap;

use read_fonts::{FontRef, TableProvider};

use crate::model::RecoveryMethod;
use crate::pdf::glyph_names::glyph_name_to_unicode;
use crate::pdf::glyph_shapes::{match_glyph_shapes, GLYPH_SHAPES};
use crate::pdf::gsub::apply_gsub_reverse;

/// Recovers glyph-to-Unicode mappings and advance widths directly from embedded
/// TrueType/OpenType font bytes (`cmap`, `post`, outlines, `GSUB`, and `hmtx`).
pub fn inspect_embedded_font(font_bytes: &[u8]) -> EmbeddedFontInfo {
    let mut gid_map: HashMap<u16, (String, RecoveryMethod)> = HashMap::new();
    let mut widths: HashMap<u16, f32> = HashMap::new();

    let Ok(font) = FontRef::new(font_bytes) else {
        return EmbeddedFontInfo {
            gid_map,
            widths,
            num_glyphs: None,
            symbol_code_to_gid: HashMap::new(),
        };
    };
    let num_glyphs = font.maxp().ok().map(|m| m.num_glyphs());

    // 0. Symbolic simple fonts map one-byte codes to glyphs through the Windows symbol cmap
    //    (U+F000 + code); subsetters re-encode Khmer fonts this way.
    let mut symbol_code_to_gid = HashMap::new();
    if let Ok(cmap) = font.cmap() {
        for code in 0u32..=0xFF {
            if let Some(gid) = cmap.map_codepoint(0xF000 + code) {
                if let Ok(gid16) = u16::try_from(gid.to_u32()) {
                    if gid16 > 0 {
                        symbol_code_to_gid.insert(code as u8, gid16);
                    }
                }
            }
        }
    }

    // 1. Horizontal advance widths normalized to 1000 PDF text units.
    if let (Ok(head), Ok(hmtx)) = (font.head(), font.hmtx()) {
        let upem = head.units_per_em().max(1) as f32;
        for (gid, metric) in hmtx.h_metrics().iter().enumerate() {
            if gid <= u16::MAX as usize {
                widths.insert(gid as u16, (metric.advance() as f32) * 1000.0 / upem);
            }
        }
    }

    // 2. Direct Unicode cmap reverse lookup (prioritize Khmer, ASCII, and common punctuation).
    if let Ok(cmap) = font.cmap() {
        let ranges = (0x1780u32..=0x17FF)
            .chain(0x19E0..=0x19FF)
            .chain(0x0020..=0x007E)
            .chain(0x00A0..=0x00FF)
            .chain(0x2000..=0x206F);

        for cp in ranges {
            if let Some(gid) = cmap.map_codepoint(cp) {
                let gid_u32 = gid.to_u32();
                if gid_u32 > 0 && gid_u32 <= u16::MAX as u32 {
                    if let Some(ch) = char::from_u32(cp) {
                        gid_map
                            .entry(gid_u32 as u16)
                            .or_insert_with(|| (ch.to_string(), RecoveryMethod::FontCmap));
                    }
                }
            }
        }
    }

    // 2b. Sequential Khmer GID inference for subsetted "Khmer OS" fonts.
    //
    // These fonts store base Khmer consonants at a fixed GID offset without
    // explicit cmap entries (the cmap covers only ~52 of 728 glyphs).
    // If we can identify the GID of U+1780 (ក) from the cmap lookup above,
    // we can infer the entire Khmer Consonant + Vowel block sequentially.
    if let Some(base_gid) = find_khmer_base_gid(&gid_map) {
        for offset in 0u32..=(KHMER_SEQUENTIAL_LAST as u32 - 0x1780) {
            let cp = 0x1780u32 + offset;
            let gid = (base_gid as u32).wrapping_add(offset) as u16;
            if let Some(ch) = char::from_u32(cp) {
                gid_map
                    .entry(gid)
                    .or_insert_with(|| (ch.to_string(), RecoveryMethod::FontCmap));
            }
        }
    }

    // 3. PostScript glyph name recovery (`uni1780`, `uni17D2179A`, etc.).
    if let Ok(post) = font.post() {
        let max_gids = font.maxp().map(|m| m.num_glyphs()).unwrap_or(512);
        for raw_gid in 1..max_gids {
            if gid_map.contains_key(&raw_gid) {
                continue;
            }
            if let Some(name) = post.glyph_name(read_fonts::types::GlyphId16::new(raw_gid)) {
                if let Some(u) = glyph_name_to_unicode(name) {
                    gid_map.insert(raw_gid, (u, RecoveryMethod::PostGlyphName));
                }
            }
        }
    }

    // 3b. Outlines identical to those of a published open font: subsets that kept only the
    //     shapes (no cmap, names or GSUB) still identify their glyphs.
    //     Their empty zero-width placeholders read as nothing (`ResolvedFont::decode_code`).
    let shapes = match_glyph_shapes(&font, GLYPH_SHAPES);
    for (gid, text) in shapes.texts {
        gid_map
            .entry(gid)
            .or_insert_with(|| (text.to_string(), RecoveryMethod::GlyphShape));
    }
    for gid in shapes.blank {
        gid_map
            .entry(gid)
            .or_insert_with(|| (String::new(), RecoveryMethod::GlyphShape));
    }

    // 4. Reverse GSUB lookup: recover ligature/coeng/contextual glyphs whose cmap/post entries were stripped.
    apply_gsub_reverse(&font, &mut gid_map);

    EmbeddedFontInfo {
        gid_map,
        widths,
        num_glyphs,
        symbol_code_to_gid,
    }
}

/// Extends a subset font that has no Khmer mappings of its own with those of a sibling subset
/// of the same font program (same glyph numbering), then re-runs the subset's own GSUB so its
/// ligature and subscript glyphs resolve from the borrowed base letters.
pub fn borrow_sibling_glyphs(
    target_program: &[u8],
    target_map: &mut HashMap<u16, (String, RecoveryMethod)>,
    sibling_map: &HashMap<u16, (String, RecoveryMethod)>,
) {
    for (&gid, entry) in sibling_map {
        target_map.entry(gid).or_insert_with(|| entry.clone());
    }
    if let Ok(font) = FontRef::new(target_program) {
        apply_gsub_reverse(&font, target_map);
    }
}

/// Glyph-level data recovered from an embedded TrueType/OpenType font program.
pub struct EmbeddedFontInfo {
    pub gid_map: HashMap<u16, (String, RecoveryMethod)>,
    /// Advance widths by GID in 1/1000 text space units.
    pub widths: HashMap<u16, f32>,
    pub num_glyphs: Option<u16>,
    pub symbol_code_to_gid: HashMap<u8, u16>,
}

/// Finds a GID offset such that every Khmer glyph in the font's own cmap sits at
/// `offset + (codepoint - U+1780)`. Khmer OS fonts lay the whole block out sequentially, so a
/// subsetted cmap that kept only some codepoints still pins down the rest (notably `្` U+17D2,
/// which subsetters drop because it only ever appears inside GSUB coeng ligatures).
///
/// Returns `None` unless at least eight cmap entries agree and none contradict the offset.
pub(crate) fn find_khmer_base_gid(gid_map: &HashMap<u16, (String, RecoveryMethod)>) -> Option<u16> {
    let mut base: Option<i64> = None;
    let mut agreeing = 0usize;
    for (&gid, (text, method)) in gid_map {
        if *method != RecoveryMethod::FontCmap {
            continue;
        }
        let mut chars = text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            continue;
        };
        let cp = c as i64;
        // Letters, vowels and signs share one sequential run; digits and symbols are often
        // placed elsewhere in the glyph order, so they neither vote nor get inferred.
        if !(0x1780..=KHMER_SEQUENTIAL_LAST).contains(&cp) {
            continue;
        }
        let candidate = gid as i64 - (cp - 0x1780);
        match base {
            None => base = Some(candidate),
            Some(b) if b == candidate => {}
            Some(_) => return None,
        }
        agreeing += 1;
    }
    let base = base?;
    (agreeing >= 8 && base > 0 && base + 0x7F <= u16::MAX as i64).then_some(base as u16)
}

/// Last codepoint (U+17DD) covered by sequential Khmer OS glyph inference.
pub(crate) const KHMER_SEQUENTIAL_LAST: i64 = 0x17DD;
