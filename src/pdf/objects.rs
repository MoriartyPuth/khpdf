//! Small helpers for lopdf objects, streams, and 2D affine matrices.

use lopdf::{Document as LopdfDoc, Object, ObjectId};

pub(crate) fn resolve_page_dimensions(pdf: &LopdfDoc, page_id: ObjectId) -> (f32, f32) {
    if let Ok(page_dict) = pdf.get_dictionary(page_id) {
        for key in [b"CropBox".as_slice(), b"MediaBox".as_slice()] {
            if let Ok(obj) = page_dict.get(key) {
                if let Ok((_, resolved)) = pdf.dereference(obj) {
                    if let Ok(arr) = resolved.as_array() {
                        if arr.len() >= 4 {
                            let x0 = as_f32(&arr[0]).unwrap_or(0.0);
                            let y0 = as_f32(&arr[1]).unwrap_or(0.0);
                            let x1 = as_f32(&arr[2]).unwrap_or(595.0);
                            let y1 = as_f32(&arr[3]).unwrap_or(842.0);
                            return ((x1 - x0).abs(), (y1 - y0).abs());
                        }
                    }
                }
            }
        }
    }
    (595.0, 842.0)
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
        let mut stream = stream.clone();
        let Ok(objstm) = lopdf::ObjectStream::new(&mut stream) else {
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
