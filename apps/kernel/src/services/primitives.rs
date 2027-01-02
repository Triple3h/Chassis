//! 系统原语（v1 `services/shell.ts`；requirements §6.1 / §8.6）。
//!
//! 壳只提供原语、不做业务；这里做**参数校验 + 审计**，再转发给壳。
//! 宿主内部调用（窗口控制等）不审计插件。

use std::sync::Arc;

use serde_json::{json, Value};

use crate::audit::AuditLog;
use crate::error::{KernelError, Result};
use crate::link::ShellLink;
use crate::services::audited;

/// 壳返回的截图结果 → 内核语义：取消为 `Ok(false)`，其余失败按明确错误码抛出。
fn map_screenshot_response(res: &Value) -> Result<bool> {
    if res.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(true);
    }
    match res.get("reason").and_then(Value::as_str) {
        None | Some("cancelled") => Ok(false),
        Some("timeout") => Err(KernelError::new("TIMEOUT", "等待系统截图完成超时")),
        Some("permission") => Err(KernelError::new("PERMISSION_DENIED", "没有屏幕录制权限，无法进行系统截图")),
        Some("busy") => Err(KernelError::new(
            "SCREENSHOT_BUSY",
            "已有系统交互或截图任务正在进行，请完成或取消后再试",
        )),
        Some("unsupported") => Err(KernelError::new("SCREENSHOT_FAILED", "当前平台不支持系统截图")),
        Some(_) => Err(KernelError::new("SCREENSHOT_FAILED", "系统截图工具调用失败")),
    }
}

const ALLOWED_URL_PROTOCOLS: [&str; 3] = ["http:", "https:", "mailto:"];

/// 交互式截图要等用户操作（拖选区 / 取消，可能几十秒）：链路超时给足。
/// 别用默认 3s —— 那会把「用户正在截图」判成失败，截图完成时内核早已放弃。
const SCREENSHOT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// 原生文件选择框同样会等用户操作（可能很久）：链路超时给足。
const DIALOG_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// 壳自身信息（版本 / 安装位置 / 能否自更新）：更新页进页面就问，别拖。
const SHELL_INFO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// 应用自更新：壳要跑候选包自检（`--hot-probe`）+ 写台账 + 交 helper，之后才退出重启 ——
/// 回执在退出**之前**发出，所以这里正常能收到；给足余量只是为了让慢机器上的自检不被误判成超时。
const SHELL_UPDATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppUsage {
    pub rss: i64,
    pub cpu_ms: i64,
}

/// `window.show` 的结果：前台选中文本 + 当前鼠标所在屏的宿主几何摘要（老壳 / 无壳时为 None）。
#[derive(Debug, Clone, Default)]
pub struct ShowOutcome {
    pub selection: Option<String>,
    pub host: Option<Value>,
}

/// 壳报回的**完整**窗口几何（位置 = 屏幕物理像素、尺寸 = 逻辑像素）；
/// 只认「四个数字都在」的形状 —— 缺一个就当问不到。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct WindowGeometry {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

impl WindowGeometry {
    fn parse(value: &Value) -> Option<Self> {
        let number = |key: &str| value.get(key).and_then(Value::as_f64).filter(|item| item.is_finite());
        Some(Self {
            x: number("x")?.round() as i64,
            y: number("y")?.round() as i64,
            width: number("width")?.round() as i64,
            height: number("height")?.round() as i64,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accelerator: Option<String>,
    pub fallback: bool,
}

pub struct Primitives {
    link: ShellLink,
    audit: Arc<AuditLog>,
}

impl Primitives {
    pub fn new(link: ShellLink, audit: Arc<AuditLog>) -> Self {
        Self { link, audit }
    }

    pub fn link(&self) -> &ShellLink {
        &self.link
    }

    // ── 插件侧（带审计 + 参数校验）──────────────────────────────

    pub async fn shell_open_url(&self, plugin_id: &str, url: &str) -> Result<()> {
        audited(&self.audit, plugin_id, "ui", "ctx.shell.openUrl", "shell.open", Some(json!({ "url": url })), async {
            assert_http_url(url)?;
            self.link.request("open.url", Some(json!({ "url": url }))).await?;
            Ok(())
        })
        .await
    }

    pub async fn shell_open_path(&self, plugin_id: &str, target: &str) -> Result<()> {
        audited(&self.audit, plugin_id, "ui", "ctx.shell.openPath", "shell.open", Some(json!({ "target": target })), async {
            assert_path(target)?;
            self.link.request("open.path", Some(json!({ "path": target }))).await?;
            Ok(())
        })
        .await
    }

    pub async fn shell_reveal(&self, plugin_id: &str, target: &str) -> Result<()> {
        audited(&self.audit, plugin_id, "ui", "ctx.shell.reveal", "shell.open", Some(json!({ "target": target })), async {
            assert_path(target)?;
            self.link.request("open.reveal", Some(json!({ "path": target }))).await?;
            Ok(())
        })
        .await
    }

    pub async fn clipboard_read_text(&self, plugin_id: &str, channel: &'static str) -> Result<String> {
        audited(&self.audit, plugin_id, channel, "ctx.clipboard.readText", "clipboard.read", None, async {
            let value = self.link.request("clipboard.readText", None).await?;
            Ok(match value {
                Value::String(text) => text,
                other => other.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
            })
        })
        .await
    }

    pub async fn clipboard_write_text(&self, plugin_id: &str, channel: &'static str, text: &str) -> Result<()> {
        audited(
            &self.audit,
            plugin_id,
            channel,
            "ctx.clipboard.writeText",
            "clipboard.write",
            Some(json!({ "text": text })),
            async {
                self.link.request("clipboard.writeText", Some(json!({ "text": text }))).await?;
                Ok(())
            },
        )
        .await
    }

    pub async fn notify_show(
        &self,
        plugin_id: &str,
        channel: &'static str,
        title: &str,
        body: &str,
        silent: bool,
    ) -> Result<bool> {
        let args = json!({ "title": title, "body": body, "silent": silent });
        audited(&self.audit, plugin_id, channel, "ctx.notify.show", "notify.show", Some(args.clone()), async {
            let res = self.link.request("notify.show", Some(args)).await?;
            Ok(res.get("ok").and_then(Value::as_bool) != Some(false))
        })
        .await
    }

    /// 区域截图 → 系统剪贴板。
    ///
    /// 截图是**系统调用，由壳执行**（architecture D18：内核不再直接 exec；macOS 壳跑
    /// `screencapture -i -c`、Windows 壳跑 `ms-screenclip:`、其余平台壳返回 `unsupported`）。
    /// 交互式截图会等用户完成 / 取消（可能几十秒），超时按 `SCREENSHOT_TIMEOUT` 给足。
    ///
    /// 返回语义（OCR-11）：
    /// - `Ok(true)`：成功截到图片并写入系统剪贴板；
    /// - `Ok(false)`：用户主动取消（壳返回 `reason: "cancelled"`）；
    /// - `Err(TIMEOUT)` / `Err(PERMISSION_DENIED)` / `Err(SCREENSHOT_BUSY)` / `Err(SCREENSHOT_FAILED)`：
    ///   分别表示超时、缺少屏幕录制权限、已有系统交互/截图任务冲突、系统截图调用失败。
    pub async fn screenshot_start(&self, plugin_id: &str) -> Result<bool> {
        audited(&self.audit, plugin_id, "ui", "ctx.screenshot.start", "screenshot", None, async {
            let res = match self.link.request_with_timeout("screenshot.start", None, SCREENSHOT_TIMEOUT).await {
                Ok(res) => res,
                Err(err) => {
                    crate::log_warn!("截图原语不可用（{}）：{}", err.code, err.message);
                    if err.code == "TIMEOUT" {
                        return Err(KernelError::new("TIMEOUT", "等待系统截图完成超时"));
                    }
                    return Err(KernelError::new("SCREENSHOT_FAILED", "无法调用系统截图工具"));
                }
            };
            map_screenshot_response(&res)
        })
        .await
    }

    /// 系统文件选择框：返回用户选中的绝对路径（`None` = 取消）。
    ///
    /// 路径由用户在原生面板里挑；这里**不读文件** —— 读写仍由插件自己的 script 完成。
    /// 壳未连接 / 老壳不支持时返回错误，插件据此退回「手填路径」。
    pub async fn dialog_pick_file(
        &self,
        plugin_id: &str,
        channel: &'static str,
        title: &str,
        extensions: &[String],
        directory: Option<&str>,
        mode: Option<&str>,
    ) -> Result<Option<String>> {
        let title = normalize_dialog_title(title);
        let extensions = normalize_extensions(extensions)?;
        let directory = directory.map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
        let mut args = json!({ "title": title, "extensions": extensions, "directory": directory });
        if let Some(mode) = mode {
            args["mode"] = json!(mode);
        }
        audited(&self.audit, plugin_id, channel, "ctx.dialog.pickFile", "dialog.pick", Some(args.clone()), async {
            let res = self.link.request_with_timeout("dialog.pickFile", Some(args), DIALOG_TIMEOUT).await?;
            if res.get("ok").and_then(Value::as_bool) == Some(false) {
                let reason = res.get("reason").and_then(Value::as_str).unwrap_or("文件选择框不可用");
                return Err(KernelError::new("DIALOG_FAILED", reason.to_string()));
            }
            Ok(res
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(str::to_string))
        })
        .await
    }

    /// 系统保存对话框：返回用户选择的目标绝对路径（`None` = 取消）。
    ///
    /// 与 `dialog_pick_file` 一样，这里**不写文件** —— 写盘仍由插件自己的 script 完成。
    /// `fileName` 只接受文件名（basename），不允许路径分隔符。
    pub async fn dialog_save_file(
        &self,
        plugin_id: &str,
        channel: &'static str,
        title: &str,
        file_name: &str,
        extensions: &[String],
        directory: Option<&str>,
    ) -> Result<Option<String>> {
        let title = normalize_save_title(title);
        let file_name = normalize_file_name(file_name)?;
        let extensions = normalize_extensions(extensions)?;
        let directory = directory.map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
        let args = json!({ "title": title, "fileName": file_name, "extensions": extensions, "directory": directory });
        audited(&self.audit, plugin_id, channel, "ctx.dialog.saveFile", "dialog.save", Some(args.clone()), async {
            let res = self.link.request_with_timeout("dialog.saveFile", Some(args), DIALOG_TIMEOUT).await?;
            if res.get("ok").and_then(Value::as_bool) == Some(false) {
                let reason = res.get("reason").and_then(Value::as_str).unwrap_or("保存对话框不可用");
                return Err(KernelError::new("DIALOG_FAILED", reason.to_string()));
            }
            Ok(res
                .get("path")
                .and_then(Value::as_str)
                .filter(|path| !path.is_empty())
                .map(str::to_string))
        })
        .await
    }

    /// 应用（壳）自更新：把候选安装目录交给壳（macOS `.app` / Windows 绿色版目录）—— 校验、备份、替换、重启全在壳侧
    /// （见 `apps/shell/src/update.rs`：helper 在壳完全退出后才动手）。
    ///
    /// `plugin_id` 只可能是 internal 插件：注入闸门（plugin-spec §3.4）让 `ctx.settings` 只对
    /// `internal-` 插件开放，而这条动作只能由视图层经 `pluginAction` 发起。
    pub async fn shell_apply_update(&self, plugin_id: &str, app_path: &str, expected: Option<&str>) -> Result<Value> {
        audited(&self.audit, plugin_id, "ui", "ctx.settings.applyShellUpdate", "shell.update", Some(json!({ "appPath": app_path })), async {
            assert_path(app_path)?;
            let res = self
                .link
                .request_with_timeout("shell.applyUpdate", Some(json!({ "appPath": app_path, "version": expected })), SHELL_UPDATE_TIMEOUT)
                .await?;
            if res.get("ok").and_then(Value::as_bool) == Some(false) {
                let reason = res.get("reason").and_then(Value::as_str).unwrap_or("壳拒绝了这次更新");
                return Err(KernelError::new("UPDATE_FAILED", reason.to_string()));
            }
            Ok(res)
        })
        .await
    }

    // ── 宿主内部（UI / 内核自己调用，不审计插件）────────────────

    /// 显示窗口，返回壳在**上屏之前**读到的前台选中文本与当前屏宿主几何摘要。
    pub async fn show_window(&self, focus: bool) -> Result<ShowOutcome> {
        let res = self.link.request("window.show", Some(json!({ "focus": focus }))).await?;
        let selection = res.get("selection").and_then(Value::as_str).unwrap_or_default();
        let host = res.get("host").filter(|v| v.is_object()).cloned();
        Ok(ShowOutcome { selection: (!selection.is_empty()).then(|| selection.to_string()), host })
    }

    pub async fn hide_window(&self) -> Result<()> {
        self.link.request("window.hide", None).await?;
        Ok(())
    }

    /// 无边框窗口：UI 在拖拽区 mousedown 时调用（系统接管后续移动）。
    pub async fn start_dragging(&self) -> Result<()> {
        self.link.request("window.startDragging", None).await?;
        Ok(())
    }

    pub async fn start_resize_dragging(&self, direction: &str) -> Result<()> {
        self.link.request("window.startResizeDragging", Some(json!({ "direction": direction }))).await?;
        Ok(())
    }

    /// 窗口当前是否可见。**问不到就返回 `None`，绝不退化成 `false`**
    /// （「壳没连上」与「窗口被藏起来了」是两件事）。
    pub async fn is_visible(&self) -> Option<bool> {
        if !self.link.is_connected() {
            return None;
        }
        match self.link.request("window.isVisible", None).await {
            Ok(value) => Some(value.as_bool().unwrap_or(false)),
            Err(_) => None,
        }
    }

    pub async fn set_height(&self, height: f64, detent: Option<&str>, reposition: bool) -> Result<Value> {
        let mut params = serde_json::Map::new();
        params.insert("height".to_string(), json!(height));
        if let Some(detent) = detent {
            params.insert("detent".to_string(), json!(detent));
        }
        if reposition {
            params.insert("reposition".to_string(), json!(true));
        }
        self.link.request("window.setHeight", Some(Value::Object(params))).await
    }

    /// 折叠态无壳：关掉系统窗口投影（透明的 720×64 窗口若保留投影，会沿矩形画出黑边）。
    pub async fn set_shadow(&self, enabled: bool) -> Result<()> {
        self.link.request("window.setShadow", Some(json!({ "enabled": enabled }))).await?;
        Ok(())
    }

    /// 窗口原生玻璃表面（macOS Liquid Glass / Vibrancy；无壳或非 macOS 返回 `supported: false`）。
    pub async fn set_surface(&self, payload: Value) -> Value {
        if !self.link.is_connected() {
            return json!({ "supported": false, "mode": "none" });
        }
        match self.link.request("window.setSurface", Some(payload)).await {
            Ok(value) => value,
            Err(_) => json!({ "supported": false, "mode": "none" }),
        }
    }

    /// 折叠态固定 64px：关掉原生缩放（边缘不再出现「调整大小」光标）；展开态 / 插件页恢复。
    pub async fn set_resizable(&self, enabled: bool) -> Result<()> {
        self.link.request("window.setResizable", Some(json!({ "enabled": enabled }))).await?;
        Ok(())
    }

    /// 当前窗口几何及当前屏宿主几何摘要。
    /// **问不到就返回 `(None, None)`** —— 半份几何绝不能拿去设窗口。
    pub async fn window_bounds_with_host(&self) -> (Option<WindowGeometry>, Option<Value>) {
        if !self.link.is_connected() {
            return (None, None);
        }
        let Ok(value) = self.link.request("window.bounds", None).await else {
            return (None, None);
        };
        let host = value.get("host").filter(|v| v.is_object()).cloned();
        (WindowGeometry::parse(&value), host)
    }

    /// 打开独立插件窗口（壳建**原生**窗口；URL 已由内核拼好）。
    /// `sid` 同时进窗口 label，关窗时壳据此回报内核；
    /// `size_hint` / `override_size` 交由壳复用同一套 Display-Aware 求解器。
    pub async fn detach_window(
        &self,
        sid: &str,
        url: &str,
        title: &str,
        width: f64,
        height: f64,
        size_hint: Option<Value>,
        override_size: Option<(i64, i64)>,
    ) -> Result<()> {
        let mut params = json!({ "sid": sid, "url": url, "title": title, "width": width, "height": height });
        if let Some(hint) = size_hint {
            params["sizeHint"] = hint;
        }
        if let Some((ov_w, ov_h)) = override_size {
            params["overrideSize"] = json!({ "width": ov_w, "height": ov_h });
        }
        self.link.request("window.detach", Some(params)).await?;
        Ok(())
    }

    /// 关掉某个会话对应的独立窗口（窗口不存在时壳按幂等处理）。
    pub async fn close_detached(&self, sid: &str) -> Result<()> {
        self.link.request("window.closeDetached", Some(json!({ "sid": sid }))).await?;
        Ok(())
    }

    /// 应用窗口几何或插件页 Center Gravity 原子展示。
    pub async fn set_bounds(&self, params: serde_json::Map<String, Value>) -> Result<Value> {
        if params.is_empty() {
            return Err(KernelError::bad_args("至少要给一对几何参数或 gravity / sizeHint"));
        }
        self.link.request("window.setBounds", Some(Value::Object(params))).await
    }

    /// 壳进程自身的占用（常驻内存 + 累计 CPU 毫秒）。
    /// 壳没连上 / 老版本壳不认 / 超时：一律 `None`，由调用方退化成「只报内核」。
    pub async fn app_usage(&self) -> Option<AppUsage> {
        if !self.link.is_connected() {
            return None;
        }
        // 800ms：串在 3s 一次的状态条请求里，别用默认 3s 超时拖住整次采样
        let res = self
            .link
            .request_with_timeout("app.usage", Some(json!({})), std::time::Duration::from_millis(800))
            .await
            .ok()?;
        if res.get("ok").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let rss = res.get("rss").and_then(Value::as_f64)?;
        let cpu_ms = res.get("cpuMs").and_then(Value::as_f64)?;
        if !rss.is_finite() || !cpu_ms.is_finite() || rss <= 0.0 {
            return None;
        }
        Some(AppUsage { rss: rss as i64, cpu_ms: cpu_ms as i64 })
    }

    /// 壳自身信息（`app.info` 原语）：壳版本 / 安装位置 / 能否自更新。
    ///
    /// 壳未连接（或老版本壳不认这个字段）⇒ `None`：调用方显示「不可用」，
    /// **不要**拿内核版本凑一个数 —— 那会让更新页拿错版本去比对。
    pub async fn shell_info(&self) -> Option<Value> {
        if !self.link.is_connected() {
            return None;
        }
        self.link.request_with_timeout("app.info", None, SHELL_INFO_TIMEOUT).await.ok()
    }

    pub async fn register_hotkey(&self, accelerator: &str) -> HotkeyResult {
        match self.link.request("hotkey.register", Some(json!({ "accelerator": accelerator }))).await {
            Ok(res) => HotkeyResult {
                ok: res.get("ok").and_then(Value::as_bool) != Some(false),
                reason: res.get("reason").and_then(Value::as_str).map(str::to_string),
                accelerator: res.get("accelerator").and_then(Value::as_str).map(str::to_string),
                fallback: res.get("fallback").and_then(Value::as_bool).unwrap_or(false),
            },
            Err(err) => HotkeyResult { ok: false, reason: Some(err.message), accelerator: None, fallback: false },
        }
    }

    pub async fn set_autostart(&self, enabled: bool) -> Result<()> {
        self.link.request("app.setAutostart", Some(json!({ "enabled": enabled }))).await?;
        Ok(())
    }

    /// 订阅 / 取消订阅系统剪贴板变化（plugin-spec §8.1）。
    ///
    /// 壳不支持（非 Windows）时返回 `false` —— 这是**预期内的降级**，不是错误：
    /// 内核据此不订阅，插件则必须能在「从未收到事件」时仍然可用。
    pub async fn clipboard_watch(&self, enabled: bool) -> bool {
        match self.link.request("clipboard.watch", Some(json!({ "enabled": enabled }))).await {
            Ok(res) => res.get("ok").and_then(Value::as_bool).unwrap_or(false),
            Err(_) => false,
        }
    }

    pub async fn set_tray_menu(&self, items: Value) -> Result<()> {
        self.link.request("tray.setMenu", Some(json!({ "items": items }))).await?;
        Ok(())
    }

    pub async fn quit(&self) -> Result<()> {
        self.link.request("app.quit", None).await?;
        Ok(())
    }
}

fn normalize_dialog_title(title: &str) -> String {
    normalize_title(title, "选择文件")
}

fn normalize_save_title(title: &str) -> String {
    normalize_title(title, "保存文件")
}

fn normalize_title(title: &str, fallback: &str) -> String {
    let trimmed: String = title.trim().chars().take(120).collect();
    if trimmed.is_empty() { fallback.to_string() } else { trimmed }
}

/// 保存对话框的默认文件名：只接受 basename（不允许任何路径分隔符）。
fn normalize_file_name(name: &str) -> Result<Option<String>> {
    let trimmed: String = name.trim().chars().take(120).collect();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.contains(['/', '\\', ':', '\0']) || trimmed == "." || trimmed == ".." {
        return Err(KernelError::bad_args("文件名只能是文件名（不能带路径分隔符）".to_string()));
    }
    Ok(Some(trimmed))
}

/// 扩展名只是**展示过滤**（不是安全边界）：允许 1-16 位字母数字、可带前导点、大小写归一。
fn normalize_extensions(extensions: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for raw in extensions.iter().take(16) {
        let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
        if ext.is_empty() {
            continue;
        }
        let valid = (1..=16).contains(&ext.len()) && ext.bytes().all(|byte| byte.is_ascii_alphanumeric());
        if !valid {
            return Err(KernelError::bad_args(format!("非法扩展名：{raw}（只允许字母数字，1-16 位，不带点）")));
        }
        if !out.contains(&ext) {
            out.push(ext);
        }
    }
    Ok(out)
}

pub fn assert_http_url(url: &str) -> Result<()> {
    let lower = url.to_lowercase();
    let Some((scheme, _rest)) = lower.split_once(':') else {
        return Err(KernelError::bad_args(format!("非法 URL：{url}")));
    };
    if !ALLOWED_URL_PROTOCOLS.contains(&format!("{scheme}:").as_str()) {
        return Err(KernelError::bad_args(format!("只允许 http/https/mailto：{scheme}:")));
    }
    Ok(())
}

pub fn assert_path(target: &str) -> Result<()> {
    if target.trim().is_empty() {
        return Err(KernelError::bad_args("path 必须是非空字符串"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_guard_allows_only_http_https_mailto() {
        assert!(assert_http_url("https://example.com/a?b=1").is_ok());
        assert!(assert_http_url("http://127.0.0.1:8080").is_ok());
        assert!(assert_http_url("mailto:a@b.com").is_ok());
        assert_eq!(assert_http_url("file:///etc/passwd").unwrap_err().code, "BAD_ARGS");
        assert_eq!(assert_http_url("javascript:alert(1)").unwrap_err().code, "BAD_ARGS");
        assert_eq!(assert_http_url("not-a-url").unwrap_err().code, "BAD_ARGS");
    }

    #[test]
    fn path_guard_rejects_empty() {
        assert!(assert_path("/tmp/x").is_ok());
        assert_eq!(assert_path("   ").unwrap_err().code, "BAD_ARGS");
    }

    #[test]
    fn dialog_filters_are_sanitized() {
        assert_eq!(
            normalize_extensions(&["KDBX".into(), ".kdbx".into(), " kdb ".into(), "".into()]).unwrap(),
            vec!["kdbx".to_string(), "kdb".to_string()]
        );
        assert_eq!(normalize_extensions(&["../x".into()]).unwrap_err().code, "BAD_ARGS");
        assert_eq!(normalize_extensions(&["a b".into()]).unwrap_err().code, "BAD_ARGS");
        assert_eq!(normalize_dialog_title("  "), "选择文件");
        assert_eq!(normalize_dialog_title(" 选择密码库 "), "选择密码库");
        assert_eq!(normalize_save_title("  "), "保存文件");
    }

    #[test]
    fn save_file_name_is_basename_only() {
        assert_eq!(normalize_file_name("").unwrap(), None);
        assert_eq!(normalize_file_name("  ").unwrap(), None);
        assert_eq!(normalize_file_name(" 密码库.kdbx ").unwrap(), Some("密码库.kdbx".to_string()));
        for bad in ["a/b.kdbx", "a\\b.kdbx", "c:evil", ".", ".."] {
            assert_eq!(normalize_file_name(bad).unwrap_err().code, "BAD_ARGS", "{bad}");
        }
    }

    #[tokio::test]
    async fn visibility_usage_and_screenshot_when_disconnected() {
        let link = ShellLink::new(Arc::new(|_| {}));
        let primitives = Primitives::new(link, Arc::new(AuditLog::new(std::path::Path::new("/tmp/nowhere-primitives"))));
        assert_eq!(primitives.is_visible().await, None, "壳未连接必须返回 None 而不是 false");
        assert!(primitives.app_usage().await.is_none());
        // 截图已下沉到壳（D18）：壳未连接属于系统调用失败，必须与「用户取消」区分，且绝不在内核自己 exec
        let shot = primitives.screenshot_start("test-plugin").await.unwrap_err();
        assert_eq!(shot.code, "SCREENSHOT_FAILED", "壳未连接不能伪装成用户取消");
        assert!(
            primitives.dialog_pick_file("test-plugin", "ui", "选库", &[], None, None).await.is_err(),
            "壳未连接时文件选择框返回错误（插件退回手填）"
        );
        assert!(
            primitives.dialog_save_file("test-plugin", "ui", "导出", "x.kdbx", &[], None).await.is_err(),
            "壳未连接时保存对话框同样报错（插件提示需要更新）"
        );
    }

    #[test]
    fn screenshot_response_distinguishes_cancel_timeout_permission_busy_and_failure() {
        assert_eq!(map_screenshot_response(&json!({ "ok": true })).unwrap(), true);
        assert_eq!(map_screenshot_response(&json!({ "ok": false, "reason": "cancelled" })).unwrap(), false, "取消 = Ok(false)");
        // 兼容旧壳：没有 reason 的 ok:false 沿用取消语义
        assert_eq!(map_screenshot_response(&json!({ "ok": false })).unwrap(), false);

        for (reason, expected) in [
            ("timeout", "TIMEOUT"),
            ("permission", "PERMISSION_DENIED"),
            ("busy", "SCREENSHOT_BUSY"),
            ("failed", "SCREENSHOT_FAILED"),
            ("unsupported", "SCREENSHOT_FAILED"),
            ("mystery", "SCREENSHOT_FAILED"),
        ] {
            let error = map_screenshot_response(&json!({ "ok": false, "reason": reason })).unwrap_err();
            assert_eq!(error.code, expected, "reason={reason}");
        }
    }
}
