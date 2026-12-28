//! 命令 `grab-clip`（script）：剪贴板序号、读取剪贴板图片落盘、清理临时图。
//!
//! args:
//! - `{ op: "token" }` → 当前剪贴板变化计数（截图前取基线）
//! - `{ op: "grab", since?, waitMs? }` → 读取图片到 `dataPath/tmp/ocr-*.png`，返回临时路径与小预览
//! - `{ op: "clean" }` → 删除 `dataPath/tmp` 下全部 `ocr-*.png`
//!
//! 截图协作流程：UI 先取 token → 调宿主 `screenshot.start()` → 以 `since=token` 长轮询 grab；
//! macOS 截图原语会阻塞到完成，Windows 唤起即返回，所以 Windows 端由 UI 分多次短轮询直到新图出现或超时。

use launcher_plugin_ocr::{
    backend, cleanup_temp_files, err, error_response, load_image_file, new_temp_png_path, OcrError,
    ERR_BAD_ARGS,
};
use launcher_plugin_sdk::{json, Context, Level, Result, Value};
use serde_json::Map;

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();
    let op = args.get("op").and_then(Value::as_str).unwrap_or("token");
    let outcome = match op {
        "token" => op_token(),
        "grab" => op_grab(ctx, &args),
        "clean" => op_clean(ctx),
        other => Err(err(
            ERR_BAD_ARGS,
            format!("未知操作：{other}（只支持 token / grab / clean）"),
        )),
    };
    match outcome {
        Ok(value) => {
            let _ = ctx.log(&format!("grab-clip: 完成 op={op}"), None, Level::Info);
            ctx.done(value)
        }
        Err(error) => {
            let _ = ctx.log(
                &format!(
                    "grab-clip: 失败 op={op} code={} message={}",
                    error.code, error.message
                ),
                None,
                Level::Warn,
            );
            ctx.done(error_response(&error))
        }
    }
}

fn op_token() -> std::result::Result<Value, OcrError> {
    let token = backend::clipboard_token()?;
    Ok(json!({ "ok": true, "token": token }))
}

fn op_grab(ctx: &Context, args: &Value) -> std::result::Result<Value, OcrError> {
    let since = args.get("since").and_then(Value::as_u64);
    let wait_ms = args
        .get("waitMs")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(5_000);
    let data_path = ctx.data_path();
    let temp = new_temp_png_path(data_path)?;
    if let Err(error) = cleanup_temp_files(data_path, false, Some(&temp)) {
        let _ = ctx.log(
            &format!("grab-clip: 清理旧临时图失败 {}", error.message),
            None,
            Level::Warn,
        );
    }
    let grab = match backend::grab_clipboard_image(&temp, since, wait_ms) {
        Ok(grab) => grab,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    };
    let loaded = match load_image_file(&temp) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    };
    let mut map = Map::new();
    map.insert("ok".into(), Value::Bool(true));
    map.insert("token".into(), Value::from(grab.token));
    map.insert(
        "path".into(),
        Value::String(temp.to_string_lossy().to_string()),
    );
    map.insert("width".into(), Value::from(loaded.width));
    map.insert("height".into(), Value::from(loaded.height));
    map.insert("bytes".into(), Value::from(grab.bytes));
    if let Some(preview) = loaded.preview {
        map.insert("preview".into(), Value::String(preview));
    }
    Ok(Value::Object(map))
}

fn op_clean(ctx: &Context) -> std::result::Result<Value, OcrError> {
    let removed = cleanup_temp_files(ctx.data_path(), true, None)?;
    Ok(json!({ "ok": true, "removed": removed }))
}
