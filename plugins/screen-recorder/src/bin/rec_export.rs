//! rec-export：视频预览缩略图探测 / 无损裁剪 / 导出动图 GIF。
//! macOS 走原生 `rec-engine`（AVAssetExportSession + AVAssetImageGenerator + ImageIO GIF）；
//! Windows 走本机已装的 ffmpeg。

use launcher_plugin_screen_recorder as rec;
use launcher_plugin_sdk::{json, Context, Level, Result};

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let options = match rec::ExportOptions::from_args(ctx.raw_args()) {
        Ok(opts) => opts,
        Err(error) => {
            return ctx.done(json!({ "ok": false, "code": "INVALID_ARGS", "error": error }));
        }
    };

    match rec::backend::export(&options, ctx.data_path()) {
        Ok(value) => {
            let ok = value.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let _ = ctx.log(
                &format!("rec-export: action={} ok={} input={}", options.action, ok, options.input_path),
                None,
                Level::Info,
            );
            ctx.done(value)
        }
        Err(error) => {
            let _ = ctx.log(&format!("rec-export 失败：{} {}", options.action, error), None, Level::Warn);
            ctx.done(json!({
                "ok": false,
                "code": "EXPORT_FAILED",
                "error": error,
            }))
        }
    }
}
