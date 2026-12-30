//! 命令 `recognize`（script）：OCR 状态查询与文字识别。
//!
//! args:
//! - `{ op: "status" }`（或省略 source）→ 引擎可用性、语言列表、屏幕录制权限预检
//! - `{ source: "file", path, session, language? }` → 识别用户选择或当前会话临时图片
//! - `{ source: "clipboard", session, language? }` → 读取剪贴板图片并识别（临时图归属 session）
//!
//! 临时图生命周期由调用方按 session 通过 `grab-clip cleanup` 管理；本命令失败时只清理自己刚创建的临时图，
//! 不触碰旧结果。日志只记录引擎 / 语言 / 行数 / 耗时等元数据，不含识别文本或完整路径。

use std::path::PathBuf;
use std::time::Instant;

use launcher_plugin_ocr::{
    backend, build_response, err, error_response, is_session_temp_path, load_image_file,
    new_temp_png_path, session_from_args, OcrError, ERR_BAD_ARGS,
};
use launcher_plugin_sdk::{json, Context, Level, Result, Value};
use serde_json::Map;

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();
    let op = args.get("op").and_then(Value::as_str).unwrap_or("");
    if op == "status" || (op.is_empty() && args.get("source").is_none()) {
        let status = backend::status();
        let mut value = status.to_value();
        value["clipboardRead"] = json!(ctx.has_capability("clipboard.read"));
        value["screenshotAllowed"] = json!(ctx.has_capability("screenshot"));
        return ctx.done(value);
    }
    if !op.is_empty() && op != "recognize" {
        let error = err(ERR_BAD_ARGS, format!("未知操作：{op}"));
        let _ = ctx.log(
            &format!("recognize: 参数错误 {}", error.message),
            None,
            Level::Warn,
        );
        return ctx.done(error_response(&error));
    }
    match run_recognize(ctx, &args) {
        Ok(value) => {
            let lines = value
                .get("lines")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let engine = value
                .get("engine")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let language = value
                .get("language")
                .and_then(Value::as_str)
                .unwrap_or("auto");
            let truncated = value
                .get("metadata")
                .and_then(|meta| meta.get("truncated"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let _ = ctx.log(
                &format!("recognize: 完成 engine={engine} lang={language} lines={lines} truncated={truncated}"),
                None,
                Level::Info,
            );
            ctx.done(value)
        }
        Err(error) => {
            let _ = ctx.log(
                &format!(
                    "recognize: 失败 code={} message={}",
                    error.code, error.message
                ),
                None,
                Level::Warn,
            );
            ctx.done(error_response(&error))
        }
    }
}

fn run_recognize(ctx: &Context, args: &Value) -> std::result::Result<Value, OcrError> {
    let started = Instant::now();
    let source = args.get("source").and_then(Value::as_str).unwrap_or("");
    let language = args
        .get("language")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());

    let data_path = ctx.data_path();
    let session = session_from_args(args)?;
    let (image_path, temp_path): (PathBuf, Option<PathBuf>) = match source {
        "file" => {
            let raw = args
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if raw.is_empty() {
                return Err(err(ERR_BAD_ARGS, "缺少图片路径"));
            }
            let path = PathBuf::from(raw);
            let is_temp = is_session_temp_path(data_path, &session, &path);
            (path, is_temp.then(|| PathBuf::from(raw)))
        }
        "clipboard" => {
            if !ctx.has_capability("clipboard.read") {
                return Err(err("CAPABILITY_DENIED", "未授予剪贴板读取权限"));
            }
            let temp = new_temp_png_path(data_path, &session)?;
            if let Err(error) = backend::grab_clipboard_image(&temp, None, 0) {
                let _ = std::fs::remove_file(&temp);
                return Err(error);
            }
            (temp.clone(), Some(temp))
        }
        other => {
            return Err(err(
                ERR_BAD_ARGS,
                if other.is_empty() {
                    "缺少 source 参数（file 或 clipboard）".to_string()
                } else {
                    format!("不支持的 source：{other}（只支持 file / clipboard）")
                },
            ));
        }
    };

    let loaded = match load_image_file(&image_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            if source == "clipboard" {
                let _ = std::fs::remove_file(&image_path);
            }
            return Err(error);
        }
    };

    let backend_result = match backend::recognize(&image_path, &loaded.image, language) {
        Ok(result) => result,
        Err(error) => {
            if source == "clipboard" {
                let _ = std::fs::remove_file(&image_path);
            }
            return Err(error);
        }
    };

    let elapsed_ms = started.elapsed().as_millis() as u64;
    let mut metadata = Map::new();
    metadata.insert("elapsedMs".into(), Value::from(elapsed_ms));
    metadata.insert(
        "image".into(),
        json!({
            "width": loaded.width,
            "height": loaded.height,
            "bytes": loaded.bytes,
            "source": source,
        }),
    );
    if let Some(preview) = &loaded.preview {
        metadata.insert("preview".into(), Value::String(preview.clone()));
    }
    if let Some(temp) = &temp_path {
        metadata.insert(
            "tempPath".into(),
            Value::String(temp.to_string_lossy().to_string()),
        );
    }
    for (key, value) in backend_result.metadata {
        metadata.insert(key, value);
    }

    let response = build_response(
        &backend_result.engine,
        backend_result.language.as_deref(),
        backend_result.lines,
        metadata,
    );
    Ok(response)
}
