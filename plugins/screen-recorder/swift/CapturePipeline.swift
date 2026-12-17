import AppKit
import AVFoundation
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import ScreenCaptureKit

/// ScreenCaptureKit + AVAssetWriter 原生录屏会话编排器：
/// 负责 选区/选窗 → 倒计时 → SCStream + 麦克风采集 → 实时混音 → 真暂停(CMTime 偏移) → 悬浮 HUD/外框/点击涟漪 → 收尾写盘/转 GIF。
@MainActor
final class RecordingSessionController: NSObject {
    private let config: RecordConfig
    private let dataDir: URL
    private let stateURL: URL
    private let controlURL: URL
    private let lastResultURL: URL
    private let tempMp4URL: URL?

    private var state: RecordingStateFile
    private var picker: OverlayPickerCoordinator?
    private var countdown: CountdownOverlay?
    private var borderWindow: BorderOverlayWindow?
    private var hudPanel: FloatingHUDPanel?
    private var rippleOverlay: ClickRippleOverlay?

    private var stream: SCStream?
    private var micSession: AVCaptureSession?
    private var writerPipeline: MediaWriterPipeline?

    private var sigIntSource: DispatchSourceSignal?
    private var sigTermSource: DispatchSourceSignal?
    private var sigUsr1Source: DispatchSourceSignal?
    private var heartbeatTimer: Timer?
    private var stopping = false
    private var finished = false

    init(config: RecordConfig) {
        self.config = config
        self.dataDir = URL(fileURLWithPath: config.dataPath)
        self.stateURL = dataDir.appendingPathComponent(StateIO.stateFileName)
        self.controlURL = dataDir.appendingPathComponent(StateIO.controlFileName)
        self.lastResultURL = dataDir.appendingPathComponent(StateIO.lastResultFileName)
        self.tempMp4URL = config.format == "gif"
            ? dataDir.appendingPathComponent("rec-gif-tmp-\(ProcessInfo.processInfo.processIdentifier).mp4")
            : nil

        let now = StateIO.nowMillis()
        self.state = RecordingStateFile(
            pid: ProcessInfo.processInfo.processIdentifier,
            workerPid: nil,
            backend: "screencapturekit",
            path: config.outputPath,
            startedAt: now,
            mode: config.mode,
            interactive: config.mode == "region" || config.mode == "window",
            seconds: config.seconds.map { UInt64($0) },
            audio: config.audio,
            systemAudio: config.systemAudio,
            clicks: config.clicks,
            fps: UInt32(config.fps),
            format: config.format,
            phase: (config.mode == "region" || config.mode == "window") ? "picking" : (config.delaySec > 0 ? "countdown" : "recording"),
            micMuted: false,
            pausedAt: nil,
            pausedTotalMs: 0
        )
        super.init()
    }

    func launch() {
        try? FileManager.default.removeItem(at: controlURL)
        try? FileManager.default.removeItem(at: lastResultURL)
        persistState()
        installSignals()

        Task { @MainActor in
            await beginFlow()
        }
    }

    private func installSignals() {
        signal(SIGINT, SIG_IGN)
        signal(SIGTERM, SIG_IGN)
        signal(SIGUSR1, SIG_IGN)

        let intSrc = DispatchSource.makeSignalSource(signal: SIGINT, queue: .main)
        intSrc.setEventHandler { [weak self] in self?.stopAndFinalize() }
        intSrc.resume()
        self.sigIntSource = intSrc

        let termSrc = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
        termSrc.setEventHandler { [weak self] in self?.stopAndFinalize() }
        termSrc.resume()
        self.sigTermSource = termSrc

        let usrSrc = DispatchSource.makeSignalSource(signal: SIGUSR1, queue: .main)
        usrSrc.setEventHandler { [weak self] in self?.consumeControlFile() }
        usrSrc.resume()
        self.sigUsr1Source = usrSrc
    }

    private func beginFlow() async {
        // 1) 检查麦克风权限（若开启麦克风）
        if config.audio {
            let status = AVCaptureDevice.authorizationStatus(for: .audio)
            if status == .denied || status == .restricted {
                failAndExit(
                    code: "AUDIO_UNAVAILABLE",
                    message: "麦克风未授权：到 系统设置 → 隐私与安全性 → 麦克风 里勾选 Chassis，或改用无声录制",
                    detail: "AVAuthorizationStatus=\(status.rawValue)",
                    retryWithoutAudio: true
                )
                return
            }
            if status == .notDetermined {
                let granted = await AVCaptureDevice.requestAccess(for: .audio)
                if !granted {
                    failAndExit(
                        code: "AUDIO_UNAVAILABLE",
                        message: "麦克风授权被拒绝，无法采集麦克风音频",
                        detail: "mic access denied",
                        retryWithoutAudio: true
                    )
                    return
                }
            }
        }

        // 2) 拉取可共享内容（也会验证屏幕录制 TCC）
        let content: SCShareableContent
        do {
            content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        } catch {
            failAndExit(
                code: "PERMISSION",
                message: "系统没放行屏幕录制：到 系统设置 → 隐私与安全性 → 屏幕录制 里勾选 Chassis，然后重新打开启动台",
                detail: error.localizedDescription,
                retryWithoutAudio: false
            )
            return
        }

        // 3) 选择目标（全屏直接进下一步；区域 / 窗口弹原生浮层）
        if config.mode == "region" || config.mode == "window" {
            state.phase = "picking"
            persistState()
            let coord = OverlayPickerCoordinator(mode: config.mode, content: content)
            self.picker = coord
            let outcome: PickerOutcome = await withCheckedContinuation { cont in
                coord.present { result in
                    cont.resume(returning: result)
                }
            }
            self.picker = nil
            switch outcome {
            case .cancelled:
                failAndExit(code: "CANCELLED", message: "录制已取消", detail: "", retryWithoutAudio: false)
                return
            case .region(let akRect, let cgRect, let displayID, let scale):
                await proceedAfterPick(
                    target: .region(appKitRect: akRect, cgRect: cgRect, displayID: displayID, scale: scale),
                    initialContent: content
                )
            case .window(let win, let akRect, let scale):
                await proceedAfterPick(
                    target: .window(win, appKitRect: akRect, scale: scale),
                    initialContent: content
                )
            }
        } else {
            // 全屏：选鼠标所在的屏幕（或主屏）
            let mouse = NSEvent.mouseLocation
            let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) }) ?? NSScreen.main ?? NSScreen.screens.first
            guard let screen = screen else {
                failAndExit(code: "START_FAILED", message: "未找到可用显示器", detail: "", retryWithoutAudio: false)
                return
            }
            let displayID = OverlayPickerCoordinator.displayID(for: screen)
            await proceedAfterPick(
                target: .full(displayID: displayID, appKitRect: screen.frame, scale: screen.backingScaleFactor),
                initialContent: content
            )
        }
    }

    private enum ResolvedTarget {
        case full(displayID: CGDirectDisplayID, appKitRect: CGRect, scale: CGFloat)
        case region(appKitRect: CGRect, cgRect: CGRect, displayID: CGDirectDisplayID, scale: CGFloat)
        case window(SCWindow, appKitRect: CGRect, scale: CGFloat)

        var anchorAppKitRect: CGRect {
            switch self {
            case .full(_, let rect, _): return rect
            case .region(let rect, _, _, _): return rect
            case .window(_, let rect, _): return rect
            }
        }
    }

    private func proceedAfterPick(target: ResolvedTarget, initialContent: SCShareableContent) async {
        // 4) 倒计时（交互模式同样支持，彻底打破 screencapture 的限制）
        if config.delaySec > 0 {
            state.phase = "countdown"
            persistState()
            let overlay = CountdownOverlay()
            self.countdown = overlay
            let proceed: Bool = await withCheckedContinuation { cont in
                overlay.run(seconds: config.delaySec, anchorAppKitRect: target.anchorAppKitRect) { ok in
                    cont.resume(returning: ok)
                }
            }
            self.countdown = nil
            if !proceed || stopping {
                failAndExit(code: "CANCELLED", message: "倒计时已取消", detail: "", retryWithoutAudio: false)
                return
            }
        }

        // 5) 启动 HUD、录制外框、点击涟漪
        var excludedWindowNumbers = Set<CGWindowID>()
        if config.hud {
            if case .region(let akRect, _, _, _) = target {
                let border = BorderOverlayWindow(captureAppKitRect: akRect)
                border.orderFrontRegardless()
                self.borderWindow = border
                excludedWindowNumbers.insert(CGWindowID(border.windowNumber))
            }
            let hud = FloatingHUDPanel(
                anchorAppKitRect: target.anchorAppKitRect,
                hasMic: config.audio,
                onTogglePause: { [weak self] in self?.togglePause() },
                onToggleMic: { [weak self] in self?.toggleMicMute() },
                onStop: { [weak self] in self?.stopAndFinalize() }
            )
            hud.orderFrontRegardless()
            self.hudPanel = hud
            excludedWindowNumbers.insert(CGWindowID(hud.windowNumber))
        }

        if config.clicks {
            let ripple = ClickRippleOverlay()
            ripple.start()
            self.rippleOverlay = ripple
        }

        // 6) 重新获取内容以拿到 HUD/外框对应的 SCWindow，从流中双保险排除
        let freshContent = (try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)) ?? initialContent
        let excludedSCWindows = freshContent.windows.filter { excludedWindowNumbers.contains($0.windowID) }

        // 7) 组装 SCContentFilter + SCStreamConfiguration
        let filter: SCContentFilter
        let streamConfig = SCStreamConfiguration()
        let outPixelSize: (width: Int, height: Int)

        switch target {
        case .full(let displayID, _, let scale):
            guard let display = freshContent.displays.first(where: { $0.displayID == displayID }) ?? freshContent.displays.first else {
                failAndExit(code: "START_FAILED", message: "找不到目标显示器", detail: "", retryWithoutAudio: false)
                return
            }
            filter = SCContentFilter(display: display, excludingWindows: excludedSCWindows)
            outPixelSize = CaptureGeometry.evenPixelSize(pointSize: display.frame.size, scale: scale)

        case .region(_, let cgRect, let displayID, let scale):
            guard let display = freshContent.displays.first(where: { $0.displayID == displayID }) ?? freshContent.displays.first else {
                failAndExit(code: "START_FAILED", message: "找不到选区所在显示器", detail: "", retryWithoutAudio: false)
                return
            }
            let localSource = CaptureGeometry.displayLocalSourceRect(globalCGRect: cgRect, displayFrame: display.frame)
            filter = SCContentFilter(display: display, excludingWindows: excludedSCWindows)
            streamConfig.sourceRect = localSource
            outPixelSize = CaptureGeometry.evenPixelSize(pointSize: localSource.size, scale: scale)

        case .window(let win, _, let scale):
            let matched = freshContent.windows.first(where: { $0.windowID == win.windowID }) ?? win
            filter = SCContentFilter(desktopIndependentWindow: matched)
            outPixelSize = CaptureGeometry.evenPixelSize(pointSize: matched.frame.size, scale: scale)
        }

        let targetFps = min(max(config.fps, 15), 120)
        streamConfig.width = outPixelSize.width
        streamConfig.height = outPixelSize.height
        streamConfig.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(targetFps))
        streamConfig.pixelFormat = kCVPixelFormatType_32BGRA
        streamConfig.showsCursor = config.cursor
        streamConfig.queueDepth = 6

        var wantsSystemAudio = false
        if config.systemAudio {
            if #available(macOS 13.0, *) {
                streamConfig.capturesAudio = true
                streamConfig.excludesCurrentProcessAudio = true
                streamConfig.sampleRate = Int(LiveAudioMixer.sampleRate)
                streamConfig.channelCount = LiveAudioMixer.channels
                wantsSystemAudio = true
            }
        }

        // 8) 初始化 AVAssetWriter 管线（GIF 模式先硬件写临时 mp4，收尾转 GIF）
        let writeTargetURL = tempMp4URL ?? URL(fileURLWithPath: config.outputPath)
        let enableAudioTrack = wantsSystemAudio || config.audio
        let pipeline: MediaWriterPipeline
        do {
            pipeline = try MediaWriterPipeline(
                outputURL: writeTargetURL,
                width: outPixelSize.width,
                height: outPixelSize.height,
                fps: targetFps,
                enableAudio: enableAudioTrack
            )
        } catch {
            failAndExit(
                code: "START_FAILED",
                message: "初始化视频写入器失败：\(error.localizedDescription)",
                detail: String(describing: error),
                retryWithoutAudio: false
            )
            return
        }
        self.writerPipeline = pipeline

        // 9) 启动麦克风采集（若开启）
        if config.audio {
            do {
                let session = try startMicCapture(pipeline: pipeline)
                self.micSession = session
            } catch {
                failAndExit(
                    code: "AUDIO_UNAVAILABLE",
                    message: "麦克风启动失败：\(error.localizedDescription)",
                    detail: String(describing: error),
                    retryWithoutAudio: true
                )
                return
            }
        }

        // 10) 启动 SCStream
        let scStream = SCStream(filter: filter, configuration: streamConfig, delegate: pipeline)
        do {
            try scStream.addStreamOutput(pipeline, type: .screen, sampleHandlerQueue: pipeline.videoQueue)
            if wantsSystemAudio {
                if #available(macOS 13.0, *) {
                    try scStream.addStreamOutput(pipeline, type: .audio, sampleHandlerQueue: pipeline.audioQueue)
                }
            }
            try await scStream.startCapture()
        } catch {
            micSession?.stopRunning()
            micSession = nil
            failAndExit(
                code: "START_FAILED",
                message: "ScreenCaptureKit 启动失败：\(error.localizedDescription)",
                detail: String(describing: error),
                retryWithoutAudio: false
            )
            return
        }
        self.stream = scStream

        // 真正开始计时（扣掉选区和倒计时耗时）
        state.startedAt = StateIO.nowMillis()
        state.phase = "recording"
        state.pausedAt = nil
        state.pausedTotalMs = 0
        persistState()

        // 11) 心跳定时器：刷新 HUD 计时、检查控制命令文件、检查限时上限
        heartbeatTimer = Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { [weak self] _ in
            DispatchQueue.main.async {
                self?.onHeartbeat()
            }
        }
    }

    private func startMicCapture(pipeline: MediaWriterPipeline) throws -> AVCaptureSession {
        guard let device = AVCaptureDevice.default(for: .audio) else {
            throw NSError(domain: "ChassisRec", code: 1, userInfo: [NSLocalizedDescriptionKey: "未找到可用麦克风设备"])
        }
        let session = AVCaptureSession()
        let input = try AVCaptureDeviceInput(device: device)
        guard session.canAddInput(input) else {
            throw NSError(domain: "ChassisRec", code: 2, userInfo: [NSLocalizedDescriptionKey: "无法挂载麦克风输入"])
        }
        session.addInput(input)

        let output = AVCaptureAudioDataOutput()
        output.audioSettings = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: LiveAudioMixer.sampleRate,
            AVNumberOfChannelsKey: LiveAudioMixer.channels,
            AVLinearPCMBitDepthKey: 32,
            AVLinearPCMIsFloatKey: true,
            AVLinearPCMIsNonInterleaved: false,
        ]
        output.setSampleBufferDelegate(pipeline, queue: pipeline.micQueue)
        guard session.canAddOutput(output) else {
            throw NSError(domain: "ChassisRec", code: 3, userInfo: [NSLocalizedDescriptionKey: "无法挂载麦克风输出"])
        }
        session.addOutput(output)
        session.startRunning()
        return session
    }

    private func activeDurationMs() -> UInt64 {
        let now = StateIO.nowMillis()
        let elapsed = now >= state.startedAt ? (now - state.startedAt) : 0
        let pendingPause = state.pausedAt.map { now >= $0 ? (now - $0) : 0 } ?? 0
        return elapsed > (state.pausedTotalMs + pendingPause)
            ? (elapsed - state.pausedTotalMs - pendingPause)
            : 0
    }

    private func onHeartbeat() {
        consumeControlFile()
        guard !stopping else { return }
        let activeMs = activeDurationMs()
        hudPanel?.update(activeMs: activeMs, paused: state.pausedAt != nil, micMuted: state.micMuted)

        if let maxSec = config.seconds, maxSec > 0, activeMs >= UInt64(maxSec) * 1000 {
            stopAndFinalize()
        }
    }

    private func consumeControlFile() {
        guard FileManager.default.fileExists(atPath: controlURL.path),
              let cmd = StateIO.readJSON(ControlCommand.self, from: controlURL) else {
            return
        }
        try? FileManager.default.removeItem(at: controlURL)
        switch cmd.action {
        case "pause":
            setPaused(true)
        case "resume":
            setPaused(false)
        case "toggle":
            togglePause()
        case "toggle-mic":
            toggleMicMute()
        case "stop":
            stopAndFinalize()
        default:
            break
        }
    }

    private func togglePause() {
        setPaused(state.pausedAt == nil)
    }

    private func setPaused(_ wantPaused: Bool) {
        guard !stopping, state.phase == "recording" || state.phase == "paused" else { return }
        let currentlyPaused = (state.pausedAt != nil)
        guard wantPaused != currentlyPaused else { return }

        let now = StateIO.nowMillis()
        if wantPaused {
            state.pausedAt = now
            state.phase = "paused"
        } else if let pAt = state.pausedAt {
            state.pausedTotalMs += (now >= pAt ? now - pAt : 0)
            state.pausedAt = nil
            state.phase = "recording"
        }
        writerPipeline?.setPaused(wantPaused)
        borderWindow?.setPaused(wantPaused)
        hudPanel?.update(activeMs: activeDurationMs(), paused: wantPaused, micMuted: state.micMuted)
        persistState()
    }

    private func toggleMicMute() {
        guard config.audio else { return }
        state.micMuted.toggle()
        writerPipeline?.setMicMuted(state.micMuted)
        hudPanel?.update(activeMs: activeDurationMs(), paused: state.pausedAt != nil, micMuted: state.micMuted)
        persistState()
    }

    private func stopAndFinalize() {
        guard !stopping else { return }
        stopping = true
        heartbeatTimer?.invalidate()
        heartbeatTimer = nil

        // 若还在选区或倒计时阶段被要求停止，直接取消
        if let activePicker = picker {
            activePicker.cancel()
            return
        }
        if countdown != nil {
            failAndExit(code: "CANCELLED", message: "倒计时已取消", detail: "", retryWithoutAudio: false)
            return
        }

        state.phase = "finalizing"
        persistState()
        teardownOverlays()

        Task { @MainActor in
            if let scStream = self.stream {
                try? await scStream.stopCapture()
                self.stream = nil
            }
            self.micSession?.stopRunning()
            self.micSession = nil

            let durationMs = self.activeDurationMs()
            let writtenURL: URL? = await self.writerPipeline?.finish()
            self.writerPipeline = nil

            guard let rawURL = writtenURL else {
                self.failAndExit(
                    code: "CAPTURE_FAILED",
                    message: "未能写入录制文件（录制时间过短或未采集到画面帧）",
                    detail: "",
                    retryWithoutAudio: false
                )
                return
            }

            if self.config.format == "gif" {
                let gifOut = URL(fileURLWithPath: self.config.outputPath)
                let gifRes = await GifAndTrimEngine.exportGIF(
                    inputURL: rawURL,
                    outputURL: gifOut,
                    startSec: 0,
                    endSec: nil,
                    fps: min(self.config.fps, 15),
                    maxWidth: 1280
                )
                try? FileManager.default.removeItem(at: rawURL)
                self.finishAndExit(result: gifRes)
            } else {
                let size = (try? FileManager.default.attributesOfItem(atPath: rawURL.path)[.size] as? UInt64) ?? 0
                let res = EngineResult(
                    ok: size > 0,
                    code: size > 0 ? nil : "CAPTURE_FAILED",
                    error: size > 0 ? nil : "录制文件为空",
                    path: rawURL.path,
                    size: size,
                    durationMs: durationMs
                )
                self.finishAndExit(result: res)
            }
        }
    }

    private func teardownOverlays() {
        borderWindow?.orderOut(nil)
        borderWindow?.close()
        borderWindow = nil

        hudPanel?.orderOut(nil)
        hudPanel?.close()
        hudPanel = nil

        rippleOverlay?.stop()
        rippleOverlay = nil
    }

    private func persistState() {
        StateIO.writeJSON(state, to: stateURL)
    }

    private func failAndExit(code: String, message: String, detail: String, retryWithoutAudio: Bool) {
        let res = EngineResult(
            ok: false,
            code: code,
            error: message,
            detail: detail.isEmpty ? nil : detail,
            retryWithoutAudio: retryWithoutAudio
        )
        finishAndExit(result: res)
    }

    private func finishAndExit(result: EngineResult) {
        guard !finished else { return }
        finished = true
        teardownOverlays()
        StateIO.writeJSON(result, to: lastResultURL)
        try? FileManager.default.removeItem(at: stateURL)
        try? FileManager.default.removeItem(at: controlURL)
        if !result.ok, let msg = result.error {
            StateIO.logErr("\(result.code ?? "ERROR"): \(msg)")
        }
        NSApp.terminate(nil)
        exit(result.ok ? 0 : 1)
    }
}

// MARK: - 底层编码与时间轴偏移写入管线（线程安全）

final class MediaWriterPipeline: NSObject, SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    let videoQueue = DispatchQueue(label: "chassis.rec.video", qos: .userInteractive)
    let audioQueue = DispatchQueue(label: "chassis.rec.sysaudio", qos: .userInteractive)
    let micQueue = DispatchQueue(label: "chassis.rec.micaudio", qos: .userInteractive)
    private let writerQueue = DispatchQueue(label: "chassis.rec.writer", qos: .userInteractive)

    private let outputURL: URL
    private let writer: AVAssetWriter
    private let videoInput: AVAssetWriterInput
    private let audioInput: AVAssetWriterInput?
    private var mixer: LiveAudioMixer?

    private var sessionStarted = false
    private var finishing = false
    private var isPaused = false
    private var pauseStartPTS: CMTime?
    private var totalPausedOffset: CMTime = .zero
    private var lastVideoPTS: CMTime = .invalid
    private var wroteAnyFrame = false

    init(outputURL: URL, width: Int, height: Int, fps: Int, enableAudio: Bool) throws {
        self.outputURL = outputURL
        try? FileManager.default.createDirectory(at: outputURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: outputURL)

        let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mp4)
        let bitrate = CaptureGeometry.recommendedBitrate(width: width, height: height, fps: fps)
        let videoSettings: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: bitrate,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
                AVVideoMaxKeyFrameIntervalKey: max(30, fps * 2),
                AVVideoExpectedSourceFrameRateKey: fps,
            ],
        ]
        let vInput = AVAssetWriterInput(mediaType: .video, outputSettings: videoSettings)
        vInput.expectsMediaDataInRealTime = true
        guard writer.canAdd(vInput) else {
            throw NSError(domain: "ChassisRec", code: 10, userInfo: [NSLocalizedDescriptionKey: "AVAssetWriter 拒绝视频轨道"])
        }
        writer.add(vInput)

        var aInput: AVAssetWriterInput?
        if enableAudio {
            let audioSettings: [String: Any] = [
                AVFormatIDKey: kAudioFormatMPEG4AAC,
                AVSampleRateKey: LiveAudioMixer.sampleRate,
                AVNumberOfChannelsKey: LiveAudioMixer.channels,
                AVEncoderBitRateKey: 192_000,
            ]
            let input = AVAssetWriterInput(mediaType: .audio, outputSettings: audioSettings)
            input.expectsMediaDataInRealTime = true
            if writer.canAdd(input) {
                writer.add(input)
                aInput = input
            }
        }

        self.writer = writer
        self.videoInput = vInput
        self.audioInput = aInput
        super.init()

        if aInput != nil {
            self.mixer = LiveAudioMixer { [weak self] mixedBuffer in
                self?.appendMixedAudio(mixedBuffer)
            }
        }
    }

    func setPaused(_ paused: Bool) {
        writerQueue.async {
            self.isPaused = paused
            self.mixer?.setPaused(paused)
        }
    }

    func setMicMuted(_ muted: Bool) {
        mixer?.setMicMuted(muted)
    }

    // MARK: - SCStreamOutput

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard CMSampleBufferIsValid(sampleBuffer) else { return }
        switch type {
        case .screen:
            guard isCompleteVideoFrame(sampleBuffer) else { return }
            writerQueue.async {
                self.handleVideoSample(sampleBuffer)
            }
        case .audio:
            mixer?.pushSystemAudio(sampleBuffer)
        default:
            break
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        StateIO.logErr("SCStream stopped with error: \(error.localizedDescription)")
    }

    // MARK: - AVCaptureAudioDataOutputSampleBufferDelegate

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        guard CMSampleBufferIsValid(sampleBuffer) else { return }
        mixer?.pushMicAudio(sampleBuffer)
    }

    // MARK: - 帧处理与真暂停时间戳偏移

    private func isCompleteVideoFrame(_ sampleBuffer: CMSampleBuffer) -> Bool {
        guard CMSampleBufferGetImageBuffer(sampleBuffer) != nil else { return false }
        guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let first = attachments.first,
              let statusRaw = first[.status] as? Int,
              let status = SCFrameStatus(rawValue: statusRaw) else {
            return true
        }
        return status == .complete
    }

    private func handleVideoSample(_ sampleBuffer: CMSampleBuffer) {
        guard !finishing else { return }
        let rawPTS = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        guard rawPTS.isValid else { return }

        if isPaused {
            if pauseStartPTS == nil {
                pauseStartPTS = rawPTS
            }
            return
        }

        if let pStart = pauseStartPTS {
            let delta = CMTimeSubtract(rawPTS, pStart)
            if CMTimeCompare(delta, .zero) > 0 {
                totalPausedOffset = CMTimeAdd(totalPausedOffset, delta)
            }
            pauseStartPTS = nil
        }

        let adjustedPTS = CMTimeSubtract(rawPTS, totalPausedOffset)
        if !sessionStarted {
            guard writer.startWriting() else {
                StateIO.logErr("AVAssetWriter startWriting failed: \(writer.error?.localizedDescription ?? "unknown")")
                return
            }
            writer.startSession(atSourceTime: adjustedPTS)
            sessionStarted = true
            mixer?.start(sessionStartPTS: adjustedPTS)
        }

        guard writer.status == .writing, videoInput.isReadyForMoreMediaData else { return }
        if lastVideoPTS.isValid && CMTimeCompare(adjustedPTS, lastVideoPTS) <= 0 {
            return
        }

        let bufferToWrite: CMSampleBuffer
        if CMTimeCompare(totalPausedOffset, .zero) > 0 {
            guard let shifted = shiftTiming(of: sampleBuffer, bySubtracting: totalPausedOffset) else { return }
            bufferToWrite = shifted
        } else {
            bufferToWrite = sampleBuffer
        }

        if videoInput.append(bufferToWrite) {
            lastVideoPTS = adjustedPTS
            wroteAnyFrame = true
        }
    }

    private func appendMixedAudio(_ sampleBuffer: CMSampleBuffer) {
        writerQueue.async {
            guard !self.finishing, self.sessionStarted, !self.isPaused,
                  self.writer.status == .writing,
                  let aInput = self.audioInput,
                  aInput.isReadyForMoreMediaData else {
                return
            }
            aInput.append(sampleBuffer)
        }
    }

    private func shiftTiming(of sampleBuffer: CMSampleBuffer, bySubtracting offset: CMTime) -> CMSampleBuffer? {
        var count: CMItemCount = 0
        guard CMSampleBufferGetSampleTimingInfoArray(sampleBuffer, entryCount: 0, arrayToFill: nil, entriesNeededOut: &count) == noErr,
              count > 0 else {
            return nil
        }
        var timings = [CMSampleTimingInfo](repeating: CMSampleTimingInfo(), count: count)
        guard CMSampleBufferGetSampleTimingInfoArray(sampleBuffer, entryCount: count, arrayToFill: &timings, entriesNeededOut: &count) == noErr else {
            return nil
        }
        for i in 0..<timings.count {
            if timings[i].presentationTimeStamp.isValid {
                timings[i].presentationTimeStamp = CMTimeSubtract(timings[i].presentationTimeStamp, offset)
            }
            if timings[i].decodeTimeStamp.isValid {
                timings[i].decodeTimeStamp = CMTimeSubtract(timings[i].decodeTimeStamp, offset)
            }
        }
        var out: CMSampleBuffer?
        let status = CMSampleBufferCreateCopyWithNewTiming(
            allocator: kCFAllocatorDefault,
            sampleBuffer: sampleBuffer,
            sampleTimingEntryCount: timings.count,
            sampleTimingArray: &timings,
            sampleBufferOut: &out
        )
        return status == noErr ? out : nil
    }

    func finish() async -> URL? {
        mixer?.stop()
        return await withCheckedContinuation { cont in
            writerQueue.async {
                guard !self.finishing else {
                    cont.resume(returning: nil)
                    return
                }
                self.finishing = true
                guard self.sessionStarted, self.wroteAnyFrame else {
                    self.writer.cancelWriting()
                    try? FileManager.default.removeItem(at: self.outputURL)
                    cont.resume(returning: nil)
                    return
                }
                self.videoInput.markAsFinished()
                self.audioInput?.markAsFinished()
                self.writer.finishWriting {
                    if self.writer.status == .completed {
                        cont.resume(returning: self.outputURL)
                    } else {
                        StateIO.logErr("finishWriting failed: \(self.writer.error?.localizedDescription ?? "unknown")")
                        cont.resume(returning: nil)
                    }
                }
            }
        }
    }
}
