//! 文本工具（对齐 v1 `util/text.ts`）：稳定序列化 / 稳定 key / 审计截断与打码。

use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};

/// 稳定 JSON 序列化（键排序）—— `args → 稳定 key` 的输入。
pub fn stable_stringify(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            format!("[{}]", items.iter().map(stable_stringify).collect::<Vec<_>>().join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let body = keys
                .iter()
                .map(|key| {
                    let key_json = serde_json::to_string(key.as_str()).unwrap_or_default();
                    format!("{key_json}:{}", stable_stringify(&map[key.as_str()]))
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{body}}}")
        }
        Value::String(text) => serde_json::to_string(text).unwrap_or_default(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_string()),
    }
}

/// sha1 前 `len` 位十六进制（与 v1 `shortHash` 一致：8 位）。
pub fn short_hash(input: &str, len: usize) -> String {
    let mut hasher = Sha1::new();
    hasher.update(input.as_bytes());
    let hex = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    hex.chars().take(len).collect()
}

/// 历史 / 固定的稳定 key（绝不使用下标）。
pub fn item_key(plugin_id: &str, command: &str, args: Option<&Value>) -> String {
    let payload = args.cloned().unwrap_or(Value::Null);
    format!("{plugin_id}:{command}:{}", short_hash(&stable_stringify(&payload), 8))
}

const SENSITIVE_KEYS: [&str; 10] =
    ["token", "key", "secret", "password", "passwd", "pwd", "authorization", "credential", "otp", "totp"];

/// 审计用：截断到 `limit` 字符（默认 200），敏感字段打码。
pub fn truncate_for_audit(value: &Value, limit: usize) -> String {
    let masked = mask_sensitive(value, 0);
    render_audit_value_text(&masked, limit)
}

/// 已按方法白名单生成的安全摘要 → 截断文本（摘要本身不再走字段名黑名单，
/// 否则 `key` 之类结构化字段名会被误伤；摘要只包含我们主动放行的元数据）。
pub fn render_audit_value_text(value: &Value, limit: usize) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    if text.chars().count() > limit {
        format!("{}…", text.chars().take(limit).collect::<String>())
    } else {
        text
    }
}

/// 方法级审计参数白名单（数据最小化）。
///
/// 返回 `Some(summary)` 表示该方法已定义安全摘要（只记录允许的元数据，绝不记录正文/值）；
/// 返回 `None` 的方法沿用通用打码（兼容既有审计能力）。这里只按**宿主方法名**判断，
/// 不针对任何具体插件做特判。
pub fn summarize_audit_args(method: &str, args: &Value) -> Option<Value> {
    let method = method.strip_prefix("bridge:").unwrap_or(method);
    let method = method.strip_prefix("ctx.").unwrap_or(method);
    let value_bytes = |value: Option<&Value>| -> usize {
        value
            .map(|item| match item {
                Value::String(text) => text.len(),
                other => serde_json::to_vec(other).map(|bytes| bytes.len()).unwrap_or(0),
            })
            .unwrap_or(0)
    };
    let key_summary = |args: &Value| -> Map<String, Value> {
        let mut summary = Map::new();
        if let Some(key) = args.get("key").and_then(Value::as_str).filter(|key| !key.is_empty()) {
            summary.insert("key".into(), Value::String(mask_audit_key(key)));
        }
        summary
    };

    match method {
        "clipboard.writeText" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            Some(json!({ "textLength": text.chars().count(), "textBytes": text.len() }))
        }
        "clipboard.readText" => Some(json!({})),
        "storage.set" => {
            let mut summary = key_summary(args);
            summary.insert("bytes".into(), Value::from(value_bytes(args.get("value"))));
            Some(Value::Object(summary))
        }
        "storage.get" | "storage.remove" => Some(Value::Object(key_summary(args))),
        "storage.all" | "storage.clear" => Some(json!({})),
        "exec.run" => {
            let command = args.get("command").and_then(Value::as_str).unwrap_or("");
            Some(json!({
                "command": truncate_text(command, 80),
                "argsBytes": value_bytes(args.get("args")),
            }))
        }
        "log" | "log.info" => {
            let message = args.get("message").and_then(Value::as_str).unwrap_or("");
            Some(json!({ "messageLength": message.chars().count() }))
        }
        "commands.invoke" => {
            let command = args.get("command").and_then(Value::as_str).unwrap_or("");
            Some(json!({
                "command": truncate_text(command, 80),
                "argsBytes": value_bytes(args.get("args")),
            }))
        }
        "searchResult.set" | "searchResult.append" => {
            let count = args.get("items").and_then(Value::as_array).map_or(0, Vec::len);
            Some(json!({ "items": count }))
        }
        "searchResult.clear" => Some(json!({})),
        "hostUi.setSearchContent" => {
            let value = args.get("value").and_then(Value::as_str).unwrap_or("");
            Some(json!({ "length": value.chars().count() }))
        }
        "hostUi.setFooter" => {
            let count = args.get("buttons").and_then(Value::as_array).map_or(0, Vec::len);
            Some(json!({ "buttons": count }))
        }
        "notify.show" => {
            let title = args.get("title").and_then(Value::as_str).unwrap_or("");
            let body = args.get("body").and_then(Value::as_str).unwrap_or("");
            Some(json!({
                "titleLength": title.chars().count(),
                "bodyLength": body.chars().count(),
                "silent": args.get("silent").and_then(Value::as_bool).unwrap_or(false),
            }))
        }
        _ => None,
    }
}

fn truncate_text(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        format!("{}…", text.chars().take(limit).collect::<String>())
    } else {
        text.to_string()
    }
}

/// 存储键可能本身带敏感词：命中敏感键名规则就整键打码，其余按键名截断保留。
fn mask_audit_key(key: &str) -> String {
    if is_sensitive_key(key) {
        return "***".to_string();
    }
    truncate_text(key, 120)
}

/// 搜索归一化：小写 + 去首尾空白。
pub fn normalize_query(input: &str) -> String {
    input.trim().to_lowercase()
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_lowercase();
    SENSITIVE_KEYS.iter().any(|needle| lower.contains(needle))
}

fn mask_sensitive(value: &Value, depth: usize) -> Value {
    if depth > 4 {
        return Value::String("…".to_string());
    }
    match value {
        Value::Array(items) => {
            Value::Array(items.iter().take(20).map(|item| mask_sensitive(item, depth + 1)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    let masked = if is_sensitive_key(key) {
                        Value::String("***".to_string())
                    } else {
                        mask_sensitive(item, depth + 1)
                    };
                    (key.clone(), masked)
                })
                .collect(),
        ),
        Value::String(text) if text.chars().count() > 120 => {
            Value::String(format!("{}…", text.chars().take(120).collect::<String>()))
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stable_stringify_sorts_object_keys() {
        let a = stable_stringify(&json!({ "b": 1, "a": [2, { "z": 1, "y": 2 }] }));
        let b = stable_stringify(&json!({ "a": [2, { "y": 2, "z": 1 }], "b": 1 }));
        assert_eq!(a, b);
        assert_eq!(a, r#"{"a":[2,{"y":2,"z":1}],"b":1}"#);
    }

    #[test]
    fn item_key_prefix_matches_v1_format() {
        let key = item_key("app-launcher", "open", Some(&json!({ "n": 21 })));
        assert!(key.starts_with("app-launcher:open:"));
        assert_eq!(key.split(':').count(), 3);
        assert_eq!(key.rsplit(':').next().unwrap().len(), 8);
    }

    #[test]
    fn short_hash_is_stable_sha1_prefix() {
        // sha1("") = da39a3ee5e6b4b0d3255bfef95601890afd80709
        assert_eq!(short_hash("", 8), "da39a3ee");
    }

    #[test]
    fn summarize_audit_args_is_allowlisted_per_method() {
        let write = summarize_audit_args("ctx.clipboard.writeText", &json!({ "text": "机密 text" })).unwrap();
        assert_eq!(write["textLength"], json!(7));
        assert!(!write.to_string().contains("机密"));

        let read = summarize_audit_args("ctx.clipboard.readText", &json!({ "ignored": "x" })).unwrap();
        assert_eq!(read, json!({}));

        let set = summarize_audit_args("ctx.storage.set", &json!({ "key": "ocr:history", "value": [{ "text": "秘密" }] })).unwrap();
        assert_eq!(set["key"], json!("ocr:history"));
        assert!(set["bytes"].as_u64().unwrap() > 0);
        assert!(!set.to_string().contains("秘密"));

        let sensitive_key = summarize_audit_args("ctx.storage.set", &json!({ "key": "auth:token", "value": "v" })).unwrap();
        assert_eq!(sensitive_key["key"], json!("***"));

        let get = summarize_audit_args("ctx.storage.get", &json!({ "key": "ocr:history" })).unwrap();
        assert_eq!(get, json!({ "key": "ocr:history" }));

        let exec = summarize_audit_args("ctx.exec.run", &json!({ "command": "recognize", "args": { "secret": "x" } })).unwrap();
        assert_eq!(exec["command"], json!("recognize"));
        assert!(exec.get("args").is_none(), "exec 参数只记大小，不记原文");
        assert!(!exec.to_string().contains("secret"));

        assert!(summarize_audit_args("ctx.shell.openUrl", &json!({ "url": "https://example.com" })).is_none());
    }

    #[test]
    fn truncate_masks_sensitive_keys_and_limits_length() {
        let masked = truncate_for_audit(&json!({ "token": "abc", "path": "/tmp/x" }), 200);
        assert!(masked.contains("\"***\""));
        assert!(!masked.contains("abc"));

        // 字符串在 mask 阶段就截到 120 + 省略号（与 v1 `maskSensitive` 一致）
        let long = truncate_for_audit(&json!("x".repeat(500)), 200);
        assert_eq!(long.chars().count(), 121);

        // 结构化的长对象走 truncate_for_audit 的 200 上限（足够多的小键才能超过 200 字符）
        let many: serde_json::Map<String, Value> =
            (0..100).map(|index| (format!("key{index:03}"), json!(index))).collect();
        let wide = truncate_for_audit(&Value::Object(many), 200);
        assert_eq!(wide.chars().count(), 201, "200 字符 + 省略号");
    }
}
