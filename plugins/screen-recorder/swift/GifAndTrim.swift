import AppKit
import AVFoundation
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// 视频元信息探测 + 缩略图时间轴 + 无损裁剪 + 动图 GIF 导出（纯 Apple 原生框架，零 ffmpeg 依赖）。
enum GifAndTrimEngine {
    static func handleExport(config: ExportConfig) async {
        let inputURL = URL(fileURLWithPath: config.inputPath)
        guard FileManager.default.fileExists(atPath: inputURL.path) else {
            StateIO.printJSON(EngineResult(ok: false, code: "NOT_FOUND", error: "找不到视频文件：\(config.inputPath)"))
            return
        }

        switch config.action {
        case "probe":
            let res = await probe(url: inputURL)
            StateIO.printJSON(res)
        case "trim":
            guard let outPath = config.outputPath, !outPath.isEmpty else {
                StateIO.printJSON(EngineResult(ok: false, code: "INVALID_ARGS", error: "缺少输出路径"))
                return
            }
            let res = await trim(
                inputURL: inputURL,
                outputURL: URL(fileURLWithPath: outPath),
                startSec: max(0, config.startSec ?? 0),
                endSec: config.endSec
            )
            StateIO.printJSON(res)
        case "gif":
            guard let outPath = config.outputPath, !outPath.isEmpty else {
                StateIO.printJSON(EngineResult(ok: false, code: "INVALID_ARGS", error: "缺少 GIF 输出路径"))
                return
            }
            let res = await exportGIF(
                inputURL: inputURL,
                outputURL: URL(fileURLWithPath: outPath),
                startSec: max(0, config.startSec ?? 0),
                endSec: config.endSec,
                fps: min(max(config.fps ?? 12, 5), 24),
                maxWidth: min(max(config.maxWidth ?? 960, 240), 1920)
            )
            StateIO.printJSON(res)
        default:
            StateIO.printJSON(EngineResult(ok: false, code: "INVALID_ARGS", error: "未知导出动作：\(config.action)"))
        }
    }

    static func probe(url: URL) async -> ProbeResult {
        let asset = AVURLAsset(url: url)
        do {
            let duration = try await asset.load(.duration)
            let durationSec = max(0, CMTimeGetSeconds(duration))
            let videoTracks = try await asset.loadTracks(withMediaType: .video)
            let audioTracks = try await asset.loadTracks(withMediaType: .audio)

            var width = 0
            var height = 0
            if let track = videoTracks.first {
                let nat = try await track.load(.naturalSize)
                let tf = try await track.load(.preferredTransform)
                let transformed = nat.applying(tf)
                width = Int(abs(transformed.width).rounded())
                height = Int(abs(transformed.height).rounded())
            }

            let fileSize = (try? FileManager.default.attributesOfItem(atPath: url.path)[.size] as? UInt64) ?? 0

            let generator = AVAssetImageGenerator(asset: asset)
            generator.appliesPreferredTrackTransform = true
            generator.requestedTimeToleranceBefore = CMTime(seconds: 0.25, preferredTimescale: 600)
            generator.requestedTimeToleranceAfter = CMTime(seconds: 0.25, preferredTimescale: 600)

            // 预览大图（首帧）
            generator.maximumSize = CGSize(width: 640, height: 420)
            var previewUrl: String?
            if let firstImg = try? generator.copyCGImage(at: CMTime(seconds: min(0.1, durationSec / 2), preferredTimescale: 600), actualTime: nil) {
                previewUrl = jpegDataURL(from: firstImg, quality: 0.76)
            }

            // 8 张等距时间轴缩略图
            generator.maximumSize = CGSize(width: 220, height: 140)
            let count = durationSec > 0.2 ? 8 : 1
            var thumbs: [ThumbnailFrame] = []
            for i in 0..<count {
                let frac = count > 1 ? Double(i) / Double(count - 1) : 0.0
                let t = max(0, min(max(0, durationSec - 0.05), durationSec * frac))
                let cm = CMTime(seconds: t, preferredTimescale: 600)
                if let img = try? generator.copyCGImage(at: cm, actualTime: nil),
                   let dataUrl = jpegDataURL(from: img, quality: 0.62) {
                    thumbs.append(ThumbnailFrame(timeSec: (t * 100).rounded() / 100, dataUrl: dataUrl))
                }
            }

            return ProbeResult(
                ok: true,
                path: url.path,
                durationMs: UInt64((durationSec * 1000.0).rounded()),
                width: width,
                height: height,
                size: fileSize,
                hasAudio: !audioTracks.isEmpty,
                previewDataUrl: previewUrl,
                thumbnails: thumbs
            )
        } catch {
            return ProbeResult(ok: false, error: "读取视频元信息失败：\(error.localizedDescription)")
        }
    }

    static func trim(inputURL: URL, outputURL: URL, startSec: Double, endSec: Double?) async -> EngineResult {
        let asset = AVURLAsset(url: inputURL)
        do {
            let duration = try await asset.load(.duration)
            let totalSec = max(0, CMTimeGetSeconds(duration))
            let clampedStart = min(max(0, startSec), max(0, totalSec - 0.1))
            let clampedEnd = min(totalSec, max(clampedStart + 0.1, endSec ?? totalSec))
            let range = CMTimeRange(
                start: CMTime(seconds: clampedStart, preferredTimescale: 600),
                duration: CMTime(seconds: clampedEnd - clampedStart, preferredTimescale: 600)
            )

            try? FileManager.default.createDirectory(at: outputURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? FileManager.default.removeItem(at: outputURL)

            // 优先无损直通裁剪（毫秒级）；容器不兼容时退回最高质量重编码
            let presets = [AVAssetExportPresetPassthrough, AVAssetExportPresetHighestQuality]
            var lastErr = "导出器初始化失败"
            for preset in presets {
                guard let session = AVAssetExportSession(asset: asset, presetName: preset) else { continue }
                let fileType: AVFileType = session.supportedFileTypes.contains(.mp4) ? .mp4 : .mov
                session.outputURL = outputURL
                session.outputFileType = fileType
                session.timeRange = range
                session.shouldOptimizeForNetworkUse = true

                await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
                    session.exportAsynchronously {
                        cont.resume()
                    }
                }
                if session.status == .completed {
                    let size = (try? FileManager.default.attributesOfItem(atPath: outputURL.path)[.size] as? UInt64) ?? 0
                    return EngineResult(
                        ok: true,
                        path: outputURL.path,
                        size: size,
                        durationMs: UInt64(((clampedEnd - clampedStart) * 1000.0).rounded())
                    )
                }
                lastErr = session.error?.localizedDescription ?? "导出状态异常(\(session.status.rawValue))"
                try? FileManager.default.removeItem(at: outputURL)
            }
            return EngineResult(ok: false, code: "EXPORT_FAILED", error: "裁剪失败：\(lastErr)")
        } catch {
            return EngineResult(ok: false, code: "EXPORT_FAILED", error: "裁剪失败：\(error.localizedDescription)")
        }
    }

    static func exportGIF(
        inputURL: URL,
        outputURL: URL,
        startSec: Double,
        endSec: Double?,
        fps: Int,
        maxWidth: Int
    ) async -> EngineResult {
        let asset = AVURLAsset(url: inputURL)
        do {
            let duration = try await asset.load(.duration)
            let totalSec = max(0, CMTimeGetSeconds(duration))
            let clampedStart = min(max(0, startSec), max(0, totalSec - 0.05))
            let clampedEnd = min(totalSec, max(clampedStart + 0.1, endSec ?? totalSec))
            let clipSec = clampedEnd - clampedStart

            // 保护内存：单次 GIF 最多抽 480 帧（例如 12fps 下 40 秒），超过则自动放宽帧间隔
            let maxFrames = 480
            let rawFrames = max(1, Int((clipSec * Double(fps)).rounded()))
            let frameCount = min(rawFrames, maxFrames)
            let actualDelay = clipSec / Double(frameCount)

            try? FileManager.default.createDirectory(at: outputURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? FileManager.default.removeItem(at: outputURL)

            guard let dest = CGImageDestinationCreateWithURL(
                outputURL as CFURL,
                UTType.gif.identifier as CFString,
                frameCount,
                nil
            ) else {
                return EngineResult(ok: false, code: "EXPORT_FAILED", error: "无法创建 GIF 文件")
            }

            let fileProps: [String: Any] = [
                kCGImagePropertyGIFDictionary as String: [
                    kCGImagePropertyGIFLoopCount as String: 0,
                ]
            ]
            CGImageDestinationSetProperties(dest, fileProps as CFDictionary)

            let generator = AVAssetImageGenerator(asset: asset)
            generator.appliesPreferredTrackTransform = true
            generator.maximumSize = CGSize(width: CGFloat(maxWidth), height: CGFloat(maxWidth))
            let tol = CMTime(seconds: actualDelay * 0.45, preferredTimescale: 600)
            generator.requestedTimeToleranceBefore = tol
            generator.requestedTimeToleranceAfter = tol

            let frameProps: [String: Any] = [
                kCGImagePropertyGIFDictionary as String: [
                    kCGImagePropertyGIFUnclampedDelayTime as String: actualDelay,
                    kCGImagePropertyGIFDelayTime as String: actualDelay,
                ]
            ]

            var written = 0
            var outW = 0
            var outH = 0
            for i in 0..<frameCount {
                let t = clampedStart + Double(i) * actualDelay
                let cm = CMTime(seconds: t, preferredTimescale: 600)
                if let img = try? generator.copyCGImage(at: cm, actualTime: nil) {
                    outW = img.width
                    outH = img.height
                    CGImageDestinationAddImage(dest, img, frameProps as CFDictionary)
                    written += 1
                }
            }

            guard written > 0, CGImageDestinationFinalize(dest) else {
                try? FileManager.default.removeItem(at: outputURL)
                return EngineResult(ok: false, code: "EXPORT_FAILED", error: "GIF 写入失败（未提取到有效视频帧）")
            }

            let size = (try? FileManager.default.attributesOfItem(atPath: outputURL.path)[.size] as? UInt64) ?? 0
            return EngineResult(
                ok: true,
                path: outputURL.path,
                size: size,
                durationMs: UInt64((clipSec * 1000.0).rounded()),
                width: outW,
                height: outH
            )
        } catch {
            return EngineResult(ok: false, code: "EXPORT_FAILED", error: "导出 GIF 失败：\(error.localizedDescription)")
        }
    }

    private static func jpegDataURL(from cgImage: CGImage, quality: CGFloat) -> String? {
        let rep = NSBitmapImageRep(cgImage: cgImage)
        guard let data = rep.representation(using: .jpeg, properties: [.compressionFactor: quality]) else {
            return nil
        }
        return "data:image/jpeg;base64,\(data.base64EncodedString())"
    }
}
