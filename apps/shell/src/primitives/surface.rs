//! 原生窗口玻璃表面原语（`window.setSurface`）：
//!
//! - **macOS 26+**：在透明 `WKWebView` 正下方挂载原生 `NSGlassEffectContainerView` + 多个
//!   `NSGlassEffectView`（折叠态分别托起搜索胶囊与每个圆钮，展开态合并为整窗 24px 圆角玻璃），
//!   实时折射桌面壁纸与背后窗口，并随 Chassis 主题同步 `NSAppearance`。
//! - **macOS 11–15**：运行时未检测到 `NSGlassEffectView` 时自动回落为 `NSVisualEffectView`
//!   （`BehindWindow` 原生毛玻璃 + continuous 圆角）。
//! - **Windows 10/11**：在 `WRY_WEBVIEW` 子窗口正下方绑定 DirectComposition 视觉层
//!   （`topmost = false`）与预乘 Alpha 合成交换链，利用 DXGI Desktop Duplication + HLSL
//!   连续曲率折射着色器渲染实时液态玻璃；不支持环境自动回落 `{ supported: false, mode: "none" }`。
//! - **其余平台（Linux 等）**：返回 `{ supported: false, mode: "none" }`，由 UI 的 CSS
//!   玻璃降级样式承接。

#[cfg(target_os = "macos")]
use super::surface_model::SurfaceRegion;
use super::surface_model::SurfaceRequest;
use serde_json::Value;
use tauri::AppHandle;

pub fn set_surface(app: &AppHandle, params: &Value) -> Result<Value, String> {
    let req: SurfaceRequest =
        serde_json::from_value(params.clone()).map_err(|err| format!("surface 参数不合法：{err}"))?;
    apply_platform_surface(app, req)
}

/// 窗口尺寸或位置变化后同步原生玻璃层。
/// 使用非阻塞派发，可在 IPC 线程 `set_height`/`set_bounds` 与主线程 `WindowEvent::Resized`/`Moved` 中安全调用。
pub fn sync_bounds(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        let win_handle = window.clone();
        let _ = window.run_on_main_thread(move || {
            macos_impl::sync_bounds_on_main(&win_handle);
        });
    }
    #[cfg(windows)]
    {
        super::surface_win::sync_bounds(window);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = window;
    }
}

/// 已在 macOS 主线程上时同步更新原生玻璃层（配合单次原子 `setFrame:display:` 零延迟同步）。
#[cfg(target_os = "macos")]
pub(crate) fn sync_bounds_on_main(window: &tauri::WebviewWindow) {
    macos_impl::sync_bounds_on_main(window);
}

/// 窗口显隐变化通知：Windows 下隐藏时立即暂停 Desktop Duplication 并休眠渲染线程（0 占用）。
pub fn on_visibility_changed(window: &tauri::WebviewWindow, visible: bool) {
    #[cfg(windows)]
    {
        super::surface_win::on_visibility_changed(window, visible);
    }
    #[cfg(not(windows))]
    {
        let _ = (window, visible);
    }
}

/// 应用退出前收口原生表面线程与 GPU 资源。
pub fn shutdown() {
    #[cfg(windows)]
    {
        super::surface_win::shutdown();
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn apply_platform_surface(_app: &AppHandle, _req: SurfaceRequest) -> Result<Value, String> {
    Ok(serde_json::json!({ "supported": false, "mode": "none" }))
}

#[cfg(windows)]
fn apply_platform_surface(app: &AppHandle, req: SurfaceRequest) -> Result<Value, String> {
    use crate::primitives::window::main_window;
    let window = main_window(app)?;
    super::surface_win::apply(&window, req)
}

#[cfg(target_os = "macos")]
fn apply_platform_surface(app: &AppHandle, req: SurfaceRequest) -> Result<Value, String> {
    use crate::primitives::window::main_window;
    let window = main_window(app)?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Value, String>>(1);
    let win_handle = window.clone();

    window
        .run_on_main_thread(move || {
            let outcome = macos_impl::apply_on_main(&win_handle, &req);
            let _ = tx.send(outcome);
        })
        .map_err(|err| err.to_string())?;

    rx.recv().map_err(|err| format!("等待主线程应用表面失败：{err}"))?
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use super::{SurfaceRegion, SurfaceRequest};
    use crate::logging::log;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
    use objc2::{msg_send, sel};
    use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
    use serde_json::{json, Value};
    use std::cell::RefCell;
    use std::ffi::CStr;
    use tauri::WebviewWindow;

    /// AppKit 常量（避免引入整个 objc2-app-kit 庞大 feature 树）
    const NS_WINDOW_BELOW: isize = -1;
    const NS_VIEW_WIDTH_SIZABLE: usize = 2;
    const NS_VIEW_HEIGHT_SIZABLE: usize = 16;
    /// NSVisualEffectBlendingModeBehindWindow = 0
    const NS_VISUAL_EFFECT_BLENDING_BEHIND_WINDOW: isize = 0;
    /// NSVisualEffectStateActive = 1
    const NS_VISUAL_EFFECT_STATE_ACTIVE: isize = 1;
    /// NSVisualEffectMaterialPopover = 6
    const NS_VISUAL_EFFECT_MATERIAL_POPOVER: isize = 6;
    /// NSGlassEffectViewStyleRegular = 0 / Clear = 1
    const NS_GLASS_STYLE_REGULAR: isize = 0;
    const NS_GLASS_STYLE_CLEAR: isize = 1;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SurfaceMode {
        LiquidGlass,
        Vibrancy,
    }

    impl SurfaceMode {
        fn as_str(self) -> &'static str {
            match self {
                Self::LiquidGlass => "liquid-glass",
                Self::Vibrancy => "vibrancy",
            }
        }
    }

    struct PoolSlot {
        view: Retained<AnyObject>,
        fill_window: bool,
    }

    struct SurfaceState {
        window_ptr: usize,
        mode: SurfaceMode,
        /// 挂在 `NSWindow.contentView` 下、位于 `WKWebView` 正下方的根容器
        /// （macOS 26+ 为 `NSGlassEffectContainerView`，macOS 11-15 直接是 flipped host）
        container: Retained<AnyObject>,
        /// 所有玻璃子视图的直接父视图（flipped 坐标系：`isFlipped = YES`）
        host: Retained<AnyObject>,
        /// 复用的子玻璃视图池（`NSGlassEffectView` 或 `NSVisualEffectView`）
        pool: Vec<PoolSlot>,
        /// 当前整窗裁剪圆角（展开态 / 插件页为 24pt，折叠态无壳为 0）
        window_corner_radius: CGFloat,
    }

    thread_local! {
        static STATE: RefCell<Option<SurfaceState>> = const { RefCell::new(None) };
    }

    fn ns_string(cstr: &CStr) -> Option<Retained<AnyObject>> {
        let cls = AnyClass::get(c"NSString")?;
        unsafe {
            let ptr: *mut AnyObject = msg_send![cls, stringWithUTF8String: cstr.as_ptr()];
            Retained::retain(ptr)
        }
    }

    fn apply_window_appearance(ns_window: *mut AnyObject, theme: Option<&str>) {
        let Some(theme) = theme else { return };
        let name = match theme {
            "dark" => c"NSAppearanceNameDarkAqua",
            "light" => c"NSAppearanceNameAqua",
            _ => return,
        };
        let Some(cls) = AnyClass::get(c"NSAppearance") else { return };
        let Some(name_str) = ns_string(name) else { return };
        unsafe {
            let appearance: *mut AnyObject = msg_send![cls, appearanceNamed: &*name_str];
            if !appearance.is_null() {
                let _: () = msg_send![ns_window, setAppearance: appearance];
            }
        }
    }

    /// 获取或注册一个真正继承自 `NSView` 的 flipped 视图类（`isFlipped = YES`，`hitTest:` 返回 `nil`）。
    /// 使用左上角原点坐标系，与 DOM `getBoundingClientRect()` 完全一致，窗口向下拉高时顶部元素零位移抖动。
    fn flipped_nsview_class() -> Option<&'static AnyClass> {
        use std::sync::OnceLock;
        static CLASS_PTR: OnceLock<usize> = OnceLock::new();

        let ptr = *CLASS_PTR.get_or_init(|| unsafe {
            if let Some(existing) = AnyClass::get(c"ChassisFlippedSurfaceView") {
                return existing as *const AnyClass as usize;
            }
            let Some(ns_view) = AnyClass::get(c"NSView") else {
                return 0;
            };
            extern "C" {
                fn objc_allocateClassPair(
                    superclass: *const AnyClass,
                    name: *const std::ffi::c_char,
                    extra_bytes: usize,
                ) -> *mut AnyClass;
                fn objc_registerClassPair(cls: *mut AnyClass);
                fn class_addMethod(
                    cls: *mut AnyClass,
                    name: Sel,
                    imp: *const std::ffi::c_void,
                    types: *const std::ffi::c_char,
                ) -> Bool;
            }

            extern "C" fn imp_is_flipped(_this: *mut AnyObject, _cmd: Sel) -> Bool {
                Bool::YES
            }

            extern "C" fn imp_hit_test(
                _this: *mut AnyObject,
                _cmd: Sel,
                _point: CGPoint,
            ) -> *mut AnyObject {
                std::ptr::null_mut()
            }

            let cls = objc_allocateClassPair(ns_view, c"ChassisFlippedSurfaceView".as_ptr(), 0);
            if cls.is_null() {
                return 0;
            }
            let _ = class_addMethod(cls, sel!(isFlipped), imp_is_flipped as *const _, c"B@:".as_ptr());
            let _ = class_addMethod(
                cls,
                sel!(hitTest:),
                imp_hit_test as *const _,
                c"@:{CGPoint=dd}".as_ptr(),
            );
            objc_registerClassPair(cls);
            cls as usize
        });

        if ptr == 0 {
            None
        } else {
            Some(unsafe { &*(ptr as *const AnyClass) })
        }
    }

    fn alloc_view_with_frame(cls: &AnyClass, frame: CGRect) -> Option<Retained<AnyObject>> {
        unsafe {
            let raw: *mut AnyObject = msg_send![cls, alloc];
            if raw.is_null() {
                return None;
            }
            let initialized: *mut AnyObject = msg_send![raw, initWithFrame: frame];
            Retained::from_raw(initialized)
        }
    }

    fn set_autoresizing(view: &AnyObject, full: bool) {
        unsafe {
            let mask: usize = if full {
                NS_VIEW_WIDTH_SIZABLE | NS_VIEW_HEIGHT_SIZABLE
            } else {
                0
            };
            let _: () = msg_send![view, setAutoresizingMask: mask];
        }
    }

    fn apply_window_corner_clip(ns_window: *mut AnyObject, content_view: *mut AnyObject, radius: CGFloat) {
        let clamped = radius.max(0.0);
        let clip = clamped > 0.0;
        unsafe {
            if !content_view.is_null() {
                let _: () = msg_send![content_view, setWantsLayer: Bool::YES];
                let layer: *mut AnyObject = msg_send![content_view, layer];
                if !layer.is_null() {
                    let _: () = msg_send![layer, setCornerRadius: clamped];
                    let _: () = msg_send![layer, setMasksToBounds: Bool::new(clip)];
                    if clip {
                        if let Some(curve) = ns_string(c"continuous") {
                            let supports_curve: Bool =
                                msg_send![layer, respondsToSelector: sel!(setCornerCurve:)];
                            if supports_curve.as_bool() {
                                let _: () = msg_send![layer, setCornerCurve: &*curve];
                            }
                        }
                    }
                }
            }
            // 无边框透明 NSWindow（NSNextStepFrame）默认 _cornerRadius 为 0，开启 hasShadow 后
            // WindowServer 会沿整个矩形边界画投影与暗边，导致底部两角在 24pt 玻璃圆弧外露出方角。
            // 同步窗口圆角半径并刷新窗口 corner mask，使系统投影与连续曲率圆角完全贴合。
            let supports_set_radius: Bool =
                msg_send![ns_window, respondsToSelector: sel!(_setCornerRadius:)];
            if supports_set_radius.as_bool() {
                let _: () = msg_send![ns_window, _setCornerRadius: clamped];
            }
            let supports_update_mask: Bool =
                msg_send![ns_window, respondsToSelector: sel!(_updateWindowCornerMask)];
            if supports_update_mask.as_bool() {
                let _: () = msg_send![ns_window, _updateWindowCornerMask];
            }
        }
    }

    fn init_state(ns_window: *mut AnyObject) -> Result<SurfaceState, String> {
        let content_view: *mut AnyObject = unsafe { msg_send![ns_window, contentView] };
        if content_view.is_null() {
            return Err("主窗口缺少 contentView".to_string());
        }
        let bounds: CGRect = unsafe { msg_send![content_view, bounds] };
        let flipped_cls = flipped_nsview_class().ok_or_else(|| "无法创建 flipped NSView".to_string())?;
        let host = alloc_view_with_frame(flipped_cls, bounds)
            .ok_or_else(|| "无法初始化 flipped host view".to_string())?;
        set_autoresizing(&host, true);

        // 找到 contentView 的最底层子视图（WKWebView），把玻璃层插在它正下方
        let first_subview: *mut AnyObject = unsafe {
            let subviews: *mut AnyObject = msg_send![content_view, subviews];
            let count: usize = msg_send![subviews, count];
            if count > 0 {
                msg_send![subviews, objectAtIndex: 0usize]
            } else {
                std::ptr::null_mut()
            }
        };

        let (mode, container) = match (
            AnyClass::get(c"NSGlassEffectContainerView"),
            AnyClass::get(c"NSGlassEffectView"),
        ) {
            (Some(container_cls), Some(_glass_cls)) => {
                let container = alloc_view_with_frame(container_cls, bounds)
                    .ok_or_else(|| "无法初始化 NSGlassEffectContainerView".to_string())?;
                set_autoresizing(&container, true);
                unsafe {
                    let _: () = msg_send![&*container, setContentView: &*host];
                    let _: () = msg_send![&*container, setSpacing: 0.0 as CGFloat];
                }
                log("[surface] 启用 macOS 原生 Liquid Glass (NSGlassEffectContainerView)");
                (SurfaceMode::LiquidGlass, container)
            }
            _ => {
                log("[surface] 回落 macOS 原生 Vibrancy (NSVisualEffectView)");
                (SurfaceMode::Vibrancy, host.clone())
            }
        };

        unsafe {
            let _: () = msg_send![
                content_view,
                addSubview: &*container,
                positioned: NS_WINDOW_BELOW,
                relativeTo: first_subview
            ];
            let _: () = msg_send![ns_window, setOpaque: Bool::NO];
        }

        Ok(SurfaceState {
            window_ptr: ns_window as usize,
            mode,
            container,
            host,
            pool: Vec::new(),
            window_corner_radius: 0.0,
        })
    }

    fn create_region_view(mode: SurfaceMode, frame: CGRect) -> Option<Retained<AnyObject>> {
        match mode {
            SurfaceMode::LiquidGlass => {
                let cls = AnyClass::get(c"NSGlassEffectView")?;
                alloc_view_with_frame(cls, frame)
            }
            SurfaceMode::Vibrancy => {
                let cls = AnyClass::get(c"NSVisualEffectView")?;
                let view = alloc_view_with_frame(cls, frame)?;
                unsafe {
                    let _: () = msg_send![&*view, setBlendingMode: NS_VISUAL_EFFECT_BLENDING_BEHIND_WINDOW];
                    let _: () = msg_send![&*view, setState: NS_VISUAL_EFFECT_STATE_ACTIVE];
                    let _: () = msg_send![&*view, setMaterial: NS_VISUAL_EFFECT_MATERIAL_POPOVER];
                    let _: () = msg_send![&*view, setWantsLayer: Bool::YES];
                }
                Some(view)
            }
        }
    }

    /// 在 0 时长事务中把视图 frame 立即落位，同时冲掉此前残留的 `animator.setFrame` 补间。
    /// 折叠态胶囊动画中途立刻切到展开态 `fill_window` 时，若不冲掉旧补间，AppKit autoresizing
    /// 会把中间态的非零边距冻结在窗口里，导致展开面板内出现错位白框。
    unsafe fn snap_frame_without_animation(view: &AnyObject, frame: CGRect) {
        if let Some(ctx_cls) = AnyClass::get(c"NSAnimationContext") {
            let _: () = msg_send![ctx_cls, beginGrouping];
            let ctx: *mut AnyObject = msg_send![ctx_cls, currentContext];
            if !ctx.is_null() {
                let _: () = msg_send![ctx, setDuration: 0.0 as f64];
                let _: () = msg_send![ctx, setAllowsImplicitAnimation: Bool::NO];
            }
            let animator: *mut AnyObject = msg_send![view, animator];
            if !animator.is_null() {
                let _: () = msg_send![animator, setFrame: frame];
            }
            let _: () = msg_send![view, setFrame: frame];
            let _: () = msg_send![ctx_cls, endGrouping];
        } else {
            let _: () = msg_send![view, setFrame: frame];
        }
    }

    fn configure_region_view(
        view: &AnyObject,
        mode: SurfaceMode,
        region: &SurfaceRegion,
        host_bounds: CGRect,
        animated: bool,
        prev_fill_window: bool,
    ) {
        let frame = if region.fill_window {
            host_bounds
        } else {
            CGRect::new(
                CGPoint::new(region.x as CGFloat, region.y as CGFloat),
                CGSize::new(region.width.max(0.0) as CGFloat, region.height.max(0.0) as CGFloat),
            )
        };
        let radius = region.radius.max(0.0) as CGFloat;
        let alpha = region.alpha.clamp(0.0, 1.0) as CGFloat;

        set_autoresizing(view, region.fill_window);

        unsafe {
            let was_hidden: Bool = msg_send![view, isHidden];
            let prev_alpha: CGFloat = msg_send![view, alphaValue];
            let _: () = msg_send![view, setHidden: Bool::NO];

            match mode {
                SurfaceMode::LiquidGlass => {
                    let style = match region.style.as_deref() {
                        Some("clear") => NS_GLASS_STYLE_CLEAR,
                        _ => NS_GLASS_STYLE_REGULAR,
                    };
                    let _: () = msg_send![view, setStyle: style];
                    let _: () = msg_send![view, setCornerRadius: radius];
                    let supports_interactive: Bool =
                        msg_send![view, respondsToSelector: sel!(setEffectIsInteractive:)];
                    if supports_interactive.as_bool() {
                        let _: () = msg_send![view, setEffectIsInteractive: Bool::new(region.interactive)];
                    }
                }
                SurfaceMode::Vibrancy => {
                    let _: () = msg_send![view, setWantsLayer: Bool::YES];
                    let layer: *mut AnyObject = msg_send![view, layer];
                    if !layer.is_null() {
                        let _: () = msg_send![layer, setCornerRadius: radius];
                        let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
                        if let Some(curve) = ns_string(c"continuous") {
                            let supports_curve: Bool =
                                msg_send![layer, respondsToSelector: sel!(setCornerCurve:)];
                            if supports_curve.as_bool() {
                                let _: () = msg_send![layer, setCornerCurve: &*curve];
                            }
                        }
                    }
                }
            }

            if region.fill_window {
                // 整窗玻璃绝不走 frame 补间：直接贴死 host_bounds，随后由窗口缩放逐帧同步
                snap_frame_without_animation(view, frame);
                if animated {
                    let target: *mut AnyObject = msg_send![view, animator];
                    if !target.is_null() {
                        if was_hidden.as_bool() {
                            let _: () = msg_send![view, setAlphaValue: 0.0 as CGFloat];
                        }
                        let _: () = msg_send![target, setAlphaValue: alpha];
                        return;
                    }
                }
                let _: () = msg_send![view, setAlphaValue: alpha];
                return;
            }

            if animated {
                let target: *mut AnyObject = msg_send![view, animator];
                if !target.is_null() {
                    if was_hidden.as_bool() || prev_alpha <= 0.01 || prev_fill_window {
                        // 新揭示的圆钮、从不可见恢复、或从整窗态切回折叠态：
                        // 直接落位在目标坐标再淡入，绝不从旧大尺寸补间成「从大变小」
                        snap_frame_without_animation(view, frame);
                        if was_hidden.as_bool() {
                            let _: () = msg_send![view, setAlphaValue: 0.0 as CGFloat];
                        }
                        let _: () = msg_send![target, setAlphaValue: alpha];
                    } else {
                        let _: () = msg_send![target, setFrame: frame];
                        let _: () = msg_send![target, setAlphaValue: alpha];
                    }
                    return;
                }
            }
            snap_frame_without_animation(view, frame);
            let _: () = msg_send![view, setAlphaValue: alpha];
        }
    }

    pub fn sync_bounds_on_main(window: &WebviewWindow) {
        let Ok(raw_window) = window.ns_window() else { return };
        let ns_window = raw_window as *mut AnyObject;
        if ns_window.is_null() {
            return;
        }
        STATE.with(|slot| {
            let guard = slot.borrow();
            let Some(state) = guard.as_ref() else { return };
            if state.window_ptr != ns_window as usize {
                return;
            }
            unsafe {
                let content_view: *mut AnyObject = msg_send![ns_window, contentView];
                if content_view.is_null() {
                    return;
                }
                let bounds: CGRect = msg_send![content_view, bounds];
                let _: () = msg_send![&*state.container, setFrame: bounds];
                if state.mode == SurfaceMode::LiquidGlass {
                    let _: () = msg_send![&*state.host, setFrame: bounds];
                }
                let mut resized_fill = false;
                for item in &state.pool {
                    if item.fill_window {
                        let is_hidden: Bool = msg_send![&*item.view, isHidden];
                        if !is_hidden.as_bool() {
                            snap_frame_without_animation(&item.view, bounds);
                            resized_fill = true;
                        }
                    }
                }
                if resized_fill && state.window_corner_radius > 0.0 {
                    let supports_update_mask: Bool =
                        msg_send![ns_window, respondsToSelector: sel!(_updateWindowCornerMask)];
                    if supports_update_mask.as_bool() {
                        let _: () = msg_send![ns_window, _updateWindowCornerMask];
                    }
                    let _: () = msg_send![ns_window, invalidateShadow];
                }
            }
        });
    }

    pub fn apply_on_main(window: &WebviewWindow, req: &SurfaceRequest) -> Result<Value, String> {
        let ns_window = window.ns_window().map_err(|err| err.to_string())? as *mut AnyObject;
        if ns_window.is_null() {
            return Err("无法获取主窗口 NSWindow".to_string());
        }

        apply_window_appearance(ns_window, req.theme.as_deref());

        STATE.with(|slot| {
            let mut guard = slot.borrow_mut();
            let needs_init = match guard.as_ref() {
                Some(state) => state.window_ptr != ns_window as usize,
                None => true,
            };
            if needs_init {
                *guard = Some(init_state(ns_window)?);
            }
            let state = guard.as_mut().expect("surface state initialized");

            let content_view: *mut AnyObject = unsafe { msg_send![ns_window, contentView] };
            let host_bounds = unsafe {
                if !content_view.is_null() {
                    let bounds: CGRect = msg_send![content_view, bounds];
                    let _: () = msg_send![&*state.container, setFrame: bounds];
                    if state.mode == SurfaceMode::LiquidGlass {
                        let _: () = msg_send![&*state.host, setFrame: bounds];
                        if let Some(spacing) = req.spacing {
                            let _: () = msg_send![&*state.container, setSpacing: spacing.max(0.0) as CGFloat];
                        }
                    }
                    bounds
                } else {
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0))
                }
            };

            let window_corner_radius = if req.regions.len() == 1 && req.regions[0].fill_window {
                req.regions[0].radius.max(0.0) as CGFloat
            } else {
                0.0 as CGFloat
            };
            state.window_corner_radius = window_corner_radius;
            apply_window_corner_clip(ns_window, content_view, window_corner_radius);

            while state.pool.len() < req.regions.len() {
                let zero = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
                let view = create_region_view(state.mode, zero)
                    .ok_or_else(|| "创建原生玻璃子视图失败".to_string())?;
                unsafe {
                    let _: () = msg_send![&*view, setHidden: Bool::YES];
                    let _: () = msg_send![&*state.host, addSubview: &*view];
                }
                state.pool.push(PoolSlot { view, fill_window: false });
            }

            let duration_ms = req.duration_ms.unwrap_or(0.0).clamp(0.0, 600.0);
            let animated = duration_ms > 0.0;

            if animated {
                if let Some(ctx_cls) = AnyClass::get(c"NSAnimationContext") {
                    unsafe {
                        let _: () = msg_send![ctx_cls, beginGrouping];
                        let ctx: *mut AnyObject = msg_send![ctx_cls, currentContext];
                        if !ctx.is_null() {
                            let _: () = msg_send![ctx, setDuration: duration_ms / 1000.0];
                            let _: () = msg_send![ctx, setAllowsImplicitAnimation: Bool::YES];
                        }
                    }
                }
            }

            for (idx, region) in req.regions.iter().enumerate() {
                let prev_fill_window = state.pool[idx].fill_window;
                state.pool[idx].fill_window = region.fill_window;
                configure_region_view(
                    &state.pool[idx].view,
                    state.mode,
                    region,
                    host_bounds,
                    animated,
                    prev_fill_window,
                );
            }
            for item in state.pool.iter_mut().skip(req.regions.len()) {
                item.fill_window = false;
                unsafe {
                    let _: () = msg_send![&*item.view, setHidden: Bool::YES];
                }
            }

            if animated {
                if let Some(ctx_cls) = AnyClass::get(c"NSAnimationContext") {
                    unsafe {
                        let _: () = msg_send![ctx_cls, endGrouping];
                    }
                }
            }

            unsafe {
                let _: () = msg_send![ns_window, invalidateShadow];
            }

            Ok(json!({
                "supported": true,
                "mode": state.mode.as_str(),
                "count": req.regions.len(),
            }))
        })
    }
}
