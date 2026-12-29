//! Windows 10/11 原生 GPU 折射玻璃后端（`window.setSurface`）：
//!
//! 架构（不改前端，直接消费现有 `regions` 协议）：
//! - 在 Tauri 主窗口 `HWND` 上绑定 `IDCompositionTarget`（`topmost = false`），
//!   让 DirectComposition 视觉层落在 `WRY_WEBVIEW` 子窗口正下方、系统桌面正上方；
//! - 视觉层挂载预乘 Alpha 的 `IDXGISwapChain1`（`CreateSwapChainForComposition`），
//!   透明像素完全透出桌面，支持折叠态多独立胶囊/圆钮与展开态 24px 连续曲率整窗；
//! - 按 `MonitorFromWindow` 定位显示器并在拥有该显示器的 DXGI 适配器上建 D3D11 设备
//!   （解决双显卡笔记本 `DuplicateOutput` 跨卡失败问题），通过 DXGI Desktop Duplication
//!   零拷贝复制窗口 ROI 桌面背景并生成硬件 mipmap；
//! - 通过 `SetWindowCompositionAttribute(WCA_EXCLUDED_FROM_DDA)`（回退 `WDA_EXCLUDEFROMCAPTURE`）
//!   将启动台自身从捕获中排除，杜绝自折射回环；
//! - 窗口隐藏时立即释放 `IDXGIOutputDuplication` 并休眠渲染线程，隐藏态 0% CPU/GPU 占用；
//! - 任一环节（显卡不支持、远程桌面、旋转屏、排除捕获失败）不可用时返回 `supported: false`，
//!   前端无缝回落 CSS 中性玻璃。

use super::surface_model::{
    compute_roi_layout, resolve_regions, GlassUniforms, PhysicalRegion, RegionAnimator, RoiLayout,
    SurfaceRequest, SurfaceTheme, DEFAULT_ROI_ALIGN_PX, DEFAULT_ROI_PAD_PX,
};
use crate::logging::log;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::WebviewWindow;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_ACCESSDENIED, HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA,
    D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BOX, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CULL_NONE,
    D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_RTV_DIMENSION_TEXTURE2D, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY,
    DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory2,
    IDXGIOutput, IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource, IDXGISwapChain1,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_NOT_FOUND, DXGI_ERROR_SESSION_DISCONNECTED, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
};

const SHADER_SOURCE: &str = include_str!("surface_win.hlsl");
const WCA_EXCLUDED_FROM_DDA: u32 = 24;

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

/// 跨线程共享的轻量指令状态（所有 COM / D3D11 / DXGI 对象仅归渲染线程独占）。
struct SharedControl {
    pending_request: Option<SurfaceRequest>,
    geometry_dirty: bool,
    visible: bool,
    scale: f64,
    shutdown: bool,
    /// `Some(true)` = 原生折射可用；`Some(false)` = 永久回落 CSS；`None` = 初始化中。
    available: Option<bool>,
}

struct SurfaceWorker {
    hwnd_raw: usize,
    shared: Arc<(Mutex<SharedControl>, Condvar)>,
}

static WORKER: OnceLock<Mutex<Option<SurfaceWorker>>> = OnceLock::new();

fn worker_slot() -> &'static Mutex<Option<SurfaceWorker>> {
    WORKER.get_or_init(|| Mutex::new(None))
}

fn hwnd_of(window: &WebviewWindow) -> Result<HWND, String> {
    let raw = window.hwnd().map_err(|err| format!("获取主窗口 HWND 失败：{err}"))?;
    if raw.0.is_null() {
        return Err("主窗口 HWND 为空".to_string());
    }
    Ok(HWND(raw.0))
}

fn scale_of(window: &WebviewWindow) -> f64 {
    window.scale_factor().unwrap_or(1.0).clamp(0.5, 4.0)
}

fn ensure_worker(window: &WebviewWindow) -> Result<Arc<(Mutex<SharedControl>, Condvar)>, String> {
    let hwnd = hwnd_of(window)?;
    let hwnd_raw = hwnd.0 as usize;
    let scale = scale_of(window);
    let visible = window.is_visible().unwrap_or(false);

    let mut slot = worker_slot()
        .lock()
        .map_err(|_| "surface worker 锁异常".to_string())?;

    if let Some(existing) = slot.as_ref() {
        if existing.hwnd_raw == hwnd_raw {
            return Ok(Arc::clone(&existing.shared));
        }
        // 极罕见的窗口重建场景：先停掉旧线程
        if let Ok(mut ctrl) = existing.shared.0.lock() {
            ctrl.shutdown = true;
            existing.shared.1.notify_all();
        }
    }

    let shared = Arc::new((
        Mutex::new(SharedControl {
            pending_request: None,
            geometry_dirty: true,
            visible,
            scale,
            shutdown: false,
            available: None,
        }),
        Condvar::new(),
    ));

    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let thread_shared = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("chassis-win-surface".to_string())
        .spawn(move || run_render_thread(hwnd_raw, thread_shared, init_tx))
        .map_err(|err| format!("启动 Windows 玻璃渲染线程失败：{err}"))?;

    // 首次初始化在有界等待内确认显卡/DComp/采集排除是否可用，防止前端误切透明样式
    let init_outcome = match init_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(res) => res,
        Err(_) => Err("等待 Windows 玻璃管线初始化超时".to_string()),
    };

    if let Ok(mut ctrl) = shared.0.lock() {
        ctrl.available = Some(init_outcome.is_ok());
    }

    *slot = Some(SurfaceWorker {
        hwnd_raw,
        shared: Arc::clone(&shared),
    });

    if let Err(err) = init_outcome {
        log(&format!("[surface] Windows 原生玻璃不可用，回落 CSS：{err}"));
        return Err(err);
    }
    log("[surface] 启用 Windows 原生 GPU 折射玻璃 (DirectComposition + D3D11 + DXGI)");
    Ok(shared)
}

pub fn apply(window: &WebviewWindow, req: SurfaceRequest) -> Result<Value, String> {
    let count = req.regions.len();
    let shared = match ensure_worker(window) {
        Ok(shared) => shared,
        Err(_) => return Ok(json!({ "supported": false, "mode": "none" })),
    };

    let scale = scale_of(window);
    let visible = window.is_visible().unwrap_or(false);
    let available = {
        let Ok(mut ctrl) = shared.0.lock() else {
            return Ok(json!({ "supported": false, "mode": "none" }));
        };
        if ctrl.available != Some(true) {
            false
        } else {
            ctrl.pending_request = Some(req);
            ctrl.scale = scale;
            ctrl.visible = visible;
            ctrl.geometry_dirty = true;
            shared.1.notify_all();
            true
        }
    };

    if !available {
        return Ok(json!({ "supported": false, "mode": "none" }));
    }

    Ok(json!({
        "supported": true,
        "mode": "liquid-glass",
        "count": count,
    }))
}

pub fn sync_bounds(window: &WebviewWindow) {
    let shared = {
        let Ok(slot) = worker_slot().lock() else { return };
        slot.as_ref().map(|worker| Arc::clone(&worker.shared))
    };
    let Some(shared) = shared else { return };
    let scale = scale_of(window);
    if let Ok(mut ctrl) = shared.0.lock() {
        if ctrl.available != Some(true) {
            return;
        }
        ctrl.scale = scale;
        ctrl.geometry_dirty = true;
        shared.1.notify_all();
    };
}

pub fn on_visibility_changed(window: &WebviewWindow, visible: bool) {
    let shared = {
        let Ok(slot) = worker_slot().lock() else { return };
        slot.as_ref().map(|worker| Arc::clone(&worker.shared))
    };
    let Some(shared) = shared else { return };
    let scale = scale_of(window);
    if let Ok(mut ctrl) = shared.0.lock() {
        if ctrl.available != Some(true) {
            return;
        }
        ctrl.visible = visible;
        ctrl.scale = scale;
        if visible {
            ctrl.geometry_dirty = true;
        }
        shared.1.notify_all();
    };
}

pub fn shutdown() {
    let Ok(mut slot) = worker_slot().lock() else { return };
    if let Some(worker) = slot.take() {
        if let Ok(mut ctrl) = worker.shared.0.lock() {
            ctrl.shutdown = true;
            worker.shared.1.notify_all();
        }
    }
}

/// 将启动台窗口排除在桌面捕获之外，防止玻璃采样到自身形成无限镜像。
/// 优先使用 `WCA_EXCLUDED_FROM_DDA`（仅对 Desktop Duplication 隐身，不影响普通截图）；
/// 失败时退回 `WDA_EXCLUDEFROMCAPTURE`（Windows 10 2004+）。两者均失败则拒绝启用实时折射。
fn exclude_window_from_capture(hwnd: HWND) -> Result<(), String> {
    unsafe {
        let user32_name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        if let Ok(module) = GetModuleHandleW(PCWSTR(user32_name.as_ptr())) {
            if let Some(proc) = GetProcAddress(module, PCSTR(c"SetWindowCompositionAttribute".as_ptr() as _)) {
                let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc);
                let mut excluded: i32 = 1;
                let mut data = WindowCompositionAttribData {
                    attrib: WCA_EXCLUDED_FROM_DDA,
                    data: &mut excluded as *mut i32 as *mut c_void,
                    size: std::mem::size_of::<i32>(),
                };
                if func(hwnd, &mut data) != 0 {
                    return Ok(());
                }
            }
        }
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)
            .map_err(|err| format!("窗口排除捕获失败（WCA 与 WDA 均不可用）：{err}"))?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WindowMetrics {
    client_pos: (i32, i32),
    client_size: (u32, u32),
    monitor_raw: isize,
    monitor_rect: (i32, i32, i32, i32),
}

fn query_window_metrics(hwnd: HWND) -> Option<WindowMetrics> {
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc).ok()?;
        let mut origin = POINT { x: 0, y: 0 };
        if !ClientToScreen(hwnd, &mut origin).as_bool() {
            return None;
        }
        let width = (rc.right - rc.left).max(1) as u32;
        let height = (rc.bottom - rc.top).max(1) as u32;

        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_invalid() {
            return None;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return None;
        }
        let mr = mi.rcMonitor;
        Some(WindowMetrics {
            client_pos: (origin.x, origin.y),
            client_size: (width, height),
            monitor_raw: monitor.0 as isize,
            monitor_rect: (mr.left, mr.top, mr.right, mr.bottom),
        })
    }
}

/// 在所有 DXGI 适配器中查找承载目标 `HMONITOR` 的适配器与输出。
/// 笔记本双显卡场景下只有真正驱动该屏幕的适配器才能成功 `DuplicateOutput`。
fn find_adapter_and_output(
    factory: &IDXGIFactory1,
    target_monitor: HMONITOR,
) -> Result<(IDXGIAdapter1, IDXGIOutput), String> {
    unsafe {
        let mut adapter_idx = 0u32;
        loop {
            let adapter = match factory.EnumAdapters1(adapter_idx) {
                Ok(a) => a,
                Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(err) => return Err(format!("枚举 DXGI 适配器失败：{err}")),
            };
            let mut output_idx = 0u32;
            loop {
                let output = match adapter.EnumOutputs(output_idx) {
                    Ok(o) => o,
                    Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(_) => break,
                };
                if let Ok(desc) = output.GetDesc() {
                    if desc.Monitor == target_monitor {
                        return Ok((adapter, output));
                    }
                }
                output_idx += 1;
            }
            adapter_idx += 1;
        }
    }
    Err("未找到承载当前显示器的 DXGI 输出（可能处于远程桌面或无显示输出环境）".to_string())
}

fn compile_shader(entry: &std::ffi::CStr, target: &std::ffi::CStr) -> Result<Vec<u8>, String> {
    unsafe {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        let result = D3DCompile(
            SHADER_SOURCE.as_ptr() as *const c_void,
            SHADER_SOURCE.len(),
            PCSTR(c"surface_win.hlsl".as_ptr() as _),
            None,
            None,
            PCSTR(entry.as_ptr() as _),
            PCSTR(target.as_ptr() as _),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        );
        if let Err(err) = result {
            let detail = errors
                .as_ref()
                .map(|blob| {
                    let slice = std::slice::from_raw_parts(
                        blob.GetBufferPointer() as *const u8,
                        blob.GetBufferSize(),
                    );
                    String::from_utf8_lossy(slice).trim().to_string()
                })
                .unwrap_or_else(|| err.to_string());
            return Err(format!("HLSL 编译失败（{}）：{detail}", entry.to_string_lossy()));
        }
        let blob = code.ok_or_else(|| "D3DCompile 未返回着色器字节码".to_string())?;
        let slice = std::slice::from_raw_parts(
            blob.GetBufferPointer() as *const u8,
            blob.GetBufferSize(),
        );
        Ok(slice.to_vec())
    }
}

struct DesktopCapture {
    monitor_raw: isize,
    duplication: Option<IDXGIOutputDuplication>,
    retry_after: Instant,
    permanent_fail: bool,
}

enum AcquireOutcome {
    Frame(ID3D11Texture2D),
    Timeout,
    /// 需要按当前显示器重新初始化捕获（如锁屏/UAC 切换后失效）
    ReopenLater,
    /// 当前显示器位于另一张显卡，需要重建 D3D11 管线
    AdapterChanged,
    /// 环境不支持（如屏幕旋转或策略禁止）
    Unsupported(String),
}

impl DesktopCapture {
    fn new(monitor_raw: isize) -> Self {
        Self {
            monitor_raw,
            duplication: None,
            retry_after: Instant::now(),
            permanent_fail: false,
        }
    }

    fn pause(&mut self) {
        self.duplication = None;
    }

    fn ensure_open(&mut self, device: &ID3D11Device, target_monitor: HMONITOR) -> Result<(), AcquireOutcome> {
        if self.permanent_fail {
            return Err(AcquireOutcome::Unsupported("Desktop Duplication 不可用".to_string()));
        }
        if self.duplication.is_some() && self.monitor_raw == target_monitor.0 as isize {
            return Ok(());
        }
        if Instant::now() < self.retry_after {
            return Err(AcquireOutcome::ReopenLater);
        }

        self.duplication = None;
        self.monitor_raw = target_monitor.0 as isize;

        unsafe {
            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|e| AcquireOutcome::Unsupported(format!("cast IDXGIDevice 失败：{e}")))?;
            let adapter: IDXGIAdapter = dxgi_device
                .GetAdapter()
                .map_err(|e| AcquireOutcome::Unsupported(format!("GetAdapter 失败：{e}")))?;

            let mut matched: Option<IDXGIOutput> = None;
            let mut idx = 0u32;
            loop {
                match adapter.EnumOutputs(idx) {
                    Ok(out) => {
                        if let Ok(desc) = out.GetDesc() {
                            if desc.Monitor == target_monitor {
                                matched = Some(out);
                                break;
                            }
                        }
                        idx += 1;
                    }
                    Err(_) => break,
                }
            }

            let Some(output) = matched else {
                return Err(AcquireOutcome::AdapterChanged);
            };

            // 优先用 DuplicateOutput1 指定 BGRA8，让 DWM 在硬件层自动把 HDR/scRGB 屏幕色调映射到 SDR
            let dup = if let Ok(output5) = output.cast::<IDXGIOutput5>() {
                let formats = [DXGI_FORMAT_B8G8R8A8_UNORM];
                output5.DuplicateOutput1(device, 0, &formats)
            } else {
                let output1: IDXGIOutput1 = output
                    .cast()
                    .map_err(|e| AcquireOutcome::Unsupported(format!("cast IDXGIOutput1 失败：{e}")))?;
                output1.DuplicateOutput(device)
            };

            let dup = match dup {
                Ok(d) => d,
                Err(err) => {
                    let code = err.code();
                    if code == E_ACCESSDENIED
                        || code == DXGI_ERROR_SESSION_DISCONNECTED
                        || code == DXGI_ERROR_ACCESS_LOST
                    {
                        self.retry_after = Instant::now() + Duration::from_millis(500);
                        return Err(AcquireOutcome::ReopenLater);
                    }
                    self.permanent_fail = true;
                    return Err(AcquireOutcome::Unsupported(format!(
                        "DuplicateOutput 失败：{err}"
                    )));
                }
            };

            let desc = dup.GetDesc();
            if desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
                && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED
            {
                self.permanent_fail = true;
                return Err(AcquireOutcome::Unsupported(
                    "检测到旋转显示器，暂不启用 Desktop Duplication 折射".to_string(),
                ));
            }

            self.duplication = Some(dup);
            Ok(())
        }
    }

    fn acquire(
        &mut self,
        device: &ID3D11Device,
        target_monitor: HMONITOR,
        timeout_ms: u32,
    ) -> AcquireOutcome {
        if let Err(outcome) = self.ensure_open(device, target_monitor) {
            return outcome;
        }
        let Some(dup) = self.duplication.as_ref() else {
            return AcquireOutcome::ReopenLater;
        };

        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource: Option<IDXGIResource> = None;
            match dup.AcquireNextFrame(timeout_ms, &mut info, &mut resource) {
                Ok(()) => {
                    // 仅鼠标指针更新（LastPresentTime == 0 且无元数据）不构成新背景帧
                    if info.LastPresentTime == 0 && info.TotalMetadataBufferSize == 0 {
                        let _ = dup.ReleaseFrame();
                        return AcquireOutcome::Timeout;
                    }
                    let tex = resource.and_then(|res| res.cast::<ID3D11Texture2D>().ok());
                    match tex {
                        Some(tex) => AcquireOutcome::Frame(tex),
                        None => {
                            let _ = dup.ReleaseFrame();
                            AcquireOutcome::Timeout
                        }
                    }
                }
                Err(err) => {
                    let code = err.code();
                    if code == DXGI_ERROR_WAIT_TIMEOUT {
                        AcquireOutcome::Timeout
                    } else if code == DXGI_ERROR_ACCESS_LOST
                        || code == DXGI_ERROR_SESSION_DISCONNECTED
                        || code == E_ACCESSDENIED
                    {
                        self.duplication = None;
                        self.retry_after = Instant::now() + Duration::from_millis(300);
                        AcquireOutcome::ReopenLater
                    } else {
                        self.duplication = None;
                        self.retry_after = Instant::now() + Duration::from_millis(1000);
                        AcquireOutcome::ReopenLater
                    }
                }
            }
        }
    }

    fn release_frame(&mut self) {
        if let Some(dup) = self.duplication.as_ref() {
            unsafe {
                let _ = dup.ReleaseFrame();
            }
        }
    }
}

struct GpuPipeline {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    roi_tex: ID3D11Texture2D,
    roi_srv: ID3D11ShaderResourceView,
    roi_rtv: ID3D11RenderTargetView,
    roi_size: (u32, u32),
    swap_size: (u32, u32),
}

impl GpuPipeline {
    fn create(hwnd: HWND, metrics: WindowMetrics) -> Result<Self, String> {
        unsafe {
            let factory1: IDXGIFactory1 =
                CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1 失败：{e}"))?;
            let monitor = HMONITOR(metrics.monitor_raw as *mut c_void);
            let (adapter, _output) = find_adapter_and_output(&factory1, monitor)?;

            let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice 失败：{e}"))?;

            let device = device.ok_or_else(|| "D3D11CreateDevice 未返回 device".to_string())?;
            let context = context.ok_or_else(|| "D3D11CreateDevice 未返回 context".to_string())?;

            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|e| format!("cast IDXGIDevice 失败：{e}"))?;
            let factory2: IDXGIFactory2 = factory1
                .cast()
                .map_err(|e| format!("cast IDXGIFactory2 失败：{e}"))?;

            let swap_w = metrics.client_size.0.max(1);
            let swap_h = metrics.client_size.1.max(1);
            let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: swap_w,
                Height: swap_h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = factory2
                .CreateSwapChainForComposition(&device, &swap_desc, None)
                .map_err(|e| format!("CreateSwapChainForComposition 失败：{e}"))?;

            let rtv = create_swap_rtv(&device, &swap_chain)
                .map_err(|e| format!("创建交换链 RTV 失败：{e}"))?;

            // DirectComposition：topmost = false ⇒ 严格位于 `WRY_WEBVIEW` 子窗口下方
            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)
                .map_err(|e| format!("DCompositionCreateDevice 失败：{e}"))?;
            let dcomp_target = dcomp_device
                .CreateTargetForHwnd(hwnd, false)
                .map_err(|e| format!("CreateTargetForHwnd(topmost=false) 失败：{e}"))?;
            let dcomp_visual = dcomp_device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual 失败：{e}"))?;
            dcomp_visual
                .SetContent(&swap_chain)
                .map_err(|e| format!("SetContent(swap_chain) 失败：{e}"))?;
            dcomp_target
                .SetRoot(&dcomp_visual)
                .map_err(|e| format!("SetRoot 失败：{e}"))?;
            dcomp_device
                .Commit()
                .map_err(|e| format!("DirectComposition Commit 失败：{e}"))?;

            let vs_bytes = compile_shader(c"VS", c"vs_5_0")?;
            let ps_bytes = compile_shader(c"PS", c"ps_5_0")?;
            let mut vs: Option<ID3D11VertexShader> = None;
            let mut ps: Option<ID3D11PixelShader> = None;
            device
                .CreateVertexShader(&vs_bytes, None, Some(&mut vs))
                .map_err(|e| format!("CreateVertexShader 失败：{e}"))?;
            device
                .CreatePixelShader(&ps_bytes, None, Some(&mut ps))
                .map_err(|e| format!("CreatePixelShader 失败：{e}"))?;
            let vs = vs.ok_or_else(|| "CreateVertexShader 未返回实例".to_string())?;
            let ps = ps.ok_or_else(|| "CreatePixelShader 未返回实例".to_string())?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<GlassUniforms>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cb: Option<ID3D11Buffer> = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cb))
                .map_err(|e| format!("CreateBuffer(cb) 失败：{e}"))?;
            let cb = cb.ok_or_else(|| "CreateBuffer 未返回实例".to_string())?;

            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: Default::default(),
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            device
                .CreateSamplerState(&sampler_desc, Some(&mut sampler))
                .map_err(|e| format!("CreateSamplerState 失败：{e}"))?;
            let sampler = sampler.ok_or_else(|| "CreateSamplerState 未返回实例".to_string())?;

            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: false.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend: Option<ID3D11BlendState> = None;
            device
                .CreateBlendState(&blend_desc, Some(&mut blend))
                .map_err(|e| format!("CreateBlendState 失败：{e}"))?;
            let blend = blend.ok_or_else(|| "CreateBlendState 未返回实例".to_string())?;

            let rast_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            };
            let mut rasterizer: Option<ID3D11RasterizerState> = None;
            device
                .CreateRasterizerState(&rast_desc, Some(&mut rasterizer))
                .map_err(|e| format!("CreateRasterizerState 失败：{e}"))?;
            let rasterizer = rasterizer.ok_or_else(|| "CreateRasterizerState 未返回实例".to_string())?;

            let initial_roi = compute_roi_layout(
                metrics.client_pos,
                metrics.client_size,
                metrics.monitor_rect,
                DEFAULT_ROI_PAD_PX,
                DEFAULT_ROI_ALIGN_PX,
            );
            let (roi_tex, roi_srv, roi_rtv) =
                create_roi_resources(&device, initial_roi.roi_width, initial_roi.roi_height)?;

            Ok(Self {
                device,
                context,
                swap_chain,
                rtv: Some(rtv),
                dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                vs,
                ps,
                cb,
                sampler,
                blend,
                rasterizer,
                roi_tex,
                roi_srv,
                roi_rtv,
                roi_size: (initial_roi.roi_width, initial_roi.roi_height),
                swap_size: (swap_w, swap_h),
            })
        }
    }

    fn ensure_swap_size(&mut self, width: u32, height: u32) -> Result<(), windows::core::Error> {
        let w = width.max(1);
        let h = height.max(1);
        if self.swap_size == (w, h) {
            return Ok(());
        }
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            // 释放旧 backbuffer 引用后再 ResizeBuffers
            self.rtv = None;
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.rtv = Some(create_swap_rtv(&self.device, &self.swap_chain)?);
            let _ = self.dcomp_device.Commit();
            self.swap_size = (w, h);
        }
        Ok(())
    }

    fn ensure_roi_size(&mut self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(DEFAULT_ROI_ALIGN_PX);
        let h = height.max(DEFAULT_ROI_ALIGN_PX);
        if self.roi_size == (w, h) {
            return Ok(());
        }
        let (tex, srv, rtv) = create_roi_resources(&self.device, w, h)?;
        self.roi_tex = tex;
        self.roi_srv = srv;
        self.roi_rtv = rtv;
        self.roi_size = (w, h);
        Ok(())
    }

    fn update_backdrop(
        &mut self,
        desktop_tex: &ID3D11Texture2D,
        roi: &RoiLayout,
        theme: SurfaceTheme,
    ) -> Result<bool, String> {
        self.ensure_roi_size(roi.roi_width, roi.roi_height)?;

        unsafe {
            let mut src_desc = D3D11_TEXTURE2D_DESC::default();
            desktop_tex.GetDesc(&mut src_desc);
            if src_desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                return Ok(false);
            }

            let Some(copy_box) = roi.copy_box else {
                return Ok(false);
            };
            // 二次按真实纹理尺寸钳制，防止分辨率切换瞬间的短暂越界
            let src_right = copy_box.src_right.min(src_desc.Width);
            let src_bottom = copy_box.src_bottom.min(src_desc.Height);
            if copy_box.src_left >= src_right || copy_box.src_top >= src_bottom {
                return Ok(false);
            }

            let copy_w = src_right - copy_box.src_left;
            let copy_h = src_bottom - copy_box.src_top;
            let full_cover = copy_box.dst_x == 0
                && copy_box.dst_y == 0
                && copy_w == roi.roi_width
                && copy_h == roi.roi_height;
            if !full_cover {
                let clear = if theme.is_dark() {
                    [0.11, 0.115, 0.135, 1.0]
                } else {
                    [0.95, 0.955, 0.97, 1.0]
                };
                self.context.ClearRenderTargetView(&self.roi_rtv, &clear);
            }

            let d3d_box = D3D11_BOX {
                left: copy_box.src_left,
                top: copy_box.src_top,
                front: 0,
                right: src_right,
                bottom: src_bottom,
                back: 1,
            };
            self.context.CopySubresourceRegion(
                &self.roi_tex,
                0,
                copy_box.dst_x,
                copy_box.dst_y,
                0,
                desktop_tex,
                0,
                Some(&d3d_box),
            );
            self.context.GenerateMips(&self.roi_srv);
        }
        Ok(true)
    }

    fn render_and_present(
        &mut self,
        roi: &RoiLayout,
        scale: f64,
        theme: SurfaceTheme,
        spacing: f64,
        has_backdrop: bool,
        regions: &[PhysicalRegion],
    ) -> Result<(), windows::core::Error> {
        let uniforms = GlassUniforms::build(
            self.swap_size,
            roi,
            scale,
            theme,
            spacing,
            has_backdrop,
            regions,
        );
        unsafe {
            self.context.UpdateSubresource(
                &self.cb,
                0,
                None,
                &uniforms as *const GlassUniforms as *const c_void,
                0,
                0,
            );

            let Some(rtv) = self.rtv.as_ref() else {
                return Ok(());
            };
            let clear = [0.0f32, 0.0, 0.0, 0.0];
            self.context.ClearRenderTargetView(rtv, &clear);

            let rtvs = [Some(rtv.clone())];
            self.context.OMSetRenderTargets(Some(&rtvs), None);
            self.context.OMSetBlendState(&self.blend, None, u32::MAX);
            self.context.RSSetState(&self.rasterizer);

            let viewport = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.swap_size.0 as f32,
                Height: self.swap_size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[viewport]));

            if !regions.is_empty() {
                self.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                self.context.VSSetShader(&self.vs, None);
                self.context.PSSetShader(&self.ps, None);
                let cbs = [Some(self.cb.clone())];
                self.context.PSSetConstantBuffers(0, Some(&cbs));
                let srvs = [Some(self.roi_srv.clone())];
                self.context.PSSetShaderResources(0, Some(&srvs));
                let samplers = [Some(self.sampler.clone())];
                self.context.PSSetSamplers(0, Some(&samplers));
                self.context.Draw(3, 0);
                let empty_srv = [None];
                self.context.PSSetShaderResources(0, Some(&empty_srv));
            }

            // 合成交换链由 DWM 垂直同步调度，Present(0, 0) 不阻塞渲染线程
            self.swap_chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        Ok(())
    }
}

fn create_swap_rtv(
    device: &ID3D11Device,
    swap_chain: &IDXGISwapChain1,
) -> windows::core::Result<ID3D11RenderTargetView> {
    unsafe {
        let back_buffer: ID3D11Texture2D = swap_chain.GetBuffer(0)?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        device.CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))?;
        Ok(rtv.expect("swap rtv created"))
    }
}

fn create_roi_resources(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11RenderTargetView), String> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut tex))
            .map_err(|e| format!("CreateTexture2D(ROI) 失败：{e}"))?;
        let tex = tex.ok_or_else(|| "CreateTexture2D(ROI) 未返回实例".to_string())?;

        let mut srv: Option<ID3D11ShaderResourceView> = None;
        device
            .CreateShaderResourceView(&tex, None, Some(&mut srv))
            .map_err(|e| format!("CreateShaderResourceView(ROI) 失败：{e}"))?;
        let srv = srv.ok_or_else(|| "CreateShaderResourceView(ROI) 未返回实例".to_string())?;

        let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        device
            .CreateRenderTargetView(&tex, Some(&rtv_desc), Some(&mut rtv))
            .map_err(|e| format!("CreateRenderTargetView(ROI) 失败：{e}"))?;
        let rtv = rtv.ok_or_else(|| "CreateRenderTargetView(ROI) 未返回实例".to_string())?;

        Ok((tex, srv, rtv))
    }
}

fn run_render_thread(
    hwnd_raw: usize,
    shared: Arc<(Mutex<SharedControl>, Condvar)>,
    init_tx: SyncSender<Result<(), String>>,
) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let hwnd = HWND(hwnd_raw as *mut c_void);

    let init = (|| -> Result<(GpuPipeline, WindowMetrics, DesktopCapture), String> {
        exclude_window_from_capture(hwnd)?;
        let metrics = query_window_metrics(hwnd).ok_or_else(|| "无法读取窗口客户区或显示器信息".to_string())?;
        let pipeline = GpuPipeline::create(hwnd, metrics)?;
        let mut capture = DesktopCapture::new(metrics.monitor_raw);
        let monitor = HMONITOR(metrics.monitor_raw as *mut c_void);
        if let Err(AcquireOutcome::Unsupported(reason)) = capture.ensure_open(&pipeline.device, monitor) {
            return Err(reason);
        }
        // 初始化探针完成后若窗口当前不可见，立刻释放捕获，保持隐藏态 0 占用
        let visible_now = shared.0.lock().map(|c| c.visible).unwrap_or(false);
        if !visible_now {
            capture.pause();
        }
        Ok((pipeline, metrics, capture))
    })();

    let (mut pipeline, mut last_metrics, mut capture) = match init {
        Ok(state) => {
            let _ = init_tx.send(Ok(()));
            state
        }
        Err(err) => {
            let _ = init_tx.send(Err(err));
            if com_ok {
                unsafe { CoUninitialize() };
            }
            return;
        }
    };

    let epoch = Instant::now();
    let mut animator = RegionAnimator::default();
    let mut theme = SurfaceTheme::Dark;
    let mut spacing = 0.0f64;
    let mut scale = 1.0f64;
    let mut has_backdrop = false;
    let mut dirty = true;

    loop {
        // 1. 拉取来自主线程/IPC 的最新状态；不可见时阻塞休眠（0% CPU/GPU）
        let (pending_req, geometry_dirty, visible, next_scale, woke_from_hide) = {
            let Ok(mut ctrl) = shared.0.lock() else { break };
            let mut slept = false;
            while !ctrl.visible && !ctrl.shutdown {
                capture.pause();
                has_backdrop = false;
                slept = true;
                let Ok(guard) = shared.1.wait(ctrl) else {
                    if com_ok {
                        unsafe { CoUninitialize() };
                    }
                    return;
                };
                ctrl = guard;
            }
            if ctrl.shutdown {
                break;
            }
            let req = ctrl.pending_request.take();
            let geo = std::mem::replace(&mut ctrl.geometry_dirty, false);
            (req, geo, ctrl.visible, ctrl.scale, slept)
        };

        if !visible {
            continue;
        }
        if woke_from_hide {
            dirty = true;
        }

        let now_ms = epoch.elapsed().as_millis() as u64;
        if (next_scale - scale).abs() > 0.001 {
            scale = next_scale;
            dirty = true;
        }

        // 2. 同步窗口位置、尺寸与所在显示器
        if geometry_dirty || pending_req.is_some() {
            if let Some(metrics) = query_window_metrics(hwnd) {
                let size_changed = metrics.client_size != last_metrics.client_size;
                let pos_changed = metrics.client_pos != last_metrics.client_pos;
                let mon_changed = metrics.monitor_raw != last_metrics.monitor_raw;
                last_metrics = metrics;

                if size_changed {
                    if let Err(err) =
                        pipeline.ensure_swap_size(metrics.client_size.0, metrics.client_size.1)
                    {
                        log(&format!("[surface] 交换链缩放失败：{err}"));
                        if !rebuild_pipeline(hwnd, metrics, &mut pipeline, &mut capture) {
                            mark_unavailable(&shared);
                            break;
                        }
                    }
                    animator.sync_fill_window_size(metrics.client_size.0, metrics.client_size.1);
                    dirty = true;
                }
                if pos_changed || mon_changed {
                    if mon_changed {
                        has_backdrop = false;
                    }
                    dirty = true;
                }
            }
        }

        // 3. 消费前端下发的 regions / theme / spacing / durationMs
        if let Some(req) = pending_req {
            if let Some(parsed) = SurfaceTheme::parse(req.theme.as_deref()) {
                theme = parsed;
            }
            if let Some(sp) = req.spacing {
                spacing = sp;
            }
            let resolved = resolve_regions(
                &req.regions,
                last_metrics.client_size.0,
                last_metrics.client_size.1,
                scale,
            );
            animator.set_target(resolved, req.duration_ms.unwrap_or(0.0), now_ms);
            dirty = true;
        }

        let animating = animator.is_animating(now_ms);
        let roi = compute_roi_layout(
            last_metrics.client_pos,
            last_metrics.client_size,
            last_metrics.monitor_rect,
            DEFAULT_ROI_PAD_PX,
            DEFAULT_ROI_ALIGN_PX,
        );

        // 4. 捕获最新桌面帧（刚唤出尚未拿到首帧时短暂等待 32ms，动画中零阻塞，静止可见态 8ms 节拍）
        let acquire_timeout = if !has_backdrop {
            32
        } else if animating || dirty {
            0
        } else {
            8
        };
        let monitor = HMONITOR(last_metrics.monitor_raw as *mut c_void);
        match capture.acquire(&pipeline.device, monitor, acquire_timeout) {
            AcquireOutcome::Frame(desktop_tex) => {
                match pipeline.update_backdrop(&desktop_tex, &roi, theme) {
                    Ok(true) => {
                        has_backdrop = true;
                        dirty = true;
                    }
                    Ok(false) => {}
                    Err(err) => log(&format!("[surface] 更新背景 ROI 失败：{err}")),
                }
                // 必须在 ReleaseFrame 之前释放对桌面纹理的 COM 引用
                drop(desktop_tex);
                capture.release_frame();
            }
            AcquireOutcome::Timeout => {}
            AcquireOutcome::ReopenLater => {
                if !dirty && !animating {
                    std::thread::sleep(Duration::from_millis(32));
                }
            }
            AcquireOutcome::AdapterChanged => {
                log("[surface] 窗口跨 GPU 显示器移动，重建 D3D11 折射管线");
                has_backdrop = false;
                if !rebuild_pipeline(hwnd, last_metrics, &mut pipeline, &mut capture) {
                    mark_unavailable(&shared);
                    break;
                }
                dirty = true;
            }
            AcquireOutcome::Unsupported(reason) => {
                log(&format!("[surface] 运行中退出 Windows 原生玻璃，回落 CSS：{reason}"));
                mark_unavailable(&shared);
                break;
            }
        }

        // 5. 仅在背景变化、参数变化或过渡动画进行中时重绘并提交
        if dirty || animating {
            let sample_ms = epoch.elapsed().as_millis() as u64;
            let active_regions = animator.sample(sample_ms);
            if let Err(err) = pipeline.render_and_present(
                &roi,
                scale,
                theme,
                spacing,
                has_backdrop,
                &active_regions,
            ) {
                let code = err.code();
                if code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET {
                    log(&format!("[surface] GPU 设备重置（{err}），尝试重建管线"));
                    has_backdrop = false;
                    if !rebuild_pipeline(hwnd, last_metrics, &mut pipeline, &mut capture) {
                        mark_unavailable(&shared);
                        break;
                    }
                } else {
                    log(&format!("[surface] Present 失败：{err}"));
                }
            }
            dirty = false;
            if animating {
                // 约 120Hz 节拍，既丝滑又避免空转打满单核
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }

    capture.pause();
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

fn rebuild_pipeline(
    hwnd: HWND,
    metrics: WindowMetrics,
    pipeline: &mut GpuPipeline,
    capture: &mut DesktopCapture,
) -> bool {
    capture.pause();
    match GpuPipeline::create(hwnd, metrics) {
        Ok(new_pipe) => {
            *pipeline = new_pipe;
            *capture = DesktopCapture::new(metrics.monitor_raw);
            true
        }
        Err(err) => {
            log(&format!("[surface] 重建 Windows 玻璃管线失败：{err}"));
            false
        }
    }
}

fn mark_unavailable(shared: &Arc<(Mutex<SharedControl>, Condvar)>) {
    if let Ok(mut ctrl) = shared.0.lock() {
        ctrl.available = Some(false);
    }
}
