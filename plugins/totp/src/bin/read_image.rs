//! 命令 `read-image`（script）：本地图片扫描、分块读取（图片 / 备份）与分块原子导出写入。
//!
//! 兼容旧版调用：
//!   `{ listOnly: true, withinMinutes?: number, limit?: number }` → 只列候选（不带 base64）
//!   `{ path: '/Users/x/Desktop/截图.png' }`                      → 一次性读取小图（向后兼容）
//!
//! 分块协议（args.op，突破宿主 1 MB NDJSON 单行与 Windows 32 KB argv 限制）：
//!   `{ op: 'stat', path }`                                       → 校验并返回元信息
//!   `{ op: 'read', path, offset?, length? }`                     → 读取单个 512 KB 以内分块
//!   `{ op: 'write-begin', path }`                                → 开启原子写入会话，返回 uploadId
//!   `{ op: 'write-chunk', path, uploadId, data }`                → 追加 base64 分块
//!   `{ op: 'write-commit', path, uploadId, size }`               → 校验长度并原子落盘
//!   `{ op: 'write-abort', path, uploadId }`                      → 取消并清理临时文件

use base64::Engine as _;
use launcher_plugin_sdk::{json, Context, Level, Result, Value};
use launcher_plugin_totp::{
    default_scan_dirs, read_image_file, read_import_chunk, scan_recent_images, stat_import_file,
    write_abort, write_begin, write_chunk, write_commit, ScanOptions, READ_MAX_CHUNK,
};

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();

    if let Some(op) = args.get("op").and_then(Value::as_str) {
        return dispatch_op(ctx, op, &args);
    }

    let dirs = default_scan_dirs();
    let dirs_json: Vec<String> = dirs.iter().map(|dir| dir.to_string_lossy().to_string()).collect();

    if let Some(path) = args.get("path").and_then(Value::as_str) {
        return match read_image_file(path) {
            Ok(file) => {
                ctx.log(&format!("read-image: 读取指定文件 {}", file.path), None, Level::Info)?;
                ctx.done(json!({ "ok": true, "files": [file], "dirs": dirs_json }))
            }
            Err(message) => {
                ctx.log(&format!("read-image: 失败 {message}"), None, Level::Error)?;
                ctx.done(json!({ "ok": false, "files": [], "dirs": dirs_json, "error": message }))
            }
        };
    }

    let within = positive(args.get("withinMinutes")).unwrap_or(30).clamp(1, 24 * 60);
    let limit = positive(args.get("limit")).unwrap_or(8).clamp(1, 20) as usize;
    let candidates = scan_recent_images(&ScanOptions {
        within_minutes: Some(within),
        limit: Some(limit),
        dirs: Some(dirs),
        now: None,
    });
    ctx.log(&format!("read-image: 扫描最近截图 count={}", candidates.len()), None, Level::Info)?;

    if args.get("listOnly").and_then(Value::as_bool) == Some(true) {
        return ctx.done(json!({ "ok": true, "files": candidates, "dirs": dirs_json }));
    }
    if candidates.is_empty() {
        return ctx.done(json!({ "ok": true, "files": [], "dirs": dirs_json }));
    }
    match read_image_file(&candidates[0].path) {
        Ok(file) => ctx.done(json!({ "ok": true, "files": [file], "dirs": dirs_json })),
        Err(message) => {
            ctx.log(&format!("read-image: 失败 {message}"), None, Level::Error)?;
            ctx.done(json!({ "ok": false, "files": [], "dirs": dirs_json, "error": message }))
        }
    }
}

fn dispatch_op(ctx: &Context, op: &str, args: &Value) -> Result<()> {
    let Some(path) = args.get("path").and_then(Value::as_str) else {
        return ctx.done(json!({ "ok": false, "error": "缺少 path 参数" }));
    };

    match op {
        "stat" => match stat_import_file(path) {
            Ok(meta) => ctx.done(json!({
                "ok": true,
                "path": meta.path,
                "name": meta.name,
                "size": meta.size,
                "mtime": meta.mtime,
                "mime": meta.mime,
                "kind": meta.kind,
            })),
            Err(message) => {
                ctx.log(&format!("read-image[stat]: {message}"), None, Level::Warn)?;
                ctx.done(json!({ "ok": false, "error": message }))
            }
        },
        "read" => {
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
            let length = args.get("length").and_then(Value::as_u64).unwrap_or(READ_MAX_CHUNK);
            match read_import_chunk(path, offset, length) {
                Ok((meta, bytes)) => ctx.done(json!({
                    "ok": true,
                    "path": meta.path,
                    "name": meta.name,
                    "size": meta.size,
                    "mtime": meta.mtime,
                    "mime": meta.mime,
                    "kind": meta.kind,
                    "offset": offset,
                    "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                })),
                Err(message) => {
                    ctx.log(&format!("read-image[read]: {message}"), None, Level::Warn)?;
                    ctx.done(json!({ "ok": false, "error": message }))
                }
            }
        }
        "write-begin" => match write_begin(path) {
            Ok(upload_id) => ctx.done(json!({ "ok": true, "uploadId": upload_id })),
            Err(message) => {
                ctx.log(&format!("read-image[write-begin]: {message}"), None, Level::Warn)?;
                ctx.done(json!({ "ok": false, "error": message }))
            }
        },
        "write-chunk" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return ctx.done(json!({ "ok": false, "error": "缺少 uploadId" }));
            };
            let data = args.get("data").and_then(Value::as_str).unwrap_or("");
            match base64::engine::general_purpose::STANDARD.decode(data) {
                Ok(bytes) => match write_chunk(path, upload_id, &bytes) {
                    Ok(written) => ctx.done(json!({ "ok": true, "written": written })),
                    Err(message) => ctx.done(json!({ "ok": false, "error": message })),
                },
                Err(err) => ctx.done(json!({ "ok": false, "error": format!("写入分块不是合法 Base64：{err}") })),
            }
        }
        "write-commit" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return ctx.done(json!({ "ok": false, "error": "缺少 uploadId" }));
            };
            let Some(size) = args.get("size").and_then(Value::as_u64) else {
                return ctx.done(json!({ "ok": false, "error": "缺少 size" }));
            };
            match write_commit(path, upload_id, size) {
                Ok(saved) => {
                    ctx.log(&format!("read-image[write-commit]: 保存导出文件 {}", saved.path), None, Level::Info)?;
                    ctx.done(json!({ "ok": true, "path": saved.path, "name": saved.name, "size": saved.size }))
                }
                Err(message) => {
                    ctx.log(&format!("read-image[write-commit]: {message}"), None, Level::Warn)?;
                    ctx.done(json!({ "ok": false, "error": message }))
                }
            }
        }
        "write-abort" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return ctx.done(json!({ "ok": false, "error": "缺少 uploadId" }));
            };
            match write_abort(path, upload_id) {
                Ok(()) => ctx.done(json!({ "ok": true })),
                Err(message) => ctx.done(json!({ "ok": false, "error": message })),
            }
        }
        other => ctx.done(json!({ "ok": false, "error": format!("未知操作：{other}") })),
    }
}

fn positive(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_i64()?;
    (number != 0).then_some(number)
}
