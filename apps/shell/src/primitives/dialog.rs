//! 原生文件选择框（requirements §6.1 / §8.6）。
//!
//! 插件要「按路径读写文件」时，路径应当由用户在系统对话框里挑，而不是手敲。
//! 与截图一样，**执行必须放到独立线程**：面板会一直等到用户选完或取消，
//! 而 `ipc::Link` 的读循环是单线程串行的 —— 内联等待会把热键唤出、窗口控制等
//! 其它请求全部堵住。所以返回「完成信号」，由读循环之外的线程等它并应答
//! （见 `ipc::Outcome::Later`）。
//!
//! 线程里用的是 `blocking_pick_file`：它自己把面板调度回主线程再等结果，
//! 正适合「非主线程发起、UI 留在主线程」的这条路径。
//!
//! 面板必须**挂在启动台窗口下**（macOS 上是 sheet）：不设父窗口时 rfd 走
//! `runModal` 的 app-modal 循环，面板一开着启动台就跟着失焦被隐藏，之后所有
//! `window.show` 都排不进模态会话 —— 表现是「选完 / 取消都回不来，启动台再也打不开」。
//! 面板开着期间失焦隐藏也必须避让（见 `is_open` 的调用方）：sheet 抢走 key window
//! 是正常的，不代表用户离开了启动台。

use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

/// 打开中的原生面板数量（正常只会是 0 / 1）
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// 原生面板是否正开着：失焦隐藏与热键 toggle 都要避让
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed) > 0
}

struct OpenGuard;

impl OpenGuard {
    fn new() -> Self {
        OPEN.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

/// 弹出选择单个文件的原生面板。立刻返回完成信号（结果在 `Receiver` 里）。
pub fn pick_file(app: &AppHandle, params: &Value) -> Receiver<Result<Value, String>> {
    let (sender, receiver) = channel();
    let app = app.clone();
    let params = params.clone();
    std::thread::spawn(move || {
        let _ = sender.send(run(&app, &params));
    });
    receiver
}

/// 弹出保存文件的原生面板。立刻返回完成信号（结果在 `Receiver` 里）。
/// 本原语只负责「让用户挑一个目标路径」，**不写文件** —— 写盘仍由插件自己的脚本完成。
pub fn save_file(app: &AppHandle, params: &Value) -> Receiver<Result<Value, String>> {
    let (sender, receiver) = channel();
    let app = app.clone();
    let params = params.clone();
    std::thread::spawn(move || {
        let _ = sender.send(run_save(&app, &params));
    });
    receiver
}

fn run_save(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let _guard = OpenGuard::new();
    let title = params.get("title").and_then(Value::as_str).unwrap_or("保存文件");
    let mut dialog = app.dialog().file().set_title(title);

    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    if let Some(name) = params.get("fileName").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        dialog = dialog.set_file_name(name);
    }
    let extensions: Vec<String> = params
        .get("extensions")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if !extensions.is_empty() {
        let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
        dialog = dialog.add_filter("支持的类型", &refs).add_filter("所有文件", &["*"]);
    }
    if let Some(directory) = params.get("directory").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        dialog = dialog.set_directory(directory);
    }

    let picked = dialog.blocking_save_file();
    let path = picked
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().to_string());
    Ok(json!({ "ok": true, "path": path }))
}

fn run(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let _guard = OpenGuard::new();
    let title = params.get("title").and_then(Value::as_str).unwrap_or("选择文件");
    let mut dialog = app.dialog().file().set_title(title);

    // 挂到启动台窗口上（macOS = sheet）：面板不进入 app-modal 循环，主线程继续服务
    // `window.show/hide`；面板也会跟着窗口一起收放，不会留下「无主的模态面板」。
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }

    let extensions: Vec<String> = params
        .get("extensions")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if !extensions.is_empty() {
        let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
        // 有过滤条件时仍保留「所有文件」：像 KDBX 这种可以不带扩展名的库不能被挡在门外。
        dialog = dialog.add_filter("支持的类型", &refs).add_filter("所有文件", &["*"]);
    }
    if let Some(directory) = params.get("directory").and_then(Value::as_str).filter(|value| !value.is_empty()) {
        dialog = dialog.set_directory(directory);
    }

    let picked = if params.get("mode").and_then(Value::as_str) == Some("folder") {
        dialog.blocking_pick_folder()
    } else {
        dialog.blocking_pick_file()
    };
    let path = picked
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().to_string());
    Ok(json!({ "ok": true, "path": path }))
}
