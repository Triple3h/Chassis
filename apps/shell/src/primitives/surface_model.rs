#![cfg_attr(not(windows), allow(dead_code))]

//! 原生窗口玻璃表面的纯数据模型与跨平台数学层：
//! - 负责 `SurfaceRequest` 解析、逻辑像素到物理像素的 DPI 换算；
//! - 负责折叠态 / 展开态区域过渡的状态机（`RegionAnimator`）；
//! - 负责桌面 ROI 裁剪框计算与越界钳制（防止窗口拖出屏幕边缘时传出非法 `D3D11_BOX`）；
//! - 负责 HLSL `cbuffer` 对齐结构（`GlassUniforms`）的构建与 ABI 校验。
//!
//! 本模块不依赖任何平台 API，macOS 与 Windows 均会编译并执行单元测试。

use serde::Deserialize;

/// 单次渲染支持的玻璃区域上限（折叠态 1 胶囊 + 最多 6 圆钮，留足余量）。
pub const MAX_REGIONS: usize = 12;

/// 桌面背景 ROI 相对窗口四周的额外采样边距（物理像素），保证边缘折射与模糊不出现边界截断。
pub const DEFAULT_ROI_PAD_PX: u32 = 48;

/// ROI 纹理原点对齐粒度（物理像素，2 的幂），确保窗口拖动时 mipmap 采样网格相位锁死在桌面像素上。
pub const DEFAULT_ROI_ALIGN_PX: u32 = 64;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    #[serde(default = "default_alpha")]
    pub alpha: f64,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub interactive: bool,
    /// 为 true 时自动撑满窗口客户区并随窗口缩放同步（展开态 / 插件页零延迟贴合）。
    #[serde(default)]
    pub fill_window: bool,
}

fn default_alpha() -> f64 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceRequest {
    #[serde(default)]
    pub regions: Vec<SurfaceRegion>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub spacing: Option<f64>,
    #[serde(default)]
    pub duration_ms: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceTheme {
    Light,
    Dark,
}

impl SurfaceTheme {
    pub fn parse(raw: Option<&str>) -> Option<Self> {
        match raw? {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// 已换算到窗口物理像素坐标系的单个玻璃区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalRegion {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub radius: f32,
    pub alpha: f32,
    pub clear_style: bool,
    pub interactive: bool,
    pub fill_window: bool,
}

impl PhysicalRegion {
    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }
}

/// 将前端传入的逻辑像素区域列表转换为物理像素区域列表。
pub fn resolve_regions(
    regions: &[SurfaceRegion],
    window_w: u32,
    window_h: u32,
    scale: f64,
) -> Vec<PhysicalRegion> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 4.0)
    } else {
        1.0
    };
    let win_w = window_w as f32;
    let win_h = window_h as f32;
    let mut out = Vec::with_capacity(regions.len().min(MAX_REGIONS));

    for region in regions.iter().take(MAX_REGIONS) {
        let alpha = if region.alpha.is_finite() {
            region.alpha.clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        let clear_style = region.style.as_deref() == Some("clear");
        let radius = if region.radius.is_finite() {
            (region.radius.max(0.0) * scale) as f32
        } else {
            0.0
        };

        if region.fill_window {
            if window_w == 0 || window_h == 0 {
                continue;
            }
            let max_r = (win_w.min(win_h) * 0.5).max(0.0);
            out.push(PhysicalRegion {
                left: 0.0,
                top: 0.0,
                right: win_w,
                bottom: win_h,
                radius: radius.min(max_r),
                alpha,
                clear_style,
                interactive: region.interactive,
                fill_window: true,
            });
            continue;
        }

        if !region.x.is_finite()
            || !region.y.is_finite()
            || !region.width.is_finite()
            || !region.height.is_finite()
            || region.width <= 0.0
            || region.height <= 0.0
        {
            continue;
        }

        let left = (region.x * scale) as f32;
        let top = (region.y * scale) as f32;
        let width = (region.width * scale) as f32;
        let height = (region.height * scale) as f32;
        let max_r = (width.min(height) * 0.5).max(0.0);

        out.push(PhysicalRegion {
            left,
            top,
            right: left + width,
            bottom: top + height,
            radius: radius.min(max_r),
            alpha,
            clear_style,
            interactive: region.interactive,
            fill_window: false,
        });
    }

    out
}

#[derive(Debug, Clone, Copy)]
struct SlotTrack {
    from: PhysicalRegion,
    to: PhysicalRegion,
    /// 为 true 时仅淡出消失，动画结束后剔除。
    removing: bool,
}

/// 玻璃区域过渡状态机：对齐 macOS `NSAnimationContext` 语义：
/// - `fill_window` 区域永不插值矩形框（直接贴死窗口尺寸，杜绝折叠↔展开错位白框）；
/// - 新揭示或从整窗态切回的独立区域在目标位置直接落位后淡入，绝不从旧尺寸缩放飞入；
/// - 已有独立区域（如折叠态搜索胶囊宽度变化）按 ease-out cubic 平滑插值。
#[derive(Debug, Default)]
pub struct RegionAnimator {
    tracks: Vec<SlotTrack>,
    start_ms: u64,
    duration_ms: u64,
}

impl RegionAnimator {
    pub fn set_target(
        &mut self,
        next: Vec<PhysicalRegion>,
        duration_ms: f64,
        now_ms: u64,
    ) {
        let clamped_dur = if duration_ms.is_finite() {
            duration_ms.clamp(0.0, 600.0).round() as u64
        } else {
            0
        };

        if clamped_dur == 0 {
            self.tracks = next
                .into_iter()
                .map(|region| SlotTrack {
                    from: region,
                    to: region,
                    removing: false,
                })
                .collect();
            self.start_ms = now_ms;
            self.duration_ms = 0;
            return;
        }

        let current = self.sample_raw(now_ms);
        let mut tracks = Vec::with_capacity(next.len().max(current.len()).min(MAX_REGIONS));

        for (idx, target) in next.into_iter().take(MAX_REGIONS).enumerate() {
            let prev = current.get(idx).copied();
            let from = match prev {
                None => PhysicalRegion {
                    alpha: 0.0,
                    ..target
                },
                Some(p) if target.fill_window => PhysicalRegion {
                    alpha: if p.alpha <= 0.01 { 0.0 } else { p.alpha },
                    ..target
                },
                Some(p) if p.fill_window || p.alpha <= 0.01 => PhysicalRegion {
                    alpha: 0.0,
                    ..target
                },
                Some(p) => p,
            };
            tracks.push(SlotTrack {
                from,
                to: target,
                removing: false,
            });
        }

        // 多出的旧独立槽位（如折叠态圆钮减少）淡出后移除；整窗态不残留淡出。
        for prev in current.into_iter().skip(tracks.len()) {
            if tracks.len() >= MAX_REGIONS {
                break;
            }
            if prev.fill_window || prev.alpha <= 0.01 {
                continue;
            }
            tracks.push(SlotTrack {
                from: prev,
                to: PhysicalRegion { alpha: 0.0, ..prev },
                removing: true,
            });
        }

        self.tracks = tracks;
        self.start_ms = now_ms;
        self.duration_ms = clamped_dur;
    }

    /// 窗口尺寸变化时立即更新所有 `fill_window` 区域，不重启过渡动画。
    pub fn sync_fill_window_size(&mut self, window_w: u32, window_h: u32) {
        let w = window_w as f32;
        let h = window_h as f32;
        for track in &mut self.tracks {
            if track.to.fill_window {
                let max_r = (w.min(h) * 0.5).max(0.0);
                track.to.left = 0.0;
                track.to.top = 0.0;
                track.to.right = w;
                track.to.bottom = h;
                track.to.radius = track.to.radius.min(max_r);
                track.from.left = 0.0;
                track.from.top = 0.0;
                track.from.right = w;
                track.from.bottom = h;
                track.from.radius = track.from.radius.min(max_r);
            }
        }
    }

    pub fn is_animating(&self, now_ms: u64) -> bool {
        self.duration_ms > 0 && now_ms.saturating_sub(self.start_ms) < self.duration_ms
    }

    /// 采样当前时刻的可见玻璃区域列表（过滤完全透明项，并在动画结束后清理已移除槽位）。
    pub fn sample(&mut self, now_ms: u64) -> Vec<PhysicalRegion> {
        let finished = !self.is_animating(now_ms);
        let raw = self.sample_raw(now_ms);
        if finished && self.duration_ms > 0 {
            self.tracks.retain(|t| !t.removing);
            for track in &mut self.tracks {
                track.from = track.to;
            }
            self.duration_ms = 0;
        }
        raw.into_iter()
            .filter(|r| r.alpha > 0.001 && r.width() > 0.5 && r.height() > 0.5)
            .collect()
    }

    fn sample_raw(&self, now_ms: u64) -> Vec<PhysicalRegion> {
        let ease = if self.duration_ms == 0 {
            1.0f32
        } else {
            let elapsed = now_ms.saturating_sub(self.start_ms);
            let t = (elapsed as f32 / self.duration_ms as f32).clamp(0.0, 1.0);
            let inv = 1.0 - t;
            1.0 - inv * inv * inv
        };

        self.tracks
            .iter()
            .map(|track| {
                let lerp = |a: f32, b: f32| a + (b - a) * ease;
                PhysicalRegion {
                    left: lerp(track.from.left, track.to.left),
                    top: lerp(track.from.top, track.to.top),
                    right: lerp(track.from.right, track.to.right),
                    bottom: lerp(track.from.bottom, track.to.bottom),
                    radius: lerp(track.from.radius, track.to.radius),
                    alpha: lerp(track.from.alpha, track.to.alpha),
                    clear_style: track.to.clear_style,
                    interactive: track.to.interactive,
                    fill_window: track.to.fill_window,
                }
            })
            .collect()
    }
}

/// 桌面纹理 → ROI 纹理的安全复制矩形（保证源框与目标框均严格在各自纹理范围内）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyBox {
    pub src_left: u32,
    pub src_top: u32,
    pub src_right: u32,
    pub src_bottom: u32,
    pub dst_x: u32,
    pub dst_y: u32,
}

/// 窗口在桌面 ROI 纹理中的定位与裁剪信息。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoiLayout {
    pub roi_width: u32,
    pub roi_height: u32,
    /// 窗口客户区左上角在 ROI 纹理中的偏移（像素）。
    pub window_origin: [f32; 2],
    /// 从当前显示器捕获纹理复制到 ROI 纹理的合法矩形；窗口完全在显示器外时为 `None`。
    pub copy_box: Option<CopyBox>,
}

fn align_up(value: u32, align: u32) -> u32 {
    let a = align.max(1);
    value.saturating_add(a - 1) / a * a
}

/// 计算桌面捕获 ROI 纹理尺寸、桌面像素对齐原点与安全复制区域。
///
/// - `window_pos`: 窗口客户区左上角（虚拟桌面物理像素）
/// - `window_size`: 窗口客户区尺寸（物理像素）
/// - `monitor_rect`: 显示器范围 `(left, top, right, bottom)`（虚拟桌面物理像素）
pub fn compute_roi_layout(
    window_pos: (i32, i32),
    window_size: (u32, u32),
    monitor_rect: (i32, i32, i32, i32),
    pad_px: u32,
    align_px: u32,
) -> RoiLayout {
    let align = align_px.max(1);
    let win_w = window_size.0.max(1);
    let win_h = window_size.1.max(1);

    // 预留两侧 pad + 一格对齐余量，确保向下对齐后仍完全包裹 `[rel - pad, rel + win + pad]`。
    let roi_width = align_up(
        win_w.saturating_add(pad_px.saturating_mul(2)).saturating_add(align - 1),
        align,
    );
    let roi_height = align_up(
        win_h.saturating_add(pad_px.saturating_mul(2)).saturating_add(align - 1),
        align,
    );

    let (mon_left, mon_top, mon_right, mon_bottom) = monitor_rect;
    let mon_w = (mon_right as i64 - mon_left as i64).max(0);
    let mon_h = (mon_bottom as i64 - mon_top as i64).max(0);

    let rel_x = window_pos.0 as i64 - mon_left as i64;
    let rel_y = window_pos.1 as i64 - mon_top as i64;

    let align_i = align as i64;
    let pad_i = pad_px as i64;
    let crop_left = (rel_x - pad_i).div_euclid(align_i) * align_i;
    let crop_top = (rel_y - pad_i).div_euclid(align_i) * align_i;

    let window_origin = [(rel_x - crop_left) as f32, (rel_y - crop_top) as f32];

    let crop_right = crop_left + roi_width as i64;
    let crop_bottom = crop_top + roi_height as i64;

    let isect_left = crop_left.max(0);
    let isect_top = crop_top.max(0);
    let isect_right = crop_right.min(mon_w);
    let isect_bottom = crop_bottom.min(mon_h);

    let copy_box = if isect_right > isect_left && isect_bottom > isect_top {
        Some(CopyBox {
            src_left: isect_left as u32,
            src_top: isect_top as u32,
            src_right: isect_right as u32,
            src_bottom: isect_bottom as u32,
            dst_x: (isect_left - crop_left) as u32,
            dst_y: (isect_top - crop_top) as u32,
        })
    } else {
        None
    };

    RoiLayout {
        roi_width,
        roi_height,
        window_origin,
        copy_box,
    }
}

/// 与 `surface_win.hlsl` `cbuffer GlassParams : register(b0)` 逐字节对齐的常量缓冲区结构。
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GlassUniforms {
    pub window_size: [f32; 2],
    pub roi_origin: [f32; 2],
    pub roi_size: [f32; 2],
    pub scale: f32,
    pub is_dark: f32,
    pub region_count: u32,
    pub has_backdrop: u32,
    pub spacing: f32,
    pub _pad0: f32,
    pub region_rect: [[f32; 4]; MAX_REGIONS],
    pub region_meta: [[f32; 4]; MAX_REGIONS],
}

// 编译期校验常量缓冲区严格满足 D3D11 16 字节对齐与预期大小（48 + 12*16 + 12*16 = 432 字节）。
const _: () = {
    assert!(std::mem::size_of::<GlassUniforms>() == 432);
    assert!(std::mem::size_of::<GlassUniforms>() % 16 == 0);
};

impl GlassUniforms {
    pub fn build(
        window_size: (u32, u32),
        roi: &RoiLayout,
        scale: f64,
        theme: SurfaceTheme,
        spacing_logical: f64,
        has_backdrop: bool,
        regions: &[PhysicalRegion],
    ) -> Self {
        let scale_f = if scale.is_finite() && scale > 0.0 {
            scale.clamp(0.5, 4.0) as f32
        } else {
            1.0
        };
        let spacing = if spacing_logical.is_finite() {
            (spacing_logical.max(0.0) as f32) * scale_f
        } else {
            0.0
        };
        let count = regions.len().min(MAX_REGIONS);
        let mut region_rect = [[0.0f32; 4]; MAX_REGIONS];
        let mut region_meta = [[0.0f32; 4]; MAX_REGIONS];

        for (i, r) in regions.iter().take(count).enumerate() {
            region_rect[i] = [r.left, r.top, r.right, r.bottom];
            region_meta[i] = [
                r.radius,
                r.alpha,
                if r.clear_style { 1.0 } else { 0.0 },
                if r.fill_window { 1.0 } else { 0.0 },
            ];
        }

        Self {
            window_size: [window_size.0.max(1) as f32, window_size.1.max(1) as f32],
            roi_origin: roi.window_origin,
            roi_size: [roi.roi_width.max(1) as f32, roi.roi_height.max(1) as f32],
            scale: scale_f,
            is_dark: if theme.is_dark() { 1.0 } else { 0.0 },
            region_count: count as u32,
            has_backdrop: if has_backdrop { 1 } else { 0 },
            spacing,
            _pad0: 0.0,
            region_rect,
            region_meta,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_region(x: f64, y: f64, w: f64, h: f64, r: f64) -> SurfaceRegion {
        SurfaceRegion {
            x,
            y,
            width: w,
            height: h,
            radius: r,
            alpha: 1.0,
            style: Some("regular".into()),
            interactive: false,
            fill_window: false,
        }
    }

    #[test]
    fn resolves_logical_regions_with_dpi_and_fill_window() {
        let mut fill = make_region(0.0, 0.0, 10.0, 10.0, 24.0);
        fill.fill_window = true;
        let capsule = make_region(8.0, 6.0, 480.0, 52.0, 26.0);
        let invalid = make_region(0.0, 0.0, 0.0, 52.0, 10.0);

        let resolved = resolve_regions(&[fill, capsule, invalid], 1080, 720, 1.5);
        assert_eq!(resolved.len(), 2);

        assert_eq!(resolved[0].left, 0.0);
        assert_eq!(resolved[0].top, 0.0);
        assert_eq!(resolved[0].right, 1080.0);
        assert_eq!(resolved[0].bottom, 720.0);
        assert_eq!(resolved[0].radius, 36.0);
        assert!(resolved[0].fill_window);

        assert_eq!(resolved[1].left, 12.0);
        assert_eq!(resolved[1].top, 9.0);
        assert_eq!(resolved[1].right, 732.0);
        assert_eq!(resolved[1].bottom, 87.0);
        assert_eq!(resolved[1].radius, 39.0);
    }

    #[test]
    fn animator_snaps_fill_window_and_fades_new_or_removed_circles() {
        let mut anim = RegionAnimator::default();
        let pill = resolve_regions(&[make_region(8.0, 6.0, 704.0, 52.0, 26.0)], 720, 64, 1.0);
        anim.set_target(pill, 0.0, 100);

        // 折叠态揭示右侧圆钮：胶囊宽度平滑缩短，新圆钮原地淡入而非从 (0,0) 飞入
        let shrunk_and_circle = resolve_regions(
            &[
                make_region(8.0, 6.0, 640.0, 52.0, 26.0),
                make_region(660.0, 6.0, 52.0, 52.0, 26.0),
            ],
            720,
            64,
            1.0,
        );
        anim.set_target(shrunk_and_circle, 200.0, 200);
        assert!(anim.is_animating(250));

        let mid = anim.sample(300); // t = 0.5, ease-out cubic = 0.875
        assert_eq!(mid.len(), 2);
        assert!(mid[0].right < 712.0 && mid[0].right > 648.0);
        assert_eq!(mid[1].left, 660.0);
        assert!((mid[1].alpha - 0.875).abs() < 0.01);

        // 切到展开态 fill_window：矩形立即贴满窗口，不从折叠胶囊尺寸补间
        let mut expanded = make_region(0.0, 0.0, 720.0, 480.0, 24.0);
        expanded.fill_window = true;
        anim.set_target(resolve_regions(&[expanded], 720, 480, 1.0), 180.0, 400);
        let at_start = anim.sample(400);
        assert_eq!(at_start[0].left, 0.0);
        assert_eq!(at_start[0].top, 0.0);
        assert_eq!(at_start[0].right, 720.0);
        assert_eq!(at_start[0].bottom, 480.0);

        // 窗口缩放时 sync_fill_window_size 立即贴合新高度
        anim.sync_fill_window_size(720, 560);
        let resized = anim.sample(450);
        assert_eq!(resized[0].bottom, 560.0);
    }

    #[test]
    fn roi_layout_keeps_copy_box_inside_monitor_and_roi_when_partially_offscreen() {
        // 副屏在主屏左侧：[-1920, 0, 0, 1080]，窗口拖到副屏左上角外侧
        let roi = compute_roi_layout((-1940, -10), (720, 480), (-1920, 0, 0, 1080), 48, 64);
        assert_eq!(roi.roi_width % 64, 0);
        assert_eq!(roi.roi_height % 64, 0);
        let box_ = roi.copy_box.expect("partially visible window has copy box");
        assert_eq!(box_.src_left, 0);
        assert_eq!(box_.src_top, 0);
        assert!(box_.src_right <= 1920);
        assert!(box_.src_bottom <= 1080);
        assert!(box_.dst_x + (box_.src_right - box_.src_left) <= roi.roi_width);
        assert!(box_.dst_y + (box_.src_bottom - box_.src_top) <= roi.roi_height);
        // 窗口原点应在 ROI 内部
        assert!(roi.window_origin[0] >= 0.0 && roi.window_origin[1] >= 0.0);
    }

    #[test]
    fn roi_layout_handles_completely_offscreen_window() {
        let roi = compute_roi_layout((5000, 5000), (720, 480), (0, 0, 1920, 1080), 48, 64);
        assert!(roi.copy_box.is_none());
    }

    #[test]
    fn uniforms_pack_regions_and_theme_flags() {
        assert_eq!(SurfaceTheme::parse(Some("light")), Some(SurfaceTheme::Light));
        assert_eq!(SurfaceTheme::parse(Some("dark")), Some(SurfaceTheme::Dark));
        assert_eq!(SurfaceTheme::parse(Some("other")), None);
        assert_eq!(SurfaceTheme::parse(None), None);
        assert!(!SurfaceTheme::Light.is_dark());
        assert!(SurfaceTheme::Dark.is_dark());

        let roi = compute_roi_layout((200, 100), (720, 64), (0, 0, 1920, 1080), 48, 64);
        let regions = resolve_regions(&[make_region(8.0, 6.0, 704.0, 52.0, 26.0)], 720, 64, 1.0);
        let u = GlassUniforms::build((720, 64), &roi, 1.0, SurfaceTheme::Dark, 8.0, true, &regions);
        assert_eq!(u.region_count, 1);
        assert_eq!(u.has_backdrop, 1);
        assert_eq!(u.is_dark, 1.0);
        assert_eq!(u.spacing, 8.0);
        assert_eq!(u.region_rect[0], [8.0, 6.0, 712.0, 58.0]);
        assert_eq!(u.region_meta[0], [26.0, 1.0, 0.0, 0.0]);
    }
}
