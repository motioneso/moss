use super::{image_mime, Meta};
use base64::Engine;
use serde_json::{json, Value};

pub fn read(meta: &Meta, bytes: &[u8], args: &Value) -> Result<Value, u16> {
    if image_mime(&meta.mime_type) {
        return Ok(
            json!({"fileName":meta.file_name,"mossAttachmentImageV1":{"mimeType":meta.mime_type,"data":base64::engine::general_purpose::STANDARD.encode(bytes)}}),
        );
    }
    if !meta.mime_type.starts_with("text/") && meta.mime_type != "application/json" {
        return Err(415);
    }
    let text = String::from_utf8_lossy(bytes);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut offset = (args["offset"].as_u64().unwrap_or(0) as usize).min(units.len());
    if offset > 0
        && units
            .get(offset)
            .is_some_and(|c| (0xdc00..=0xdfff).contains(c))
    {
        offset -= 1;
    }
    let mut result = json!({"fileName":meta.file_name,"mimeType":meta.mime_type,"totalChars":units.len(),"offset":offset});
    if let Some(search) = args["search"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let term: String = search.chars().take(100).collect();
        let pattern = regex::RegexBuilder::new(&regex::escape(&term))
            .case_insensitive(true)
            .build()
            .map_err(|_| 400u16)?;
        let hits: Vec<_> = pattern
            .find_iter(&text)
            .filter_map(|m| {
                let at = text[..m.start()].encode_utf16().count();
                (at >= offset).then_some((at, text[..m.end()].encode_utf16().count()))
            })
            .take(7)
            .collect();
        let matches: Vec<_> = hits
            .iter()
            .take(6)
            .map(|(start, end)| {
                let a = start.saturating_sub(120);
                let b = (end + 120).min(units.len());
                json!({"offset":start,"text":String::from_utf16_lossy(&units[a..b])})
            })
            .collect();
        result["matches"] = json!(matches);
        result["search"] = json!(term);
        if hits.len() > 6 {
            result["nextOffset"] = json!(hits[6].0);
        }
    } else {
        // Bound tool replies, as the old attachment tool does; never inline the entire file.
        let limit = args["limit"].as_u64().unwrap_or(12000).clamp(1, 12000) as usize;
        let mut end = (offset + limit).min(units.len());
        if end < units.len() && end > offset && (0xdc00..=0xdfff).contains(&units[end]) {
            end -= 1;
        }
        if end == offset && end < units.len() {
            end = (offset + 2).min(units.len());
        }
        loop {
            result["text"] = json!(String::from_utf16_lossy(&units[offset..end]));
            result["returnedChars"] = json!(end - offset);
            result.as_object_mut().unwrap().remove("nextOffset");
            if end < units.len() {
                result["nextOffset"] = json!(end);
            }
            if result.to_string().len() <= 16000 {
                break;
            }
            end = offset + (end - offset) / 2;
            if end > offset && end < units.len() && (0xdc00..=0xdfff).contains(&units[end]) {
                end -= 1;
            }
        }
    }
    Ok(result)
}
