//! 窗口原语（requirements §6.1 / §6.2）：显隐、可见性、高度、拖动/缩放，以及「居中于鼠标所在屏」。

use crate::ipc::Link;
use crate::logging::log;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, Position, Size, WebviewWindow};
// `start_resize_dragging` 只长在 `Window` 上（`WebviewWindow` 没有），方向类型住在 tauri-runtime
use tauri_runtime::ResizeDirection;

/// 内容自适应的宽度（`window.setHeight` 固定用它）与高度钳制
pub const DEFAULT_WIDTH: f64 = 720.0;
/// 折叠态只有一行搜索（64px），高度下限必须允许它；展开态的下限由 UI 自己保证
pub const MIN_HEIGHT: f64 = 64.0;
pub const MAX_HEIGHT: f64 = 640.0;

// 注：用户记忆几何（`window.setBounds`）的钳制在**内核**（`config.rs` 的
// MIN/MAX_WINDOW_* 与 MAX_WINDOW_POS）—— 壳只收到已经合法的值，不再自己夹一遍。

/// 唤出后的"防抖窗口"：这段时间内的失焦一律忽略。
/// 原因：窗口从隐藏变可见时会先收到一次 `Focused(false)`（此时 set_focus 还没生效），
/// 不加保护就会"按热键 → 窗口闪一下就消失"。
pub const SHOW_GRACE_MS: u64 = 600;

/// 壳自己发起的隐藏（热键 / 托盘 / ⌘W）**只报告、不落地**：真正的 `hide()` 由内核在
/// UI 回执「离场动画的最后一帧已经画出来了」之后发起（`window/hide`）。
///
/// 为什么壳不能自己定时落地：隐藏广播要穿过 壳 → 内核 → SSE → webview 才会变成 CSS 的起点，
/// 这段延迟不可控；任何固定时长都可能砍在淡出中途 —— 被砍掉的那一帧（半透明面板）
/// 会被 webview 留成「最后一帧」，下次唤出时合成器先亮它：用户看到「闪一下，像打开了两次」。
///
/// 这里只排一个兜底：内核没起来 / 失联时没人会来回执，窗口不能永远赖着不走。
pub const HIDE_FALLBACK_MS: u64 = 800;

static LAST_SHOWN_MS: AtomicU64 = AtomicU64::new(0);
static HAS_FOCUSED: AtomicBool = AtomicBool::new(false);
/// 排队的隐藏计划落地时间（ms 时间戳；0 = 没有排队的隐藏）
static HIDE_AT_MS: AtomicU64 = AtomicU64::new(0);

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

/// 窗口占工作区（扣掉任务栏 / Dock / 菜单栏）的最大比例：小屏 / 高缩放比下窗口不能顶满屏幕。
const MAX_WORK_AREA_RATIO: f64 = 0.94;

/// 该屏工作区能容纳的最大窗口尺寸（逻辑像素）。
fn max_logical_size(monitor: &Monitor) -> (f64, f64) {
    let area = monitor.work_area();
    let scale = monitor.scale_factor().max(0.5);
    (
        area.size.width as f64 / scale * MAX_WORK_AREA_RATIO,
        area.size.height as f64 / scale * MAX_WORK_AREA_RATIO,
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

/// 把窗口整个挪进某屏工作区（只平移、不改尺寸；窗口比工作区还大时贴左上角）。
fn shift_into_work_area(window: &WebviewWindow, monitor: &Monitor) {
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
    let area = monitor.work_area();
    let clamp_axis = |value: i32, len: u32, start: i32, span: u32| -> i32 {
        if len >= span {
            start
        } else {
            value.clamp(start, start + (span - len) as i32)
        }
    };
    let x = clamp_axis(pos.x, size.width, area.position.x, area.size.width);
    let y = clamp_axis(pos.y, size.height, area.position.y, area.size.height);
    if x != pos.x || y != pos.y {
        let _ = window.set_position(Position::Physical(PhysicalPosition::new(x, y)));
    }
}

/// 窗口超出该屏工作区时缩到放得下为止（逻辑像素；只缩不放）。
fn shrink_to_fit(window: &WebviewWindow, monitor: &Monitor) {
    let (max_w, max_h) = max_logical_size(monitor);
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let Ok(size) = window.inner_size() else { return };
    let (w, h) = (size.width as f64 / scale, size.height as f64 / scale);
    if w > max_w || h > max_h {
        let _ = window.set_size(Size::Logical(LogicalSize::new(w.min(max_w).round(), h.min(max_h).round())));
    }
}

/// 多屏：读鼠标坐标 → 选最近屏 → 该屏**工作区**居中。
/// 窗口比工作区大就先缩到放得下；高度只占一小部分时偏上（1/4 处更符合习惯），否则正中。
pub fn center_on_cursor_screen(app: &AppHandle, window: &WebviewWindow) {
    let Some(monitor) = cursor_monitor(app) else { return };
    shrink_to_fit(window, &monitor);
    let Ok(window_size) = window.outer_size() else { return };

    let area = monitor.work_area();
    let width = window_size.width as f64;
    let height = window_size.height as f64;
    let area_w = area.size.width as f64;
    let area_h = area.size.height as f64;

    let divisor = if height > area_h * 0.5 { 2.0 } else { 4.0 };
    let x = area.position.x as f64 + (area_w - width) / 2.0;
    let y = area.position.y as f64 + (area_h - height) / divisor;
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(x.round() as i32, y.round() as i32)));
    shift_into_work_area(window, &monitor);
}

/// 唤出前把窗口放到位（requirements §3.1「唤出表现」）。
///
/// 宿主搜索态固定在屏幕中间：**每次唤出都居中于鼠标所在屏**，不沿用上次的位置 ——
/// 插件页的位置由 UI 在进入插件页时用 `window.setBounds` 应用，不走这里。
fn place_on_show(app: &AppHandle, window: &WebviewWindow) {
    center_on_cursor_screen(app, window);
}

pub fn show(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let focus = params.get("focus").and_then(|v| v.as_bool()).unwrap_or(true);
    mark_shown();
    // 唤出要把还排在队里的那次隐藏作废（热键连按不能被上一次隐藏偷走窗口）
    cancel_pending_hide();
    place_on_show(app, &window);
    // 选中文本**必须在窗口上屏之前**读：窗口一显示，前台 App 就成了自己（见 selection.rs）
    let selection = crate::primitives::selection::read_for_show(app);
    window.show().map_err(|err| err.to_string())?;
    crate::primitives::surface::on_visibility_changed(&window, true);
    // 诊断（临时）：唤起时窗口的真实尺寸 vs 页面自报视口
    let (w, h, scale) = match (window.inner_size(), window.scale_factor()) {
        (Ok(size), Ok(scale)) if scale > 0.0 => (
            size.width as f64 / scale,
            size.height as f64 / scale,
            scale,
        ),
        _ => (0.0, 0.0, 0.0),
    };
    log(&format!(
        "[window] show 实测窗口 {w:.1}x{h:.1} @{scale} scale，页面自报：{}",
        window.title().unwrap_or_default()
    ));
    if focus {
        // 焦点分两层，缺一层键盘就进不来：
        //  ① 窗口层：makeKey + 激活 App（tao 的 Window::set_focus）；
        //  ② WebView 层：WKWebView 成为 first responder（wry 的 Webview::set_focus =
        //     makeFirstResponder(webview)）。只做 ① 时窗口是 key、App 在前台，
        //     但键盘事件落不到 webview —— 表现就是「唤出后直接打字没有反应」。
        //
        // 第一次 set_focus 常常发生在 window.show() 还没上屏时：tao 的 set_focus 会先检查
        // isVisible，不可见就直接跳过（连 app 激活也一起丢）。所以 150ms 后再补一次两层。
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
    // 唤出时前台 App 里选中的文本（读不到就是 null）：内核决定要不要填进搜索框
    Ok(json!({ "selection": selection }))
}

/// 无边框窗口的「按住面板拖动」：UI 在拖拽区 mousedown 时调用，之后的移动交给系统。
/// 一次性调用（不是每帧发位置）：系统接管鼠标后直到松开都不会再回来。
pub fn start_dragging(app: &AppHandle) -> Result<Value, String> {
    let window = main_window(app)?;
    window.start_dragging().map_err(|err| err.to_string())?;
    Ok(json!(null))
}

/// 无边框窗口的四边 / 四角缩放（系统拖拽区不存在，把手由 UI 自己画）。
pub fn start_resize_dragging(app: &AppHandle, params: &Value) -> Result<Value, String> {
    // 走 `Window` 而不是 `WebviewWindow`：`start_resize_dragging` 只在 `Window` 上（tauri 2.11），
    // 而 `Manager::get_window` 要先开 `unstable` feature —— 从 webview 这一侧拿就不必开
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
    // 文件选择框（sheet）开着时不落地：藏母窗口会把面板一起带走，
    // 选文件的线程永远等不到结果。回执语义照旧（已应答），下一次 toggle/show 照常。
    if crate::primitives::interaction::is_active() {
        log("[window] hide 忽略（系统交互会话进行中）");
        return Ok(json!(null));
    }
    let window = main_window(app)?;
    window.hide().map_err(|err| err.to_string())?;
    crate::primitives::surface::on_visibility_changed(&window, false);
    // 落地了就没有「排队中的隐藏」了：不清的话，热键下一次按会被当成「取消隐藏」
    // （而窗口其实早藏了），表现是「按了热键没反应」。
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
///
/// 调用方必须**先** `notify_toggled(app, false)`：正常路径是内核收到 UI 的回执后调
/// `window/hide` 落地，这里只负责「内核没起来 / 失联」时窗口不会永远赖着不走。
pub fn arm_hide_fallback(app: &AppHandle) {
    let at = now_ms() + HIDE_FALLBACK_MS;
    HIDE_AT_MS.store(at, Ordering::Relaxed);
    let handle = app.clone();
    std::thread::spawn(move || {
        let now = now_ms();
        if at > now {
            std::thread::sleep(Duration::from_millis(at - now));
        }
        // 被取消 / 已被新的一次取代：什么都不动，状态归当前那一次管
        if HIDE_AT_MS.load(Ordering::Relaxed) != at {
            return;
        }
        HIDE_AT_MS.store(0, Ordering::Relaxed);
        // 这行日志 = 「内核 / UI 的回执没回来」。看到它就说明回执链路断了
        // （内核没起来、SSE 断了、或 UI 里那次离场被别的东西吞了）。
        log("[window] 隐藏兜底到点（没等到回执），直接落地");
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.hide();
            crate::primitives::surface::on_visibility_changed(&window, false);
        }
    });
}

/// 热键 / 托盘左键共用的显隐切换 —— **全仓库唯一的 toggle 入口**。
///
/// 第一件事是处理「正在演离场的窗口仍然可见」：这时再按一次要**取消隐藏**
/// （否则用户会觉得"按了没反应，窗口还是没了"）。这个判断必须排在最前面。
///
/// **显隐的裁决者只有壳这一处**：内核只接收切换结果（`window/toggled`），
/// 绝不能再自己 toggle 一次 —— 否则一次按键会被 toggle 两遍（壳先显示、内核随即隐藏），
/// 表现就是"按热键窗口闪一下就消失"。
pub fn toggle(app: &AppHandle) {
    // 文件选择框（sheet）开着时按键要留给面板（Esc 取消等）：这时藏母窗口会把面板
    // 一起带走，选文件的线程永远等不到结果 —— 这一次切换直接忽略。
    if crate::primitives::interaction::is_active() {
        log("[window] toggle 忽略（系统交互会话进行中）");
        return;
    }
    if has_pending_hide() {
        cancel_pending_hide();
        // 窗口本来就还看得见，这次只是"撤销离场"：不需要（也不该）重读选区
        notify_toggled(app, true, None);
        log("[window] toggle → 取消排队中的隐藏");
        return;
    }
    let visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    if visible {
        // 先报告、再排兜底：内核收到 UI 的回执后调 `window/hide` 落地；
        // 这里只保证「内核没起来 / 失联」时窗口不会永远赖着不走
        notify_toggled(app, false, None);
        arm_hide_fallback(app);
    } else {
        // 唤出：走"显示 + 回报"这一条（选区随之带回内核，见 show_and_report）
        show_and_report(app, true);
    }
    log(&format!("[window] toggle → visible={}", !visible));
}

/// 显示窗口 + 把结果（含"上屏之前读到的选中文本"）回报给内核。
///
/// 热键 / 托盘 / 单实例三条用户路径必须走同一个函数：选区是 `show()` 的返回值，
/// 谁调用 `show()` 谁就得负责把它转交给内核 —— 各写一遍一定会漏（实测：热键那条路
/// 一开始就是把返回值丢掉，表现为"选中了文本按热键却不带"）。
pub fn show_and_report(app: &AppHandle, focus: bool) {
    let selection = show(app, &json!({ "focus": focus }))
        .ok()
        .and_then(|value| value.get("selection").and_then(|v| v.as_str()).map(str::to_string));
    notify_toggled(app, true, selection);
}

/// 用户主动切换显隐后，把**结果**告诉内核（内核只广播状态，绝不能再 toggle 一次）。
///
/// 只在用户触发的路径调用：全局热键、托盘左键。
/// 内核自己发起的 `window.show` / `window.hide` 不回报，否则会形成"自己通知自己"的回环。
///
/// `selection` = 这次显示**之前**前台 App 里选中的文本（`None` = 没读到 / 不该带）。
pub fn notify_toggled(app: &AppHandle, visible: bool, selection: Option<String>) {
    if let Some(link) = app.try_state::<Arc<Link>>() {
        let mut params = json!({ "visible": visible });
        if let Some(text) = selection {
            params["selection"] = json!(text);
        }
        link.notify("window/toggled", params);
    }
}

pub fn is_visible(app: &AppHandle) -> Result<Value, String> {
    let window = main_window(app)?;
    Ok(json!(window.is_visible().unwrap_or(false)))
}

/// 当前窗口几何（requirements §6.1 `window.bounds`）：位置 = 屏幕物理像素、尺寸 = 逻辑像素。
/// 隐藏状态下也能读（窗口 frame 一直在）—— UI 的「窗口几何记忆」就是在离场前读它落盘的。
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
    Ok(json!({
        "x": position.x,
        "y": position.y,
        "width": width.round(),
        "height": height.round(),
    }))
}

/// 应用用户记忆的窗口几何（requirements §6.1 `window.setBounds`）：位置 / 尺寸各自成对、可只给一半。
/// 内容自适应那条路仍走 `set_height`（宽度固定回 `DEFAULT_WIDTH`），两者别混用 ——
/// 否则"恢复默认大小"会被一次内容变化又拉回 720 宽。
pub fn set_bounds(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let number = |key: &str| {
        params
            .get(key)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value.round())
    };
    // 记忆的几何可能来自另一块屏 / 另一个分辨率（换小屏、改缩放比、拔了外接屏）：
    // 尺寸按目标屏工作区夹住，位置不在任何屏上就回到居中，最后整体挪进工作区。
    let position = match (number("x"), number("y")) {
        (Some(x), Some(y)) => Some((x as i32, y as i32)),
        _ => None,
    };
    let target_monitor = position
        .and_then(|(x, y)| app.monitor_from_point(x as f64, y as f64).ok().flatten())
        .or_else(|| window_monitor(app, &window));
    let off_screen = position.is_some()
        && position
            .and_then(|(x, y)| app.monitor_from_point(x as f64, y as f64).ok().flatten())
            .is_none();

    if let (Some(width), Some(height)) = (number("width"), number("height")) {
        if width > 0.0 && height > 0.0 {
            let (width, height) = match &target_monitor {
                Some(monitor) => {
                    let (max_w, max_h) = max_logical_size(monitor);
                    (width.min(max_w).round(), height.min(max_h).round())
                }
                None => (width, height),
            };
            window
                .set_size(Size::Logical(LogicalSize::new(width, height)))
                .map_err(|err| err.to_string())?;
            crate::primitives::surface::sync_bounds(&window);
        }
    }
    if let Some((x, y)) = position {
        window
            .set_position(Position::Physical(PhysicalPosition::new(x, y)))
            .map_err(|err| err.to_string())?;
        if off_screen {
            center_on_cursor_screen(app, &window);
        } else if let Some(monitor) = &target_monitor {
            shift_into_work_area(&window, monitor);
        }
        crate::primitives::surface::sync_bounds(&window);
    }
    log(&format!("[window] set_bounds {params}（用户记忆几何）"));
    bounds(app)
}

/// 窗口系统投影开关：折叠态窗口层完全透明，系统投影会沿 720×64 的矩形画一圈黑边 ——
/// 与「无壳」冲突，所以折叠态关掉、展开态恢复。
pub fn set_shadow(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let enabled = params
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "enabled 必填（布尔）".to_string())?;
    // Windows：Tauri 的 shadow(true) 会给无边框透明窗口描 1px 白边（构建期就刻意关掉了），
    // 这里保持关闭；折叠态的「无壳」只靠 CSS 组件投影。macOS 才真的切系统投影。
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

/// 原生缩放开关：折叠态固定 64px 时关掉（边缘不再出现「调整大小」光标），
/// 展开态 / 插件页恢复。程序化的 `set_size` 不受这个开关影响。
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

pub fn set_height(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let window = main_window(app)?;
    let requested = params.get("height").and_then(|v| v.as_f64()).unwrap_or(MIN_HEIGHT);
    let monitor = window_monitor(app, &window);
    // 小屏 / 高缩放比：宽高都不能超过工作区（720×640 在 1366×768 @150% 的屏上就是满屏）
    let (max_w, max_h) = monitor
        .as_ref()
        .map(max_logical_size)
        .unwrap_or((DEFAULT_WIDTH, MAX_HEIGHT));
    let width = DEFAULT_WIDTH.min(max_w.max(480.0)).round();
    let height = requested.clamp(MIN_HEIGHT, MAX_HEIGHT).min(max_h.max(MIN_HEIGHT)).round();
    window
        .set_size(Size::Logical(LogicalSize::new(width, height)))
        .map_err(|err| err.to_string())?;
    if let Some(monitor) = &monitor {
        shift_into_work_area(&window, monitor);
    }
    crate::primitives::surface::sync_bounds(&window);
    // 诊断（临时）：窗口尺寸 vs 页面自报的视口（UI 把它写在窗口标题里）
    log(&format!(
        "[window] set_height 请求 {height:.0}，页面自报：{}",
        window.title().unwrap_or_default()
    ));
    Ok(json!({ "height": height }))
}

/// 独立插件窗口的 label 前缀：`plugin-<sid>`。
pub const DETACHED_PREFIX: &str = "plugin-";

/// 打开独立插件窗口（requirements §3.1「独立窗口」）。
///
/// 原生标题栏 + 原生缩放：拖动 / 改大小交给系统，UI 不自绘把手，也不落盘尺寸。
/// URL 由内核拼好（带 `detached=1&sid=…`），壳只负责建窗、定位与聚焦。
pub fn detach(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let sid = params
        .get("sid")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "sid 必填".to_string())?;
    let url = params.get("url").and_then(Value::as_str).ok_or_else(|| "url 必填".to_string())?;
    let title = params.get("title").and_then(Value::as_str).unwrap_or("Chassis");
    let mut width = params.get("width").and_then(Value::as_f64).unwrap_or(720.0).clamp(480.0, 2000.0);
    let mut height = params.get("height").and_then(Value::as_f64).unwrap_or(560.0).clamp(240.0, 1400.0);
    // 独立窗口有原生标题栏（占额外高度），按鼠标所在屏工作区再留余量
    if let Some(monitor) = cursor_monitor(app) {
        let (max_w, max_h) = max_logical_size(&monitor);
        width = width.min(max_w.max(480.0)).round();
        height = height.min((max_h - 40.0).max(240.0)).round();
    }
    let label = format!("{DETACHED_PREFIX}{sid}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Ok(json!({ "label": label }));
    }
    let parsed: tauri::Url = url.parse().map_err(|err| format!("独立窗口 URL 非法：{err}"))?;
    let window = tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(parsed))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(480.0, 240.0)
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
    center_on_cursor_screen(app, &window);
    let _ = window.show();
    let _ = window.set_focus();
    log(&format!("[window] 独立窗口已打开：{label}（{width:.0}×{height:.0}）"));
    Ok(json!({ "label": label }))
}

/// Windows WebView2 权限桥：对本机 `127.0.0.1` / `localhost`（启动台 UI 与插件端口）
/// 发起的摄像头与剪贴板权限请求直接放行，避免 WebView2 弹出原生气泡抢走无边框窗口焦点
/// 导致失焦自动隐藏或静默拒绝；非本机来源一律不放行，系统层仍受 Windows 隐私开关约束。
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
