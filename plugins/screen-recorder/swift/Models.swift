import Foundation

// MARK: - 录制 / 截图 / 导出配置与协议数据结构（与 Rust 侧 src/lib.rs / src/macos.rs 逐字段对齐）

struct RecordConfig: Codable {
    let mode: String           // "full" | "region" | "window"
    let delaySec: Int
    let seconds: Int?          // 最长录制秒数；nil 表示不限时
    let audio: Bool            // 麦克风
    let systemAudio: Bool      // 系统音频（macOS 13+）
    let clicks: Bool           // 点击涟漪高亮
    let cursor: Bool           // 录制鼠标指针
    let fps: Int               // 30 | 60 | 120
    let format: String         // "mp4" | "gif"
    let hud: Bool              // 悬浮控制条与区域外框
    let outputPath: String
    let dataPath: String
}

struct RecordingStateFile: Codable {
    var pid: Int32
    var workerPid: Int32?
    var backend: String
    var path: String
    var startedAt: UInt64
    var mode: String
    var interactive: Bool
    var seconds: UInt64?
    var audio: Bool
    var systemAudio: Bool
    var clicks: Bool
    var fps: UInt32
    var format: String
    var phase: String          // "picking" | "countdown" | "recording" | "paused" | "finalizing"
    var micMuted: Bool
    var pausedAt: UInt64?
    var pausedTotalMs: UInt64
}

struct ControlCommand: Codable {
    let action: String         // "pause" | "resume" | "toggle" | "stop" | "toggle-mic"
}

struct EngineResult: Codable {
    let ok: Bool
    var code: String?
    var error: String?
    var detail: String?
    var path: String?
    var size: UInt64?
    var durationMs: UInt64?
    var width: Int?
    var height: Int?
    var clipboard: Bool?
    var retryWithoutAudio: Bool?
}

struct ShotConfig: Codable {
    let mode: String           // "full" | "region" | "window" | "clipboard"
    let delaySec: Int
    let cursor: Bool
    let outputPath: String?
    let copyToClipboard: Bool?
}

struct ExportConfig: Codable {
    let action: String         // "probe" | "trim" | "gif"
    let inputPath: String
    let outputPath: String?
    let startSec: Double?
    let endSec: Double?
    let fps: Int?
    let maxWidth: Int?
}

struct ThumbnailFrame: Codable {
    let timeSec: Double
    let dataUrl: String
}

struct ProbeResult: Codable {
    let ok: Bool
    var error: String?
    var path: String?
    var durationMs: UInt64?
    var width: Int?
    var height: Int?
    var size: UInt64?
    var hasAudio: Bool?
    var previewDataUrl: String?
    var thumbnails: [ThumbnailFrame]?
}

struct EnvProbeResult: Codable {
    let ok: Bool
    let macosVersion: String
    let sckAvailable: Bool
    let systemAudioAvailable: Bool
    let screenRecordingGranted: Bool
    let micStatus: String
}

// MARK: - 原子文件读写与时间工具

enum StateIO {
    static let stateFileName = "recording.json"
    static let controlFileName = "control.json"
    static let lastResultFileName = "last-result.json"

    static func nowMillis() -> UInt64 {
        UInt64(Date().timeIntervalSince1970 * 1000.0)
    }

    static func writeJSON<T: Encodable>(_ value: T, to url: URL) {
        let dir = url.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(value) else { return }
        let tmp = url.appendingPathExtension("tmp")
        do {
            try data.write(to: tmp, options: .atomic)
            if FileManager.default.fileExists(atPath: url.path) {
                try? FileManager.default.removeItem(at: url)
            }
            try FileManager.default.moveItem(at: tmp, to: url)
        } catch {
            try? data.write(to: url, options: .atomic)
            try? FileManager.default.removeItem(at: tmp)
        }
    }

    static func readJSON<T: Decodable>(_ type: T.Type, from url: URL) -> T? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    static func printJSON<T: Encodable>(_ value: T) {
        let encoder = JSONEncoder()
        guard let data = try? encoder.encode(value),
              let text = String(data: data, encoding: .utf8) else { return }
        FileHandle.standardOutput.write(Data((text + "\n").utf8))
    }

    static func logErr(_ message: String) {
        FileHandle.standardError.write(Data(("[rec-engine] " + message + "\n").utf8))
    }
}
