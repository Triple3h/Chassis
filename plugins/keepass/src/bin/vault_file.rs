//! 命令 `vault-file`（script）：KDBX 文件的分块读写。
//!
//! 为什么分块：宿主把参数塞进 `--launcher-context` 的一个 argv 字符串里，
//! Windows 命令行上限 32767 字符、Linux 单参数 128KB —— 整库 base64 一次传会直接 spawn 失败。
//! 读取方向的限制则是 NDJSON 单行 1MB（见 lib.rs 顶部注释）。

use base64::Engine as _;
use launcher_plugin_keepass::{
    read_chunk, stat_vault, write_abort, write_begin, write_chunk, write_commit, Kind, OpError,
};
use launcher_plugin_sdk::{json, Context, Level, Result, Value};

fn kind_of(args: &Value) -> std::result::Result<Kind, OpError> {
    Kind::parse(args.get("kind").and_then(Value::as_str).unwrap_or(""))
}

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();
    let op = args.get("op").and_then(Value::as_str).unwrap_or("");
    let path = match args.get("path").and_then(Value::as_str) {
        Some(path) => path.to_string(),
        None => return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 path"))),
    };

    ctx.log(&format!("vault-file: op={op}"), None, Level::Debug)?;

    match op {
        "stat" => reply(
            ctx,
            stat_vault(&path).map(|meta| {
                json!({
                    "ok": true,
                    "path": meta.path,
                    "size": meta.size,
                    "mtimeMs": meta.mtime_ms,
                    "sha256": meta.sha256,
                })
            }),
        ),
        "read" => {
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
            let length = args.get("length").and_then(Value::as_u64).unwrap_or(0);
            let kind = match kind_of(&args) {
                Ok(kind) => kind,
                Err(err) => return reply(ctx, Err(err)),
            };
            reply(
                ctx,
                read_chunk(&path, offset, length, kind).map(|(meta, bytes)| {
                    json!({
                        "ok": true,
                        "path": meta.path,
                        "size": meta.size,
                        "mtimeMs": meta.mtime_ms,
                        "sha256": meta.sha256,
                        "offset": offset,
                        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                    })
                }),
            )
        }
        "write-begin" => {
            let expected = args.get("expectedSha256").and_then(Value::as_str).unwrap_or("");
            let create = args.get("create").and_then(Value::as_bool).unwrap_or(false);
            let overwrite = args.get("overwrite").and_then(Value::as_bool).unwrap_or(false);
            let kind = match kind_of(&args) {
                Ok(kind) => kind,
                Err(err) => return reply(ctx, Err(err)),
            };
            reply(
                ctx,
                write_begin(&path, expected, create, overwrite, kind).map(|(upload_id, current)| {
                    json!({ "ok": true, "uploadId": upload_id, "currentSha256": current })
                }),
            )
        }
        "write-chunk" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            let data = args.get("data").and_then(Value::as_str).unwrap_or("");
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|err| OpError::new("BAD_ARGS", format!("上传内容不是合法 base64：{err}")));
            match decoded {
                Ok(bytes) => reply(
                    ctx,
                    write_chunk(&path, upload_id, &bytes)
                        .map(|written| json!({ "ok": true, "written": written })),
                ),
                Err(err) => reply(ctx, Err(err)),
            }
        }
        "write-commit" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            let Some(size) = args.get("size").and_then(Value::as_u64) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 size")));
            };
            let kind = match kind_of(&args) {
                Ok(kind) => kind,
                Err(err) => return reply(ctx, Err(err)),
            };
            reply(
                ctx,
                write_commit(&path, upload_id, size, kind).map(|saved| {
                    json!({
                        "ok": true,
                        "path": saved.path,
                        "size": saved.size,
                        "mtimeMs": saved.mtime_ms,
                        "sha256": saved.sha256,
                        "backupPath": saved.backup_path,
                    })
                }),
            )
        }
        "write-abort" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            reply(ctx, write_abort(&path, upload_id).map(|()| json!({ "ok": true })))
        }
        other => reply(ctx, Err(OpError::new("BAD_ARGS", format!("未知操作：{other}")))),
    }
}

fn reply(ctx: &Context, outcome: std::result::Result<Value, OpError>) -> Result<()> {
    match outcome {
        Ok(value) => ctx.done(value),
        Err(err) => {
            ctx.log(&format!("vault-file: {} {}", err.code, err.message), None, Level::Warn)?;
            ctx.done(json!({ "ok": false, "code": err.code, "error": err.message }))
        }
    }
}
