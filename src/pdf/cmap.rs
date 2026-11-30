use std::collections::{BTreeMap, HashMap};

use read_fonts::tables::gsub::SubstitutionSubtables;
use read_fonts::{FontRef, TableProvider};

use crate::khmer::{is_khmer_char, legacy_byte_to_char, LegacyFontFamily, VISUAL_PREBASE_MARK};
use crate::model::RecoveryMethod;

/// Resolved character-code mapping table for a single PDF font dictionary.
#[derive(Debug, Clone)]
pub struct ResolvedFont {
    pub resource_name: String,
    pub base_font: String,
    pub subtype: String,
    pub encoding_name: Option<String>,
    pub is_cid: bool,
    pub bold: bool,
    pub legacy_family: Option<LegacyFontFamily>,
    pub to_unicode: BTreeMap<u32, String>,
    pub has_embedded_font: bool,
    pub gid_to_unicode: HashMap<u16, (String, RecoveryMethod)>,
    pub differences: HashMap<u8, String>,
    /// Glyph widths in 1/1000 text space units, keyed by character code / CID.
    pub widths: HashMap<u32, f32>,
    pub default_width: f32,
    /// Advance widths by GID normalized to 1/1000 text space units.
    pub hmtx_widths: HashMap<u16, f32>,
    /// Explicit `/CIDToGIDMap` stream for Type0 fonts (absent means Identity).
    pub cid_to_gid: Option<Vec<u16>>,
    /// Glyph count of the embedded font program, when one was parsed.
    pub num_glyphs: Option<u16>,
}

impl ResolvedFont {
    /// Decodes a raw PDF string byte slice into Unicode text and the recovery methods used.
    pub fn decode_bytes(&self, bytes: &[u8]) -> Vec<(u32, String, RecoveryMethod, f32)> {
        if let Some(family) = self.legacy_family {
            // Legacy fonts are returned as their raw Latin-slot characters; the caller decodes
            // them after joining adjacent fragments, because Limon syllables are often split
            // across several PDF font subsets (e.g. `esck` + `!` + `I`).
            let method = match family {
                LegacyFontFamily::Limon | LegacyFontFamily::Khek => RecoveryMethod::LegacyLimon,
                LegacyFontFamily::Abc => RecoveryMethod::LegacyAbc,
            };
            return bytes
                .iter()
                .map(|&b| {
                    let code = b as u32;
                    (code, self.legacy_raw_char(b).to_string(), method, self.char_width(code))
                })
                .collect();
        }

        let codes = self.split_codes(bytes);
        if self.is_misencoded_single_byte_ascii(bytes) {
            return bytes
                .iter()
                .map(|&b| (b as u32, (b as char).to_string(), RecoveryMethod::PdfEncoding, 500.0))
                .collect();
        }
        let mut out = Vec::with_capacity(codes.len());
        for code in codes {
            let (mut text, method) = self.decode_code(code);
            // A glyph that on its own decodes to a pre-base vowel or `្រ` was drawn left of its
            // base: content streams are in visual order. Tag it so the reorder pass can move it
            // after the base consonant without guessing for text that was already logical.
            if matches!(text.as_str(), "េ" | "ែ" | "ៃ" | "្រ") {
                text.insert(0, VISUAL_PREBASE_MARK);
            }
            let width = self.char_width(code);
            out.push((code, text, method, width));
        }
        out
    }

    /// Resolves a legacy-font byte to the Latin character slot the legacy encoding was designed
    /// around: a single-character `/ToUnicode` target first (subset fonts remap codes), then the
    /// font's declared base encoding (MacRoman vs. WinAnsi place the same glyphs differently).
    fn legacy_raw_char(&self, b: u8) -> char {
        if let Some(mapped) = self.to_unicode.get(&(b as u32)) {
            let mut it = mapped.chars();
            if let (Some(c), None) = (it.next(), it.next()) {
                if !is_suspicious_to_unicode(mapped) {
                    return c;
                }
            }
        }
        if let Some(glyph_name) = self.differences.get(&b) {
            if let Some(u) = glyph_name_to_unicode(glyph_name) {
                let mut it = u.chars();
                if let (Some(c), None) = (it.next(), it.next()) {
                    return c;
                }
            }
        }
        legacy_byte_to_char(b, self.encoding_name.as_deref())
    }

    /// Some producers (e.g. Word TOC leader dots and page numbers) write plain one-byte ASCII
    /// into a two-byte Identity-H font. Every resulting code (`..` = 0x2E2E) lies past the end
    /// of the embedded font, so the string cannot be real glyph IDs; read it as ASCII instead.
    fn is_misencoded_single_byte_ascii(&self, bytes: &[u8]) -> bool {
        let Some(num_glyphs) = self.num_glyphs else {
            return false;
        };
        self.is_cid
            && self.cid_to_gid.is_none()
            && bytes.iter().all(|b| (0x20..=0x7E).contains(b))
            // An odd-length string leaves a trailing one-byte code; only the full pairs count.
            && bytes
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]) as u32)
                .all(|c| c >= num_glyphs as u32 && !self.to_unicode.contains_key(&c))
            && bytes.len() >= 2
    }

    fn glyph_id(&self, code: u32) -> Option<u16> {
        match &self.cid_to_gid {
            Some(map) => map.get(code as usize).copied(),
            None => u16::try_from(code).ok(),
        }
    }

    /// Splits raw bytes into 2-byte CIDs for Identity-H/V / Type0 fonts, or 1-byte codes otherwise.
    fn split_codes(&self, bytes: &[u8]) -> Vec<u32> {
        let two_byte = self.is_cid
            || self
                .encoding_name
                .as_deref()
                .is_some_and(|e| e.starts_with("Identity"));

        if two_byte && bytes.len() >= 2 {
            let mut codes = Vec::with_capacity(bytes.len() / 2);
            let mut i = 0;
            while i + 1 < bytes.len() {
                codes.push(u16::from_be_bytes([bytes[i], bytes[i + 1]]) as u32);
                i += 2;
            }
            if i < bytes.len() {
                codes.push(bytes[i] as u32);
            }
            codes
        } else {
            bytes.iter().map(|&b| b as u32).collect()
        }
    }

    fn decode_code(&self, code: u32) -> (String, RecoveryMethod) {
        // Codes of simple (non-CID) fonts are not glyph IDs, so the embedded-font tables only
        // apply to Type0 fonts.
        let font_derived = if self.is_cid {
            self.glyph_id(code).and_then(|gid| self.gid_to_unicode.get(&gid))
        } else {
            None
        };

        // Word and other producers write `/ToUnicode` maps for Khmer fonts that label each
        // shared glyph with the first cluster it appeared in (e.g. the pre-base `្រ` glyph as
        // `ត្រ`). When the embedded font itself identifies a Khmer glyph, trust the font.
        if let Some((recovered, method)) = font_derived {
            if recovered.chars().any(is_khmer_char) {
                return (recovered.clone(), *method);
            }
        }

        if let Some(mapped) = self.to_unicode.get(&code) {
            if !is_suspicious_to_unicode(mapped) {
                return (mapped.clone(), RecoveryMethod::ToUnicode);
            }
        }

        if let Some((recovered, method)) = font_derived {
            return (recovered.clone(), *method);
        }

        if code <= u8::MAX as u32 {
            if let Some(glyph_name) = self.differences.get(&(code as u8)) {
                if let Some(u) = glyph_name_to_unicode(glyph_name) {
                    return (u, RecoveryMethod::PdfEncoding);
                }
            }
            if let Some(ch) = decode_single_byte_encoding(code as u8, self.encoding_name.as_deref())
            {
                return (ch.to_string(), RecoveryMethod::PdfEncoding);
            }
        }

        // Preserve valid /ToUnicode fallback if nothing better existed.
        if let Some(mapped) = self.to_unicode.get(&code) {
            return (mapped.clone(), RecoveryMethod::ToUnicode);
        }

        if let Some(ch) = char::from_u32(code).filter(|c| !c.is_control()) {
            (ch.to_string(), RecoveryMethod::RawFallback)
        } else {
            ("\u{FFFD}".to_string(), RecoveryMethod::RawFallback)
        }
    }

    pub fn char_width(&self, code: u32) -> f32 {
        if let Some(&w) = self.widths.get(&code) {
            return w;
        }
        if code <= u16::MAX as u32 {
            if let Some(&w) = self.hmtx_widths.get(&(code as u16)) {
                return w;
            }
        }
        self.default_width
    }

    pub fn has_to_unicode(&self) -> bool {
        !self.to_unicode.is_empty()
    }

    pub fn legacy_family_name(&self) -> Option<String> {
        self.legacy_family.map(|f| f.as_str().to_string())
    }
}

/// Checks whether a `/ToUnicode` target looks corrupted (replacement char, NUL, or PUA).
pub fn is_suspicious_to_unicode(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    s.chars().any(|c| {
        c == '\u{FFFD}' || c == '\0' || matches!(c as u32, 0xE000..=0xF8FF)
    })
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
                                if !base_dst.is_empty() && hi_code >= lo_code && hi_code - lo_code <= 4096 {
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

fn tokenize_cmap(text: &str) -> Vec<String> {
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

fn strip_angle_hex(token: &str) -> Option<String> {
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

fn parse_hex_code(token: &str) -> Option<u32> {
    let hex = strip_angle_hex(token)?;
    u32::from_str_radix(&hex, 16).ok()
}

fn parse_hex_utf16_units(token: &str) -> Option<Vec<u16>> {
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
    for chunk in bytes.chunks_exact(4) {
        let s = std::str::from_utf8(chunk).ok()?;
        units.push(u16::from_str_radix(s, 16).ok()?);
    }
    Some(units)
}

fn parse_hex_utf16_string(token: &str) -> Option<String> {
    let units = parse_hex_utf16_units(token)?;
    Some(String::from_utf16_lossy(&units))
}

/// Recovers glyph-to-Unicode mappings and advance widths directly from embedded
/// TrueType/OpenType font bytes (`cmap`, `post`, `GSUB`, and `hmtx`).
pub fn inspect_embedded_font(font_bytes: &[u8]) -> EmbeddedFontInfo {
    let mut gid_map: HashMap<u16, (String, RecoveryMethod)> = HashMap::new();
    let mut widths: HashMap<u16, f32> = HashMap::new();

    let Ok(font) = FontRef::new(font_bytes) else {
        return EmbeddedFontInfo { gid_map, widths, num_glyphs: None };
    };
    let num_glyphs = font.maxp().ok().map(|m| m.num_glyphs());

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
                gid_map.entry(gid).or_insert_with(|| (ch.to_string(), RecoveryMethod::FontCmap));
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

    // 4. Reverse GSUB lookup: recover ligature/coeng/contextual glyphs whose cmap/post entries were stripped.
    if let Ok(gsub) = font.gsub() {
        if let Ok(lookup_list) = gsub.lookup_list() {
            // Iterate up to a few passes so chained single/ligature substitutions resolve cleanly.
            for _pass in 0..3 {
                let mut changed = false;
                for lookup_res in lookup_list.lookups().iter() {
                    let Ok(lookup) = lookup_res else { continue };
                    let Ok(subtables) = lookup.subtables() else { continue };
                    match subtables {
                        SubstitutionSubtables::Single(subs) => {
                            for sub_res in subs.iter() {
                                let Ok(sub) = sub_res else { continue };
                                match sub {
                                    read_fonts::tables::gsub::SingleSubst::Format1(f1) => {
                                        let Ok(cov) = f1.coverage() else { continue };
                                        let delta = f1.delta_glyph_id() as i32;
                                        for src in cov.iter() {
                                            let src_u16 = src.to_u16();
                                            let dst_i32 = (src_u16 as i32 + delta).rem_euclid(65536);
                                            let dst_u16 = dst_i32 as u16;
                                            if !gid_map.contains_key(&dst_u16) {
                                                if let Some((text, _)) = gid_map.get(&src_u16).cloned() {
                                                    gid_map.insert(dst_u16, (text, RecoveryMethod::GsubReverse));
                                                    changed = true;
                                                }
                                            }
                                        }
                                    }
                                    read_fonts::tables::gsub::SingleSubst::Format2(f2) => {
                                        let Ok(cov) = f2.coverage() else { continue };
                                        for (src, dst) in cov.iter().zip(f2.substitute_glyph_ids().iter()) {
                                            let src_u16 = src.to_u16();
                                            let dst_u16 = dst.get().to_u16();
                                            if !gid_map.contains_key(&dst_u16) {
                                                if let Some((text, _)) = gid_map.get(&src_u16).cloned() {
                                                    gid_map.insert(dst_u16, (text, RecoveryMethod::GsubReverse));
                                                    changed = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        SubstitutionSubtables::Ligature(ligs) => {
                            for sub_res in ligs.iter() {
                                let Ok(sub) = sub_res else { continue };
                                let Ok(cov) = sub.coverage() else { continue };
                                for (first_gid, set_res) in cov.iter().zip(sub.ligature_sets().iter()) {
                                    let Ok(set) = set_res else { continue };
                                    for lig_res in set.ligatures().iter() {
                                        let Ok(lig) = lig_res else { continue };
                                        let target_gid = lig.ligature_glyph().to_u16();
                                        if gid_map.contains_key(&target_gid) {
                                            continue;
                                        }
                                        let mut resolved = String::new();
                                        let mut all_known = true;
                                        if let Some((head_txt, _)) = gid_map.get(&first_gid.to_u16()) {
                                            resolved.push_str(head_txt);
                                        } else {
                                            all_known = false;
                                        }
                                        if all_known {
                                            for comp in lig.component_glyph_ids() {
                                                if let Some((part, _)) = gid_map.get(&comp.get().to_u16()) {
                                                    resolved.push_str(part);
                                                } else {
                                                    all_known = false;
                                                    break;
                                                }
                                            }
                                        }
                                        if all_known && !resolved.is_empty() {
                                            gid_map.insert(
                                                target_gid,
                                                (resolved, RecoveryMethod::GsubReverse),
                                            );
                                            changed = true;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !changed {
                    break;
                }
            }
        }
    }

    EmbeddedFontInfo { gid_map, widths, num_glyphs }
}

/// Glyph-level data recovered from an embedded TrueType/OpenType font program.
pub struct EmbeddedFontInfo {
    pub gid_map: HashMap<u16, (String, RecoveryMethod)>,
    /// Advance widths by GID in 1/1000 text space units.
    pub widths: HashMap<u16, f32>,
    pub num_glyphs: Option<u16>,
}

/// Finds a GID offset such that every Khmer glyph in the font's own cmap sits at
/// `offset + (codepoint - U+1780)`. Khmer OS fonts lay the whole block out sequentially, so a
/// subsetted cmap that kept only some codepoints still pins down the rest (notably `្` U+17D2,
/// which subsetters drop because it only ever appears inside GSUB coeng ligatures).
///
/// Returns `None` unless at least eight cmap entries agree and none contradict the offset.
fn find_khmer_base_gid(gid_map: &HashMap<u16, (String, RecoveryMethod)>) -> Option<u16> {
    let mut base: Option<i64> = None;
    let mut agreeing = 0usize;
    for (&gid, (text, method)) in gid_map {
        if *method != RecoveryMethod::FontCmap {
            continue;
        }
        let mut chars = text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { continue };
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
const KHMER_SEQUENTIAL_LAST: i64 = 0x17DD;

/// Converts standard PostScript glyph names (e.g. `uni1780`, `uni17D2179A`, `u1780`, `space`)
/// into Unicode strings.
pub fn glyph_name_to_unicode(name: &str) -> Option<String> {
    // Strip OpenType feature suffixes like `uni1780.below` or `uni179A.pre`.
    let base = name.split('.').next().unwrap_or(name);

    if let Some(hex_body) = base.strip_prefix("uni") {
        if hex_body.len() >= 4 && hex_body.len() % 4 == 0 {
            let mut out = String::new();
            for chunk in hex_body.as_bytes().chunks_exact(4) {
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

fn decode_single_byte_encoding(code: u8, encoding: Option<&str>) -> Option<char> {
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
    fn detects_suspicious_to_unicode_and_glyph_names() {
        assert!(is_suspicious_to_unicode("\u{FFFD}"));
        assert!(is_suspicious_to_unicode("\u{E001}"));
        assert!(!is_suspicious_to_unicode("ក"));
        assert_eq!(glyph_name_to_unicode("uni1780").as_deref(), Some("ក"));
        assert_eq!(glyph_name_to_unicode("uni17D2179A.below").as_deref(), Some("្រ"));
    }
}
