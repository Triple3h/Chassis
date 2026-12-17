import AppKit
import QuartzCore

// MARK: - 录制区域外框指示（画在采集区之外 + sharingType=.none + SCContentFilter 排除，绝不入画面）

@MainActor
final class BorderOverlayWindow: NSPanel {
    private let borderView: BorderStrokeView

    init(captureAppKitRect: CGRect) {
        let frame = CaptureGeometry.outerBorderRect(for: captureAppKitRect, borderWidth: 2, margin: 2)
        self.borderView = BorderStrokeView(frame: CGRect(origin: .zero, size: frame.size))
        super.init(
            contentRect: frame,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        self.level = .statusBar
        self.isOpaque = false
        self.backgroundColor = .clear
        self.hasShadow = false
        self.ignoresMouseEvents = true
        self.sharingType = .none
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        self.contentView = borderView
    }

    func setPaused(_ paused: Bool) {
        borderView.isPaused = paused
        borderView.needsDisplay = true
    }
}

@MainActor
private final class BorderStrokeView: NSView {
    var isPaused = false

    override func draw(_ dirtyRect: NSRect) {
        let strokeRect = bounds.insetBy(dx: 1.5, dy: 1.5)
        let path = NSBezierPath(roundedRect: strokeRect, xRadius: 5, yRadius: 5)
        path.lineWidth = 2.0
        if isPaused {
            let pattern: [CGFloat] = [6, 4]
            path.setLineDash(pattern, count: 2, phase: 0)
            NSColor.systemOrange.withAlphaComponent(0.92).setStroke()
        } else {
            NSColor.systemRed.withAlphaComponent(0.92).setStroke()
        }
        path.stroke()
    }
}

// MARK: - 录制中悬浮控制条（Floating HUD：计时 / 暂停 / 静音 / 停止，可拖拽，不入画面）

@MainActor
final class FloatingHUDPanel: NSPanel {
    private let dotLayer = CALayer()
    private let timerLabel = NSTextField(labelWithString: "00:00")
    private let pauseButton = NSButton()
    private let micButton = NSButton()
    private let stopButton = NSButton()

    private let hasMic: Bool
    private let onTogglePause: () -> Void
    private let onToggleMic: () -> Void
    private let onStop: () -> Void

    init(
        anchorAppKitRect: CGRect,
        hasMic: Bool,
        onTogglePause: @escaping () -> Void,
        onToggleMic: @escaping () -> Void,
        onStop: @escaping () -> Void
    ) {
        self.hasMic = hasMic
        self.onTogglePause = onTogglePause
        self.onToggleMic = onToggleMic
        self.onStop = onStop

        let hudWidth: CGFloat = hasMic ? 216 : 182
        let hudHeight: CGFloat = 38
        let origin = Self.defaultOrigin(anchor: anchorAppKitRect, size: CGSize(width: hudWidth, height: hudHeight))

        super.init(
            contentRect: CGRect(origin: origin, size: CGSize(width: hudWidth, height: hudHeight)),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        self.level = .floating
        self.isOpaque = false
        self.backgroundColor = .clear
        self.hasShadow = true
        self.isMovableByWindowBackground = true
        self.sharingType = .none
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        setupUI(width: hudWidth, height: hudHeight)
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    private static func defaultOrigin(anchor: CGRect, size: CGSize) -> CGPoint {
        let screen = NSScreen.screens.first(where: { $0.frame.intersects(anchor) }) ?? NSScreen.main
        let visible = screen?.visibleFrame ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        // 默认贴在选区下方居中；若选区接近全屏或贴底则贴到屏幕顶部中央
        var x = anchor.midX - size.width / 2
        x = max(visible.minX + 12, min(visible.maxX - size.width - 12, x))
        let belowY = anchor.minY - size.height - 14
        let y: CGFloat
        if belowY >= visible.minY + 12 {
            y = belowY
        } else {
            y = visible.maxY - size.height - 16
        }
        return CGPoint(x: x, y: y)
    }

    private func setupUI(width: CGFloat, height: CGFloat) {
        let glass = NSVisualEffectView(frame: CGRect(x: 0, y: 0, width: width, height: height))
        glass.material = .hudWindow
        glass.blendingMode = .behindWindow
        glass.state = .active
        glass.appearance = NSAppearance(named: .darkAqua)
        glass.wantsLayer = true
        glass.layer?.cornerRadius = height / 2
        glass.layer?.masksToBounds = true
        glass.layer?.borderWidth = 1
        glass.layer?.borderColor = NSColor.white.withAlphaComponent(0.16).cgColor

        // 红点指示
        let dotHost = NSView(frame: CGRect(x: 13, y: (height - 8) / 2, width: 8, height: 8))
        dotHost.wantsLayer = true
        dotLayer.frame = CGRect(x: 0, y: 0, width: 8, height: 8)
        dotLayer.cornerRadius = 4
        dotLayer.backgroundColor = NSColor.systemRed.cgColor
        dotHost.layer?.addSublayer(dotLayer)
        glass.addSubview(dotHost)
        startPulse()

        // 等宽计时
        timerLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .semibold)
        timerLabel.textColor = .white
        timerLabel.alignment = .left
        timerLabel.frame = CGRect(x: 27, y: (height - 18) / 2, width: 58, height: 18)
        glass.addSubview(timerLabel)

        var cursorX: CGFloat = 90

        // 暂停 / 继续
        configureIconButton(pauseButton, symbol: "pause.fill", tooltip: "暂停 / 继续录制", x: cursorX, y: (height - 26) / 2)
        pauseButton.target = self
        pauseButton.action = #selector(handlePause)
        glass.addSubview(pauseButton)
        cursorX += 32

        // 麦克风静音（仅开麦时出现）
        if hasMic {
            configureIconButton(micButton, symbol: "mic.fill", tooltip: "静音 / 取消静音麦克风", x: cursorX, y: (height - 26) / 2)
            micButton.target = self
            micButton.action = #selector(handleMic)
            glass.addSubview(micButton)
            cursorX += 32
        }

        // 停止并保存（醒目红色胶囊按钮）
        stopButton.frame = CGRect(x: cursorX + 2, y: (height - 26) / 2, width: 48, height: 26)
        stopButton.isBordered = false
        stopButton.wantsLayer = true
        stopButton.layer?.backgroundColor = NSColor.systemRed.cgColor
        stopButton.layer?.cornerRadius = 13
        stopButton.title = ""
        stopButton.toolTip = "停止并保存"
        if let img = NSImage(systemSymbolName: "stop.fill", accessibilityDescription: "停止") {
            let cfg = NSImage.SymbolConfiguration(pointSize: 11, weight: .bold)
            stopButton.image = img.withSymbolConfiguration(cfg)
            stopButton.contentTintColor = .white
        }
        stopButton.target = self
        stopButton.action = #selector(handleStop)
        glass.addSubview(stopButton)

        self.contentView = glass
    }

    private func configureIconButton(_ btn: NSButton, symbol: String, tooltip: String, x: CGFloat, y: CGFloat) {
        btn.frame = CGRect(x: x, y: y, width: 26, height: 26)
        btn.isBordered = false
        btn.wantsLayer = true
        btn.layer?.backgroundColor = NSColor.white.withAlphaComponent(0.10).cgColor
        btn.layer?.cornerRadius = 13
        btn.title = ""
        btn.toolTip = tooltip
        if let img = NSImage(systemSymbolName: symbol, accessibilityDescription: tooltip) {
            let cfg = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
            btn.image = img.withSymbolConfiguration(cfg)
            btn.contentTintColor = .white
        }
    }

    private func startPulse() {
        dotLayer.removeAllAnimations()
        let anim = CABasicAnimation(keyPath: "opacity")
        anim.fromValue = 1.0
        anim.toValue = 0.28
        anim.duration = 0.7
        anim.autoreverses = true
        anim.repeatCount = .infinity
        dotLayer.add(anim, forKey: "pulse")
    }

    func update(activeMs: UInt64, paused: Bool, micMuted: Bool) {
        let total = Int(activeMs / 1000)
        let h = total / 3600
        let m = (total % 3600) / 60
        let s = total % 60
        timerLabel.stringValue = h > 0
            ? String(format: "%d:%02d:%02d", h, m, s)
            : String(format: "%02d:%02d", m, s)

        if paused {
            dotLayer.removeAllAnimations()
            dotLayer.opacity = 1.0
            dotLayer.backgroundColor = NSColor.systemOrange.cgColor
            if let img = NSImage(systemSymbolName: "play.fill", accessibilityDescription: "继续") {
                pauseButton.image = img.withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold))
            }
        } else {
            dotLayer.backgroundColor = NSColor.systemRed.cgColor
            if dotLayer.animation(forKey: "pulse") == nil {
                startPulse()
            }
            if let img = NSImage(systemSymbolName: "pause.fill", accessibilityDescription: "暂停") {
                pauseButton.image = img.withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold))
            }
        }

        if hasMic {
            let symbol = micMuted ? "mic.slash.fill" : "mic.fill"
            if let img = NSImage(systemSymbolName: symbol, accessibilityDescription: "麦克风") {
                micButton.image = img.withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold))
                micButton.contentTintColor = micMuted ? NSColor.systemOrange : .white
            }
        }
    }

    @objc private func handlePause() { onTogglePause() }
    @objc private func handleMic() { onToggleMic() }
    @objc private func handleStop() { onStop() }
}

// MARK: - 鼠标点击涟漪高亮（刻意不设 sharingType=.none，使其被录进视频画面）

@MainActor
final class ClickRippleOverlay {
    private var windows: [NSWindow] = []
    private var monitor: Any?

    func start() {
        for screen in NSScreen.screens {
            let win = NSWindow(
                contentRect: screen.frame,
                styleMask: [.borderless],
                backing: .buffered,
                defer: false
            )
            win.level = .statusBar
            win.isOpaque = false
            win.backgroundColor = .clear
            win.hasShadow = false
            win.ignoresMouseEvents = true
            win.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
            let root = NSView(frame: CGRect(origin: .zero, size: screen.frame.size))
            root.wantsLayer = true
            win.contentView = root
            win.orderFrontRegardless()
            windows.append(win)
        }

        monitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] event in
            let isRight = (event.type == .rightMouseDown)
            let location = NSEvent.mouseLocation
            DispatchQueue.main.async {
                self?.spawnRipple(at: location, isRightClick: isRight)
            }
        }
    }

    func stop() {
        if let m = monitor {
            NSEvent.removeMonitor(m)
            monitor = nil
        }
        for win in windows {
            win.orderOut(nil)
            win.close()
        }
        windows.removeAll()
    }

    private func spawnRipple(at globalAppKitPoint: CGPoint, isRightClick: Bool) {
        guard let win = windows.first(where: { $0.frame.contains(globalAppKitPoint) }),
              let hostLayer = win.contentView?.layer else { return }

        let local = CGPoint(
            x: globalAppKitPoint.x - win.frame.origin.x,
            y: globalAppKitPoint.y - win.frame.origin.y
        )
        let diameter: CGFloat = 52
        let ring = CAShapeLayer()
        ring.bounds = CGRect(x: 0, y: 0, width: diameter, height: diameter)
        ring.position = local
        ring.path = CGPath(ellipseIn: ring.bounds, transform: nil)
        let color = isRightClick ? NSColor.systemOrange : NSColor.systemBlue
        ring.fillColor = color.withAlphaComponent(0.18).cgColor
        ring.strokeColor = color.withAlphaComponent(0.90).cgColor
        ring.lineWidth = 3.0

        hostLayer.addSublayer(ring)

        let scale = CABasicAnimation(keyPath: "transform.scale")
        scale.fromValue = 0.25
        scale.toValue = 1.35

        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0.95
        fade.toValue = 0.0

        let group = CAAnimationGroup()
        group.animations = [scale, fade]
        group.duration = 0.36
        group.timingFunction = CAMediaTimingFunction(name: .easeOut)
        group.fillMode = .forwards
        group.isRemovedOnCompletion = false

        CATransaction.begin()
        CATransaction.setCompletionBlock {
            ring.removeFromSuperlayer()
        }
        ring.add(group, forKey: "ripple")
        CATransaction.commit()
    }
}
