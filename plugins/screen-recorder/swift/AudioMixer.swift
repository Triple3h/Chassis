import AVFoundation
import CoreMedia
import Foundation

/// 实时双源音频混音器（48kHz Stereo Float32 交错 PCM）。
///
/// 为什么用固定节拍（20ms = 960 帧）拉流混音而不是双音轨直写：
/// 1. QuickTime / 浏览器 `<video>` 默认只播放第一条音轨，系统声音 + 麦克风写成两条轨会丢失麦克风；
/// 2. macOS ScreenCaptureKit 在系统静音时会停止推送 `.audio` 回调，直接对齐会让麦克风队列积压或音画漂移；
/// 3. 定时拉流在任一通道静音/暂停/静音开关打开时自动补零，天然避免漂移与卡死，且无缝支持真暂停。
final class LiveAudioMixer {
    static let sampleRate: Double = 48_000
    static let channels: Int = 2
    private static let chunkFrames: Int = 960 // 20ms @ 48kHz
    private static let maxBufferedFrames: Int = 48_000 // 最多缓存 1 秒，防爆内存

    private let lock = NSLock()
    private var sysBuffer: [Float] = []   // interleaved L,R
    private var micBuffer: [Float] = []   // interleaved L,R
    private var formatDesc: CMAudioFormatDescription?

    private var timer: DispatchSourceTimer?
    private let queue = DispatchQueue(label: "chassis.rec.audio.mixer", qos: .userInteractive)

    private var basePTS: CMTime = .invalid
    private var emittedFrames: Int64 = 0
    private var paused: Bool = false
    private var micMuted: Bool = false
    private var running: Bool = false

    private let onBuffer: (CMSampleBuffer) -> Void

    init(onBuffer: @escaping (CMSampleBuffer) -> Void) {
        self.onBuffer = onBuffer
        self.formatDesc = Self.makeFormatDescription()
    }

    func start(sessionStartPTS: CMTime) {
        lock.lock()
        guard !running else {
            lock.unlock()
            return
        }
        running = true
        basePTS = sessionStartPTS
        emittedFrames = 0
        sysBuffer.removeAll(keepingCapacity: true)
        micBuffer.removeAll(keepingCapacity: true)
        lock.unlock()

        let source = DispatchSource.makeTimerSource(queue: queue)
        source.schedule(deadline: .now() + .milliseconds(20), repeating: .milliseconds(20), leeway: .milliseconds(2))
        source.setEventHandler { [weak self] in
            self?.tick()
        }
        timer = source
        source.resume()
    }

    func stop() {
        lock.lock()
        running = false
        lock.unlock()
        timer?.cancel()
        timer = nil
    }

    func setPaused(_ isPaused: Bool) {
        lock.lock()
        paused = isPaused
        if isPaused {
            sysBuffer.removeAll(keepingCapacity: true)
            micBuffer.removeAll(keepingCapacity: true)
        }
        lock.unlock()
    }

    func setMicMuted(_ muted: Bool) {
        lock.lock()
        micMuted = muted
        if muted {
            micBuffer.removeAll(keepingCapacity: true)
        }
        lock.unlock()
    }

    /// 推入系统音频样本（来自 ScreenCaptureKit `.audio`）
    func pushSystemAudio(_ sampleBuffer: CMSampleBuffer) {
        guard let samples = Self.extractStereoFloat32(from: sampleBuffer) else { return }
        lock.lock()
        if running && !paused {
            appendCapped(&sysBuffer, samples)
        }
        lock.unlock()
    }

    /// 推入麦克风音频样本（来自 AVCaptureAudioDataOutput）
    func pushMicAudio(_ sampleBuffer: CMSampleBuffer) {
        guard let samples = Self.extractStereoFloat32(from: sampleBuffer) else { return }
        lock.lock()
        if running && !paused && !micMuted {
            appendCapped(&micBuffer, samples)
        }
        lock.unlock()
    }

    private func appendCapped(_ buffer: inout [Float], _ incoming: [Float]) {
        buffer.append(contentsOf: incoming)
        let maxSamples = Self.maxBufferedFrames * Self.channels
        if buffer.count > maxSamples {
            buffer.removeFirst(buffer.count - maxSamples)
        }
    }

    private func tick() {
        lock.lock()
        guard running, !paused, basePTS.isValid, let formatDesc = formatDesc else {
            lock.unlock()
            return
        }

        let sampleCount = Self.chunkFrames * Self.channels
        var mixed = [Float](repeating: 0, count: sampleCount)

        let sysTake = min(sysBuffer.count, sampleCount)
        if sysTake > 0 {
            for i in 0..<sysTake {
                mixed[i] += sysBuffer[i]
            }
            sysBuffer.removeFirst(sysTake)
        }

        let micTake = min(micBuffer.count, sampleCount)
        if micTake > 0 {
            for i in 0..<micTake {
                mixed[i] += micBuffer[i]
            }
            micBuffer.removeFirst(micTake)
        }

        // 柔和限幅（防止双通道叠加削波爆音）
        for i in 0..<sampleCount {
            let v = mixed[i]
            if v > 1.0 {
                mixed[i] = 1.0
            } else if v < -1.0 {
                mixed[i] = -1.0
            }
        }

        let pts = CMTimeAdd(basePTS, CMTime(value: emittedFrames, timescale: Int32(Self.sampleRate)))
        emittedFrames += Int64(Self.chunkFrames)
        lock.unlock()

        if let sb = Self.makeSampleBuffer(samples: mixed, frameCount: Self.chunkFrames, pts: pts, formatDesc: formatDesc) {
            onBuffer(sb)
        }
    }

    private static func makeFormatDescription() -> CMAudioFormatDescription? {
        var asbd = AudioStreamBasicDescription(
            mSampleRate: sampleRate,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
            mBytesPerPacket: UInt32(channels * MemoryLayout<Float>.size),
            mFramesPerPacket: 1,
            mBytesPerFrame: UInt32(channels * MemoryLayout<Float>.size),
            mChannelsPerFrame: UInt32(channels),
            mBitsPerChannel: 32,
            mReserved: 0
        )
        var desc: CMAudioFormatDescription?
        let status = CMAudioFormatDescriptionCreate(
            allocator: kCFAllocatorDefault,
            asbd: &asbd,
            layoutSize: 0,
            layout: nil,
            magicCookieSize: 0,
            magicCookie: nil,
            extensions: nil,
            formatDescriptionOut: &desc
        )
        return status == noErr ? desc : nil
    }

    private static func makeSampleBuffer(
        samples: [Float],
        frameCount: Int,
        pts: CMTime,
        formatDesc: CMAudioFormatDescription
    ) -> CMSampleBuffer? {
        let byteSize = samples.count * MemoryLayout<Float>.size
        var blockBuffer: CMBlockBuffer?
        let createStatus = CMBlockBufferCreateWithMemoryBlock(
            allocator: kCFAllocatorDefault,
            memoryBlock: nil,
            blockLength: byteSize,
            blockAllocator: kCFAllocatorDefault,
            customBlockSource: nil,
            offsetToData: 0,
            dataLength: byteSize,
            flags: 0,
            blockBufferOut: &blockBuffer
        )
        guard createStatus == kCMBlockBufferNoErr, let block = blockBuffer else { return nil }

        let copyStatus = samples.withUnsafeBytes { raw in
            CMBlockBufferReplaceDataBytes(
                with: raw.baseAddress!,
                blockBuffer: block,
                offsetIntoDestination: 0,
                dataLength: byteSize
            )
        }
        guard copyStatus == kCMBlockBufferNoErr else { return nil }

        var timing = CMSampleTimingInfo(
            duration: CMTime(value: 1, timescale: Int32(sampleRate)),
            presentationTimeStamp: pts,
            decodeTimeStamp: .invalid
        )
        var sampleBuffer: CMSampleBuffer?
        let sbStatus = CMSampleBufferCreate(
            allocator: kCFAllocatorDefault,
            dataBuffer: block,
            dataReady: true,
            makeDataReadyCallback: nil,
            refcon: nil,
            formatDescription: formatDesc,
            sampleCount: frameCount,
            sampleTimingEntryCount: 1,
            sampleTimingArray: &timing,
            sampleSizeEntryCount: 0,
            sampleSizeArray: nil,
            sampleBufferOut: &sampleBuffer
        )
        return sbStatus == noErr ? sampleBuffer : nil
    }

    /// 从任意常见 PCM 格式的 CMSampleBuffer（交错/非交错 Float32 或 Int16，单声道或立体声）提取 48kHz 交错立体声 Float32
    static func extractStereoFloat32(from sampleBuffer: CMSampleBuffer) -> [Float]? {
        guard let desc = CMSampleBufferGetFormatDescription(sampleBuffer),
              let asbdPtr = CMAudioFormatDescriptionGetStreamBasicDescription(desc) else {
            return nil
        }
        let asbd = asbdPtr.pointee
        let numFrames = CMSampleBufferGetNumSamples(sampleBuffer)
        guard numFrames > 0, asbd.mFormatID == kAudioFormatLinearPCM else { return nil }

        let isFloat = (asbd.mFormatFlags & kAudioFormatFlagIsFloat) != 0
        let isNonInterleaved = (asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0
        let ch = Int(asbd.mChannelsPerFrame)
        guard ch >= 1 else { return nil }

        var blockBuffer: CMBlockBuffer?
        let listSize = MemoryLayout<AudioBufferList>.size + max(0, ch - 1) * MemoryLayout<AudioBuffer>.size
        let rawList = UnsafeMutableRawPointer.allocate(byteCount: listSize, alignment: MemoryLayout<AudioBufferList>.alignment)
        defer { rawList.deallocate() }
        let ablPtr = rawList.assumingMemoryBound(to: AudioBufferList.self)

        let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: ablPtr,
            bufferListSize: listSize,
            blockBufferAllocator: kCFAllocatorDefault,
            blockBufferMemoryAllocator: kCFAllocatorDefault,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: &blockBuffer
        )
        guard status == noErr else { return nil }

        let buffers = UnsafeMutableAudioBufferListPointer(ablPtr)
        guard !buffers.isEmpty else { return nil }

        var out = [Float](repeating: 0, count: numFrames * 2)

        if isFloat && asbd.mBitsPerChannel == 32 {
            if isNonInterleaved {
                let leftBuf = buffers[0]
                let rightBuf = buffers.count > 1 ? buffers[1] : buffers[0]
                guard let lPtr = leftBuf.mData?.assumingMemoryBound(to: Float.self),
                      let rPtr = rightBuf.mData?.assumingMemoryBound(to: Float.self) else { return nil }
                let count = min(numFrames, Int(leftBuf.mDataByteSize) / MemoryLayout<Float>.size)
                for i in 0..<count {
                    out[i * 2] = lPtr[i]
                    out[i * 2 + 1] = rPtr[i]
                }
            } else {
                guard let ptr = buffers[0].mData?.assumingMemoryBound(to: Float.self) else { return nil }
                let totalFloats = Int(buffers[0].mDataByteSize) / MemoryLayout<Float>.size
                let count = min(numFrames, totalFloats / ch)
                for i in 0..<count {
                    let l = ptr[i * ch]
                    let r = ch > 1 ? ptr[i * ch + 1] : l
                    out[i * 2] = l
                    out[i * 2 + 1] = r
                }
            }
            return resampleIfNeeded(out, fromRate: asbd.mSampleRate, toRate: sampleRate)
        }

        if !isFloat && asbd.mBitsPerChannel == 16 && !isNonInterleaved {
            guard let ptr = buffers[0].mData?.assumingMemoryBound(to: Int16.self) else { return nil }
            let totalSamples = Int(buffers[0].mDataByteSize) / MemoryLayout<Int16>.size
            let count = min(numFrames, totalSamples / ch)
            let norm: Float = 1.0 / 32768.0
            for i in 0..<count {
                let l = Float(ptr[i * ch]) * norm
                let r = ch > 1 ? Float(ptr[i * ch + 1]) * norm : l
                out[i * 2] = l
                out[i * 2 + 1] = r
            }
            return resampleIfNeeded(out, fromRate: asbd.mSampleRate, toRate: sampleRate)
        }

        return nil
    }

    private static func resampleIfNeeded(_ interleavedStereo: [Float], fromRate: Double, toRate: Double) -> [Float] {
        guard fromRate > 0, abs(fromRate - toRate) > 10.0 else { return interleavedStereo }
        let inFrames = interleavedStereo.count / 2
        let outFrames = max(1, Int((Double(inFrames) * toRate / fromRate).rounded()))
        var out = [Float](repeating: 0, count: outFrames * 2)
        let ratio = Double(inFrames - 1) / Double(max(1, outFrames - 1))
        for i in 0..<outFrames {
            let pos = Double(i) * ratio
            let idx = min(inFrames - 1, Int(pos))
            let next = min(inFrames - 1, idx + 1)
            let frac = Float(pos - Double(idx))
            out[i * 2] = interleavedStereo[idx * 2] * (1 - frac) + interleavedStereo[next * 2] * frac
            out[i * 2 + 1] = interleavedStereo[idx * 2 + 1] * (1 - frac) + interleavedStereo[next * 2 + 1] * frac
        }
        return out
    }
}
