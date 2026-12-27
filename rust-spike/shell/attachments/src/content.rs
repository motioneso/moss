use super::{image_mime, Meta};
use base64::Engine;
use serde_json::{json, Value};

pub fn read(meta: &Meta, bytes: &[u8], args: &Value) -> Result<Value, u16> {
    if image_mime(&meta.mime_type) {
        return Ok(
            json!({"fileName":meta.file_name,"mossAttachmentImageV1":{"mimeType":meta.mime_type,"data":base64::engine::general_purpose::STANDARD.encode(bytes)}}),
        );
    }
    if !meta.mime_type.starts_with("text/")
        && meta.mime_type != "application/json"
        && !super::documents::supported(&meta.mime_type)
    {
        return Err(415);
    }
    let text = if super::documents::supported(&meta.mime_type) {
        std::borrow::Cow::Owned(super::documents::extract(&meta.mime_type, bytes))
    } else {
        String::from_utf8_lossy(bytes)
    };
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
        // Convert the UTF-16 cursor once, then search only the suffix. Counting each
        // match from the beginning makes late cursors quadratic on repetitive files.
        let byte = search_byte_offset(&text, offset);
        let tail = &text[byte..];
        let (mut previous_byte, mut position) = (0, offset);
        let hits: Vec<_> = pattern
            .find_iter(tail)
            .take(7)
            .map(|m| {
                position += count_search_units(&tail[previous_byte..m.start()]);
                let start = position;
                position += count_search_units(m.as_str());
                previous_byte = m.end();
                (start, position)
            })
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

fn search_byte_offset(text: &str, offset: usize) -> usize {
    // Charge an upper bound: this pass visits at most the whole text once.
    charge_search_work(text.len());
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= offset {
            return byte;
        }
        units += ch.len_utf16();
    }
    text.len()
}

// Account for the input visited by UTF-16 conversion, without wall-clock assertions.
fn count_search_units(text: &str) -> usize {
    charge_search_work(text.len());
    text.encode_utf16().count()
}
fn charge_search_work(bytes: usize) {
    #[cfg(test)]
    SEARCH_WORK_LEFT.with(|left| {
        if let Some(remaining) = left.get() {
            assert!(
                bytes <= remaining,
                "attachment search exceeded its linear scan budget"
            );
            left.set(Some(remaining - bytes));
        }
    });
    #[cfg(not(test))]
    let _ = bytes;
}
#[cfg(test)]
thread_local! {
    static SEARCH_WORK_LEFT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Budget;
    impl Drop for Budget {
        fn drop(&mut self) {
            SEARCH_WORK_LEFT.with(|left| left.set(None));
        }
    }
    #[test]
    fn search_cursor_and_pagination_keep_utf16_offsets_for_unicode() {
        let text = "😀éAa".repeat(10);
        let meta = Meta {
            id: "synthetic".into(),
            file_name: "unicode.txt".into(),
            mime_type: "text/plain".into(),
            size_bytes: text.len(),
            created_at: String::new(),
            sent_at: None,
        };
        let result = read(&meta, text.as_bytes(), &json!({"search":"a","offset":6})).unwrap();
        assert_eq!(result["offset"], 5);
        let offsets: Vec<_> = result["matches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["offset"].as_u64().unwrap())
            .collect();
        assert_eq!(offsets, [8, 9, 13, 14, 18, 19]);
        assert_eq!(result["nextOffset"], 23);
        let end = read(&meta, text.as_bytes(), &json!({"search":"a","offset":50})).unwrap();
        assert!(end["matches"].as_array().unwrap().is_empty());
        assert!(end.get("nextOffset").is_none());
    }

    #[test]
    fn late_search_in_ten_mib_is_bounded_by_linear_scan_work() {
        let bytes = vec![b'a'; super::super::MAX_DOCUMENT];
        SEARCH_WORK_LEFT.with(|left| left.set(Some(2 * bytes.len())));
        let _reset = Budget;
        let meta = Meta {
            id: "synthetic".into(),
            file_name: "large.txt".into(),
            mime_type: "text/plain".into(),
            size_bytes: bytes.len(),
            created_at: String::new(),
            sent_at: None,
        };
        let result = read(&meta, &bytes, &json!({"search":"a","offset":9_000_000})).unwrap();
        assert_eq!(result["matches"].as_array().unwrap().len(), 6);
        assert_eq!(result["matches"][0]["offset"], 9_000_000);
        assert_eq!(result["nextOffset"], 9_000_006);
    }
}
