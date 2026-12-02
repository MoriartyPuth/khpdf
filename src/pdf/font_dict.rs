//! Reads a PDF font dictionary (encoding, widths, ToUnicode, embedded program) into a `ResolvedFont`.

use std::collections::{BTreeMap, HashMap};

use lopdf::{Dictionary, Document as LopdfDoc, Object};

use crate::khmer::detect_legacy_font;
use crate::model::{ExtractOptions, RecoveryMethod};
use crate::pdf::embedded::inspect_embedded_font;
use crate::pdf::font::ResolvedFont;
use crate::pdf::khmer_os_glyphs::{khmer_os_glyph, KHMER_OS_GLYPHS};
use crate::pdf::objects::{as_f32, read_stream_bytes};
use crate::pdf::tounicode::parse_to_unicode_cmap;

pub(crate) fn build_resolved_font(
    pdf: &LopdfDoc,
    resource_name: String,
    dict: &Dictionary,
    options: &ExtractOptions,
) -> ResolvedFont {
    let base_font = dict
        .get(b"BaseFont")
        .ok()
        .and_then(|o| pdf.dereference(o).ok())
        .and_then(|(_, o)| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_else(|| resource_name.clone());

    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default();

    let is_cid = subtype == "Type0";
    let bold = base_font.to_ascii_lowercase().contains("bold")
        || base_font.to_ascii_lowercase().contains("muol");

    let (encoding_name, differences) = parse_encoding(pdf, dict);

    let to_unicode: BTreeMap<u32, String> = dict
        .get(b"ToUnicode")
        .ok()
        .and_then(|o| pdf.dereference(o).ok())
        .and_then(|(_, o)| o.as_stream().ok())
        .and_then(read_stream_bytes)
        .map(|bytes| parse_to_unicode_cmap(&bytes))
        .unwrap_or_default();

    let mut widths = parse_simple_widths(pdf, dict);
    let mut default_width = 500.0f32;
    let mut cid_to_gid: Option<Vec<u16>> = None;

    // Resolve font descriptor (directly or via DescendantFonts for Type0 CID fonts).
    let mut descriptor_dict: Option<&Dictionary> = None;
    if let Ok(fd_obj) = dict.get(b"FontDescriptor") {
        if let Ok((_, resolved)) = pdf.dereference(fd_obj) {
            descriptor_dict = resolved.as_dict().ok();
        }
    }

    if is_cid {
        if let Ok(desc_arr_obj) = dict.get(b"DescendantFonts") {
            if let Ok((_, resolved)) = pdf.dereference(desc_arr_obj) {
                if let Ok(arr) = resolved.as_array() {
                    if let Some(first) = arr.first() {
                        if let Ok((_, cid_obj)) = pdf.dereference(first) {
                            if let Ok(cid_dict) = cid_obj.as_dict() {
                                if let Some(dw) = cid_dict.get(b"DW").ok().and_then(as_f32) {
                                    default_width = dw;
                                }
                                widths.extend(parse_cid_widths(pdf, cid_dict));
                                cid_to_gid = parse_cid_to_gid_map(pdf, cid_dict);
                                if descriptor_dict.is_none() {
                                    if let Ok(fd_obj) = cid_dict.get(b"FontDescriptor") {
                                        if let Ok((_, resolved_fd)) = pdf.dereference(fd_obj) {
                                            descriptor_dict = resolved_fd.as_dict().ok();
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut has_embedded_font = false;
    let mut gid_to_unicode = HashMap::new();
    let mut hmtx_widths = HashMap::new();
    let mut num_glyphs = None;
    let mut symbol_code_to_gid = HashMap::new();
    let mut font_program = None;

    if let Some(fd) = descriptor_dict {
        for key in [
            b"FontFile2".as_slice(),
            b"FontFile3".as_slice(),
            b"FontFile".as_slice(),
        ] {
            if let Ok(ff_obj) = fd.get(key) {
                if let Ok((_, resolved_ff)) = pdf.dereference(ff_obj) {
                    if let Ok(stream) = resolved_ff.as_stream() {
                        if let Some(font_bytes) = read_stream_bytes(stream) {
                            has_embedded_font = true;
                            let info = inspect_embedded_font(&font_bytes);
                            font_program = Some(std::sync::Arc::new(font_bytes));
                            gid_to_unicode = info.gid_map;
                            hmtx_widths = info.widths;
                            num_glyphs = info.num_glyphs;
                            symbol_code_to_gid = info.symbol_code_to_gid;
                            break;
                        }
                    }
                }
            }
        }
    }

    let code_to_gid = |code: u32| -> Option<u16> {
        if is_cid {
            cid_to_gid
                .is_none()
                .then(|| u16::try_from(code).ok())
                .flatten()
        } else {
            u8::try_from(code)
                .ok()
                .and_then(|b| symbol_code_to_gid.get(&b).copied())
        }
    };
    if (is_cid || !symbol_code_to_gid.is_empty())
        && khmer_os_template_applies(&base_font, &to_unicode, code_to_gid)
    {
        for &(gid, text) in KHMER_OS_GLYPHS {
            gid_to_unicode
                .entry(gid)
                .or_insert_with(|| (text.to_string(), RecoveryMethod::KhmerOsTemplate));
        }
    }

    // Glyphs still unnamed after all font-only steps may be named by the ligatures they build,
    // when the PDF's labels for those ligatures agree (see `infer_from_ligature_labels`).
    if is_cid && cid_to_gid.is_none() && !to_unicode.is_empty() {
        if let Some(program) = font_program.as_deref() {
            if let Ok(font) = read_fonts::FontRef::new(program) {
                let labels: HashMap<u16, String> = to_unicode
                    .iter()
                    .filter_map(|(&code, text)| Some((u16::try_from(code).ok()?, text.clone())))
                    .collect();
                crate::pdf::gsub::infer_from_ligature_labels(&font, &labels, &mut gid_to_unicode);
            }
        }
    }

    // A simple font with neither /Widths nor an embedded program is drawn with the standard
    // font metrics (Helvetica for Arial, Times for Times New Roman).
    let standard = (!is_cid && widths.is_empty() && hmtx_widths.is_empty())
        .then(|| crate::pdf::standard_widths::standard_font(&base_font))
        .flatten();
    if let Some(standard) = &standard {
        for code in 0u8..=255 {
            let ch = differences
                .get(&code)
                .and_then(|name| crate::pdf::glyph_names::glyph_name_to_unicode(name))
                .and_then(|u| u.chars().next())
                .or_else(|| {
                    crate::pdf::glyph_names::decode_single_byte_encoding(
                        code,
                        encoding_name.as_deref(),
                    )
                });
            if let Some(w) = ch.and_then(|c| standard.widths.width(c)) {
                widths.insert(code as u32, w);
            }
        }
    }

    // Khmer stacks marks well above and below the line, so fall back to generous extents
    // when the descriptor gives none (or nonsense).
    let metric = |key: &[u8]| {
        descriptor_dict
            .and_then(|fd| fd.get(key).ok())
            .and_then(|o| pdf.dereference(o).ok())
            .and_then(|(_, o)| as_f32(o))
    };
    let (default_ascent, default_descent) = standard.as_ref().map_or((1000.0, -400.0), |s| {
        (s.extents.0 as f32, s.extents.1 as f32)
    });
    let ascent = metric(b"Ascent")
        .filter(|a| (300.0..=3000.0).contains(a))
        .unwrap_or(default_ascent);
    let descent = metric(b"Descent")
        .filter(|d| (-2000.0..=0.0).contains(d) && *d != 0.0)
        .unwrap_or(default_descent);

    let legacy_family = if options.decode_legacy_fonts {
        detect_legacy_font(&base_font)
    } else {
        None
    };

    ResolvedFont {
        resource_name,
        base_font,
        subtype,
        encoding_name,
        is_cid,
        bold,
        legacy_family,
        to_unicode,
        has_embedded_font,
        gid_to_unicode,
        differences,
        widths,
        default_width,
        hmtx_widths,
        cid_to_gid,
        num_glyphs,
        symbol_code_to_gid,
        font_program,
        ascent,
        descent,
    }
}

/// Reads an explicit `/CIDToGIDMap` stream (big-endian u16 GID per CID). `/Identity` or a
/// missing entry yields `None`, meaning CID == GID.
pub(crate) fn parse_cid_to_gid_map(pdf: &LopdfDoc, cid_dict: &Dictionary) -> Option<Vec<u16>> {
    let obj = cid_dict.get(b"CIDToGIDMap").ok()?;
    let (_, resolved) = pdf.dereference(obj).ok()?;
    let stream = resolved.as_stream().ok()?;
    let bytes = read_stream_bytes(stream)?;
    Some(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect(),
    )
}

/// Decides whether the built-in Khmer OS glyph layout fits this font: the name must be a
/// Khmer OS face, and the layout must agree with at least 80% of the PDF's own `/ToUnicode`
/// entries for glyphs that are a single letter in the layout. (Word labels subscript glyphs
/// with the bare consonant, so only single-letter glyphs are a fair comparison.)
pub(crate) fn khmer_os_template_applies(
    base_font: &str,
    to_unicode: &BTreeMap<u32, String>,
    code_to_gid: impl Fn(u32) -> Option<u16>,
) -> bool {
    let name: String = base_font
        .rsplit('+')
        .next()
        .unwrap_or(base_font)
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    if !name.starts_with("khmeros") {
        return false;
    }
    let (mut compared, mut agreed) = (0usize, 0usize);
    for (&code, mapped) in to_unicode {
        let Some(gid) = code_to_gid(code) else {
            continue;
        };
        let Some(expected) = khmer_os_glyph(gid) else {
            continue;
        };
        if expected.chars().count() != 1 || mapped.chars().count() != 1 {
            continue;
        }
        compared += 1;
        if mapped == expected {
            agreed += 1;
        }
    }
    compared >= 5 && agreed * 10 >= compared * 8
}

pub(crate) fn parse_encoding(
    pdf: &LopdfDoc,
    dict: &Dictionary,
) -> (Option<String>, HashMap<u8, String>) {
    let mut enc_name = None;
    let mut differences = HashMap::new();

    let Ok(enc_obj) = dict.get(b"Encoding") else {
        return (enc_name, differences);
    };
    let Ok((_, resolved)) = pdf.dereference(enc_obj) else {
        return (enc_name, differences);
    };

    match resolved {
        Object::Name(n) => {
            enc_name = Some(String::from_utf8_lossy(n).into_owned());
        }
        Object::Dictionary(enc_dict) => {
            enc_name = enc_dict
                .get(b"BaseEncoding")
                .ok()
                .and_then(|o| o.as_name().ok())
                .map(|n| String::from_utf8_lossy(n).into_owned());

            if let Ok(diff_obj) = enc_dict.get(b"Differences") {
                if let Ok((_, diff_res)) = pdf.dereference(diff_obj) {
                    if let Ok(arr) = diff_res.as_array() {
                        let mut cur_code: u32 = 0;
                        for item in arr {
                            match item {
                                Object::Integer(n) => {
                                    cur_code = (*n).max(0) as u32;
                                }
                                Object::Name(glyph) => {
                                    if cur_code <= u8::MAX as u32 {
                                        differences.insert(
                                            cur_code as u8,
                                            String::from_utf8_lossy(glyph).into_owned(),
                                        );
                                    }
                                    cur_code = cur_code.saturating_add(1);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    (enc_name, differences)
}

pub(crate) fn parse_simple_widths(pdf: &LopdfDoc, dict: &Dictionary) -> HashMap<u32, f32> {
    let mut map = HashMap::new();
    let first_char = dict
        .get(b"FirstChar")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(0)
        .max(0) as u32;

    if let Ok(w_obj) = dict.get(b"Widths") {
        if let Ok((_, resolved)) = pdf.dereference(w_obj) {
            if let Ok(arr) = resolved.as_array() {
                for (offset, item) in arr.iter().enumerate() {
                    if let Some(w) = as_f32(item) {
                        map.insert(first_char + offset as u32, w);
                    }
                }
            }
        }
    }
    map
}

pub(crate) fn parse_cid_widths(pdf: &LopdfDoc, cid_dict: &Dictionary) -> HashMap<u32, f32> {
    let mut map = HashMap::new();
    let Ok(w_obj) = cid_dict.get(b"W") else {
        return map;
    };
    let Ok((_, resolved)) = pdf.dereference(w_obj) else {
        return map;
    };
    let Ok(arr) = resolved.as_array() else {
        return map;
    };

    let mut i = 0;
    while i + 1 < arr.len() {
        let Some(start) = arr[i].as_i64().ok().map(|v| v.max(0) as u32) else {
            i += 1;
            continue;
        };
        match &arr[i + 1] {
            Object::Array(widths) => {
                for (idx, item) in widths.iter().enumerate() {
                    if let Some(w) = as_f32(item) {
                        map.insert(start + idx as u32, w);
                    }
                }
                i += 2;
            }
            Object::Integer(end_val) if i + 2 < arr.len() => {
                let end = (*end_val).max(0) as u32;
                if let Some(w) = as_f32(&arr[i + 2]) {
                    if end >= start && end - start <= 10_000 {
                        for code in start..=end {
                            map.insert(code, w);
                        }
                    }
                }
                i += 3;
            }
            _ => {
                i += 1;
            }
        }
    }

    map
}
