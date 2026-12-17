//! 命令 `file-io`（script）：跨平台分块读写本地文件。
//!
//! 支持操作（args.op）：
//!   - `stat`         `{ path }` → 返回 `{ ok, path, name, size, mime }`
//!   - `read`         `{ path, offset?, length? }` → 返回 `{ ok, path, name, size, mime, offset, data }`
//!   - `write-begin`  `{ path }` → 返回 `{ ok, uploadId }`
//!   - `write-chunk`  `{ path, uploadId, data }` → 返回 `{ ok, written }`
//!   - `write-commit` `{ path, uploadId, size }` → 返回 `{ ok, path, name, size }`
//!   - `write-abort`  `{ path, uploadId }` → 返回 `{ ok }`

use base64::Engine as _;
use launcher_plugin_base64_tools::{
    read_chunk, stat_file, write_abort, write_begin, write_chunk, write_commit, OpError,
    READ_MAX_CHUNK,
};
use launcher_plugin_sdk::{json, Context, Level, Result, Value};

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args().clone();
    let op = args.get("op").and_then(Value::as_str).unwrap_or("");
    let Some(path) = args.get("path").and_then(Value::as_str) else {
        return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 path")));
    };

    ctx.log(&format!("file-io: op={op}"), None, Level::Debug)?;

    match op {
        "stat" => reply(
            ctx,
            stat_file(path).map(|meta| {
                json!({
                    "ok": true,
                    "path": meta.path,
                    "name": meta.name,
                    "size": meta.size,
                    "mime": meta.mime,
                })
            }),
        ),
        "read" => {
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
            let length = args
                .get("length")
                .and_then(Value::as_u64)
                .unwrap_or(READ_MAX_CHUNK);
            reply(
                ctx,
                read_chunk(path, offset, length).map(|(meta, bytes)| {
                    json!({
                        "ok": true,
                        "path": meta.path,
                        "name": meta.name,
                        "size": meta.size,
                        "mime": meta.mime,
                        "offset": offset,
                        "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                    })
                }),
            )
        }
        "write-begin" => reply(
            ctx,
            write_begin(path).map(|upload_id| json!({ "ok": true, "uploadId": upload_id })),
        ),
        "write-chunk" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            let data = args.get("data").and_then(Value::as_str).unwrap_or("");
            match base64::engine::general_purpose::STANDARD.decode(data) {
                Ok(bytes) => reply(
                    ctx,
                    write_chunk(path, upload_id, &bytes)
                        .map(|written| json!({ "ok": true, "written": written })),
                ),
                Err(err) => reply(
                    ctx,
                    Err(OpError::new("BAD_ARGS", format!("写入分块不是合法 Base64：{err}"))),
                ),
            }
        }
        "write-commit" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            let Some(size) = args.get("size").and_then(Value::as_u64) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 size")));
            };
            reply(
                ctx,
                write_commit(path, upload_id, size).map(|saved| {
                    json!({
                        "ok": true,
                        "path": saved.path,
                        "name": saved.name,
                        "size": saved.size,
                    })
                }),
            )
        }
        "write-abort" => {
            let Some(upload_id) = args.get("uploadId").and_then(Value::as_str) else {
                return reply(ctx, Err(OpError::new("BAD_ARGS", "缺少 uploadId")));
            };
            reply(ctx, write_abort(path, upload_id).map(|()| json!({ "ok": true })))
        }
        other => reply(ctx, Err(OpError::new("BAD_ARGS", format!("未知操作：{other}")))),
    }
}

fn reply(ctx: &Context, outcome: std::result::Result<Value, OpError>) -> Result<()> {
    match outcome {
        Ok(value) => ctx.done(value),
        Err(err) => {
            ctx.log(&format!("file-io: {} {}", err.code, err.message), None, Level::Warn)?;
            ctx.done(json!({ "ok": false, "code": err.code, "error": err.message }))
        }
    }
}
