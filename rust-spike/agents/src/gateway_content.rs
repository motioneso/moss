//! MCP image blocks for the host's reserved attachment reader. Other tools remain text.
use super::model_text;
use serde_json::{json, Value};

pub fn model_content(reply: &Value, tool_name: &str) -> Vec<Value> {
    let plain = || vec![json!({"type":"text","text":model_text(reply)})];
    if tool_name != "chat_readAttachment" || reply["isError"] != false {
        return plain();
    }
    let Some(value) = reply["text"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
    else {
        return plain();
    };
    let Some(image) = value.get("mossAttachmentImageV1") else {
        return plain();
    };
    let mime = image["mimeType"].as_str().unwrap_or_default();
    let data = image["data"].as_str().unwrap_or_default();
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) || data.is_empty()
        || data.len() > 7 * 1024 * 1024
        || !data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
    {
        return vec![
            json!({"type":"text","text":"Attachment image is unavailable. Please re-attach the file."}),
        ];
    }
    vec![
        json!({"type":"text","text":json!({"fileName":value["fileName"],"mimeType":mime}).to_string()}),
        json!({"type":"image","mimeType":mime,"data":data}),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attachment_images_become_media_and_never_base64_prompt_text() {
        let reply = json!({"isError":false,"text":json!({"fileName":"image.png","mossAttachmentImageV1":{"mimeType":"image/png","data":"iVBORw=="}}).to_string()});
        let content = model_content(&reply, "chat_readAttachment");
        assert_eq!(
            content[1],
            json!({"type":"image","mimeType":"image/png","data":"iVBORw=="})
        );
        assert!(!content[0]["text"].as_str().unwrap().contains("iVBORw"));
        assert_eq!(model_content(&reply, "unrelated_tool").len(), 1);
    }
    #[test]
    fn invalid_media_never_falls_back_to_the_encoded_bytes() {
        let reply = json!({"isError":false,"text":json!({"mossAttachmentImageV1":{"mimeType":"text/html","data":"secret-bytes"}}).to_string()});
        let content = model_content(&reply, "chat_readAttachment");
        assert!(!serde_json::to_string(&content)
            .unwrap()
            .contains("secret-bytes"));
        assert_eq!(content.len(), 1);
    }
}
