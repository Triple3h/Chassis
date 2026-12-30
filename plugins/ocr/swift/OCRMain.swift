import AppKit
import CoreGraphics
import Foundation
import ImageIO
import Vision

// ocr-engine：macOS 原生 OCR 辅助程序（仅调用系统框架，不随包携带模型或第三方 SDK）。
// 子命令：
//   status                             → 可用识别语言、屏幕录制权限预检
//   recognize --input <path> --languages <tag,tag> → Vision 行级识别结果
//   clipboard --op token               → NSPasteboard.changeCount
//   clipboard --op grab --out <png> [--since <n>] [--wait-ms <n>] → 剪贴板图片写 PNG

func emit(_ object: [String: Any]) {
    if JSONSerialization.isValidJSONObject(object),
       let data = try? JSONSerialization.data(withJSONObject: object, options: []),
       let text = String(data: data, encoding: .utf8) {
        FileHandle.standardOutput.write(Data((text + "\n").utf8))
    } else {
        FileHandle.standardOutput.write(Data("{\"ok\":false,\"code\":\"OCR_FAILED\",\"message\":\"结果序列化失败\"}\n".utf8))
    }
}

func emitError(_ code: String, _ message: String) {
    emit(["ok": false, "code": code, "message": message])
}

func argValue(_ flag: String, in args: [String]) -> String? {
    guard let index = args.firstIndex(of: flag), index + 1 < args.count else { return nil }
    return args[index + 1]
}

/// 使用 macOS 11+ 稳定可用的 Vision 文本识别修订版（Revision 2）。
func makeRequest() -> VNRecognizeTextRequest {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.revision = VNRecognizeTextRequestRevision2
    return request
}

func supportedLanguages() -> [String] {
    if let languages = try? VNRecognizeTextRequest.supportedRecognitionLanguages(
        for: .accurate,
        revision: VNRecognizeTextRequestRevision2
    ) {
        return languages
    }
    return []
}

func runStatus() {
    #if canImport(CoreGraphics)
    let screenGranted = CGPreflightScreenCaptureAccess()
    #else
    let screenGranted = false
    #endif
    emit([
        "ok": true,
        "revision": VNRecognizeTextRequestRevision2,
        "languages": supportedLanguages(),
        "screenRecordingGranted": screenGranted,
    ])
}

func runRecognize(_ args: [String]) {
    guard let input = argValue("--input", in: args), !input.isEmpty else {
        emitError("BAD_ARGS", "缺少 --input 图片路径")
        return
    }
    let languagesArg = argValue("--languages", in: args) ?? ""
    let requested = languagesArg
        .split(separator: ",")
        .map { String($0).trimmingCharacters(in: .whitespacesAndNewlines) }
        .filter { !$0.isEmpty }
    let available = supportedLanguages()
    let supportedSet = Set(available)
    let usable = requested.filter { supportedSet.contains($0) }
    if usable.isEmpty {
        emitError("LANGUAGE_MISSING", "系统没有可用的目标 OCR 语言")
        return
    }

    let url = URL(fileURLWithPath: input)
    guard FileManager.default.fileExists(atPath: input) else {
        emitError("FILE_NOT_FOUND", "找不到所选图片")
        return
    }
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        emitError("INVALID_IMAGE", "图片解码失败，文件可能已损坏或格式不受支持")
        return
    }

    let request = makeRequest()
    request.recognitionLanguages = usable
    let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
    do {
        try handler.perform([request])
    } catch {
        emitError("OCR_FAILED", "Vision 识别失败：\(error.localizedDescription)")
        return
    }

    var lines: [[String: Any]] = []
    if let observations = request.results {
        for observation in observations {
            guard let candidate = observation.topCandidates(1).first else { continue }
            let text = candidate.string.trimmingCharacters(in: .whitespacesAndNewlines)
            if text.isEmpty { continue }
            let box = observation.boundingBox
            let x = max(0.0, min(1.0, Double(box.origin.x)))
            let y = max(0.0, min(1.0, Double(1.0 - box.origin.y - box.size.height)))
            let width = max(0.0, min(1.0 - x, Double(box.size.width)))
            let height = max(0.0, min(1.0 - y, Double(box.size.height)))
            lines.append([
                "text": candidate.string,
                "confidence": Double(candidate.confidence),
                "boundingBox": [
                    "x": x,
                    "y": y,
                    "width": width,
                    "height": height,
                ],
            ])
        }
    }
    emit([
        "ok": true,
        "lines": lines,
        "width": cgImage.width,
        "height": cgImage.height,
        "languages": usable,
    ])
}

func readClipboardPNG() -> Data? {
    let pasteboard = NSPasteboard.general
    if let png = pasteboard.data(forType: .png), !png.isEmpty {
        return png
    }
    if let tiff = pasteboard.data(forType: .tiff), let rep = NSBitmapImageRep(data: tiff) {
        if let png = rep.representation(using: .png, properties: [:]), !png.isEmpty {
            return png
        }
    }
    return nil
}

func runClipboard(_ args: [String]) {
    let operation = argValue("--op", in: args) ?? "token"
    switch operation {
    case "token":
        emit(["ok": true, "token": NSPasteboard.general.changeCount])
    case "grab":
        guard let out = argValue("--out", in: args), !out.isEmpty else {
            emitError("BAD_ARGS", "缺少 --out 输出路径")
            return
        }
        let since = Int(argValue("--since", in: args) ?? "-1") ?? -1
        let rawWait = Int(argValue("--wait-ms", in: args) ?? "0") ?? 0
        let waitMs = max(0, min(5000, rawWait))
        let started = Date()
        while true {
            let token = NSPasteboard.general.changeCount
            let changed = since < 0 || token != since
            if changed, let data = readClipboardPNG() {
                let url = URL(fileURLWithPath: out)
                do {
                    try FileManager.default.createDirectory(
                        at: url.deletingLastPathComponent(),
                        withIntermediateDirectories: true
                    )
                    try data.write(to: url, options: .atomic)
                    emit(["ok": true, "token": token, "bytes": data.count])
                } catch {
                    emitError("TEMP_FAILED", "保存剪贴板图片失败：\(error.localizedDescription)")
                }
                return
            }
            if Date().timeIntervalSince(started) * 1000.0 >= Double(waitMs) {
                if since >= 0 && token == since {
                    emitError("CLIPBOARD_UNCHANGED", "剪贴板没有新的变化，可能已取消截图")
                } else {
                    emitError("CLIPBOARD_NO_IMAGE", "剪贴板里没有图片")
                }
                return
            }
            Thread.sleep(forTimeInterval: 0.1)
        }
    default:
        emitError("BAD_ARGS", "未知剪贴板操作：\(operation)")
    }
}

@main
enum OcrEngineMain {
    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        guard let command = args.first else {
            emitError("BAD_ARGS", "用法：ocr-engine <status|recognize|clipboard> [参数]")
            exit(2)
        }
        switch command {
        case "status":
            runStatus()
        case "recognize":
            runRecognize(Array(args.dropFirst()))
        case "clipboard":
            runClipboard(Array(args.dropFirst()))
        default:
            emitError("BAD_ARGS", "未知子命令：\(command)")
            exit(2)
        }
    }
}
