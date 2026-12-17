import CoreGraphics
import Foundation

/// 坐标转换与编码尺寸纯计算（不依赖 GUI，可单测验证）。
///
/// macOS 两套坐标系：
/// - AppKit（NSScreen / NSWindow / NSEvent）：主屏左下角为原点，Y 向上；
/// - CoreGraphics / ScreenCaptureKit（SCDisplay.frame / SCWindow.frame）：主屏左上角为原点，Y 向下。
enum CaptureGeometry {
    /// AppKit 全局矩形 → CoreGraphics 全局矩形（原点在主屏左上角）
    static func appKitToCG(_ rect: CGRect, primaryScreenHeight: CGFloat) -> CGRect {
        let cgY = primaryScreenHeight - (rect.origin.y + rect.height)
        return CGRect(x: rect.origin.x, y: cgY, width: rect.width, height: rect.height)
    }

    /// CoreGraphics 全局矩形 → AppKit 全局矩形
    static func cgToAppKit(_ rect: CGRect, primaryScreenHeight: CGFloat) -> CGRect {
        let akY = primaryScreenHeight - (rect.origin.y + rect.height)
        return CGRect(x: rect.origin.x, y: akY, width: rect.width, height: rect.height)
    }

    /// 将全局 CG 选区转换为某块显示器本地的 `SCStreamConfiguration.sourceRect`（点坐标），并裁剪到显示器边界内。
    static func displayLocalSourceRect(globalCGRect: CGRect, displayFrame: CGRect) -> CGRect {
        let clipped = globalCGRect.intersection(displayFrame)
        guard !clipped.isNull, !clipped.isEmpty else {
            return CGRect(origin: .zero, size: displayFrame.size)
        }
        return CGRect(
            x: clipped.origin.x - displayFrame.origin.x,
            y: clipped.origin.y - displayFrame.origin.y,
            width: clipped.width,
            height: clipped.height
        )
    }

    /// 计算适合 H.264 / YUV420p 的偶数像素宽高（并按需限制最大边长，防止超大 5K/6K 屏幕压垮实时编码）
    static func evenPixelSize(pointSize: CGSize, scale: CGFloat, maxDimension: Int = 3840) -> (width: Int, height: Int) {
        var rawW = max(2.0, pointSize.width * max(1.0, scale))
        var rawH = max(2.0, pointSize.height * max(1.0, scale))
        let maxSide = max(rawW, rawH)
        if maxSide > CGFloat(maxDimension) {
            let ratio = CGFloat(maxDimension) / maxSide
            rawW *= ratio
            rawH *= ratio
        }
        let evenW = max(2, (Int(rawW.rounded()) / 2) * 2)
        let evenH = max(2, (Int(rawH.rounded()) / 2) * 2)
        return (evenW, evenH)
    }

    /// 录制外框的 AppKit 矩形：向选区外侧扩出 `borderWidth + margin`，保证描边永远压不到被录制画面里
    static func outerBorderRect(for captureAppKitRect: CGRect, borderWidth: CGFloat = 2.0, margin: CGFloat = 2.0) -> CGRect {
        let inset = -(borderWidth + margin)
        return captureAppKitRect.insetBy(dx: inset, dy: inset)
    }

    /// 建议 H.264 平均码率（bps）：按分辨率与帧率自适应
    static func recommendedBitrate(width: Int, height: Int, fps: Int) -> Int {
        let pixels = Double(width * height)
        let effectiveFps = Double(min(max(fps, 15), 60))
        let raw = pixels * effectiveFps * 0.14
        return Int(min(28_000_000.0, max(4_000_000.0, raw)))
    }
}
