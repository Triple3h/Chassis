//! 命令 `grab-clip`（script）：剪贴板序号、读取剪贴板图片落盘、临时图生命周期。
//!
//! args（除 `token` 外均需 `session`，6–32 位小写字母/数字）：
//! - `{ op: "token" }` → 当前剪贴板变化计数（截图前取基线）
//! - `{ op: "grab", session, since?, waitMs? }` → 读取图片到 `dataPath/tmp/ocr-<session>-*.png`
//! - `{ op: "cleanup", session, keep? }` → 只清理当前会话临时图（`keep` 为同会话合法临时图纯文件名）
//! - `{ op: "sweep" | "clean", session }` → 清理当前会话 + 过期/异常残留 + 失联会话；保留其它活跃会话
//! - `{ op: "touch", session }` → 刷新会话心跳
//!
//! 截图协作流程：UI 先取 token → 调宿主 `screenshot.start()` → 以 `since=token` 长轮询 grab；
//! macOS 截图原语会阻塞到完成，Windows 唤起即返回，所以 Windows 端由 UI 分多次短轮询直到新图出现或超时。

use std::path::PathBuf;

use launcher_plugin_ocr::{
    backend, clean_temp_files, cleanup_temp_files, err, error_response, load_image_file,
    new_temp_png_path, session_from_args, touch_session, OcrError, TempCleanupMode, ERR_BAD_ARGS,
};
use launcher_plugin_sdk::{json, Context, Level, Result, Value};
use serde_json::Map;

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();
    let op = args.get("op").and_then(Value::as_str).unwrap_or("token");
    if matches!(op, "token" | "grab") && !ctx.has_capability("clipboard.read") {
        return ctx.done(error_response(&err("CAPABILITY_DENIED", "未授予剪贴板读取权限")));
    }
    let outcome = match op {
        "token" => op_token(),
        "grab" => op_grab(ctx, &args),
        "cleanup" => op_cleanup(ctx, &args, TempCleanupMode::Session),
        "sweep" => op_cleanup(ctx, &args, TempCleanupMode::Sweep),
        "clean" => op_clean(ctx, &args),
        "touch" => op_touch(ctx, &args),
        other => Err(err(
            ERR_BAD_ARGS,
            format!("未知操作：{other}（只支持 token / grab / cleanup / sweep / clean / touch）"),
        )),
    };
    match outcome {
        Ok(value) => {
            if op != "touch" {
                let _ = ctx.log(&format!("grab-clip: 完成 op={op}"), None, Level::Info);
            }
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

fn op_touch(ctx: &Context, args: &Value) -> std::result::Result<Value, OcrError> {
    let session = session_from_args(args)?;
    touch_session(ctx.data_path(), &session)?;
    Ok(json!({ "ok": true }))
}

fn op_grab(ctx: &Context, args: &Value) -> std::result::Result<Value, OcrError> {
    let session = session_from_args(args)?;
    let since = args.get("since").and_then(Value::as_u64);
    let wait_ms = args
        .get("waitMs")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(5_000);
    let data_path = ctx.data_path();
    let temp = new_temp_png_path(data_path, &session)?;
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

fn op_cleanup(
    ctx: &Context,
    args: &Value,
    mode: TempCleanupMode,
) -> std::result::Result<Value, OcrError> {
    let session = session_from_args(args)?;
    let keep = match args.get("keep").and_then(Value::as_str) {
        Some(raw) if !raw.trim().is_empty() => Some(PathBuf::from(raw)),
        _ => None,
    };
    if mode == TempCleanupMode::Sweep && keep.is_some() {
        return Err(err(ERR_BAD_ARGS, "sweep/clean 不支持 keep 参数"));
    }
    let report = cleanup_temp_files(ctx.data_path(), &session, keep.as_deref(), mode)?;
    Ok(json!({ "ok": true, "removed": report.removed, "failed": report.failed }))
}

fn op_clean(ctx: &Context, args: &Value) -> std::result::Result<Value, OcrError> {
    let session = session_from_args(args)?;
    if args.get("keep").is_some() {
        return Err(err(ERR_BAD_ARGS, "clean 不支持 keep 参数"));
    }
    let report = clean_temp_files(ctx.data_path(), &session)?;
    Ok(json!({ "ok": true, "removed": report.removed, "failed": report.failed }))
}
