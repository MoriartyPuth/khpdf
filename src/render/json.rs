use crate::error::Result;
use crate::model::Document;

/// Serializes an extracted `Document` as JSON.
pub fn render_json(doc: &Document, pretty: bool) -> Result<String> {
    if pretty {
        Ok(serde_json::to_string_pretty(doc)?)
    } else {
        Ok(serde_json::to_string(doc)?)
    }
}
