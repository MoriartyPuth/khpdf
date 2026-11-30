//! Resolves page and form resources (fonts, XObjects) and links sibling font subsets.

use std::collections::HashMap;

use lopdf::{Dictionary, Document as LopdfDoc, ObjectId};

use crate::model::ExtractOptions;
use crate::pdf::font::ResolvedFont;
use crate::pdf::font_dict::build_resolved_font;

pub(crate) fn collect_page_resources(
    pdf: &LopdfDoc,
    page_id: ObjectId,
    options: &ExtractOptions,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) -> (HashMap<String, ResolvedFont>, HashMap<String, ObjectId>) {
    let mut fonts = HashMap::new();
    let mut xobjects = HashMap::new();

    if let Ok((maybe_dict, inherited_ids)) = pdf.get_page_resources(page_id) {
        for id in inherited_ids {
            if let Ok(dict) = pdf.get_dictionary(id) {
                let (f, x) = extract_resources_from_dict(pdf, dict, options, font_cache);
                fonts.extend(f);
                xobjects.extend(x);
            }
        }
        if let Some(dict) = maybe_dict {
            let (f, x) = extract_resources_from_dict(pdf, dict, options, font_cache);
            fonts.extend(f);
            xobjects.extend(x);
        }
    }

    (fonts, xobjects)
}

pub(crate) fn extract_resources_from_dict(
    pdf: &LopdfDoc,
    res_dict: &Dictionary,
    options: &ExtractOptions,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) -> (HashMap<String, ResolvedFont>, HashMap<String, ObjectId>) {
    let mut fonts = HashMap::new();
    let mut xobjects = HashMap::new();

    if let Ok(font_entry) = res_dict.get(b"Font") {
        if let Ok((_, resolved)) = pdf.dereference(font_entry) {
            if let Ok(font_dict) = resolved.as_dict() {
                for (name_bytes, val) in font_dict.iter() {
                    let res_name = String::from_utf8_lossy(name_bytes).into_owned();
                    if let Ok((maybe_id, font_obj)) = pdf.dereference(val) {
                        if let Ok(dict) = font_obj.as_dict() {
                            let resolved_font = if let Some(id) = maybe_id {
                                if let Some(cached) = font_cache.get(&id) {
                                    let mut cloned = cached.clone();
                                    cloned.resource_name = res_name.clone();
                                    cloned
                                } else {
                                    let built = build_resolved_font(
                                        pdf,
                                        res_name.clone(),
                                        dict,
                                        options,
                                    );
                                    font_cache.insert(id, built.clone());
                                    built
                                }
                            } else {
                                build_resolved_font(pdf, res_name.clone(), dict, options)
                            };
                            fonts.insert(res_name, resolved_font);
                        }
                    }
                }
            }
        }
    }

    borrow_from_sibling_subsets(&mut fonts, font_cache);

    if let Ok(xobj_entry) = res_dict.get(b"XObject") {
        if let Ok((_, resolved)) = pdf.dereference(xobj_entry) {
            if let Ok(xobj_dict) = resolved.as_dict() {
                for (name_bytes, val) in xobj_dict.iter() {
                    let name = String::from_utf8_lossy(name_bytes).into_owned();
                    if let Ok(id) = val.as_reference() {
                        xobjects.insert(name, id);
                    }
                }
            }
        }
    }

    (fonts, xobjects)
}

/// Word and other producers sometimes embed several subsets of one font; a subset used only
/// for a short passage can lose its Khmer `cmap` entries entirely. Such a subset shares glyph
/// numbering with its siblings, so borrow a sibling's mappings when the two agree on the
/// advance width of every glyph both kept (at least three).
pub(crate) fn borrow_from_sibling_subsets(
    fonts: &mut HashMap<String, ResolvedFont>,
    font_cache: &mut HashMap<ObjectId, ResolvedFont>,
) {
    let donors: Vec<ResolvedFont> = fonts
        .values()
        .chain(font_cache.values())
        .filter(|f| f.font_program.is_some() && f.has_khmer_glyphs())
        .cloned()
        .collect();
    for font in fonts.values_mut() {
        if font.has_khmer_glyphs() || font.legacy_family.is_some() {
            continue;
        }
        let Some(program) = font.font_program.clone() else { continue };
        let Some(donor) = donors.iter().find(|d| is_sibling_subset(font, d)) else {
            continue;
        };
        crate::pdf::embedded::borrow_sibling_glyphs(&program, &mut font.gid_to_unicode, &donor.gid_to_unicode);
        for cached in font_cache.values_mut() {
            if cached.base_font == font.base_font
                && cached.font_program.as_ref().is_some_and(|p| std::sync::Arc::ptr_eq(p, &program))
            {
                cached.gid_to_unicode = font.gid_to_unicode.clone();
            }
        }
    }
}

pub(crate) fn strip_subset_tag(name: &str) -> &str {
    match name.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.chars().all(|c| c.is_ascii_uppercase()) => rest,
        _ => name,
    }
}

pub(crate) fn is_sibling_subset(font: &ResolvedFont, donor: &ResolvedFont) -> bool {
    if strip_subset_tag(&font.base_font) != strip_subset_tag(&donor.base_font)
        || font.num_glyphs.is_none()
        || font.num_glyphs != donor.num_glyphs
        || font.is_cid != donor.is_cid
    {
        return false;
    }
    let mut compared = 0usize;
    for (gid, &w) in &font.hmtx_widths {
        if w == 0.0 {
            continue;
        }
        match donor.hmtx_widths.get(gid) {
            Some(&dw) if dw != 0.0 => {
                if (dw - w).abs() > 0.01 {
                    return false;
                }
                compared += 1;
            }
            _ => {}
        }
    }
    compared >= 3
}
