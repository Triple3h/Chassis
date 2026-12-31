//! 启动台 UI ↔ 内核的全部 HTTP 接口，以及**壳 → 内核**的通知处理
//! （v1 `apps/kernel/src/api.ts`；architecture §6.1）。
//!
//! 响应形状与 v1 逐字段一致：成功是各 handler 自己构造的 `{ ok: true, ... }`，
//! 失败由这里统一包成 `{ ok: false, error: { code, message } }`（`BAD_ARGS` → 400，其余 500）。

use std::path::Path;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, MethodRouter};
use axum::Json;
use axum::Router;
use serde_json::{json, Value};

use crate::bridge::BridgeCall;
use crate::config::{
    MAX_WINDOW_HEIGHT, MAX_WINDOW_POS, MAX_WINDOW_WIDTH, MIN_PLUGIN_WINDOW_HEIGHT, MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
};
use crate::contract::{ItemSnapshot, ResultItem};
use crate::error::KernelError;
use crate::events::names;
use crate::history::PinnedEntry;
use crate::hot::spec::HotSpec;
use crate::kernel::Kernel;
use crate::types::SessionCloseReason;

/// 热更新对路由的选择（来自 spec.routes.disabled）。
#[derive(Debug, Clone, Default)]
pub struct RoutePolicy {
    pub disabled: Vec<String>,
}

impl RoutePolicy {
    pub fn from_spec(spec: &HotSpec) -> Self {
        Self { disabled: spec.routes.disabled.clone() }
    }

    fn allows(&self, path: &str) -> bool {
        !self.disabled.iter().any(|item| item == path)
    }
}

/// 内置路由清单（**唯一源**）：路由装配、热更新的 `disabled` 校验与冲突检查都读它。
///
/// 每个新接口都必须登记在这里 —— 否则热更新既停不了它也检查不出路径冲突。
pub fn builtin_routes() -> Vec<(&'static str, MethodRouter<Arc<Kernel>>)> {
    vec![
        ("/api/health", get(health)),
        ("/api/bootstrap", get(bootstrap)),
        ("/api/search", post(search)),
        ("/api/exec", post(exec)),
        ("/api/invoke", post(invoke)),
        ("/api/history", get(history)),
        ("/api/history/remove", post(history_remove)),
        ("/api/history/clear", post(history_clear)),
        ("/api/pinned/toggle", post(pinned_toggle)),
        ("/api/pinned/reorder", post(pinned_reorder)),
        ("/api/config", get(config_get).post(config_patch)),
        ("/api/ui/theme", post(ui_theme)),
        ("/api/plugins", get(plugins_list)),
        ("/api/plugins/action", post(plugins_action)),
        ("/api/dev/register", post(dev_register)),
        ("/api/bridge", post(bridge)),
        ("/api/session/close", post(session_close)),
        ("/api/session/crashed", post(session_crashed)),
        ("/api/window/show", post(window_show)),
        ("/api/window/hide", post(window_hide)),
        ("/api/window/hidden", post(window_hidden)),
        ("/api/window/visible", get(window_visible)),
        ("/api/window/bounds", get(window_bounds)),
        ("/api/window/setBounds", post(window_set_bounds)),
        ("/api/window/detach", post(window_detach)),
        ("/api/window/closeDetached", post(window_close_detached)),
        ("/api/window/setHeight", post(window_set_height)),
        ("/api/window/shadow", post(window_set_shadow)),
        ("/api/window/surface", post(window_set_surface)),
        ("/api/window/resizable", post(window_set_resizable)),
        ("/api/window/startDrag", post(window_start_drag)),
        ("/api/window/startResize", post(window_start_resize)),
        ("/api/system/stats", get(system_stats)),
        ("/api/app/quit", post(app_quit)),
        ("/api/app/autostart", post(app_autostart)),
        ("/api/data/openDir", post(data_open_dir)),
        ("/api/audit", get(audit_get)),
        ("/api/audit/clear", post(audit_clear)),
        // ── 内核热更新（v0.1.0）──────────────────────────────────
        ("/api/hot/status", get(hot_status)),
        ("/api/hot/log", get(hot_log)),
        ("/api/hot/apply", post(hot_apply)),
        ("/api/hot/stage", post(hot_stage)),
        ("/api/hot/rollback", post(hot_rollback)),
        ("/api/hot/binary", post(hot_binary)),
        ("/api/hot/binary/rollback", post(hot_binary_rollback)),
        ("/api/hot/restart", post(hot_restart)),
    ]
}

/// 业务路由（state 由 `serve(...)` 提供；`infra_router` 负责 SSE / 静态 / 兜底）。
///
/// 热更新每次应用都会**重建**这棵树（含扩展路由与停用清单），装配到新的 generation。
pub fn router_with(policy: &RoutePolicy, spec: &HotSpec) -> Router<Arc<Kernel>> {
    let mut router = crate::hot::spec::extension_router::<Arc<Kernel>>(spec);
    for (path, method) in builtin_routes() {
        if !policy.allows(path) {
            continue;
        }
        router = router.route(path, method);
    }
    router
}

fn body_of(body: Option<Json<Value>>) -> Value {
    body.map(|Json(value)| value).unwrap_or_else(|| json!({}))
}

fn ok_json(payload: Value) -> Response {
    (StatusCode::OK, Json(payload)).into_response()
}

fn error_json(err: KernelError) -> Response {
    let status = match err.code {
        "BAD_ARGS" | "PROBE_FAILED" => StatusCode::BAD_REQUEST,
        "NO_PREVIOUS" | "SIGNED_BUNDLE" | "UPDATE_FAILED" | "UPDATE_CHECK_FAILED" | "ROLLED_BACK" => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "ok": false, "error": { "code": err.code, "message": err.message } }))).into_response()
}

fn required<'a>(value: Option<&'a str>, field: &str) -> Result<&'a str, KernelError> {
    match value {
        Some(text) if !text.is_empty() => Ok(text),
        _ => Err(KernelError::bad_args(format!("{field} 必填"))),
    }
}

fn clamp(value: f64, min: i64, max: i64) -> i64 {
    (value.round() as i64).clamp(min, max)
}

// ── 基础 ────────────────────────────────────────────────────────

async fn health(State(kernel): State<Arc<Kernel>>) -> Response {
    ok_json(json!({ "ok": true, "version": kernel.version(), "ui": kernel.ui_port() }))
}

async fn bootstrap(State(kernel): State<Arc<Kernel>>) -> Response {
    let config = kernel.config.get();
    ok_json(json!({
        "ok": true,
        "version": kernel.version(),
        "platform": platform_string(),
        "dataRoot": kernel.data_root(),
        "config": config,
        "theme": kernel.host_ui.theme(),
        "plugins": kernel.plugins.info(),
        "snapshot": kernel.snapshot(),
        "historyLimit": config.history_limit,
        "updateSummary": kernel.update_summary(),
    }))
}

async fn search(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let query = body.get("query").and_then(Value::as_str).unwrap_or_default().to_string();
    kernel.host_ui.set_query(&query);
    let result = kernel.search.search(&query).await;
    ok_json(json!({
        "ok": true,
        "token": result.token,
        "query": result.query,
        "groups": result.groups,
        "pending": result.pending,
    }))
}

async fn exec(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let plugin_id = match required(body.get("pluginId").and_then(Value::as_str), "pluginId") {
        Ok(value) => value.to_string(),
        Err(err) => return error_json(err),
    };
    let command = body.get("command").and_then(Value::as_str).unwrap_or_default().to_string();
    let args = body.get("args").cloned();

    if let Some(action) = body.get("action") {
        let result = kernel.run_action(action, (&plugin_id, &command)).await;
        return ok_json(json!({ "ok": true, "result": result }));
    }
    if let Some(item) = body.get("item") {
        let Ok(item) = serde_json::from_value::<ResultItem>(item.clone()) else {
            return error_json(KernelError::bad_args("item 字段不合法"));
        };
        let result = kernel
            .execute_item(&plugin_id, &item, args, if command.is_empty() { None } else { Some(&command) })
            .await;
        return ok_json(json!({ "ok": true, "result": result }));
    }
    let Some(command) = (if command.is_empty() { None } else { Some(command) }) else {
        return error_json(KernelError::bad_args("command 必填"));
    };
    let result = kernel.invoke(&format!("{plugin_id}:{command}"), args, "ui").await;
    ok_json(json!({ "ok": true, "result": result }))
}

async fn invoke(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(id) = required(body.get("id").and_then(Value::as_str), "id") else {
        return error_json(KernelError::bad_args("id 必填"));
    };
    let result = kernel.invoke(id, body.get("args").cloned(), "ui").await;
    ok_json(json!({ "ok": true, "result": result }))
}

// ── 历史 / 固定 ─────────────────────────────────────────────────

async fn history(State(kernel): State<Arc<Kernel>>) -> Response {
    ok_json(json!({
        "ok": true,
        "items": kernel.history.all_recent(),
        "pinned": kernel.history.pinned_list(),
        "limit": kernel.config.get().history_limit,
    }))
}

async fn history_remove(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(key) = required(body.get("key").and_then(Value::as_str), "key") else {
        return error_json(KernelError::bad_args("key 必填"));
    };
    kernel.history.remove(key);
    ok_json(json!({ "ok": true }))
}

async fn history_clear(State(kernel): State<Arc<Kernel>>) -> Response {
    kernel.history.clear_history();
    kernel.bus.emit(names::HISTORY_CHANGED, &json!({}));
    ok_json(json!({ "ok": true }))
}

async fn pinned_toggle(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(key) = required(body.get("key").and_then(Value::as_str), "key") else {
        return error_json(KernelError::bad_args("key 必填"));
    };

    if kernel.history.is_pinned(key) {
        kernel.history.unpin(key);
        kernel.bus.emit(names::PINNED_CHANGED, &json!({ "key": key, "pinned": false }));
        return ok_json(json!({ "ok": true, "pinned": false }));
    }

    let plugin_id = match required(body.get("pluginId").and_then(Value::as_str), "pluginId") {
        Ok(value) => value.to_string(),
        Err(err) => return error_json(err),
    };
    let command = match required(body.get("command").and_then(Value::as_str), "command") {
        Ok(value) => value.to_string(),
        Err(err) => return error_json(err),
    };
    let title = match required(body.get("title").and_then(Value::as_str), "title") {
        Ok(value) => value.to_string(),
        Err(err) => return error_json(err),
    };

    kernel.history.pin(PinnedEntry {
        key: key.to_string(),
        plugin_id,
        command,
        snapshot: ItemSnapshot {
            title,
            subtitle: body.get("subtitle").and_then(Value::as_str).map(str::to_string),
            icon: body.get("icon").and_then(Value::as_str).map(str::to_string),
            args: body.get("args").cloned(),
            action: body.get("action").cloned(),
        },
    });
    kernel.bus.emit(names::PINNED_CHANGED, &json!({ "key": key, "pinned": true }));
    ok_json(json!({ "ok": true, "pinned": true }))
}

async fn pinned_reorder(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Some(keys) = body.get("keys").and_then(Value::as_array) else {
        return error_json(KernelError::bad_args("keys 必须是数组"));
    };
    let keys: Vec<String> = keys.iter().filter_map(Value::as_str).map(str::to_string).collect();
    let list = kernel.history.reorder(&keys);
    kernel.bus.emit(names::PINNED_CHANGED, &json!({ "reordered": true }));
    ok_json(json!({ "ok": true, "pinned": list }))
}

// ── 配置 / UI ───────────────────────────────────────────────────

async fn config_get(State(kernel): State<Arc<Kernel>>) -> Response {
    ok_json(json!({ "ok": true, "config": kernel.config.get() }))
}

async fn config_patch(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    // 写入收口在 `Kernel::patch_config`（落盘 + 副作用 + 广播 `config/changed`），这里只转发
    let body = body_of(body);
    match kernel.patch_config(body).await {
        Ok(result) => {
            let mut payload = json!({ "ok": true });
            if let Value::Object(object) = result {
                for (key, value) in object {
                    payload[key] = value;
                }
            }
            ok_json(payload)
        }
        Err(err) => error_json(err),
    }
}

async fn ui_theme(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let theme = body.get("theme").and_then(Value::as_str).unwrap_or_default();
    if !matches!(theme, "light" | "dark") {
        return error_json(KernelError::bad_args("theme 必须是 light 或 dark"));
    }
    kernel.host_ui.set_theme(theme);
    let payload = json!({ "theme": theme, "accent": kernel.config.get().accent });
    kernel.bus.emit(names::UI_THEME, &payload);
    if kernel.link.is_connected() {
        // 旧壳没有此原语，仍允许插件内容切换主题。
        let _ = kernel.link.request("window.setDetachedTheme", Some(payload)).await;
    }
    ok_json(json!({ "ok": true }))
}

// ── 插件管理 ────────────────────────────────────────────────────

async fn plugins_list(State(kernel): State<Arc<Kernel>>) -> Response {
    ok_json(json!({ "ok": true, "plugins": kernel.plugins.info() }))
}

async fn plugins_action(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(action) = required(body.get("action").and_then(Value::as_str), "action") else {
        return error_json(KernelError::bad_args("action 必填"));
    };
    match kernel.plugin_action(action, &body).await {
        Ok(result) => ok_json(result),
        Err(err) => error_json(err),
    }
}

/// 开发模式：把 dev server 注册到运行中的内核（热更新免重启）。
async fn dev_register(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(id) = required(body.get("id").and_then(Value::as_str), "id") else {
        return error_json(KernelError::bad_args("id 必填"));
    };
    let Ok(dev_url) = required(body.get("devUrl").and_then(Value::as_str), "devUrl") else {
        return error_json(KernelError::bad_args("devUrl 必填"));
    };
    if !dev_url.is_empty() {
        // 允许空串 = 取消注册
    }
    let mut config = kernel.config.get();
    let mut dev_plugins = config.dev_plugins.clone();
    if dev_url.is_empty() {
        dev_plugins.remove(id);
    } else {
        dev_plugins.insert(id.to_string(), dev_url.to_string());
    }
    config.dev_plugins = dev_plugins;
    if let Err(err) = kernel.config.patch(&json!({ "devPlugins": config.dev_plugins })) {
        return error_json(KernelError::new("INTERNAL", err.to_string()));
    }
    if let Err(err) = kernel.plugins.reload_or_load(id).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

// ── 插件页桥 / 会话 ─────────────────────────────────────────────

async fn bridge(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(sid) = required(body.get("sid").and_then(Value::as_str), "sid") else {
        return error_json(KernelError::bad_args("sid 必填"));
    };
    let Ok(token) = required(body.get("token").and_then(Value::as_str), "token") else {
        return error_json(KernelError::bad_args("token 必填"));
    };
    let Ok(method) = required(body.get("method").and_then(Value::as_str), "method") else {
        return error_json(KernelError::bad_args("method 必填"));
    };
    let result = kernel
        .bridge
        .dispatch(BridgeCall {
            sid: sid.to_string(),
            token: token.to_string(),
            id: body.get("id").and_then(Value::as_i64).unwrap_or(0),
            method: method.to_string(),
            params: body.get("params").cloned(),
        })
        .await;
    ok_json(serde_json::to_value(result).unwrap_or(Value::Null))
}

async fn session_close(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(sid) = required(body.get("sid").and_then(Value::as_str), "sid") else {
        return error_json(KernelError::bad_args("sid 必填"));
    };
    let closed = kernel.sessions.close(sid, SessionCloseReason::Ui);
    ok_json(json!({ "ok": closed }))
}

async fn session_crashed(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(sid) = required(body.get("sid").and_then(Value::as_str), "sid") else {
        return error_json(KernelError::bad_args("sid 必填"));
    };
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("插件页崩溃").to_string();
    if let Some(session) = kernel.sessions.get(sid) {
        kernel.plugins.mark_crashed(&session.plugin_id, &reason);
    }
    ok_json(json!({ "ok": true }))
}

// ── 窗口 / 系统 ─────────────────────────────────────────────────

async fn window_show(State(kernel): State<Arc<Kernel>>) -> Response {
    if let Err(err) = kernel.show_window_animated(true).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

async fn window_hide(State(kernel): State<Arc<Kernel>>) -> Response {
    if let Err(err) = kernel.hide_window_animated().await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

/// UI 回执：离场动画的最后一帧**已经画出来了** → 现在可以真正隐藏了。
/// 带回来的 `opacity` 是**证据**（必须是 0），这里只记日志。
async fn window_hidden(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let opacity = body.get("opacity").map(|value| value.to_string()).unwrap_or_else(|| "-".to_string());
    let elapsed = body.get("elapsedMs").map(|value| value.to_string()).unwrap_or_else(|| "-".to_string());
    kernel.log("debug", &format!("[hide-ack] opacity={opacity} elapsed={elapsed}ms"));
    kernel.finish_window_hide().await;
    ok_json(json!({ "ok": true }))
}

async fn window_visible(State(kernel): State<Arc<Kernel>>) -> Response {
    let visible = kernel.primitives.is_visible().await;
    ok_json(json!({ "ok": true, "visible": visible }))
}

async fn window_set_height(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Some(height) = body.get("height").and_then(Value::as_f64) else {
        return error_json(KernelError::bad_args("height 必须是数字"));
    };
    if !height.is_finite() {
        return error_json(KernelError::bad_args("height 必须是数字"));
    }
    let detent = match body.get("detent") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_str() {
            Some(mode @ ("collapsed" | "expanded")) => Some(mode),
            _ => return error_json(KernelError::bad_args("detent 必须是 collapsed | expanded")),
        },
    };
    let reposition = body.get("reposition").and_then(Value::as_bool).unwrap_or(false);
    let clamped = clamp(height, MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT) as f64;
    match kernel.primitives.set_height(clamped, detent, reposition).await {
        Ok(res) => {
            let mut out = json!({ "ok": true });
            if let Some(h) = res.get("height").and_then(Value::as_f64) {
                out["height"] = json!(h);
            }
            if let Some(w) = res.get("width").and_then(Value::as_f64) {
                out["width"] = json!(w);
            }
            if let Some(host) = res.get("host").filter(|v| v.is_object()) {
                out["host"] = host.clone();
            }
            ok_json(out)
        }
        Err(err) => error_json(err),
    }
}

/// 窗口系统投影开关（折叠态无壳：关掉；展开态 / 插件页：打开）。
async fn window_set_shadow(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return error_json(KernelError::bad_args("enabled 必须是布尔"));
    };
    if let Err(err) = kernel.primitives.set_shadow(enabled).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true, "enabled": enabled }))
}

/// 窗口原生玻璃表面原语转发（macOS Liquid Glass / Vibrancy；无壳或不支持平台静默回落）。
async fn window_set_surface(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let result = kernel.primitives.set_surface(body).await;
    ok_json(json!({
        "ok": true,
        "supported": result.get("supported").and_then(Value::as_bool).unwrap_or(false),
        "mode": result.get("mode").and_then(Value::as_str).unwrap_or("none"),
    }))
}

/// 原生缩放开关（折叠态固定 64px：关掉，边缘不再出现「调整大小」光标）。
async fn window_set_resizable(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return error_json(KernelError::bad_args("enabled 必须是布尔"));
    };
    if let Err(err) = kernel.primitives.set_resizable(enabled).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true, "enabled": enabled }))
}

/// 当前窗口几何及当前屏宿主几何摘要。
async fn window_bounds(State(kernel): State<Arc<Kernel>>) -> Response {
    let (bounds, host) = kernel.primitives.window_bounds_with_host().await;
    let mut out = json!({ "ok": true, "bounds": bounds });
    if let Some(host) = host {
        out["host"] = host;
    }
    ok_json(out)
}

/// 把当前插件页移到独立窗口（原生标题栏，自由拖动 / 缩放）；会话不关，由独立窗口持有。
async fn window_detach(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(sid) = required(body.get("sid").and_then(Value::as_str), "sid") else {
        return error_json(KernelError::bad_args("sid 必填"));
    };
    match kernel.detach_session(sid).await {
        Ok(payload) => ok_json(payload),
        Err(err) => error_json(err),
    }
}

/// 关掉某个会话的独立窗口（插件停用 / 卸载 / 重载、插件页自行关闭时用；不存在 = 幂等成功）。
async fn window_close_detached(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(sid) = required(body.get("sid").and_then(Value::as_str), "sid") else {
        return error_json(KernelError::bad_args("sid 必填"));
    };
    if let Err(err) = kernel.primitives.close_detached(sid).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

/// 应用窗口几何或插件页 Center Gravity 原子展示：
/// - 兼容直接传 `x/y`、`width/height`（各自成对、入口钳制）；
/// - 支持 `gravity: 'center'` + `sizeHint` / `overrideSize`，由壳按当前鼠标所在屏 Work Area 原子缩容并居中。
async fn window_set_bounds(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let position = match numeric_pair(&body, "x", "y") {
        Ok(value) => value,
        Err(err) => return error_json(err),
    };
    let size = match numeric_pair(&body, "width", "height") {
        Ok(value) => value,
        Err(err) => return error_json(err),
    };
    let gravity = match body.get("gravity") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_str() {
            Some(g @ ("center" | "north")) => Some(g),
            _ => return error_json(KernelError::bad_args("gravity 必须是 center | north")),
        },
    };
    let size_hint = match body.get("sizeHint") {
        None | Some(Value::Null) => None,
        Some(raw) => match crate::manifest::validate_window_size(raw) {
            Ok(decl) => serde_json::to_value(decl).ok(),
            Err(issue) => return error_json(KernelError::bad_args(issue.message)),
        },
    };
    let override_size = match body.get("overrideSize") {
        None | Some(Value::Null) => None,
        Some(raw) => match numeric_pair(raw, "width", "height") {
            Ok(Some((w, h))) => Some((
                clamp(w, MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH),
                clamp(h, MIN_PLUGIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT),
            )),
            Ok(None) => None,
            Err(err) => return error_json(err),
        },
    };

    if position.is_none()
        && size.is_none()
        && gravity.is_none()
        && size_hint.is_none()
        && override_size.is_none()
    {
        return error_json(KernelError::bad_args("至少要给一对：x/y、width/height 或 gravity/sizeHint"));
    }

    let mut params = serde_json::Map::new();
    if let Some((x, y)) = position {
        params.insert("x".to_string(), json!((x.round() as i64).clamp(-MAX_WINDOW_POS, MAX_WINDOW_POS)));
        params.insert("y".to_string(), json!((y.round() as i64).clamp(-MAX_WINDOW_POS, MAX_WINDOW_POS)));
    }
    if let Some((width, height)) = size {
        params.insert("width".to_string(), json!(clamp(width, MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH)));
        params.insert("height".to_string(), json!(clamp(height, MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT)));
    }
    if let Some(gravity) = gravity {
        params.insert("gravity".to_string(), json!(gravity));
    }
    if let Some(hint) = size_hint {
        params.insert("sizeHint".to_string(), hint);
    }
    if let Some((w, h)) = override_size {
        params.insert("overrideSize".to_string(), json!({ "width": w, "height": h }));
    }

    match kernel.primitives.set_bounds(params).await {
        Ok(res) => {
            let mut out = json!({ "ok": true, "bounds": res });
            if let Some(default_size) = res.get("defaultSize").filter(|v| v.is_object()) {
                out["defaultSize"] = default_size.clone();
            }
            if let Some(effective_size) = res.get("effectiveSize").filter(|v| v.is_object()) {
                out["effectiveSize"] = effective_size.clone();
            }
            ok_json(out)
        }
        Err(err) => error_json(err),
    }
}

/// 取一对数字：都缺席 ⇒ `None`；只给一个 / 非数 ⇒ `BAD_ARGS`。
/// 半份几何一定会把窗口挪到诡异位置（比如只给 x 不给 y = 沿用旧的 y），宁可在入口拒绝。
fn numeric_pair(body: &Value, first: &str, second: &str) -> std::result::Result<Option<(f64, f64)>, KernelError> {
    let left = body.get(first).and_then(Value::as_f64);
    let right = body.get(second).and_then(Value::as_f64);
    match (left, right) {
        (None, None) if body.get(first).is_none() && body.get(second).is_none() => Ok(None),
        (Some(left), Some(right)) if left.is_finite() && right.is_finite() => Ok(Some((left, right))),
        _ => Err(KernelError::bad_args(format!("{first} / {second} 必须成对给出数字"))),
    }
}

async fn window_start_drag(State(kernel): State<Arc<Kernel>>) -> Response {
    if let Err(err) = kernel.primitives.start_dragging().await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

async fn window_start_resize(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let Ok(direction) = required(body.get("direction").and_then(Value::as_str), "direction") else {
        return error_json(KernelError::bad_args("direction 必填"));
    };
    if let Err(err) = kernel.primitives.start_resize_dragging(direction).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

async fn system_stats(State(kernel): State<Arc<Kernel>>) -> Response {
    let stats = kernel.stats.read().await;
    ok_json(json!({ "ok": true, "stats": stats }))
}

async fn app_quit(State(kernel): State<Arc<Kernel>>) -> Response {
    // 不 await：`quit()` 会停掉 UI 服务，之后再写响应就来不及了 —— 先让本次响应出去，再收尾
    let kernel = kernel.clone();
    // HTTP 请求由外部发起，只退出内核会被壳的崩溃监督重新拉起。
    tokio::spawn(async move { kernel.quit(true).await });
    ok_json(json!({ "ok": true }))
}

async fn app_autostart(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let enabled = body.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    if let Err(err) = kernel.primitives.set_autostart(enabled).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

async fn data_open_dir(State(kernel): State<Arc<Kernel>>) -> Response {
    let data_root = kernel.data_root();
    if let Err(err) = kernel.primitives.shell_open_path("kernel", &data_root).await {
        return error_json(err);
    }
    ok_json(json!({ "ok": true }))
}

// ── 审计 ────────────────────────────────────────────────────────

async fn audit_get(State(kernel): State<Arc<Kernel>>, query: axum::extract::Query<Value>) -> Response {
    let limit = query
        .0
        .get("limit")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(200);
    let records = kernel.audit.query(None, None, None, limit);
    ok_json(json!({ "ok": true, "records": records, "file": "" }))
}

async fn audit_clear(State(kernel): State<Arc<Kernel>>) -> Response {
    kernel.audit.clear();
    ok_json(json!({ "ok": true }))
}

// ── 内核热更新（v0.1.0，`GET/POST /api/hot/*`）──────────────────
//
// 设计对齐插件热更新的更新语义（plugin-spec §6.4）：两阶段 + 原子切换 + 回滚 + 日志。
// 内核零能力：spec / 二进制都由外部投递到本地路径（或直接放进请求体），内核不联网。

/// 从请求体取 spec：优先 `body.spec`（内联对象），其次 `body.path` / 默认 `candidate.json`。
fn load_spec(kernel: &Arc<Kernel>, body: &Value) -> Result<(HotSpec, String), KernelError> {
    if let Some(value) = body.get("spec") {
        let spec: HotSpec = serde_json::from_value(value.clone())
            .map_err(|err| KernelError::bad_args(format!("spec 解析失败：{err}")))?;
        return Ok((spec, "api:inline".to_string()));
    }
    let path = body
        .get("path")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| kernel.hot.dir().join(crate::hot::CANDIDATE_FILE).display().to_string());
    let spec: HotSpec = crate::util::fsx::read_json(Path::new(&path), None)
        .ok_or_else(|| KernelError::bad_args(format!("spec 文件不存在或不是合法 JSON：{path}")))?;
    Ok((spec, format!("api:file:{path}")))
}

async fn hot_status(State(kernel): State<Arc<Kernel>>) -> Response {
    ok_json(json!({ "ok": true, "hot": kernel.hot.status(&kernel.version()) }))
}

async fn hot_log(State(kernel): State<Arc<Kernel>>, query: axum::extract::Query<Value>) -> Response {
    let limit = query
        .0
        .get("limit")
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 1000);
    ok_json(json!({
        "ok": true,
        "entries": kernel.hot.log_tail(limit),
        "path": kernel.hot.log().path().display().to_string(),
    }))
}

/// 两阶段之一：只校验 + 落盘到 `candidate.json`（不生效）。
async fn hot_stage(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let (spec, source) = match load_spec(&kernel, &body) {
        Ok(value) => value,
        Err(err) => return error_json(err),
    };
    match kernel.hot.stage(&spec, &source) {
        Ok(()) => ok_json(json!({
            "ok": true,
            "staged": kernel.hot.dir().join(crate::hot::CANDIDATE_FILE).display().to_string(),
            "revision": spec.revision,
        })),
        Err(err) => error_json(err),
    }
}

/// 应用：校验 → 构建 → 自检 → 原子切换 → 复核（失败自动回滚，当前代不受影响）。
async fn hot_apply(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let (spec, source) = match load_spec(&kernel, &body) {
        Ok(value) => value,
        Err(err) => return error_json(err),
    };
    match kernel.hot.apply(spec, &source).await {
        Ok(outcome) => ok_json(json!({
            "ok": true,
            "result": outcome,
            "hot": kernel.hot.status(&kernel.version()),
        })),
        Err(err) => error_json(err),
    }
}

async fn hot_rollback(State(kernel): State<Arc<Kernel>>) -> Response {
    match kernel.hot.rollback("api").await {
        Ok(outcome) => ok_json(json!({
            "ok": true,
            "result": outcome,
            "hot": kernel.hot.status(&kernel.version()),
        })),
        Err(err) => error_json(err),
    }
}

/// 内核二进制热替换：`mode=stage`（校验+暂存）或 `mode=apply`（备份+原子替换+待重启）。
async fn hot_binary(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let body = body_of(body);
    let mode = body.get("mode").and_then(Value::as_str).unwrap_or("stage");
    let Some(source) = body.get("path").and_then(Value::as_str).map(str::to_string) else {
        return error_json(KernelError::bad_args("path 必填（候选内核二进制的本地路径）"));
    };
    let to_version = body.get("version").and_then(Value::as_str).unwrap_or_default().to_string();
    let dir = kernel.hot.dir().to_path_buf();

    let staged_result = crate::hot::binary::stage(&dir, Path::new(&source), &to_version);
    let (staged, report) = match staged_result {
        Ok(value) => value,
        Err(err) => {
            kernel.hot.log().append(json!({
                "type": "binary",
                "result": "rejected",
                "stage": "probe",
                "source": source,
                "detail": err.message,
            }));
            return error_json(err);
        }
    };

    if mode == "stage" {
        kernel.hot.log().append(json!({
            "type": "binary",
            "result": "staged",
            "source": source,
            "to": report.version,
            "path": staged.display().to_string(),
        }));
        return ok_json(json!({
            "ok": true,
            "mode": "stage",
            "staged": staged.display().to_string(),
            "probe": report,
        }));
    }

    // UI 与内核同包：显式 uiPath 优先；缺省按约定取「候选二进制同目录下的 ui/」
    // （更新包解压后的结构 = launcher-kernel + ui/，由分发侧保证，见 docs/kernel-hot-update.md）
    let ui_path = crate::hot::binary::peer_ui(
        body.get("uiPath").and_then(Value::as_str).map(Path::new),
        &staged,
    );

    let current_version = kernel.version();
    // 执行者按**壳自报的能力**定，而不是按平台猜（docs/architecture.md §11）：
    // 老壳不认识替换台账 ⇒ 退回内核自换（Windows 上会明确报错），绝不写一份没人执行的台账。
    let owner = crate::hot::binary::swap_owner_for(kernel.shell_can_swap().await);
    match crate::hot::binary::apply(&dir, &staged, &current_version, &report.version, ui_path.as_deref(), owner) {
        Ok(pending) => {
            kernel.hot.log().append(json!({
                "type": "binary",
                "result": "applied",
                "source": source,
                "from": pending.from_version,
                "to": pending.to_version,
                "backup": pending.backup,
                "pending": true,
                "swapOwner": pending.swap_owner,
            }));
            let restart = body.get("restart").and_then(Value::as_bool).unwrap_or(true);
            if restart {
                let kernel_for_restart = kernel.clone();
                tokio::spawn(async move { kernel_for_restart.hot_restart("binary-update").await });
            }
            let note = if pending.swap_owner == crate::hot::binary::SwapOwner::Shell {
                "内核只登记、不动文件：壳会在「内核已退出、尚未拉起」的窗口里完成替换；\
                 新版本若连续两次启动未就绪，会登记回滚由壳换回"
            } else {
                "内核会优雅重启（等在途请求排空）；新版本若连续两次启动未就绪，下一次启动自动回滚"
            };
            ok_json(json!({
                "ok": true,
                "mode": "apply",
                "pending": pending,
                "restartScheduled": restart,
                "note": note,
            }))
        }
        Err(err) => {
            kernel.hot.log().append(json!({
                "type": "binary",
                "result": "rejected",
                "stage": "apply",
                "source": source,
                "detail": err.message,
            }));
            error_json(err)
        }
    }
}

async fn hot_binary_rollback(State(kernel): State<Arc<Kernel>>) -> Response {
    let dir = kernel.hot.dir().to_path_buf();
    match crate::hot::binary::rollback(&dir) {
        Ok(Some(message)) => {
            kernel.hot.log().append(json!({ "type": "binary", "result": "rolled-back", "detail": message }));
            ok_json(json!({ "ok": true, "rolledBack": true, "detail": message }))
        }
        Ok(None) => ok_json(json!({ "ok": true, "rolledBack": false, "detail": "没有待验证的内核更新" })),
        Err(err) => error_json(err),
    }
}

/// 优雅重启内核（热更新收尾 / 手动）：排空在途请求 → 通知壳 → 退出，壳 `supervise` 拉起新二进制。
async fn hot_restart(State(kernel): State<Arc<Kernel>>, body: Option<Json<Value>>) -> Response {
    let reason = body_of(body).get("reason").and_then(Value::as_str).unwrap_or("manual").to_string();
    let kernel = kernel.clone();
    let reason_for_task = reason.clone();
    tokio::spawn(async move { kernel.hot_restart(&reason_for_task).await });
    ok_json(json!({ "ok": true, "restarting": true, "reason": reason }))
}

// ── 壳 → 内核（stdio JSON-RPC 通知 + 请求）──────────────────────

/// 注册壳侧调用的方法（v1 `api.ts` 末尾的 `kernel.link.handle(...)`）。
pub fn register_link_handlers(kernel: &Arc<Kernel>) {
    // 先取出 link 句柄：闭包里要 clone 内核，直接 `kernel.link.handle(...)` 会同时借用与移动
    let link = kernel.link.clone();

    // 显隐切换的**结果**（不是「按键」）：壳已经完成了显示/隐藏，内核只广播状态。
    // 这里绝不能自己 isVisible → hide/show 一遍 —— 那会让一次热键被 toggle 两遍。
    {
        let kernel = kernel.clone();
        link.handle("window/toggled", move |params| {
            let kernel = kernel.clone();
            Box::pin(async move {
                let visible = params.get("visible").and_then(Value::as_bool).unwrap_or(false);
                if visible {
                    // 重新唤出要把还排在队里的那次隐藏作废：热键连按不能被上一次隐藏偷走窗口
                    kernel.cancel_pending_hide().await;
                    // 壳在窗口上屏**之前**读到的前台选中文本（读不到自然跳过）
                    kernel.apply_selection(params.get("selection").and_then(Value::as_str));
                    // 显示晚一点广播：等窗口上屏 + webview 恢复绘制，否则入场动画会被吞
                    let host = params.get("host").filter(|v| v.is_object()).cloned();
                    kernel.emit_visible_animated(host).await;
                } else {
                    // 壳只报告「该隐藏了」这个意图：真正落地由内核在 UI 回执之后执行
                    // （广播 + 等回执 + 兜底都在 hide_window_animated 里）。这里刻意不等它 ——
                    // 否则热键连按时，显示那条通知会被上一次隐藏的回执拖住。
                    let kernel = kernel.clone();
                    tokio::spawn(async move {
                        let _ = kernel.hide_window_animated().await;
                    });
                }
                Ok(json!({ "ok": true }))
            })
        });
    }
    {
        let kernel = kernel.clone();
        link.handle("tray/menu", move |params| {
            let kernel = kernel.clone();
            Box::pin(async move {
                let id = params.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
                kernel.handle_tray_menu(&id).await;
                Ok(json!({ "ok": true }))
            })
        });
    }
    {
        let kernel = kernel.clone();
        link.handle("window/blurred", move |_| {
            let kernel = kernel.clone();
            Box::pin(async move {
                if !kernel.config.get().hide_on_blur {
                    return Ok(json!({ "ok": true }));
                }
                let _ = kernel.hide_window_animated().await;
                Ok(json!({ "ok": true }))
            })
        });
    }
    {
        // 独立窗口被用户关掉（原生红绿灯）：会话随窗口结束。
        // 幂等 —— 停用 / 卸载 / 重载已经关过会话时这里是空操作。
        let kernel = kernel.clone();
        link.handle("window/detachedClosed", move |params| {
            let sid = params.get("sid").and_then(Value::as_str).map(str::to_string);
            let kernel = kernel.clone();
            Box::pin(async move {
                if let Some(sid) = sid {
                    kernel.sessions.close(&sid, SessionCloseReason::Close);
                }
                Ok(json!({ "ok": true }))
            })
        });
    }
    {
        let kernel = kernel.clone();
        link.handle("kernel/ready", move |_| {
            let kernel = kernel.clone();
            Box::pin(async move {
                kernel.link.mark_connected();
                // 壳在 listen 之前就可能来问：必须显式给出 ready，并统一字段名为 uiPort
                if !kernel.is_ready() {
                    return Ok(json!({ "ok": false, "ready": false }));
                }
                Ok(json!({
                    "ok": true,
                    "ready": true,
                    "uiPort": kernel.ui_port(),
                    "version": kernel.version(),
                    "dataRoot": kernel.data_root(),
                }))
            })
        });
    }
    {
        // 剪贴板变化（plugin-spec §8.1）：壳只通报「变了」，内容由插件的 record 命令自己读。
        // 这里刻意**不等** record 的结果 —— 通知不该被插件的耗时拖住，慢插件自己超时。
        let kernel = kernel.clone();
        link.handle("clipboard/changed", move |params| {
            let kernel = kernel.clone();
            Box::pin(async move {
                kernel.on_clipboard_changed(&params).await;
                Ok(json!({ "ok": true }))
            })
        });
    }
    {
        let kernel = kernel.clone();
        link.handle("app/shutdown", move |_| {
            let kernel = kernel.clone();
            Box::pin(async move {
                // 壳发起的退出：不必回请壳（它自己正在退）
                kernel.quit(false).await;
                Ok(json!({ "ok": true }))
            })
        });
    }
}

fn platform_string() -> String {
    match std::env::consts::OS {
        "macos" => "darwin".to_string(),
        "windows" => "win32".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_rejects_empty_and_missing() {
        assert_eq!(required(None, "key").unwrap_err().code, "BAD_ARGS");
        assert_eq!(required(Some(""), "key").unwrap_err().code, "BAD_ARGS");
        assert_eq!(required(Some("x"), "key").unwrap(), "x");
    }

    #[test]
    fn clamp_rounds_and_bounds() {
        assert_eq!(clamp(500.4, 320, 640), 500);
        assert_eq!(clamp(100.0, 320, 640), 320);
        assert_eq!(clamp(900.0, 320, 640), 640);
        assert_eq!(clamp(600.6, 320, 640), 601);
    }

    #[test]
    fn body_of_defaults_to_empty_object() {
        assert_eq!(body_of(None), json!({}));
        assert_eq!(body_of(Some(Json(json!({ "a": 1 })))), json!({ "a": 1 }));
    }
}
