import AppKit
import CoreGraphics
import CoreImage
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

/// 原生截图引擎：复用 OverlayPicker 与倒计时浮层，走 ScreenCaptureKit 单帧抓取（Retina PNG + 剪贴板支持）。
@MainActor
final class ScreenshotEngine {
    private let config: ShotConfig
    private var picker: OverlayPickerCoordinator?
    private var countdown: CountdownOverlay?

    init(config: ShotConfig) {
        self.config = config
    }

    func run() {
        Task { @MainActor in
            let res = await execute()
            StateIO.printJSON(res)
            NSApp.terminate(nil)
            exit(res.ok ? 0 : 1)
        }
    }

    private func execute() async -> EngineResult {
        let content: SCShareableContent
        do {
            content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        } catch {
            return EngineResult(
                ok: false,
                code: "PERMISSION",
                error: "系统没放行屏幕录制：到 系统设置 → 隐私与安全性 → 屏幕录制 里勾选 Chassis",
                detail: error.localizedDescription
            )
        }

        let filter: SCContentFilter
        let streamConfig = SCStreamConfiguration()
        let anchorRect: CGRect

        switch config.mode {
        case "region", "window":
            let coord = OverlayPickerCoordinator(mode: config.mode, content: content)
            self.picker = coord
            let outcome: PickerOutcome = await withCheckedContinuation { cont in
                coord.present { cont.resume(returning: $0) }
            }
            self.picker = nil
            // 给 WindowServer 一帧时间把选区浮层彻底撤出屏幕
            try? await Task.sleep(nanoseconds: 60_000_000)

            switch outcome {
            case .cancelled:
                return EngineResult(ok: false, code: "CANCELLED", error: "截图已取消")
            case .region(let akRect, let cgRect, let displayID, let scale):
                guard let display = content.displays.first(where: { $0.displayID == displayID }) ?? content.displays.first else {
                    return EngineResult(ok: false, code: "CAPTURE_FAILED", error: "找不到选区所在显示器")
                }
                let localSource = CaptureGeometry.displayLocalSourceRect(globalCGRect: cgRect, displayFrame: display.frame)
                filter = SCContentFilter(display: display, excludingWindows: [])
                streamConfig.sourceRect = localSource
                let px = CaptureGeometry.evenPixelSize(pointSize: localSource.size, scale: scale, maxDimension: 7680)
                streamConfig.width = px.width
                streamConfig.height = px.height
                anchorRect = akRect
            case .window(let win, let akRect, let scale):
                filter = SCContentFilter(desktopIndependentWindow: win)
                let px = CaptureGeometry.evenPixelSize(pointSize: win.frame.size, scale: scale, maxDimension: 7680)
                streamConfig.width = px.width
                streamConfig.height = px.height
                anchorRect = akRect
            }

        default:
            // full / clipboard：截取当前鼠标所在显示器（或主屏）
            let mouse = NSEvent.mouseLocation
            let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) }) ?? NSScreen.main ?? NSScreen.screens.first
            guard let screen = screen else {
                return EngineResult(ok: false, code: "CAPTURE_FAILED", error: "未找到可用显示器")
            }
            let displayID = OverlayPickerCoordinator.displayID(for: screen)
            guard let display = content.displays.first(where: { $0.displayID == displayID }) ?? content.displays.first else {
                return EngineResult(ok: false, code: "CAPTURE_FAILED", error: "未找到目标显示器")
            }
            filter = SCContentFilter(display: display, excludingWindows: [])
            let px = CaptureGeometry.evenPixelSize(pointSize: display.frame.size, scale: screen.backingScaleFactor, maxDimension: 7680)
            streamConfig.width = px.width
            streamConfig.height = px.height
            anchorRect = screen.frame
        }

        if config.delaySec > 0 && config.mode != "clipboard" {
            let ov = CountdownOverlay()
            self.countdown = ov
            let proceed: Bool = await withCheckedContinuation { cont in
                ov.run(seconds: config.delaySec, anchorAppKitRect: anchorRect) { cont.resume(returning: $0) }
            }
            self.countdown = nil
            if !proceed {
                return EngineResult(ok: false, code: "CANCELLED", error: "截图已取消")
            }
            try? await Task.sleep(nanoseconds: 60_000_000)
        }

        streamConfig.showsCursor = config.cursor
        streamConfig.pixelFormat = kCVPixelFormatType_32BGRA

        guard let cgImage = await captureSingleFrame(filter: filter, configuration: streamConfig) else {
            return EngineResult(ok: false, code: "CAPTURE_FAILED", error: "抓取屏幕图像失败")
        }

        let toClipboard = (config.mode == "clipboard") || (config.copyToClipboard == true)
        if toClipboard {
            writePNGToClipboard(cgImage)
        }

        if config.mode == "clipboard" {
            return EngineResult(
                ok: true,
                width: cgImage.width,
                height: cgImage.height,
                clipboard: true
            )
        }

        guard let outPath = config.outputPath, !outPath.isEmpty else {
            return EngineResult(ok: false, code: "DIR_FAILED", error: "未提供截图输出路径")
        }
        let outURL = URL(fileURLWithPath: outPath)
        try? FileManager.default.createDirectory(at: outURL.deletingLastPathComponent(), withIntermediateDirectories: true)

        guard writePNG(cgImage, to: outURL) else {
            return EngineResult(ok: false, code: "CAPTURE_FAILED", error: "保存 PNG 文件失败")
        }
        let size = (try? FileManager.default.attributesOfItem(atPath: outURL.path)[.size] as? UInt64) ?? 0
        return EngineResult(
            ok: true,
            path: outURL.path,
            size: size,
            width: cgImage.width,
            height: cgImage.height,
            clipboard: toClipboard
        )
    }

    private func captureSingleFrame(filter: SCContentFilter, configuration: SCStreamConfiguration) async -> CGImage? {
        if #available(macOS 14.0, *) {
            if let img = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration) {
                return img
            }
        }
        // macOS 12.3–13.x 兼容路径：一次性 SCStream 抓取首帧
        let grabber = OneShotFrameGrabber()
        let stream = SCStream(filter: filter, configuration: configuration, delegate: nil)
        let queue = DispatchQueue(label: "chassis.shot.oneshot")
        do {
            try stream.addStreamOutput(grabber, type: .screen, sampleHandlerQueue: queue)
            try await stream.startCapture()
            let image = await grabber.waitForImage(timeoutSec: 3.0)
            try? await stream.stopCapture()
            return image
        } catch {
            return nil
        }
    }

    private func writePNG(_ image: CGImage, to url: URL) -> Bool {
        guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
            return false
        }
        CGImageDestinationAddImage(dest, image, nil)
        return CGImageDestinationFinalize(dest)
    }

    private func writePNGToClipboard(_ image: CGImage) {
        let rep = NSBitmapImageRep(cgImage: image)
        guard let pngData = rep.representation(using: .png, properties: [:]) else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setData(pngData, forType: .png)
    }
}

private final class OneShotFrameGrabber: NSObject, SCStreamOutput, @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<CGImage?, Never>?
    private var delivered = false
    private let ciContext = CIContext()

    func waitForImage(timeoutSec: Double) async -> CGImage? {
        await withCheckedContinuation { cont in
            lock.lock()
            if delivered {
                lock.unlock()
                cont.resume(returning: nil)
                return
            }
            self.continuation = cont
            lock.unlock()

            DispatchQueue.global().asyncAfter(deadline: .now() + timeoutSec) { [weak self] in
                self?.finish(with: nil)
            }
        }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, let pixelBuf = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        let ci = CIImage(cvPixelBuffer: pixelBuf)
        if let cg = ciContext.createCGImage(ci, from: ci.extent) {
            finish(with: cg)
        }
    }

    private func finish(with image: CGImage?) {
        lock.lock()
        guard !delivered else {
            lock.unlock()
            return
        }
        delivered = true
        let cont = continuation
        continuation = nil
        lock.unlock()
        cont?.resume(returning: image)
    }
}
