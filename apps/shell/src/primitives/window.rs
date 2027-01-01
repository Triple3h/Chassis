//! 窗口原语（requirements §6.1 / §6.2）：
//! 显隐、可见性、三态 Presentation Detents、双 Window Gravity（North / Center）、
//! 拖动/缩放、独立窗口，以及由壳统一裁决的 Display-Aware Window Geometry Policy。

use crate::ipc::Link;
use crate::logging::log;
use crate::primitives::geometry::{
    center_in_work_area, solve_host_detents, solve_host_frame, solve_plugin_frame, HostDetent,
    PluginSizeHint, SolvedFrame, WorkArea, COLLAPSED_HEIGHT, HARD_MIN_HOST_HEIGHT,
    HARD_MIN_PLUGIN_HEIGHT, HARD_MIN_WINDOW_WIDTH,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, Position, Size, WebviewWindow};
// `start_resize_dragging` 只长在 `Window` 上（`WebviewWindow` 没有），方向类型住在 tauri-runtime
use tauri_runtime::ResizeDirection;

/// 独立插件窗口的 label 前缀：`plugin-<sid>`。
pub const DETACHED_PREFIX: &str = "plugin-";

/// 唤出后的"防抖窗口"：这段时间内的失焦一律忽略。
/// 原因：窗口从隐藏变可见时会先收到一次 `Focused(false)`（此时 set_focus 还没生效），
/// 不加保护就会"按热键 → 窗口闪一下就消失"。
pub const SHOW_GRACE_MS: u64 = 600;

/// 壳自己发起的隐藏（热键 / 托盘 / ⌘W）**只报告、不落地**：真正的 `hide()` 由内核在
/// UI 回执「离场动画的最后一帧已经画出来了」之后发起（`window/hide`）。
/// 这里只排一个兜底：内核没起来 / 失联时没人会来回执，窗口不能永远赖着不走。
pub const HIDE_FALLBACK_MS: u64 = 800;

static LAST_SHOWN_MS: AtomicU64 = AtomicU64::new(0);
static HAS_FOCUSED: AtomicBool = AtomicBool::new(false);
/// 排队的隐藏计划落地时间（ms 时间戳；0 = 没有排队的隐藏）
static HIDE_AT_MS: AtomicU64 = AtomicU64::new(0);
/// 最近一次宿主搜索态的 Detent（`false` = Collapsed，`true` = Expanded）
static HOST_EXPANDED: AtomicBool = AtomicBool::new(false);
/// 最近一次活动屏幕的 Work Area（用于宿主连续展开帧保持同一基准屏）
static ACTIVE_WORK_AREA: Mutex<Option<WorkArea>> = Mutex::new(None);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// 每次 `window.show` 都会重置：进入新的防抖窗口，并清空"曾获得焦点"标记
pub fn mark_shown() {
    LAST_SHOWN_MS.store(now_ms(), Ordering::Relaxed);
    HAS_FOCUSED.store(false, Ordering::Relaxed);
}

pub fn mark_focused() {
    HAS_FOCUSED.store(true, Ordering::Relaxed);
}

pub fn in_show_grace() -> bool {
    let shown = LAST_SHOWN_MS.load(Ordering::Relaxed);
    shown > 0 && now_ms().saturating_sub(shown) < SHOW_GRACE_MS
}

pub fn has_focused_since_show() -> bool {
    HAS_FOCUSED.load(Ordering::Relaxed)
}

pub fn main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window("main").ok_or_else(|| "主窗口不存在".to_string())
}

fn work_area_from_monitor(monitor: &Monitor) -> WorkArea {
    let area = monitor.work_area();
    WorkArea::from_physical(
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
        monitor.scale_factor(),
    )
}

/// 窗口当前所在屏（拿不到时退回主屏）。
fn window_monitor(app: &AppHandle, window: &WebviewWindow) -> Option<Monitor> {
    window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
}

/// 鼠标所在屏（拿不到时退回主屏）。
fn cursor_monitor(app: &AppHandle) -> Option<Monitor> {
    let from_cursor = app
        .cursor_position()
        .ok()
        .and_then(|cursor| app.monitor_from_point(cursor.x, cursor.y).ok().flatten());
    from_cursor.or_else(|| app.primary_monitor().ok().flatten())
}

/// 在 macOS 上安全地在主线程执行闭包：
/// 若当前已在主线程（如热键 / 托盘回调）则直接内联执行，避免 `run_on_main_thread + recv` 死锁；
/// 否则派发到主线程并同步等待结果。
#[cfg(target_os = "macos")]
fn run_sync_on_main<T, F>(window: &WebviewWindow, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&WebviewWindow) -> T + Send + 'static,
{
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};

    let on_main = AnyClass::get(c"NSThread")
        .map(|cls| unsafe {
            let flag: Bool = msg_send![cls, isMainThread];
            flag.as_bool()
        })
        .unwrap_or(false);
    if on_main {
        return Ok(f(window));
    }

    let (tx, rx) = std::sync::mpsc::sync_channel::<T>(1);
    let win_handle = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(f(&win_handle));
        })
        .map_err(|err| err.to_string())?;
    rx.recv().map_err(|err| format!("等待主线程执行失败：{err}"))
}

/// macOS 原生查询鼠标所在屏（或窗口所在屏）的 `NSScreen.visibleFrame`（点单位 DIP）。
#[cfg(target_os = "macos")]
fn macos_work_area_on_main(window: &WebviewWindow, prefer_cursor: bool) -> Option<WorkArea> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_core_foundation::{CGFloat, CGPoint, CGRect};

    unsafe {
        let screen_cls = AnyClass::get(c"NSScreen")?;
        let screens: *mut AnyObject = msg_send![screen_cls, screens];
        if screens.is_null() {
            return None;
        }
        let count: usize = msg_send![screens, count];
        if count == 0 {
            return None;
        }
        let primary: *mut AnyObject = msg_send![screens, objectAtIndex: 0usize];
        if primary.is_null() {
            return None;
        }
        let primary_frame: CGRect = msg_send![primary, frame];
        let primary_h = primary_frame.size.height;

        let screen_containing = |pt: CGPoint| -> *mut AnyObject {
            for idx in 0..count {
                let candidate: *mut AnyObject = msg_send![screens, objectAtIndex: idx];
                if candidate.is_null() {
                    continue;
                }
                let frame: CGRect = msg_send![candidate, frame];
                let in_x = pt.x >= frame.origin.x && pt.x < frame.origin.x + frame.size.width;
                let in_y = pt.y >= frame.origin.y && pt.y < frame.origin.y + frame.size.height;
                if in_x && in_y {
                    return candidate;
                }
            }
            // 鼠标紧贴右/底边时允许闭区间兜底
            for idx in 0..count {
                let candidate: *mut AnyObject = msg_send![screens, objectAtIndex: idx];
                if candidate.is_null() {
                    continue;
                }
                let frame: CGRect = msg_send![candidate, frame];
                let in_x = pt.x >= frame.origin.x && pt.x <= frame.origin.x + frame.size.width;
                let in_y = pt.y >= frame.origin.y && pt.y <= frame.origin.y + frame.size.height;
                if in_x && in_y {
                    return candidate;
                }
            }
            std::ptr::null_mut()
        };

        let mut target: *mut AnyObject = std::ptr::null_mut();
        if prefer_cursor {
            if let Some(event_cls) = AnyClass::get(c"NSEvent") {
                let mouse: CGPoint = msg_send![event_cls, mouseLocation];
                target = screen_containing(mouse);
            }
        } else if let Ok(raw_win) = window.ns_window() {
            let ns_win = raw_win as *mut AnyObject;
            if !ns_win.is_null() {
                target = msg_send![ns_win, screen];
            }
        }
        if target.is_null() {
            target = primary;
        }

        let visible: CGRect = msg_send![target, visibleFrame];
        let scale: CGFloat = msg_send![target, backingScaleFactor];
        let top_pt = primary_h - (visible.origin.y + visible.size.height);
        let origin_x_px = (visible.origin.x * scale).round() as i32;
        let origin_y_px = (top_pt * scale).round() as i32;

        Some(WorkArea::from_logical_cocoa(
            origin_x_px,
            origin_y_px,
            visible.origin.x,
            visible.origin.y,
            visible.size.width,
            visible.size.height,
            scale,
        ))
    }
}

/// 获取当前鼠标所在屏的逻辑可用区（DIP Work Area）。
fn cursor_work_area(app: &AppHandle, window: Option<&WebviewWindow>) -> Option<WorkArea> {
    #[cfg(target_os = "macos")]
    {
        if let Some(win) = window {
            if let Ok(Some(area)) = run_sync_on_main(win, |w| macos_work_area_on_main(w, true)) {
                return Some(area);
            }
        }
    }
    let _ = window;
    cursor_monitor(app).map(|m| work_area_from_monitor(&m))
}

/// 获取窗口当前所在屏的逻辑可用区（拿不到时退回鼠标所在屏 / 主屏）。
fn window_work_area(app: &AppHandle, window: &WebviewWindow) -> Option<WorkArea> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(Some(area)) = run_sync_on_main(window, |w| macos_work_area_on_main(w, false)) {
            return Some(area);
        }
    }
    window_monitor(app, window)
        .or_else(|| cursor_monitor(app))
        .map(|m| work_area_from_monitor(&m))
}

fn fallback_work_area() -> WorkArea {
    WorkArea::from_physical(0, 0, 1440, 860, 1.0)
}

fn remember_active_work_area(work: WorkArea) {
    if let Ok(mut slot) = ACTIVE_WORK_AREA.lock() {
        *slot = Some(work);
    }
}

fn active_or_window_work_area(app: &AppHandle, window: &WebviewWindow) -> WorkArea {
    if let Some(area) = window_work_area(app, window) {
        remember_active_work_area(area);
        return area;
    }
    if let Ok(slot) = ACTIVE_WORK_AREA.lock() {
        if let Some(cached) = *slot {
            return cached;
        }
    }
    fallback_work_area()
}

/// 单次原子几何更新：同时落地尺寸 + 定位，并在同一时刻同步原生玻璃表面。
///
/// - **macOS**：在主线程单次调用 `-[NSWindow setFrame:display:YES animate:NO]`，
///   紧接同步执行 `surface::sync_bounds_on_main`（零中间帧、零偏心闪烁、零玻璃错位）；
/// - **Windows**：单次调用 `SetWindowPos(..., SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)`
///   并立即唤醒 DirectComposition 玻璃同步；
/// - **其余平台**：先缩容再定位并同步表面。
fn apply_frame_atomic(window: &WebviewWindow, work: &WorkArea, frame: SolvedFrame) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if let Some((cx, cy, cw, ch)) = work.to_cocoa_rect(frame) {
            return run_sync_on_main(window, move |win| {
                use objc2::msg_send;
                use objc2::runtime::{AnyObject, Bool};
                use objc2_core_foundation::{CGPoint, CGRect, CGSize};

                let raw = win.ns_window().map_err(|err| err.to_string())?;
                let ns_window = raw as *mut AnyObject;
                if ns_window.is_null() {
                    return Err("无法获取主窗口 NSWindow".to_string());
                }
                unsafe {
                    let content_rect = CGRect::new(CGPoint::new(cx, cy), CGSize::new(cw, ch));
                    let frame_rect: CGRect = msg_send![ns_window, frameRectForContentRect: content_rect];
                    let _: () = msg_send![ns_window, setFrame: frame_rect, display: Bool::YES, animate: Bool::NO];
                }
                crate::primitives::surface::sync_bounds_on_main(win);
                Ok(())
            })?;
        }
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        };
        if let Ok(raw) = window.hwnd() {
            if !raw.0.is_null() {
                let hwnd = HWND(raw.0);
                let (x, y) = work.to_physical_pos(frame.offset_x, frame.offset_y);
                let (w, h) = work.to_physical_size(frame.width, frame.height);
                unsafe {
                    SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)
                        .map_err(|err| err.to_string())?;
                }
                crate::primitives::surface::sync_bounds(window);
                return Ok(());
            }
        }
    }

    // 兜底路径：先按安全区 resize，再定位，最后同步表面
    let (x, y) = work.to_physical_pos(frame.offset_x, frame.offset_y);
    window
        .set_size(Size::Logical(LogicalSize::new(frame.width, frame.height)))
        .map_err(|err| err.to_string())?;
    window
        .set_position(Position::Physical(PhysicalPosition::new(x, y)))
        .map_err(|err| err.to_string())?;
    crate::primitives::surface::sync_bounds(window);
    Ok(())
}

/// 仅把独立原生窗口按 Center Gravity 居中于目标工作区（包含原生标题栏的外框尺寸）。
fn center_detached_on_work_area(window: &WebviewWindow, work: &WorkArea) {
    let scale = window.scale_factor().unwrap_or(work.scale).max(0.5);
    let (outer_w, outer_h) = match window.outer_size() {
        Ok(size) => (size.width as f64 / scale, size.height as f64 / scale),
        Err(_) => return,
    };
    let centered = center_in_work_area(work, outer_w, outer_h);
    let (x, y) = work.to_physical_pos(centered.offset_x, centered.offset_y);
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(x, y)));
}

/// 唤出前把宿主窗口按当前鼠标所在屏 Work Area + North Gravity 原子落位，返回当前屏宿主几何摘要。
fn place_on_show(app: &AppHandle, window: &WebviewWindow) -> Value {
    let work = cursor_work_area(app, Some(window)).unwrap_or_else(fallback_work_area);
    remember_active_work_area(work);

    let detent = if HOST_EXPANDED.load(Ordering::Relaxed) {
        HostDetent::Expanded
    } else {
        HostDetent::Collapsed
    };
    let current_height = if detent == HostDetent::Expanded {
        let scale = window.scale_factor().unwrap_or(work.scale).max(0.5);
        window.inner_size().ok().map(|s| s.height as f64 / scale)
    } else {
        None
    };

    let (frame, metrics) = solve_host_frame(&work, detent, current_height);
    if let Err(err) = apply_frame_atomic(window, &work, frame) {
        log(&format!("[window] place_on_show 原子落位失败：{err}"));
    }
    metrics.to_json()
}

pub fn show(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let focus = params.get("focus").and_then(|v| v.as_bool()).unwrap_or(true);
    mark_shown();
    // 唤出要把还排在队里的那次隐藏作废（热键连按不能被上一次隐藏偷走窗口）
    cancel_pending_hide();
    let host = place_on_show(app, &window);
    // 选中文本**必须在窗口上屏之前**读：窗口一显示，前台 App 就成了自己（见 selection.rs）
    let selection = crate::primitives::selection::read_for_show(app);
    crate::primitives::clipboard::suggest(&window);
    window.show().map_err(|err| err.to_string())?;
    crate::primitives::surface::on_visibility_changed(&window, true);
    let (w, h, scale) = match (window.inner_size(), window.scale_factor()) {
        (Ok(size), Ok(scale)) if scale > 0.0 => (
            size.width as f64 / scale,
            size.height as f64 / scale,
            scale,
        ),
        _ => (0.0, 0.0, 0.0),
    };
    log(&format!(
        "[window] show 实测窗口 {w:.1}x{h:.1} @{scale} scale，host={host}"
    ));
    if focus {
        let _ = window.set_focus();
        let _ = window.as_ref().set_focus();
        #[cfg(target_os = "macos")]
        {
            let window = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                let _ = window.set_focus();
                let _ = window.as_ref().set_focus();
                log(&format!(
                    "[window] focus 重试：window_is_focused={:?}",
                    window.is_focused()
                ));
            });
        }
        #[cfg(target_os = "macos")]
        {
            let _ = window.unminimize();
        }
    }
    Ok(json!({ "selection": selection, "host": host }))
}

/// 无边框窗口的「按住面板拖动」：UI 在拖拽区 mousedown 时调用，之后的移动交给系统。
pub fn start_dragging(app: &AppHandle) -> Result<Value, String> {
    let window = main_window(app)?;
    window.start_dragging().map_err(|err| err.to_string())?;
    Ok(json!(null))
}

/// 无边框窗口的四边 / 四角缩放（系统拖拽区不存在，把手由 UI 自己画）。
pub fn start_resize_dragging(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?.as_ref().window();
    let raw = params.get("direction").and_then(|v| v.as_str()).unwrap_or("");
    let direction = match raw {
        "north" => ResizeDirection::North,
        "south" => ResizeDirection::South,
        "east" => ResizeDirection::East,
        "west" => ResizeDirection::West,
        "northEast" => ResizeDirection::NorthEast,
        "northWest" => ResizeDirection::NorthWest,
        "southEast" => ResizeDirection::SouthEast,
        "southWest" => ResizeDirection::SouthWest,
        other => return Err(format!("未知缩放方向：{other}")),
    };
    window.start_resize_dragging(direction).map_err(|err| err.to_string())?;
    Ok(json!(null))
}

pub fn hide(app: &AppHandle) -> Result<Value, String> {
    if crate::primitives::interaction::is_active() {
        log("[window] hide 忽略（系统交互会话进行中）");
        return Ok(json!(null));
    }
    let window = main_window(app)?;
    window.hide().map_err(|err| err.to_string())?;
    crate::primitives::surface::on_visibility_changed(&window, false);
    cancel_pending_hide();
    Ok(json!(null))
}

/// 是否有排队的隐藏还没落地（窗口正在演离场）
pub fn has_pending_hide() -> bool {
    let at = HIDE_AT_MS.load(Ordering::Relaxed);
    at > 0 && at > now_ms()
}

/// 作废排队中的隐藏（重新唤出时用：热键连按不能被上一次隐藏偷走窗口）
pub fn cancel_pending_hide() {
    HIDE_AT_MS.store(0, Ordering::Relaxed);
}

/// 排一个「万一没人来回执」的兜底隐藏（`HIDE_FALLBACK_MS` 之后落地）。
pub fn arm_hide_fallback(app: &AppHandle) {
    let at = now_ms() + HIDE_FALLBACK_MS;
    HIDE_AT_MS.store(at, Ordering::Relaxed);
    let handle = app.clone();
    std::thread::spawn(move || {
        let now = now_ms();
        if at > now {
            std::thread::sleep(Duration::from_millis(at - now));
        }
        if HIDE_AT_MS.load(Ordering::Relaxed) != at {
            return;
        }
        HIDE_AT_MS.store(0, Ordering::Relaxed);
        log("[window] 隐藏兜底到点（没等到回执），直接落地");
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.hide();
            crate::primitives::surface::on_visibility_changed(&window, false);
        }
    });
}

/// 热键 / 托盘左键共用的显隐切换 —— **全仓库唯一的 toggle 入口**。
pub fn toggle(app: &AppHandle) {
    if crate::primitives::interaction::is_active() {
        log("[window] toggle 忽略（系统交互会话进行中）");
        return;
    }
    if has_pending_hide() {
        cancel_pending_hide();
        notify_toggled(app, true, None, None);
        log("[window] toggle → 取消排队中的隐藏");
        return;
    }
    let visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    if visible {
        notify_toggled(app, false, None, None);
        arm_hide_fallback(app);
    } else {
        show_and_report(app, true);
    }
    log(&format!("[window] toggle → visible={}", !visible));
}

/// 显示窗口 + 把结果（含选区与当前屏宿主几何）回报给内核。
pub fn show_and_report(app: &AppHandle, focus: bool) {
    let outcome = show(app, &json!({ "focus": focus })).ok();
    let selection = outcome
        .as_ref()
        .and_then(|value| value.get("selection").and_then(|v| v.as_str()).map(str::to_string));
    let host = outcome.and_then(|value| value.get("host").cloned());
    notify_toggled(app, true, selection, host);
}

/// 用户主动切换显隐后，把**结果**告诉内核（内核只广播状态，绝不能再 toggle 一次）。
pub fn notify_toggled(app: &AppHandle, visible: bool, selection: Option<String>, host: Option<Value>) {
    if let Some(link) = app.try_state::<Arc<Link>>() {
        let mut params = json!({ "visible": visible });
        if let Some(text) = selection {
            params["selection"] = json!(text);
        }
        if let Some(host_metrics) = host {
            params["host"] = host_metrics;
        }
        link.notify("window/toggled", params);
    }
}

pub fn is_visible(app: &AppHandle) -> Result<Value, String> {
    let window = main_window(app)?;
    Ok(json!(window.is_visible().unwrap_or(false)))
}

/// 当前窗口几何（位置 = 屏幕物理像素、尺寸 = 逻辑像素）及当前屏宿主几何摘要。
pub fn bounds(app: &AppHandle) -> Result<Value, String> {
    let window = main_window(app)?;
    let position = window.outer_position().map_err(|err| err.to_string())?;
    let size = window.inner_size().map_err(|err| err.to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let (width, height) = if scale > 0.0 {
        (size.width as f64 / scale, size.height as f64 / scale)
    } else {
        (size.width as f64, size.height as f64)
    };
    let work = active_or_window_work_area(app, &window);
    let host = solve_host_detents(&work).to_json();
    Ok(json!({
        "x": position.x,
        "y": position.y,
        "width": width.round(),
        "height": height.round(),
        "host": host,
    }))
}

fn parse_size_pair(raw: Option<&Value>) -> Option<(f64, f64)> {
    let obj = raw?.as_object()?;
    let w = obj.get("width").and_then(Value::as_f64).filter(|v| v.is_finite())?;
    let h = obj.get("height").and_then(Value::as_f64).filter(|v| v.is_finite())?;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some((w.round(), h.round()))
}

/// 应用窗口几何（requirements §6.1 `window.setBounds`）：
///
/// 两条路径统一由壳裁决：
/// 1. **插件页 Center Gravity 原子展示**（`gravity: "center"` 或提供 `sizeHint` / `overrideSize`）：
///    以当前鼠标所在屏 Work Area 求解 `defaultSize` 与 `effectiveSize`，
///    在单次原子更新中同步完成安全区缩容、工作区正中定位与原生玻璃表面同步；
/// 2. **直接几何应用**（兼容旧调用：给 `x/y` 或 `width/height`）：
///    按目标屏安全区夹取并同步原生玻璃表面。
pub fn set_bounds(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let number = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value.round())
    };

    let gravity = params.get("gravity").and_then(Value::as_str);
    let size_hint = params.get("sizeHint").and_then(PluginSizeHint::parse_value);
    let override_size = parse_size_pair(params.get("overrideSize"));
    let explicit_size = match (number("width"), number("height")) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some((w, h)),
        _ => None,
    };

    if gravity == Some("center") || size_hint.is_some() || override_size.is_some() {
        let fallback_hint = size_hint.or_else(|| {
            explicit_size.map(|(w, h)| PluginSizeHint {
                width: Some(w),
                height: Some(h),
                ..Default::default()
            })
        });
        let work = cursor_work_area(app, Some(&window)).unwrap_or_else(|| active_or_window_work_area(app, &window));
        remember_active_work_area(work);

        let solution = solve_plugin_frame(&work, fallback_hint.as_ref(), override_size, false);
        apply_frame_atomic(&window, &work, solution.frame)?;

        let (px_x, px_y) = work.to_physical_pos(solution.frame.offset_x, solution.frame.offset_y);
        log(&format!(
            "[window] set_bounds(center) 原子居中：{}x{} @({px_x},{px_y}) default={}x{}",
            solution.frame.width, solution.frame.height, solution.default_size.0, solution.default_size.1
        ));
        return Ok(json!({
            "x": px_x,
            "y": px_y,
            "width": solution.frame.width,
            "height": solution.frame.height,
            "defaultSize": { "width": solution.default_size.0, "height": solution.default_size.1 },
            "effectiveSize": { "width": solution.effective_size.0, "height": solution.effective_size.1 },
        }));
    }

    // 兼容路径：显式给 x/y 与/或 width/height，按目标屏安全区约束后原子落地
    let position = match (number("x"), number("y")) {
        (Some(x), Some(y)) => Some((x as i32, y as i32)),
        _ => None,
    };
    let monitor_for_pos = position.and_then(|(x, y)| app.monitor_from_point(x as f64, y as f64).ok().flatten());
    let off_screen = position.is_some() && monitor_for_pos.is_none();

    let work = monitor_for_pos
        .as_ref()
        .map(work_area_from_monitor)
        .or_else(|| cursor_work_area(app, Some(&window)))
        .unwrap_or_else(|| active_or_window_work_area(app, &window));
    remember_active_work_area(work);

    let (safe_w, safe_h) = work.safe_size();
    let (mx, my) = work.safe_margins();
    let scale = window.scale_factor().unwrap_or(work.scale).max(0.5);
    let current_size = window
        .inner_size()
        .map(|s| ((s.width as f64 / scale).round(), (s.height as f64 / scale).round()))
        .unwrap_or((720.0, 560.0));
    let (w, h) = match explicit_size {
        Some((w, h)) => (w.min(safe_w).max(1.0).round(), h.min(safe_h).max(1.0).round()),
        None => (current_size.0.min(safe_w).max(1.0).round(), current_size.1.min(safe_h).max(1.0).round()),
    };

    let frame = match position {
        Some((px, py)) if !off_screen => {
            let rel_x = (px - work.origin_x_px) as f64 / work.scale;
            let rel_y = (py - work.origin_y_px) as f64 / work.scale;
            let clamped_x = rel_x.clamp(mx, (work.width - mx - w).max(mx)).round();
            let clamped_y = rel_y.clamp(my, (work.height - my - h).max(my)).round();
            SolvedFrame { offset_x: clamped_x, offset_y: clamped_y, width: w, height: h }
        }
        _ => center_in_work_area(&work, w, h),
    };

    apply_frame_atomic(&window, &work, frame)?;
    log(&format!("[window] set_bounds {params} → {}x{}", frame.width, frame.height));
    bounds(app)
}

/// 窗口系统投影开关：折叠态窗口层完全透明，系统投影会沿矩形画一圈黑边 ——
/// 与「无壳」冲突，所以折叠态关掉、展开态恢复。
pub fn set_shadow(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let enabled = params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "enabled 必填（布尔）".to_string())?;
    #[cfg(target_os = "macos")]
    {
        window.set_shadow(enabled).map_err(|err| err.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.set_shadow(false).map_err(|err| err.to_string())?;
        if enabled {
            log("[window] set_shadow(true) ignored on this platform（无边框透明窗口不启用系统投影）");
        }
    }
    log(&format!("[window] set_shadow {enabled}"));
    Ok(json!({ "enabled": enabled }))
}

/// 原生缩放开关：宿主搜索态关闭，插件页开放。程序化的几何更新不受影响。
pub fn set_resizable(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let enabled = params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "enabled 必填（布尔）".to_string())?;
    window.set_resizable(enabled).map_err(|err| err.to_string())?;
    log(&format!("[window] set_resizable {enabled}"));
    Ok(json!({ "enabled": enabled }))
}

/// 宿主搜索态高度调整（North Window Gravity + Constraint Adjustment）：
/// - 宽度取当前屏流体求解的 `host.width`（不再写死 720）；
/// - 折叠态与展开态共用同一条 `north_y`，展开后顶边零位移且绝不越过工作区安全下限；
/// - `reposition: true`（如从插件页返回宿主）时重读鼠标所在屏 Work Area 原子回到 North Gravity。
pub fn set_height(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let requested = params
        .get("height")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(COLLAPSED_HEIGHT)
        .max(HARD_MIN_HOST_HEIGHT);
    let detent_raw = params.get("detent").and_then(Value::as_str);
    let reposition = params.get("reposition").and_then(Value::as_bool).unwrap_or(false);
    let detent = HostDetent::parse(detent_raw, requested);
    HOST_EXPANDED.store(detent == HostDetent::Expanded, Ordering::Relaxed);

    let work = if reposition {
        let area = cursor_work_area(app, Some(&window))
            .unwrap_or_else(|| active_or_window_work_area(app, &window));
        remember_active_work_area(area);
        area
    } else {
        active_or_window_work_area(app, &window)
    };

    let (frame, metrics) = solve_host_frame(&work, detent, Some(requested));
    apply_frame_atomic(&window, &work, frame)?;
    log(&format!(
        "[window] set_height({detent:?}) → {}x{} (anchor_y={:.0}, max_h={:.0})",
        frame.width, frame.height, frame.offset_y, metrics.expanded_height
    ));
    Ok(json!({
        "height": frame.height,
        "width": frame.width,
        "host": metrics.to_json(),
    }))
}

fn native_theme(value: &str) -> Option<tauri::Theme> {
    match value {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

#[cfg(any(windows, test))]
fn detached_theme(url: &tauri::Url) -> Option<tauri::Theme> {
    url.query_pairs()
        .find(|(key, _)| key == "theme")
        .and_then(|(_, value)| native_theme(&value))
}

pub fn set_detached_theme(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let theme = params
        .get("theme")
        .and_then(Value::as_str)
        .and_then(native_theme)
        .ok_or_else(|| "theme 必须是 light 或 dark".to_string())?;
    #[cfg(windows)]
    for (label, window) in app.webview_windows() {
        if label.starts_with(DETACHED_PREFIX) {
            if let Err(err) = window.set_theme(Some(theme)) {
                log(&format!("[window] 独立窗口主题更新失败：{label} {err}"));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (app, theme);
    Ok(json!(null))
}

/// 打开独立插件窗口（requirements §3.1「独立窗口」）：
/// 复用同一套插件 Size Hint / override 求解器（额外扣除原生标题栏高度余量）并按 Center Gravity 居中于鼠标所在屏。
pub fn detach(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let sid = params
        .get("sid")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "sid 必填".to_string())?;
    let url = params.get("url").and_then(Value::as_str).ok_or_else(|| "url 必填".to_string())?;
    let title = params.get("title").and_then(Value::as_str).unwrap_or("Chassis");

    let label = format!("{DETACHED_PREFIX}{sid}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Ok(json!({ "label": label }));
    }

    let size_hint = params.get("sizeHint").and_then(PluginSizeHint::parse_value).or_else(|| {
        let w = params.get("width").and_then(Value::as_f64).filter(|v| v.is_finite());
        let h = params.get("height").and_then(Value::as_f64).filter(|v| v.is_finite());
        match (w, h) {
            (Some(w), Some(h)) => Some(PluginSizeHint {
                width: Some(w),
                height: Some(h),
                ..Default::default()
            }),
            _ => None,
        }
    });
    let override_size = parse_size_pair(params.get("overrideSize"));
    let main_ref = app.get_webview_window("main");
    let work = cursor_work_area(app, main_ref.as_ref()).unwrap_or_else(fallback_work_area);
    let solution = solve_plugin_frame(&work, size_hint.as_ref(), override_size, true);
    let (width, height) = solution.effective_size;

    let parsed: tauri::Url = url.parse().map_err(|err| format!("独立窗口 URL 非法：{err}"))?;
    #[cfg(windows)]
    let theme = detached_theme(&parsed);
    let builder = tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(parsed));
    #[cfg(windows)]
    let builder = builder.theme(theme);
    let window = builder
        .title(title)
        .inner_size(width, height)
        .min_inner_size(HARD_MIN_WINDOW_WIDTH, HARD_MIN_PLUGIN_HEIGHT)
        .resizable(true)
        .maximizable(true)
        .minimizable(true)
        .decorations(true)
        .transparent(false)
        .always_on_top(false)
        .skip_taskbar(false)
        .build()
        .map_err(|err| err.to_string())?;
    configure_webview_permissions(&window);
    center_detached_on_work_area(&window, &work);
    let _ = window.show();
    let _ = window.set_focus();
    log(&format!("[window] 独立窗口已打开：{label}（{width:.0}×{height:.0}）"));
    Ok(json!({ "label": label }))
}

/// Windows WebView2 权限桥：对本机 `127.0.0.1` / `localhost`
/// 发起的摄像头与剪贴板权限请求直接放行。
pub fn configure_webview_permissions(window: &WebviewWindow) {
    #[cfg(windows)]
    {
        let _ = window.with_webview(|webview| {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
                COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            };
            use webview2_com::{take_pwstr, PermissionRequestedEventHandler};
            use windows::core::PWSTR;

            unsafe {
                let Ok(core) = webview.controller().CoreWebView2() else {
                    return;
                };
                let mut token: i64 = 0;
                let _ = core.add_PermissionRequested(
                    &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                        args.PermissionKind(&mut kind)?;
                        if kind != COREWEBVIEW2_PERMISSION_KIND_CAMERA
                            && kind != COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ
                        {
                            return Ok(());
                        }
                        let mut raw_uri = PWSTR::null();
                        args.Uri(&mut raw_uri)?;
                        let uri = take_pwstr(raw_uri);
                        let is_local = uri.starts_with("http://127.0.0.1:")
                            || uri.starts_with("http://localhost:")
                            || uri.starts_with("https://127.0.0.1:")
                            || uri.starts_with("https://localhost:");
                        if is_local {
                            args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = window;
    }
}

/// 关掉某个会话的独立窗口（幂等：窗口不存在 = 已经关了）。
pub fn close_detached(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let sid = params.get("sid").and_then(Value::as_str).unwrap_or_default();
    let label = format!("{DETACHED_PREFIX}{sid}");
    if let Some(window) = app.get_webview_window(&label) {
        window.close().map_err(|err| err.to_string())?;
        log(&format!("[window] 独立窗口关闭：{label}"));
    }
    Ok(json!(null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_title_bar_uses_host_theme_only() {
        let theme = |query: &str| {
            let url = format!("http://127.0.0.1/?detached=1&{query}").parse().unwrap();
            detached_theme(&url)
        };
        assert_eq!(theme("view=page%3Ftheme%3Ddark&theme=light"), Some(tauri::Theme::Light));
        assert_eq!(theme("theme=dark"), Some(tauri::Theme::Dark));
        assert_eq!(theme("view=page%3Ftheme%3Ddark"), None);
        assert_eq!(theme("theme=system"), None);
    }
}
