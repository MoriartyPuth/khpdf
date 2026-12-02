//! Small helpers for lopdf objects, streams, and 2D affine matrices.

use lopdf::{Document as LopdfDoc, Object, ObjectId};

/// Where a page's content lands once displayed.
pub(crate) struct PageGeometry {
    /// Width and height in reading orientation (swapped for a quarter turn).
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Initial CTM mapping user space to the reading-oriented page with origin (0, 0).
    pub(crate) ctm: [f32; 6],
}

/// Looks up a page attribute, following `/Parent` for inheritable keys
/// (`/MediaBox`, `/CropBox`).
fn inherited_attr<'a>(pdf: &'a LopdfDoc, page_id: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut dict = pdf.get_dictionary(page_id).ok()?;
    for _ in 0..32 {
        if let Ok(obj) = dict.get(key) {
            return pdf.dereference(obj).ok().map(|(_, o)| o);
        }
        let parent = dict.get(b"Parent").ok()?.as_reference().ok()?;
        dict = pdf.get_dictionary(parent).ok()?;
    }
    None
}

/// Resolves the visible box of a page and an initial CTM that turns it by `quarter_turns`
/// clockwise quarter turns, so text that runs vertically or upside down in user space ends
/// up as upright, left-to-right lines. The turn is chosen from the text itself, not from
/// `/Rotate`: producers use `/Rotate` both to make sideways text upright and to print
/// upright landscape content sideways, so it says nothing reliable about reading direction.
pub(crate) fn page_geometry(pdf: &LopdfDoc, page_id: ObjectId, quarter_turns: u8) -> PageGeometry {
    let mut bx = [0.0, 0.0, 595.0, 842.0];
    for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
        if let Some(arr) = inherited_attr(pdf, page_id, key).and_then(|o| o.as_array().ok()) {
            if arr.len() >= 4 {
                let v: Vec<f32> = arr[..4].iter().map(|o| as_f32(o).unwrap_or(0.0)).collect();
                bx = [
                    v[0].min(v[2]),
                    v[1].min(v[3]),
                    v[0].max(v[2]),
                    v[1].max(v[3]),
                ];
                break;
            }
        }
    }
    let (w, h) = (bx[2] - bx[0], bx[3] - bx[1]);
    let origin = [1.0, 0.0, 0.0, 1.0, -bx[0], -bx[1]];
    let (rotation, width, height) = match quarter_turns % 4 {
        1 => ([0.0, -1.0, 1.0, 0.0, 0.0, w], h, w),
        2 => ([-1.0, 0.0, 0.0, -1.0, w, h], w, h),
        3 => ([0.0, 1.0, -1.0, 0.0, h, 0.0], h, w),
        _ => ([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], w, h),
    };
    PageGeometry {
        width,
        height,
        ctm: mul_matrix(origin, rotation),
    }
}

/// Maps points from the reading-oriented page `page_geometry` built back to the page as viewers
/// display it: the crop box turned by `/Rotate`, origin top left, y down (the space of
/// `pdftotext -bbox`).
pub(crate) struct DisplayMap {
    quarter_turns: u8,
    rotate: u16,
    width: f32,
    height: f32,
}

impl DisplayMap {
    pub(crate) fn new(pdf: &LopdfDoc, page_id: ObjectId, quarter_turns: u8) -> Self {
        let unturned = page_geometry(pdf, page_id, 0);
        let rotate = inherited_attr(pdf, page_id, b"Rotate")
            .and_then(as_f32)
            .map_or(0, |r| ((r / 90.0).round() as i64).rem_euclid(4) as u16 * 90);
        DisplayMap {
            quarter_turns: quarter_turns % 4,
            rotate,
            width: unturned.width,
            height: unturned.height,
        }
    }

    pub(crate) fn point(&self, x: f32, y: f32) -> [f32; 2] {
        let (w, h) = (self.width, self.height);
        // Undo the reading turn: back to the crop box, origin bottom left.
        let (x, y) = match self.quarter_turns {
            1 => (w - y, x),
            2 => (w - x, h - y),
            3 => (y, h - x),
            _ => (x, y),
        };
        // Turn clockwise by /Rotate and put the origin at the top left.
        match self.rotate {
            90 => [y, x],
            180 => [w - x, y],
            270 => [h - y, w - x],
            _ => [x, h - y],
        }
    }
}

pub(crate) fn read_stream_bytes(stream: &lopdf::Stream) -> Option<Vec<u8>> {
    if stream.dict.get(b"Filter").is_ok() {
        stream
            .decompressed_content()
            .ok()
            .or_else(|| (!stream.content.is_empty()).then(|| stream.content.clone()))
    } else {
        Some(stream.content.clone())
    }
}

pub(crate) fn as_name(obj: &Object) -> Option<String> {
    obj.as_name()
        .ok()
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

pub(crate) fn as_bytes(obj: &Object) -> Option<&[u8]> {
    match obj {
        Object::String(bytes, _) => Some(bytes),
        _ => None,
    }
}

pub(crate) fn as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Integer(i) => Some(*i as f32),
        Object::Real(f) => Some(*f),
        _ => None,
    }
}

pub(crate) fn parse_matrix(ops: &[Object]) -> Option<[f32; 6]> {
    if ops.len() < 6 {
        return None;
    }
    Some([
        as_f32(&ops[0])?,
        as_f32(&ops[1])?,
        as_f32(&ops[2])?,
        as_f32(&ops[3])?,
        as_f32(&ops[4])?,
        as_f32(&ops[5])?,
    ])
}

pub(crate) fn mul_matrix(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

pub(crate) fn transform_point(m: [f32; 6], x: f32, y: f32) -> [f32; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// lopdf fills `objects` from every object stream in the file, so in a PDF with incremental
/// updates an object stored in several streams can end up as an outdated copy. Re-read each
/// compressed object from the container its cross-reference entry names, which is the version
/// every viewer uses.
pub(crate) fn prefer_xref_object_versions(doc: &mut LopdfDoc) {
    use std::collections::{BTreeMap, HashMap};

    let mut by_container: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&id, entry) in &doc.reference_table.entries {
        if let lopdf::xref::XrefEntry::Compressed { container, .. } = entry {
            by_container.entry(*container).or_default().push(id);
        }
    }
    let mut parsed: HashMap<u32, BTreeMap<ObjectId, Object>> = HashMap::new();
    for (container, ids) in by_container {
        let Some(Object::Stream(stream)) = doc.objects.get(&(container, 0)) else {
            continue;
        };
        let Ok(objstm) = lopdf::ObjectStream::new(stream) else {
            continue;
        };
        let objects = parsed.entry(container).or_insert(objstm.objects);
        for id in ids {
            if let Some(obj) = objects.remove(&(id, 0)) {
                doc.objects.insert((id, 0), obj);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DisplayMap;

    /// A 600 x 800 page; the point 10 pt right of and 20 pt above its bottom-left corner.
    fn map(quarter_turns: u8, rotate: u16) -> DisplayMap {
        DisplayMap {
            quarter_turns,
            rotate,
            width: 600.0,
            height: 800.0,
        }
    }

    #[test]
    fn display_map_applies_rotate() {
        // No /Rotate: origin to the top left.
        assert_eq!(map(0, 0).point(10.0, 20.0), [10.0, 780.0]);
        // Turned clockwise: the bottom-left corner goes to the top left.
        assert_eq!(map(0, 90).point(10.0, 20.0), [20.0, 10.0]);
        assert_eq!(map(0, 180).point(10.0, 20.0), [590.0, 20.0]);
        assert_eq!(map(0, 270).point(10.0, 20.0), [780.0, 590.0]);
    }

    #[test]
    fn display_map_undoes_reading_turn() {
        // page_geometry's quarter turn 1 maps (x, y) to (y, 600 - x); undo it first.
        assert_eq!(map(1, 0).point(20.0, 590.0), [10.0, 780.0]);
        // Turn 2 maps (x, y) to (600 - x, 800 - y); turn 3 maps (x, y) to (800 - y, x).
        assert_eq!(map(2, 0).point(590.0, 780.0), [10.0, 780.0]);
        assert_eq!(map(3, 0).point(780.0, 10.0), [10.0, 780.0]);
    }
}
