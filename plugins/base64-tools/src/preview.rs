//! 启动台搜索框贡献型速算：
//!   - `b64 <文本>` / `b64e <文本>` / `base64 <文本>` → 实时编码推荐项
//!   - `b64d <Base64>` / `unbase64 <Base64>`           → 实时解码推荐项
//!   - `data:<mime>;base64,...`                        → 识别 Data URI，一键预览/保存
//!   - `eyJ... . eyJ... . ...`                         → 识别 JWT，一键查看 Header/Payload
//!
//! 其它输入静默（返回 None），不干扰启动台普通搜索。
//! 动作刻意不带 `args`，复用同一条历史记录，内容由 view 侧通过 `hostUi.getSearchContent()` 接手。

use base64::Engine as _;
use serde_json::{json, Value};

use crate::sniff_mime;

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            return out;
        }
        out.push(if ch == '\n' || ch == '\r' { ' ' } else { ch });
    }
    out
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn decode_lenient(raw: &str) -> Option<Vec<u8>> {
    let mut cleaned: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return None;
    }
    cleaned = cleaned.replace('-', "+").replace('_', "/");
    let rem = cleaned.len() % 4;
    if rem == 1 {
        return None;
    }
    if rem > 0 {
        for _ in 0..(4 - rem) {
            cleaned.push('=');
        }
    }
    base64::engine::general_purpose::STANDARD.decode(&cleaned).ok()
}

fn preview_data_uri(text: &str) -> Option<Value> {
    let rest = text.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().ends_with(";base64") {
        return None;
    }
    let clean_payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    if clean_payload.len() < 4 {
        return None;
    }
    let mime = meta[..meta.len() - ";base64".len()].trim();
    let mime_shown = if mime.is_empty() { "application/octet-stream" } else { mime };
    let est_bytes = (clean_payload.trim_end_matches('=').len() * 3) / 4;
    Some(json!({
        "id": "base64:data-uri",
        "title": format!("Data URI 预览（{mime_shown} · {}）", format_bytes(est_bytes)),
        "subtitle": "回车打开 Base64 工具箱预览或保存 · ⇧回车复制纯 Base64",
        "icon": "image",
        "score": 1.0,
        "action": { "type": "command", "command": "base64" },
        "actions": [{ "type": "copy", "text": clean_payload }],
    }))
}

fn preview_jwt(text: &str) -> Option<Value> {
    if !text.starts_with("eyJ") || text.contains(char::is_whitespace) {
        return None;
    }
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 || parts[0].len() < 4 || parts[1].len() < 4 {
        return None;
    }
    let header_bytes = decode_lenient(parts[0])?;
    let payload_bytes = decode_lenient(parts[1])?;
    let header: Value = serde_json::from_slice(&header_bytes).ok()?;
    let payload: Value = serde_json::from_slice(&payload_bytes).ok()?;
    if !header.is_object() || !payload.is_object() {
        return None;
    }
    let alg = header.get("alg").and_then(Value::as_str).unwrap_or("JWT");
    let sub = payload
        .get("sub")
        .or_else(|| payload.get("iss"))
        .and_then(Value::as_str)
        .map(|s| format!(" · {}", truncate_chars(s, 24)))
        .unwrap_or_default();
    let pretty_payload = serde_json::to_string_pretty(&payload).unwrap_or_default();
    Some(json!({
        "id": "base64:jwt",
        "title": format!("JWT 解码（{alg}{sub}）"),
        "subtitle": "回车打开 Base64 工具箱查看完整内容 · ⇧回车复制 Payload",
        "icon": "key",
        "score": 1.0,
        "action": { "type": "command", "command": "base64" },
        "actions": [{ "type": "copy", "text": pretty_payload }],
    }))
}

pub fn preview(query: &str) -> Option<Value> {
    let text = query.trim();
    if text.is_empty() {
        return None;
    }

    if text.starts_with("data:") {
        return preview_data_uri(text);
    }

    if let Some(item) = preview_jwt(text) {
        return Some(item);
    }

    let lower = text.to_ascii_lowercase();

    // 显式编码前缀：`b64 ` / `b64e ` / `base64 `
    for prefix in ["b64e ", "b64 ", "base64 "] {
        if lower.starts_with(prefix) {
            let payload = &text[prefix.len()..];
            if payload.is_empty() {
                return None;
            }
            let encoded = base64::engine::general_purpose::STANDARD.encode(payload.as_bytes());
            return Some(json!({
                "id": format!("base64:enc:{}", truncate_chars(payload, 32)),
                "title": format!("Base64 编码：{}", truncate_chars(&encoded, 56)),
                "subtitle": "回车打开 Base64 工具箱 · ⇧回车复制编码结果",
                "icon": "file-code",
                "score": 1.0,
                "action": { "type": "command", "command": "base64" },
                "actions": [{ "type": "copy", "text": encoded }],
            }));
        }
    }

    // 显式解码前缀：`b64d ` / `unbase64 `
    for prefix in ["b64d ", "unbase64 "] {
        if lower.starts_with(prefix) {
            let payload = text[prefix.len()..].trim();
            if payload.is_empty() {
                return None;
            }
            let bytes = decode_lenient(payload)?;
            if let Ok(decoded) = String::from_utf8(bytes.clone()) {
                return Some(json!({
                    "id": format!("base64:dec:{}", truncate_chars(payload, 32)),
                    "title": format!("Base64 解码：{}", truncate_chars(&decoded, 56)),
                    "subtitle": "回车打开 Base64 工具箱 · ⇧回车复制解码结果",
                    "icon": "file-code",
                    "score": 1.0,
                    "action": { "type": "command", "command": "base64" },
                    "actions": [{ "type": "copy", "text": decoded }],
                }));
            }
            let mime = sniff_mime(&bytes).unwrap_or("application/octet-stream");
            return Some(json!({
                "id": format!("base64:dec-bin:{}", bytes.len()),
                "title": format!("Base64 二进制解码（{mime} · {}）", format_bytes(bytes.len())),
                "subtitle": "回车打开 Base64 工具箱预览或保存为文件",
                "icon": "file",
                "score": 1.0,
                "action": { "type": "command", "command": "base64" },
            }));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_with_b64_prefix() {
        let item = preview("b64 hello world").expect("应给出编码推荐");
        assert_eq!(item["title"], "Base64 编码：aGVsbG8gd29ybGQ=");
        assert_eq!(item["actions"][0]["text"], "aGVsbG8gd29ybGQ=");
        assert_eq!(item["action"]["command"], "base64");
        assert!(item["action"].get("args").is_none());
    }

    #[test]
    fn decodes_with_b64d_prefix_including_urlsafe() {
        let item = preview("b64d 5L2g5aW9").expect("应解码 UTF-8");
        assert_eq!(item["title"], "Base64 解码：你好");
        assert_eq!(item["actions"][0]["text"], "你好");

        let urlsafe = preview("b64d aGVsbG8").expect("应自动补齐 padding");
        assert_eq!(urlsafe["actions"][0]["text"], "hello");
    }

    #[test]
    fn detects_data_uri_and_jwt() {
        let uri = preview("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB").expect("应识别 Data URI");
        assert!(uri["title"].as_str().unwrap().contains("image/png"));
        assert_eq!(uri["actions"][0]["text"], "iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB");

        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkFsaWNlIn0.sig";
        let item = preview(jwt).expect("应识别 JWT");
        assert!(item["title"].as_str().unwrap().contains("HS256"));
        assert!(item["actions"][0]["text"].as_str().unwrap().contains("Alice"));
    }

    #[test]
    fn stays_silent_on_regular_queries() {
        for q in ["", "   ", "safari", "base64", "微信", "12345", "hello.world.test"] {
            assert!(preview(q).is_none(), "{q} 不应产生推荐项");
        }
    }
}
