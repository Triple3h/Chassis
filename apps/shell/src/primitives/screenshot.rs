//! 区域截图 → 系统剪贴板（requirements §6.1 / §8.6，architecture D18）。
//!
//! 截图是**系统调用**，在壳里执行（内核不再直接 exec：本原语就是 D18 说的「下沉」）。
//! 两个平台都交给系统完成截图交互，结果**直接进系统剪贴板** —— 调用方只拿到
//! `{ ok }`（有没有成功截到并放进剪贴板），既不需要也拿不到图像数据。
//!
//! **执行必须放到独立线程**：系统截图会一直等到用户完成或取消（可能几十秒），
//! 而 `ipc::Link` 的读循环是单线程串行的 —— 在这里内联等待会把内核的其它请求
//! （热键唤出、窗口控制…）全部堵住。所以返回的是「完成信号」，由读循环之外的
//! 线程等它并应答（见 `ipc::Outcome::Later`）。
//!
//! **系统交互会话**（OCR-03）：
//! - 截图前登记 `interaction::try_begin_exclusive()`（禁止并发截图，并让失焦隐藏 / 热键 toggle 让路）；
//! - 先隐藏启动台主窗口再唤起系统截图工具，避免把 OCR 界面自身截进画面；
//! - 截图完成 / 取消 / 超时 / 异常时由 RAII 守卫恢复窗口与焦点；整个过程不经过内核显隐状态机，
//!   所以 OCR 插件会话与识别上下文保持原样；
//! - Windows 的 `ms-screenclip:` 唤起即返回，这里等待「剪贴板出现新图片」或「覆盖层窗口关闭」，
//!   取消时不会让调用方误读上一张剪贴板图片。

use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver};
use tauri::{AppHandle, Manager};

use super::interaction;

/// 用户完成或取消系统截图的最长等待时间（毫秒）。
const INTERACTION_TIMEOUT_MS: u64 = 120_000;

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    /// 屏幕录制权限预检（不弹系统授权框，仅返回当前是否已有权限）
    fn CGPreflightScreenCaptureAccess() -> bool;
}

/// 触发区域截图。立刻返回完成信号（结果在 `Receiver` 里）。
pub fn start(app: &AppHandle, _params: &Value) -> Receiver<Result<Value, String>> {
    let (sender, receiver) = channel();
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = sender.send(run(&app));
    });
    receiver
}

/// 截图期间隐藏主窗口的 RAII 守卫：无论成功、取消、超时还是出错，Drop 都会恢复窗口与焦点。
struct CaptureWindowGuard {
    app: AppHandle,
    restore: bool,
}

impl CaptureWindowGuard {
    fn hide_for_capture(app: &AppHandle) -> Self {
        let mut restore = false;
        if let Some(window) = app.get_webview_window("main") {
            restore = window.is_visible().unwrap_or(false);
            if restore {
                let _ = window.hide();
            }
        }
        log_line(&format!("[screenshot] 截图前隐藏主窗口 restore={restore}"));
        Self { app: app.clone(), restore }
    }
}

impl Drop for CaptureWindowGuard {
    fn drop(&mut self) {
        if !self.restore {
            return;
        }
        if let Some(window) = self.app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
            let _ = window.as_ref().set_focus();
            log_line("[screenshot] 截图会话结束，恢复主窗口");
            // 与 window::show 同样的焦点补偿：窗口刚上屏时第一次 set_focus 可能被系统吞掉
            let app = self.app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(120));
                if let Some(window) = app.get_webview_window("main") {
                    if window.is_visible().unwrap_or(false) && !window.is_focused().unwrap_or(false) {
                        let _ = window.set_focus();
                        let _ = window.as_ref().set_focus();
                    }
                }
            });
        }
    }
}

fn log_line(message: &str) {
    crate::logging::log(message);
}

fn run(app: &AppHandle) -> Result<Value, String> {
    // 独占会话：已经开着文件选择框或另一轮截图时直接拒绝（不并发、不抢占）
    let Some(_interaction) = interaction::try_begin_exclusive() else {
        log_line("[screenshot] 忽略：已有系统交互会话进行中");
        return Ok(json!({ "ok": false, "reason": "busy" }));
    };
    // macOS 屏幕录制权限预检：被拒绝时不隐藏窗口、不唤起截图，返回明确原因
    #[cfg(target_os = "macos")]
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        log_line("[screenshot] 无屏幕录制权限");
        return Ok(json!({ "ok": false, "reason": "permission" }));
    }
    // 先隐藏启动台，再启动系统截图工具；守卫最后析构，确保恢复窗口时仍处于受保护会话内
    let _window_guard = CaptureWindowGuard::hide_for_capture(app);

    #[cfg(target_os = "macos")]
    {
        return run_macos();
    }
    #[cfg(windows)]
    {
        return run_windows();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Ok(json!({ "ok": false, "reason": "unsupported" }))
    }
}

#[cfg(target_os = "macos")]
fn run_macos() -> Result<Value, String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child = match Command::new("/usr/sbin/screencapture")
        .args(["-i", "-c"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            log_line(&format!("[screenshot] screencapture 启动失败：{err}"));
            return Ok(json!({ "ok": false, "reason": "failed", "detail": err.to_string() }));
        }
    };
    let deadline = Instant::now() + Duration::from_millis(INTERACTION_TIMEOUT_MS);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(json!({ "ok": true }));
                }
                return Ok(json!({ "ok": false, "reason": "cancelled" }));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    log_line("[screenshot] macOS 截图等待超时，已终止并恢复窗口");
                    return Ok(json!({ "ok": false, "reason": "timeout" }));
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                log_line(&format!("[screenshot] 等待 screencapture 失败：{err}"));
                return Ok(json!({ "ok": false, "reason": "failed", "detail": err.to_string() }));
            }
        }
    }
}

#[cfg(windows)]
fn run_windows() -> Result<Value, String> {
    use std::time::{Duration, Instant};

    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::DataExchange::{
        GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL};

    const CF_DIB: u32 = 8;
    const CF_DIBV5: u32 = 17;
    const OVERLAY_APPEAR_TIMEOUT: Duration = Duration::from_secs(5);
    const OVERLAY_CONFIRM_MS: u64 = 120;
    const OVERLAY_CLOSE_GRACE: Duration = Duration::from_millis(600);

    fn clipboard_has_new_image(initial_seq: u32) -> bool {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if seq == initial_seq {
            return false;
        }
        let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        let has_dib = unsafe { IsClipboardFormatAvailable(CF_DIBV5).is_ok() || IsClipboardFormatAvailable(CF_DIB).is_ok() };
        let has_png = png_format != 0 && unsafe { IsClipboardFormatAvailable(png_format).is_ok() };
        has_dib || has_png
    }

    fn window_pid(hwnd: HWND) -> Option<u32> {
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        (pid > 0).then_some(pid)
    }

    let initial_seq = unsafe { GetClipboardSequenceNumber() };
    let initial_foreground = unsafe { GetForegroundWindow() };
    let initial_pid = window_pid(initial_foreground);

    // Explorer 可能成功转交协议后返回非零状态。直接向系统请求打开固定的截图协议。
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: w!("ms-screenclip:"),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let launched = unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = ShellExecuteExW(&mut info);
        if initialized {
            CoUninitialize();
        }
        result
    };
    if let Err(error) = launched {
        log_line(&format!("[screenshot] 无法唤起系统截图工具：{error}"));
        return Ok(json!({ "ok": false, "reason": "failed" }));
    }

    let started = Instant::now();
    let deadline = started + Duration::from_millis(INTERACTION_TIMEOUT_MS);
    let mut candidate: Option<(HWND, Instant)> = None;
    let mut overlay: Option<HWND> = None;
    let mut overlay_closed_at: Option<Instant> = None;

    loop {
        if clipboard_has_new_image(initial_seq) {
            log_line("[screenshot] 检测到剪贴板新截图");
            return Ok(json!({ "ok": true }));
        }
        let now = Instant::now();
        if now >= deadline {
            log_line("[screenshot] Windows 截图等待超时");
            return Ok(json!({ "ok": false, "reason": "timeout" }));
        }
        let foreground = unsafe { GetForegroundWindow() };
        if let Some(overlay_hwnd) = overlay {
            if foreground != overlay_hwnd {
                // 覆盖层窗口已关闭：再给剪贴板写入留一小段宽限时间
                let closed_at = *overlay_closed_at.get_or_insert(now);
                if now.duration_since(closed_at) >= OVERLAY_CLOSE_GRACE {
                    log_line("[screenshot] 截图覆盖层已关闭且剪贴板未更新（取消）");
                    return Ok(json!({ "ok": false, "reason": "cancelled" }));
                }
            } else {
                overlay_closed_at = None;
            }
        } else {
            // 等待截图覆盖层成为前台窗口；持续 120ms 才算数，避免焦点抖动误判
            let is_new_foreground = !foreground.0.is_null()
                && foreground != initial_foreground
                && window_pid(foreground) != initial_pid;
            if is_new_foreground {
                match candidate {
                    Some((hwnd, since)) if hwnd == foreground => {
                        if now.duration_since(since).as_millis() >= OVERLAY_CONFIRM_MS as u128 {
                            overlay = Some(foreground);
                            log_line("[screenshot] 已检测到系统截图覆盖层");
                        }
                    }
                    _ => candidate = Some((foreground, now)),
                }
            } else {
                candidate = None;
            }
            if overlay.is_none() && started.elapsed() >= OVERLAY_APPEAR_TIMEOUT {
                log_line("[screenshot] 未检测到系统截图覆盖层（系统调用失败）");
                return Ok(json!({ "ok": false, "reason": "failed" }));
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}
