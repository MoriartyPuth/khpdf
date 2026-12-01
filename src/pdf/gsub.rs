//! Reverse GSUB analysis: derives text for substituted glyphs and infers dropped `្`/`ា`.

use std::collections::HashMap;

use read_fonts::tables::gsub::SubstitutionSubtables;
use read_fonts::{FontRef, TableProvider};

use crate::model::RecoveryMethod;

/// Derives mappings for glyphs produced by GSUB single and ligature substitutions from the
/// mappings of their inputs, iterating so chained substitutions resolve.
pub(crate) fn apply_gsub_reverse(
    font: &FontRef<'_>,
    gid_map: &mut HashMap<u16, (String, RecoveryMethod)>,
) {
    infer_coeng_glyph(font, gid_map);
    if let Ok(gsub) = font.gsub() {
        if let Ok(lookup_list) = gsub.lookup_list() {
            // Iterate up to a few passes so chained single/ligature substitutions resolve cleanly.
            for _pass in 0..3 {
                let mut changed = false;
                for lookup_res in lookup_list.lookups().iter() {
                    let Ok(lookup) = lookup_res else { continue };
                    let Ok(subtables) = lookup.subtables() else {
                        continue;
                    };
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
                                            let dst_i32 =
                                                (src_u16 as i32 + delta).rem_euclid(65536);
                                            let dst_u16 = dst_i32 as u16;
                                            if !gid_map.contains_key(&dst_u16) {
                                                if let Some((text, _)) =
                                                    gid_map.get(&src_u16).cloned()
                                                {
                                                    gid_map.insert(
                                                        dst_u16,
                                                        (text, RecoveryMethod::GsubReverse),
                                                    );
                                                    changed = true;
                                                }
                                            }
                                        }
                                    }
                                    read_fonts::tables::gsub::SingleSubst::Format2(f2) => {
                                        let Ok(cov) = f2.coverage() else { continue };
                                        for (src, dst) in
                                            cov.iter().zip(f2.substitute_glyph_ids().iter())
                                        {
                                            let src_u16 = src.to_u16();
                                            let dst_u16 = dst.get().to_u16();
                                            if !gid_map.contains_key(&dst_u16) {
                                                if let Some((text, _)) =
                                                    gid_map.get(&src_u16).cloned()
                                                {
                                                    gid_map.insert(
                                                        dst_u16,
                                                        (text, RecoveryMethod::GsubReverse),
                                                    );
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
                                for (first_gid, set_res) in
                                    cov.iter().zip(sub.ligature_sets().iter())
                                {
                                    let Ok(set) = set_res else { continue };
                                    for lig_res in set.ligatures().iter() {
                                        let Ok(lig) = lig_res else { continue };
                                        let target_gid = lig.ligature_glyph().to_u16();
                                        if gid_map.contains_key(&target_gid) {
                                            continue;
                                        }
                                        let mut resolved = String::new();
                                        let mut all_known = true;
                                        if let Some((head_txt, _)) =
                                            gid_map.get(&first_gid.to_u16())
                                        {
                                            resolved.push_str(head_txt);
                                        } else {
                                            all_known = false;
                                        }
                                        if all_known {
                                            for comp in lig.component_glyph_ids() {
                                                if let Some((part, _)) =
                                                    gid_map.get(&comp.get().to_u16())
                                                {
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
}

/// Subsetters drop glyphs that are never drawn on their own from the cmap. Two matter for
/// Khmer and are recognizable by their role in two-glyph GSUB ligatures:
/// - `្` (U+17D2) starts the subscript ligatures `្` + consonant;
/// - `ា` (U+17B6) ends the consonant ligatures consonant + `ា` (`បា`, `មា`, `ជា`).
///
/// An unmapped glyph filling one of those roles in at least five ligatures is assigned it.
pub(crate) fn infer_coeng_glyph(
    font: &FontRef<'_>,
    gid_map: &mut HashMap<u16, (String, RecoveryMethod)>,
) {
    let Ok(gsub) = font.gsub() else { return };
    let Ok(lookup_list) = gsub.lookup_list() else {
        return;
    };
    let is_consonant = |gid_map: &HashMap<u16, (String, RecoveryMethod)>, gid: u16| {
        gid_map.get(&gid).is_some_and(|(t, _)| {
            let mut c = t.chars();
            matches!((c.next(), c.next()), (Some(ch), None) if matches!(ch as u32, 0x1780..=0x17A2))
        })
    };
    let mut first_counts: HashMap<u16, usize> = HashMap::new();
    let mut second_counts: HashMap<u16, usize> = HashMap::new();
    for lookup in lookup_list.lookups().iter().flatten() {
        let Ok(SubstitutionSubtables::Ligature(ligs)) = lookup.subtables() else {
            continue;
        };
        for sub in ligs.iter().flatten() {
            let Ok(cov) = sub.coverage() else { continue };
            for (first, set) in cov.iter().zip(sub.ligature_sets().iter()) {
                let first = first.to_u16();
                let Ok(set) = set else { continue };
                for lig in set.ligatures().iter().flatten() {
                    let comps = lig.component_glyph_ids();
                    if comps.len() != 1 {
                        continue;
                    }
                    let second = comps[0].get().to_u16();
                    if !gid_map.contains_key(&first) && is_consonant(gid_map, second) {
                        *first_counts.entry(first).or_default() += 1;
                    }
                    if !gid_map.contains_key(&second) && is_consonant(gid_map, first) {
                        *second_counts.entry(second).or_default() += 1;
                    }
                }
            }
        }
    }
    for (counts, text) in [(first_counts, "\u{17D2}"), (second_counts, "\u{17B6}")] {
        if gid_map.values().any(|(t, _)| t == text) {
            continue;
        }
        if let Some((&gid, &n)) = counts
            .iter()
            .max_by_key(|&(&g, &n)| (n, std::cmp::Reverse(g)))
        {
            if n >= 5 && !gid_map.contains_key(&gid) {
                gid_map.insert(gid, (text.to_string(), RecoveryMethod::GsubReverse));
            }
        }
    }
}

/// Names glyphs that the font tables leave unknown but whose role in two-glyph ligatures is
/// clear, using the PDF's `/ToUnicode` labels of the ligatures they build. A single label is
/// unreliable (Word labels shared glyphs wrongly), so the labels must agree:
/// - a glyph that follows known consonants (`ន` + ? → ligature) is the dependent vowel that
///   at least three such ligatures are all labelled with (with or without the consonant);
///   this recovers the right-hand part of `ៅ`, which subsetters drop with the codepoint;
/// - a glyph that precedes `ា` (? + `ា` → ligature) is the consonant every such ligature's
///   label starts with, provided the font maps that consonant nowhere else.
///
/// New names are tagged `ToUnicode` since the evidence is the labels; reverse GSUB is run
/// again so the ligatures resolve from them.
pub(crate) fn infer_from_ligature_labels(
    font: &FontRef<'_>,
    labels: &HashMap<u16, String>,
    gid_map: &mut HashMap<u16, (String, RecoveryMethod)>,
) {
    let Ok(gsub) = font.gsub() else { return };
    let Ok(lookup_list) = gsub.lookup_list() else {
        return;
    };
    let single_char = |t: &str| {
        let mut c = t.chars();
        match (c.next(), c.next()) {
            (Some(ch), None) => Some(ch),
            _ => None,
        }
    };
    let is_consonant = |c: char| matches!(c as u32, 0x1780..=0x17A2);
    let is_dependent_vowel = |c: char| matches!(c as u32, 0x17B6..=0x17C5);
    // unknown glyph -> (target ligature -> label) for each role
    let mut vowel_votes: HashMap<u16, HashMap<u16, char>> = HashMap::new();
    let mut vowel_spoiled: Vec<u16> = Vec::new();
    let mut consonant_votes: HashMap<u16, HashMap<u16, char>> = HashMap::new();
    let mut consonant_spoiled: Vec<u16> = Vec::new();
    for lookup in lookup_list.lookups().iter().flatten() {
        let Ok(SubstitutionSubtables::Ligature(ligs)) = lookup.subtables() else {
            continue;
        };
        for sub in ligs.iter().flatten() {
            let Ok(cov) = sub.coverage() else { continue };
            for (first, set) in cov.iter().zip(sub.ligature_sets().iter()) {
                let first = first.to_u16();
                let Ok(set) = set else { continue };
                for lig in set.ligatures().iter().flatten() {
                    let comps = lig.component_glyph_ids();
                    if comps.len() != 1 {
                        continue;
                    }
                    let second = comps[0].get().to_u16();
                    let target = lig.ligature_glyph().to_u16();
                    let Some(label) = labels.get(&target) else {
                        continue;
                    };
                    let first_known = gid_map.get(&first).and_then(|(t, _)| single_char(t));
                    let second_known = gid_map.get(&second).and_then(|(t, _)| single_char(t));
                    match (first_known, second_known) {
                        (Some(c), None) if is_consonant(c) => {
                            let rest = label.strip_prefix(c).unwrap_or(label);
                            match single_char(rest).filter(|&v| is_dependent_vowel(v)) {
                                Some(v) => {
                                    vowel_votes.entry(second).or_default().insert(target, v);
                                }
                                None => vowel_spoiled.push(second),
                            }
                        }
                        (None, Some('\u{17B6}')) => {
                            match label.chars().next().filter(|&c| is_consonant(c)) {
                                Some(c) => {
                                    consonant_votes.entry(first).or_default().insert(target, c);
                                }
                                None => consonant_spoiled.push(first),
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let agreed = |votes: &HashMap<u16, char>| {
        let mut it = votes.values();
        let first = *it.next()?;
        it.all(|&v| v == first).then_some(first)
    };
    let known: std::collections::HashSet<String> =
        gid_map.values().map(|(t, _)| t.clone()).collect();
    let mut changed = false;
    for (gid, votes) in &vowel_votes {
        if votes.len() >= 3 && !vowel_spoiled.contains(gid) && !gid_map.contains_key(gid) {
            if let Some(v) = agreed(votes) {
                gid_map.insert(*gid, (v.to_string(), RecoveryMethod::ToUnicode));
                changed = true;
            }
        }
    }
    for (gid, votes) in &consonant_votes {
        if consonant_spoiled.contains(gid) || gid_map.contains_key(gid) {
            continue;
        }
        if let Some(c) = agreed(votes).filter(|c| !known.contains(&c.to_string())) {
            gid_map.insert(*gid, (c.to_string(), RecoveryMethod::ToUnicode));
            changed = true;
        }
    }
    if changed {
        apply_gsub_reverse(font, gid_map);
    }
}
