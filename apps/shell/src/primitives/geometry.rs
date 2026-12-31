//! Display-Aware Window Geometry Policy（纯数学裁决引擎，平台无关、零 OS 依赖）。
//!
//! 职责边界：
//! - 所有尺寸与定位均以当前鼠标所在屏的 Work Area（按 DIP / Scale Factor 换算后的逻辑可用区）
//!   为基准，并留出安全区外边距；
//! - 主窗口三态 Presentation Detents（`collapsed` / `expanded` / `plugin`）与双 Window Gravity：
//!   - 宿主 `collapsed` 与 `expanded` 共用 **North（顶部居中）Gravity**：顶边 y 直接取展开标称高度
//!     在当前 Work Area 垂直居中后的顶边位置，因此唤出时自然居中偏上，展开时顶边零位移、整体居中，
//!     且展开全程做 Constraint Adjustment 保证不越过工作区安全下限；
//!   - 插件页（及独立窗口）使用 **Center Gravity**：按 Window Size Classes（`compact` / `standard` /
//!     `wide` / `large`）或带下限的 Size Hint 用 `clamp(min, ratio × workArea, max)` 求解尺寸，
//!     先按安全区缩容再居中，用户保存的覆盖尺寸在切屏时受当前 Work Area 安全区约束。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 安全区外边距参数（逻辑像素 DIP）：各边至少留出一定呼吸空间，绝不顶满任务栏 / Dock / 屏边。
pub const SAFE_MARGIN_RATIO: f64 = 0.03;
pub const SAFE_MARGIN_MIN: f64 = 12.0;
pub const SAFE_MARGIN_MAX: f64 = 32.0;

/// 折叠态固定高度：顶 16px + 搜索胶囊 56px + 底 24px 透明折射与焦点环安全区。
pub const COLLAPSED_HEIGHT: f64 = 96.0;
/// 宿主搜索态高度下限（兼容折叠态过渡动画中的最小高度）
pub const HARD_MIN_HOST_HEIGHT: f64 = 64.0;
/// 宿主展开态最小有效内容高度（小屏 Work Area 更小时再按安全区向下让步）
pub const HOST_MIN_EXPANDED_HEIGHT: f64 = 220.0;

/// 宿主搜索态 Fluid Clamping 参数：`clamp(min, ratio × workArea, max)`
pub const HOST_WIDTH_MIN: f64 = 640.0;
pub const HOST_WIDTH_RATIO: f64 = 0.48;
pub const HOST_WIDTH_MAX: f64 = 860.0;

pub const HOST_HEIGHT_MIN: f64 = 420.0;
pub const HOST_HEIGHT_RATIO: f64 = 0.62;
pub const HOST_HEIGHT_MAX: f64 = 680.0;

/// 插件页硬性尺寸边界（与清单校验一致）
pub const HARD_MIN_WINDOW_WIDTH: f64 = 480.0;
pub const HARD_MAX_WINDOW_WIDTH: f64 = 2000.0;
pub const HARD_MIN_PLUGIN_HEIGHT: f64 = 240.0;
pub const HARD_MAX_WINDOW_HEIGHT: f64 = 1400.0;

/// 独立插件窗口原生标题栏高度余量（逻辑像素 DIP）
pub const DETACHED_TITLEBAR_ALLOWANCE: f64 = 36.0;

/// 当前屏幕的逻辑可用区（Work Area，已扣掉任务栏 / Dock / 菜单栏并按 DIP 换算）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    /// 物理像素原点（顶部向下坐标系，来自 Tauri `monitor.work_area().position`）
    pub origin_x_px: i32,
    pub origin_y_px: i32,
    /// 逻辑可用区宽度（DIP）
    pub width: f64,
    /// 逻辑可用区高度（DIP）
    pub height: f64,
    /// 显示器缩放因子（>= 0.5）
    pub scale: f64,
    /// macOS 专用：Cocoa `visibleFrame.origin`（点单位，左下原点），用于单次 `setFrame:display:`
    pub cocoa_origin: Option<(f64, f64)>,
}

impl WorkArea {
    pub fn from_physical(origin_x_px: i32, origin_y_px: i32, width_px: u32, height_px: u32, scale: f64) -> Self {
        let scale = if scale.is_finite() && scale >= 0.5 { scale } else { 1.0 };
        Self {
            origin_x_px,
            origin_y_px,
            width: (width_px as f64 / scale).max(1.0),
            height: (height_px as f64 / scale).max(1.0),
            scale,
            cocoa_origin: None,
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn from_logical_cocoa(
        origin_x_px: i32,
        origin_y_px: i32,
        cocoa_origin_x: f64,
        cocoa_origin_y: f64,
        width: f64,
        height: f64,
        scale: f64,
    ) -> Self {
        let scale = if scale.is_finite() && scale >= 0.5 { scale } else { 1.0 };
        Self {
            origin_x_px,
            origin_y_px,
            width: width.max(1.0),
            height: height.max(1.0),
            scale,
            cocoa_origin: Some((cocoa_origin_x, cocoa_origin_y)),
        }
    }

    /// 每侧安全区外边距 `(margin_x, margin_y)`（逻辑像素 DIP）。
    pub fn safe_margins(&self) -> (f64, f64) {
        let raw_x = (self.width * SAFE_MARGIN_RATIO).clamp(SAFE_MARGIN_MIN, SAFE_MARGIN_MAX);
        let raw_y = (self.height * SAFE_MARGIN_RATIO).clamp(SAFE_MARGIN_MIN, SAFE_MARGIN_MAX);
        let mx = if self.width < HARD_MIN_WINDOW_WIDTH + 2.0 * raw_x {
            ((self.width - HARD_MIN_WINDOW_WIDTH).max(0.0) / 2.0).min(raw_x)
        } else {
            raw_x
        };
        let my = if self.height < HARD_MIN_PLUGIN_HEIGHT + 2.0 * raw_y {
            ((self.height - HARD_MIN_PLUGIN_HEIGHT).max(0.0) / 2.0).min(raw_y)
        } else {
            raw_y
        };
        (mx, my)
    }

    /// 扣除安全区外边距后的最大可用窗口尺寸 `(safe_width, safe_height)`（逻辑像素 DIP，向下取整防舍入越界）。
    pub fn safe_size(&self) -> (f64, f64) {
        let (mx, my) = self.safe_margins();
        let w = (self.width - 2.0 * mx).floor().max(1.0).min(self.width.floor().max(1.0));
        let h = (self.height - 2.0 * my).floor().max(1.0).min(self.height.floor().max(1.0));
        (w, h)
    }

    /// 把工作区相对逻辑偏移换算为物理屏幕坐标（用于 Windows `SetWindowPos` 与 Tauri `PhysicalPosition`）。
    pub fn to_physical_pos(&self, offset_x: f64, offset_y: f64) -> (i32, i32) {
        (
            self.origin_x_px + (offset_x * self.scale).round() as i32,
            self.origin_y_px + (offset_y * self.scale).round() as i32,
        )
    }

    /// 把工作区相对逻辑偏移与尺寸换算为物理尺寸（像素；Windows `SetWindowPos` 与测试用）。
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn to_physical_size(&self, width: f64, height: f64) -> (i32, i32) {
        (
            (width * self.scale).round().max(1.0) as i32,
            (height * self.scale).round().max(1.0) as i32,
        )
    }

    /// 把工作区相对逻辑帧（顶向下）换算为 macOS Cocoa 屏幕坐标（底向上，点单位）。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn to_cocoa_rect(&self, frame: SolvedFrame) -> Option<(f64, f64, f64, f64)> {
        let (cx, cy) = self.cocoa_origin?;
        let x = cx + frame.offset_x;
        let y = (cy + self.height) - frame.offset_y - frame.height;
        Some((x, y, frame.width, frame.height))
    }
}

/// 窗口相对当前 Work Area 的最终求解结果（逻辑像素 DIP，左上原点）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolvedFrame {
    pub offset_x: f64,
    pub offset_y: f64,
    pub width: f64,
    pub height: f64,
}

/// 主窗口宿主搜索态的两档 Detent（第三档为 `Plugin`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostDetent {
    Collapsed,
    Expanded,
}

impl HostDetent {
    pub fn parse(raw: Option<&str>, requested_height: f64) -> Self {
        match raw {
            Some("collapsed") => Self::Collapsed,
            Some("expanded") => Self::Expanded,
            _ => {
                if requested_height <= COLLAPSED_HEIGHT + 0.5 {
                    Self::Collapsed
                } else {
                    Self::Expanded
                }
            }
        }
    }
}

/// 当前屏幕求解出的宿主搜索态几何度量（下发给 UI 驱动网格列数、最大展开高度与原生玻璃胶囊宽度）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostDetentMetrics {
    pub width: f64,
    pub collapsed_height: f64,
    pub expanded_height: f64,
    pub min_expanded_height: f64,
    /// North Gravity 锚点：展开标称高度在当前 Work Area 垂直居中后的顶边偏移（DIP）。
    pub north_y: f64,
    pub center_x: f64,
    pub work_width: f64,
    pub work_height: f64,
    pub scale: f64,
}

impl HostDetentMetrics {
    pub fn to_json(&self) -> Value {
        json!({
            "width": self.width.round(),
            "collapsedHeight": self.collapsed_height.round(),
            "expandedHeight": self.expanded_height.round(),
            "minExpandedHeight": self.min_expanded_height.round(),
            "workArea": {
                "width": self.work_width.round(),
                "height": self.work_height.round(),
                "scale": self.scale,
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct FluidAxis {
    min: f64,
    ratio: f64,
    max: f64,
}

#[inline]
pub fn fluid_clamp(min: f64, ratio: f64, span: f64, max: f64) -> f64 {
    let lo = min.min(max);
    let hi = min.max(max);
    (ratio * span).clamp(lo, hi)
}

/// 求解当前屏幕下的宿主搜索态几何度量（Fluid Clamping + North Gravity 顶边锚点）。
pub fn solve_host_detents(work: &WorkArea) -> HostDetentMetrics {
    let (mx, my) = work.safe_margins();
    let (safe_w, safe_h) = work.safe_size();

    let width = fluid_clamp(HOST_WIDTH_MIN, HOST_WIDTH_RATIO, work.width, HOST_WIDTH_MAX)
        .min(safe_w)
        .round();
    let collapsed_height = COLLAPSED_HEIGHT.min(safe_h).max(HARD_MIN_HOST_HEIGHT).round();
    let expanded_height = fluid_clamp(HOST_HEIGHT_MIN, HOST_HEIGHT_RATIO, work.height, HOST_HEIGHT_MAX)
        .min(safe_h)
        .max(collapsed_height)
        .round();
    let min_expanded_height = HOST_MIN_EXPANDED_HEIGHT
        .min(expanded_height)
        .max(collapsed_height)
        .round();

    // North Gravity 顶边锚点：直接取 expanded 档位在当前 workArea 垂直居中后的顶边位置。
    // 折叠态与展开态共用同一条 north_y，展开后顶边零位移、整体居中。
    let north_y = ((work.height - expanded_height) / 2.0)
        .clamp(my, (work.height - my - expanded_height).max(my))
        .round();
    let center_x = ((work.width - width) / 2.0)
        .clamp(mx, (work.width - mx - width).max(mx))
        .round();

    HostDetentMetrics {
        width,
        collapsed_height,
        expanded_height,
        min_expanded_height,
        north_y,
        center_x,
        work_width: work.width,
        work_height: work.height,
        scale: work.scale,
    }
}

/// 求解宿主搜索态在给定 Detent 与期望高度下的最终帧（North Gravity + Constraint Adjustment）。
pub fn solve_host_frame(
    work: &WorkArea,
    detent: HostDetent,
    requested_height: Option<f64>,
) -> (SolvedFrame, HostDetentMetrics) {
    let metrics = solve_host_detents(work);
    let (_, my) = work.safe_margins();

    let target_h = match detent {
        HostDetent::Collapsed => metrics.collapsed_height,
        HostDetent::Expanded => {
            let req = requested_height
                .filter(|v| v.is_finite())
                .unwrap_or(metrics.expanded_height);
            // 允许弹簧动画过程中在 collapsed_height..=expanded_height 之间平滑步进
            req.clamp(metrics.collapsed_height, metrics.expanded_height)
        }
    };

    // Constraint Adjustment：保证底边绝不超出 workArea 安全下限
    let max_below_anchor = (work.height - my - metrics.north_y).max(metrics.collapsed_height);
    let height = target_h.min(max_below_anchor).round();
    let offset_y = metrics
        .north_y
        .min((work.height - my - height).max(my))
        .round();

    let frame = SolvedFrame {
        offset_x: metrics.center_x,
        offset_y,
        width: metrics.width,
        height,
    };
    (frame, metrics)
}

/// 插件页 Window Size Classes（plugin-spec §3.7）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowSizeClass {
    Compact,
    Standard,
    Wide,
    Large,
}

impl WindowSizeClass {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "compact" => Some(Self::Compact),
            "standard" => Some(Self::Standard),
            "wide" => Some(Self::Wide),
            "large" => Some(Self::Large),
            _ => None,
        }
    }

    fn curves(self) -> (FluidAxis, FluidAxis) {
        match self {
            Self::Compact => (
                FluidAxis { min: 620.0, ratio: 0.56, max: 900.0 },
                FluidAxis { min: 440.0, ratio: 0.66, max: 660.0 },
            ),
            Self::Standard => (
                FluidAxis { min: 700.0, ratio: 0.64, max: 1040.0 },
                FluidAxis { min: 480.0, ratio: 0.72, max: 720.0 },
            ),
            Self::Wide => (
                FluidAxis { min: 780.0, ratio: 0.72, max: 1180.0 },
                FluidAxis { min: 520.0, ratio: 0.78, max: 780.0 },
            ),
            Self::Large => (
                FluidAxis { min: 840.0, ratio: 0.78, max: 1320.0 },
                FluidAxis { min: 560.0, ratio: 0.82, max: 860.0 },
            ),
        }
    }

    /// 针对仅声明旧版 `{ width, height }` 的插件，按标称体量推导对应的流体比例档位。
    fn infer_from_nominal(width: f64, height: f64) -> Self {
        if width <= 900.0 && height <= 650.0 {
            Self::Compact
        } else if width <= 1040.0 && height <= 710.0 {
            Self::Standard
        } else if width <= 1160.0 && height <= 760.0 {
            Self::Wide
        } else {
            Self::Large
        }
    }
}

/// 插件页体量提示（壳侧消费的统一结构，兼容字符串档位、Size Hint 对象与旧 `{ width, height }`）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PluginSizeHint {
    pub preset: Option<WindowSizeClass>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub min_width: Option<f64>,
    pub min_height: Option<f64>,
    pub max_width: Option<f64>,
    pub max_height: Option<f64>,
}

impl PluginSizeHint {
    pub fn parse_value(raw: &Value) -> Option<Self> {
        if let Some(name) = raw.as_str() {
            return WindowSizeClass::parse(name).map(|preset| Self {
                preset: Some(preset),
                ..Default::default()
            });
        }
        let obj = raw.as_object()?;
        let num = |key: &str, min: f64, max: f64| {
            obj.get(key)
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(min, max).round())
        };
        let preset = obj.get("preset").and_then(Value::as_str).and_then(WindowSizeClass::parse);
        let width = num("width", HARD_MIN_WINDOW_WIDTH, HARD_MAX_WINDOW_WIDTH);
        let height = num("height", HARD_MIN_PLUGIN_HEIGHT, HARD_MAX_WINDOW_HEIGHT);
        let min_width = num("minWidth", HARD_MIN_WINDOW_WIDTH, HARD_MAX_WINDOW_WIDTH);
        let min_height = num("minHeight", HARD_MIN_PLUGIN_HEIGHT, HARD_MAX_WINDOW_HEIGHT);
        let max_width = num("maxWidth", HARD_MIN_WINDOW_WIDTH, HARD_MAX_WINDOW_WIDTH);
        let max_height = num("maxHeight", HARD_MIN_PLUGIN_HEIGHT, HARD_MAX_WINDOW_HEIGHT);
        if preset.is_none()
            && width.is_none()
            && height.is_none()
            && min_width.is_none()
            && min_height.is_none()
            && max_width.is_none()
            && max_height.is_none()
        {
            return None;
        }
        Some(Self { preset, width, height, min_width, min_height, max_width, max_height })
    }
}

/// 插件页求解输出：最终原子帧 + 当前屏标称默认尺寸 + 当前屏生效尺寸（含覆盖约束）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PluginFrameSolution {
    pub frame: SolvedFrame,
    pub default_size: (f64, f64),
    pub effective_size: (f64, f64),
}

/// 按当前屏 Work Area 与安全区动态求解插件页（或独立窗口）逻辑尺寸。
pub fn solve_plugin_size(
    work: &WorkArea,
    hint: Option<&PluginSizeHint>,
    override_size: Option<(f64, f64)>,
    detached: bool,
) -> (f64, f64) {
    let (safe_w, safe_h) = work.safe_size();
    let safe_h_usable = if detached {
        (safe_h - DETACHED_TITLEBAR_ALLOWANCE).max(safe_h.min(HARD_MIN_PLUGIN_HEIGHT))
    } else {
        safe_h
    };

    // 用户显式保存的尺寸覆盖：在切屏时受当前 Work Area 安全区约束，保留原始配置值不覆盖。
    if let Some((ov_w, ov_h)) = override_size {
        if ov_w.is_finite() && ov_h.is_finite() && ov_w > 0.0 && ov_h > 0.0 {
            let w = ov_w
                .clamp(HARD_MIN_WINDOW_WIDTH, HARD_MAX_WINDOW_WIDTH)
                .min(safe_w)
                .round();
            let h = ov_h
                .clamp(HARD_MIN_PLUGIN_HEIGHT, HARD_MAX_WINDOW_HEIGHT)
                .min(safe_h_usable)
                .round();
            return (w, h);
        }
    }

    let (mut w_axis, mut h_axis) = match hint {
        Some(h) if h.preset.is_some() => h.preset.unwrap().curves(),
        Some(h) if h.width.is_some() && h.height.is_some() => {
            let tw = h.width.unwrap();
            let th = h.height.unwrap();
            let tier = WindowSizeClass::infer_from_nominal(tw, th);
            let (tier_w, tier_h) = tier.curves();
            (
                FluidAxis {
                    min: (tw * 0.68).clamp(HARD_MIN_WINDOW_WIDTH, tw),
                    ratio: tier_w.ratio,
                    max: tw,
                },
                FluidAxis {
                    min: (th * 0.68).clamp(HARD_MIN_PLUGIN_HEIGHT, th),
                    ratio: tier_h.ratio,
                    max: th,
                },
            )
        }
        _ => WindowSizeClass::Standard.curves(),
    };

    if let Some(h) = hint {
        if let Some(min_w) = h.min_width {
            w_axis.min = min_w;
            if w_axis.max < min_w {
                w_axis.max = min_w;
            }
        }
        if let Some(max_w) = h.max_width {
            w_axis.max = max_w;
            if w_axis.min > max_w {
                w_axis.min = max_w;
            }
        }
        if h.preset.is_some() {
            if let Some(tw) = h.width {
                w_axis.max = tw.max(w_axis.min);
            }
        }
        if let Some(min_h) = h.min_height {
            h_axis.min = min_h;
            if h_axis.max < min_h {
                h_axis.max = min_h;
            }
        }
        if let Some(max_h) = h.max_height {
            h_axis.max = max_h;
            if h_axis.min > max_h {
                h_axis.min = max_h;
            }
        }
        if h.preset.is_some() {
            if let Some(th) = h.height {
                h_axis.max = th.max(h_axis.min);
            }
        }
    }

    let width = fluid_clamp(w_axis.min, w_axis.ratio, work.width, w_axis.max)
        .min(safe_w)
        .round();
    let height = fluid_clamp(h_axis.min, h_axis.ratio, work.height, h_axis.max)
        .min(safe_h_usable)
        .round();

    (width, height)
}

/// 求解插件页（或独立窗口）的 Center Gravity 原子帧：先按安全区缩容，再工作区正中定位。
pub fn solve_plugin_frame(
    work: &WorkArea,
    hint: Option<&PluginSizeHint>,
    override_size: Option<(f64, f64)>,
    detached: bool,
) -> PluginFrameSolution {
    let default_size = solve_plugin_size(work, hint, None, detached);
    let effective_size = solve_plugin_size(work, hint, override_size, detached);
    let frame = center_in_work_area(work, effective_size.0, effective_size.1);
    PluginFrameSolution { frame, default_size, effective_size }
}

/// Center Window Gravity：在 Work Area 内正中定位并保证不越过安全区外边距。
pub fn center_in_work_area(work: &WorkArea, width: f64, height: f64) -> SolvedFrame {
    let (mx, my) = work.safe_margins();
    let (safe_w, safe_h) = work.safe_size();
    let w = width.min(safe_w).max(1.0).round();
    let h = height.min(safe_h).max(1.0).round();
    let offset_x = ((work.width - w) / 2.0)
        .clamp(mx, (work.width - mx - w).max(mx))
        .round();
    let offset_y = ((work.height - h) / 2.0)
        .clamp(my, (work.height - my - h).max(my))
        .round();
    SolvedFrame { offset_x, offset_y, width: w, height: h }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1366×768 @ 150% 高缩放小笔记本（扣掉任务栏后逻辑可用区约 911×472）
    fn small_hidpi_laptop() -> WorkArea {
        WorkArea::from_physical(0, 0, 1366, 708, 1.5)
    }

    /// 14" MacBook Pro（逻辑可用区 1512×890 @ 2x）
    fn macbook_14() -> WorkArea {
        WorkArea::from_logical_cocoa(0, 64, 0.0, 56.0, 1512.0, 890.0, 2.0)
    }

    /// 1920×1080 @ 125% Windows 轻薄本（扣掉任务栏后逻辑可用区 1536×816）
    fn win_1080_125() -> WorkArea {
        WorkArea::from_physical(0, 0, 1920, 1020, 1.25)
    }

    /// 5K Studio Display / 2K 屏（逻辑可用区 2560×1360 @ 2x）
    fn big_5k_display() -> WorkArea {
        WorkArea::from_logical_cocoa(0, 50, 0.0, 70.0, 2560.0, 1360.0, 2.0)
    }

    /// 位于主屏左侧的副屏（负物理原点）
    fn left_secondary_monitor() -> WorkArea {
        WorkArea::from_physical(-1920, 0, 1920, 1032, 1.0)
    }

    #[test]
    fn host_collapsed_and_expanded_share_exact_north_gravity_top_edge() {
        for work in [small_hidpi_laptop(), macbook_14(), win_1080_125(), big_5k_display(), left_secondary_monitor()] {
            let (collapsed, metrics) = solve_host_frame(&work, HostDetent::Collapsed, None);
            let (expanded, _) = solve_host_frame(&work, HostDetent::Expanded, Some(metrics.expanded_height));
            let (mid, _) = solve_host_frame(&work, HostDetent::Expanded, Some(300.0));

            assert_eq!(collapsed.width, expanded.width, "折叠态与展开态宽度必须一致，零横向跳动");
            assert_eq!(collapsed.offset_x, expanded.offset_x, "水平居中偏移必须一致");
            assert_eq!(collapsed.offset_y, expanded.offset_y, "折叠态与展开态顶边 y 必须严格零位移");
            assert_eq!(collapsed.offset_y, mid.offset_y, "中等内容高度展开时顶边仍零位移");

            let (mx, my) = work.safe_margins();
            assert!(expanded.offset_x >= mx - 1.0, "左边界不得侵占安全区");
            assert!(expanded.offset_x + expanded.width <= work.width - mx + 1.0, "右边界不得侵占安全区");
            assert!(expanded.offset_y >= my - 1.0, "顶边界不得侵占安全区");
            assert!(expanded.offset_y + expanded.height <= work.height - my + 1.0, "底边界不得超出工作区安全下限");

            // 展开到标称高度时整体正好垂直居中（误差 ≤ 1px 四舍五入）
            let top_gap = expanded.offset_y;
            let bottom_gap = work.height - (expanded.offset_y + expanded.height);
            assert!((top_gap - bottom_gap).abs() <= 1.0, "展开标称高度后应垂直居中：top={top_gap}, bottom={bottom_gap}");
        }
    }

    #[test]
    fn host_fluid_clamping_adapts_from_small_laptop_to_5k_screen() {
        let small = solve_host_detents(&small_hidpi_laptop());
        let mbp = solve_host_detents(&macbook_14());
        let big = solve_host_detents(&big_5k_display());

        assert_eq!(small.width, 640.0, "小屏应落到宿主最小宽 640");
        assert!(mbp.width > 700.0 && mbp.width < 760.0, "14 寸屏宿主宽度应自然落在经典 720 附近：{}", mbp.width);
        assert_eq!(big.width, 860.0, "5K 大屏宿主宽度应扩展到 860 上限（支持 9 列）");
        assert!(small.expanded_height <= small_hidpi_laptop().safe_size().1);
        assert_eq!(big.expanded_height, 680.0, "5K 大屏展开标称高度达到 680 上限");
    }

    #[test]
    fn host_constraint_adjustment_clamps_oversized_requests() {
        let tiny = WorkArea::from_physical(0, 0, 1280, 660, 1.5); // 853.3 × 440 DIP
        let (frame, metrics) = solve_host_frame(&tiny, HostDetent::Expanded, Some(999.0));
        let (_, my) = tiny.safe_margins();
        assert_eq!(frame.height, metrics.expanded_height);
        assert!(frame.offset_y + frame.height <= tiny.height - my + 1.0, "极端小屏展开绝不超出工作区下限");
    }

    #[test]
    fn plugin_window_size_classes_scale_smoothly_and_never_overflow() {
        let small = small_hidpi_laptop();
        let big = big_5k_display();
        let (small_safe_w, small_safe_h) = small.safe_size();

        let mut prev_big_w = 0.0;
        for class in [
            WindowSizeClass::Compact,
            WindowSizeClass::Standard,
            WindowSizeClass::Wide,
            WindowSizeClass::Large,
        ] {
            let hint = PluginSizeHint { preset: Some(class), ..Default::default() };
            let sol_small = solve_plugin_frame(&small, Some(&hint), None, false);
            let sol_big = solve_plugin_frame(&big, Some(&hint), None, false);

            assert!(sol_small.frame.width <= small_safe_w + 0.5, "{class:?} 小屏宽不越安全区");
            assert!(sol_small.frame.height <= small_safe_h + 0.5, "{class:?} 小屏高不越安全区");
            assert!(sol_big.frame.width > prev_big_w, "大屏四档体量应单调递增");
            prev_big_w = sol_big.frame.width;

            // Center Gravity 验证：水平与垂直均精确居中（误差 ≤ 1px）
            let dx = sol_small.frame.offset_x - (small.width - (sol_small.frame.offset_x + sol_small.frame.width));
            let dy = sol_small.frame.offset_y - (small.height - (sol_small.frame.offset_y + sol_small.frame.height));
            assert!(dx.abs() <= 1.0 && dy.abs() <= 1.0, "插件页必须严格居中于 Work Area");
        }
    }

    #[test]
    fn plugin_size_hint_with_min_floor_and_legacy_dimensions() {
        let mbp = macbook_14();
        let big = big_5k_display();
        let small = small_hidpi_laptop();

        // 带 minWidth / minHeight 下限的 Size Hint
        let hint = PluginSizeHint {
            preset: Some(WindowSizeClass::Standard),
            min_width: Some(820.0),
            min_height: Some(500.0),
            ..Default::default()
        };
        let sol_small = solve_plugin_frame(&small, Some(&hint), None, false);
        assert!(sol_small.frame.width >= 820.0 && sol_small.frame.width <= small.safe_size().0);
        assert_eq!(sol_small.frame.height, small.safe_size().1.round(), "下限超出屏幕安全高度时由安全区兜底");

        // 兼容旧版 { width, height }：大屏保持声明尺寸，小屏自动流体收缩
        let legacy = PluginSizeHint { width: Some(1100.0), height: Some(720.0), ..Default::default() };
        let sol_big = solve_plugin_frame(&big, Some(&legacy), None, false);
        assert_eq!(sol_big.effective_size, (1100.0, 720.0));
        let sol_mbp = solve_plugin_frame(&mbp, Some(&legacy), None, false);
        assert!(sol_mbp.effective_size.0 <= 1100.0 && sol_mbp.effective_size.0 >= 748.0);
        let sol_small_legacy = solve_plugin_frame(&small, Some(&legacy), None, false);
        assert!(sol_small_legacy.effective_size.0 <= small.safe_size().0);
        assert!(sol_small_legacy.effective_size.1 <= small.safe_size().1);
    }

    #[test]
    fn user_saved_override_is_constrained_when_moving_to_smaller_screen() {
        let small = small_hidpi_laptop();
        let big = big_5k_display();
        let hint = PluginSizeHint { preset: Some(WindowSizeClass::Wide), ..Default::default() };
        let saved = Some((1400.0, 900.0));

        let on_big = solve_plugin_frame(&big, Some(&hint), saved, false);
        assert_eq!(on_big.effective_size, (1400.0, 900.0), "大屏上原样采用用户保存的覆盖尺寸");
        assert_ne!(on_big.default_size, on_big.effective_size, "同时返回该屏标称默认尺寸供保存/恢复状态判断");

        let on_small = solve_plugin_frame(&small, Some(&hint), saved, false);
        assert!(on_small.effective_size.0 <= small.safe_size().0 + 0.5, "切到小屏时保存覆盖必须受当前 Work Area 约束");
        assert!(on_small.effective_size.1 <= small.safe_size().1 + 0.5);
    }

    #[test]
    fn detached_window_reuses_solver_with_titlebar_allowance() {
        let small = small_hidpi_laptop();
        let hint = PluginSizeHint { preset: Some(WindowSizeClass::Large), ..Default::default() };
        let docked = solve_plugin_frame(&small, Some(&hint), None, false);
        let detached = solve_plugin_frame(&small, Some(&hint), None, true);
        assert!(
            detached.effective_size.1 <= docked.effective_size.1 - DETACHED_TITLEBAR_ALLOWANCE + 1.0,
            "独立窗口应为原生标题栏预留额外高度余量"
        );
    }

    #[test]
    fn cocoa_top_edge_stays_identical_across_collapsed_and_expanded() {
        let mbp = macbook_14();
        let (collapsed, metrics) = solve_host_frame(&mbp, HostDetent::Collapsed, None);
        let (expanded, _) = solve_host_frame(&mbp, HostDetent::Expanded, Some(metrics.expanded_height));
        let c_rect = mbp.to_cocoa_rect(collapsed).unwrap();
        let e_rect = mbp.to_cocoa_rect(expanded).unwrap();
        // Cocoa y 向上：顶边 = y + height
        assert_eq!(c_rect.1 + c_rect.3, e_rect.1 + e_rect.3, "macOS Cocoa 顶边坐标必须像素级零位移");
    }

    #[test]
    fn negative_origin_secondary_monitor_positions_correctly() {
        let left = left_secondary_monitor();
        let (frame, _) = solve_host_frame(&left, HostDetent::Collapsed, None);
        let (px_x, px_y) = left.to_physical_pos(frame.offset_x, frame.offset_y);
        assert!(px_x < 0 && px_x > -1920, "左副屏物理 x 坐标应落在 [-1920, 0) 内：{px_x}");
        assert!(px_y > 0 && px_y < 1032, "物理 y 坐标应落在工作区内：{px_y}");
    }
}
