import AppKit
import Foundation
import ScreenCaptureKit

enum PickerOutcome {
    case region(appKitRect: CGRect, cgRect: CGRect, displayID: CGDirectDisplayID, scale: CGFloat)
    case window(SCWindow, appKitRect: CGRect, scale: CGFloat)
    case cancelled
}

/// 跨多屏原生选区 / 选窗浮层（借鉴 macshot 的清爽交互：暗角挖空、像素尺寸标尺、空格切窗口吸附、Esc 取消）。
@MainActor
final class OverlayPickerCoordinator {
    private var windows: [PickerOverlayWindow] = []
    private var shareableWindows: [SCWindow] = []
    private var displays: [SCDisplay] = []
    private var primaryHeight: CGFloat = 0
    private var mode: String // "region" | "window"
    private var completion: ((PickerOutcome) -> Void)?
    private var completed = false

    init(mode: String, content: SCShareableContent) {
        self.mode = mode
        self.displays = content.displays
        self.primaryHeight = Self.primaryScreenHeight()
        // 过滤掉不可见、极小或本进程自身的窗口
        let selfPid = ProcessInfo.processInfo.processIdentifier
        self.shareableWindows = content.windows.filter { win in
            guard win.isOnScreen else { return false }
            guard win.windowLayer == 0 else { return false }
            guard win.frame.width >= 40 && win.frame.height >= 40 else { return false }
            if let app = win.owningApplication, app.processID == selfPid { return false }
            return true
        }
    }

    func present(completion: @escaping (PickerOutcome) -> Void) {
        self.completion = completion
        NSApp.activate(ignoringOtherApps: true)

        for screen in NSScreen.screens {
            let panel = PickerOverlayWindow(
                screen: screen,
                mode: mode,
                primaryHeight: primaryHeight,
                coordinator: self
            )
            windows.append(panel)
            panel.orderFrontRegardless()
        }
        // 让鼠标所在屏幕的浮层成为 key window 以接收 Esc / Space 键盘事件
        let mouse = NSEvent.mouseLocation
        if let active = windows.first(where: { $0.frame.contains(mouse) }) ?? windows.first {
            active.makeKeyAndOrderFront(nil)
        }
        NSCursor.crosshair.push()
    }

    func toggleMode() {
        mode = (mode == "window") ? "region" : "window"
        for panel in windows {
            panel.updateMode(mode)
        }
    }

    func windowUnder(appKitPoint: CGPoint) -> (SCWindow, CGRect)? {
        let cgPoint = CGPoint(x: appKitPoint.x, y: primaryHeight - appKitPoint.y)
        for win in shareableWindows {
            if win.frame.contains(cgPoint) {
                let akRect = CaptureGeometry.cgToAppKit(win.frame, primaryScreenHeight: primaryHeight)
                return (win, akRect)
            }
        }
        return nil
    }

    func finishRegion(appKitRect: CGRect, screen: NSScreen) {
        guard !completed else { return }
        completed = true
        cleanup()

        let cgRect = CaptureGeometry.appKitToCG(appKitRect, primaryScreenHeight: primaryHeight)
        let displayID = Self.displayID(for: screen)
        let scale = screen.backingScaleFactor
        completion?(.region(appKitRect: appKitRect, cgRect: cgRect, displayID: displayID, scale: scale))
    }

    func finishWindow(_ win: SCWindow) {
        guard !completed else { return }
        completed = true
        cleanup()

        let akRect = CaptureGeometry.cgToAppKit(win.frame, primaryScreenHeight: primaryHeight)
        let screen = NSScreen.screens.first(where: { $0.frame.intersects(akRect) }) ?? NSScreen.main
        let scale = screen?.backingScaleFactor ?? 2.0
        completion?(.window(win, appKitRect: akRect, scale: scale))
    }

    func cancel() {
        guard !completed else { return }
        completed = true
        cleanup()
        completion?(.cancelled)
    }

    private func cleanup() {
        NSCursor.pop()
        for panel in windows {
            panel.orderOut(nil)
            panel.close()
        }
        windows.removeAll()
    }

    static func primaryScreenHeight() -> CGFloat {
        if let originZero = NSScreen.screens.first(where: { $0.frame.origin == .zero }) {
            return originZero.frame.height
        }
        return NSScreen.screens.first?.frame.height ?? 1080
    }

    static func displayID(for screen: NSScreen) -> CGDirectDisplayID {
        let key = NSDeviceDescriptionKey("NSScreenNumber")
        if let num = screen.deviceDescription[key] as? NSNumber {
            return CGDirectDisplayID(num.uint32Value)
        }
        return CGMainDisplayID()
    }
}

@MainActor
private final class PickerOverlayWindow: NSPanel {
    private let pickerView: PickerCanvasView
    private weak var coordinator: OverlayPickerCoordinator?

    init(screen: NSScreen, mode: String, primaryHeight: CGFloat, coordinator: OverlayPickerCoordinator) {
        self.coordinator = coordinator
        self.pickerView = PickerCanvasView(
            frame: CGRect(origin: .zero, size: screen.frame.size),
            screen: screen,
            mode: mode,
            primaryHeight: primaryHeight,
            coordinator: coordinator
        )
        super.init(
            contentRect: screen.frame,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        self.level = .screenSaver
        self.isOpaque = false
        self.backgroundColor = .clear
        self.hasShadow = false
        self.ignoresMouseEvents = false
        self.acceptsMouseMovedEvents = true
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        self.sharingType = .none
        self.contentView = pickerView
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    func updateMode(_ mode: String) {
        pickerView.mode = mode
        pickerView.refreshHover()
        pickerView.needsDisplay = true
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { // Escape
            coordinator?.cancel()
            return
        }
        if event.keyCode == 49 { // Space: 切换选区 / 选窗
            coordinator?.toggleMode()
            return
        }
        super.keyDown(with: event)
    }

    override func cancelOperation(_ sender: Any?) {
        coordinator?.cancel()
    }
}

@MainActor
private final class PickerCanvasView: NSView {
    private let screenRef: NSScreen
    private let primaryHeight: CGFloat
    private weak var coordinator: OverlayPickerCoordinator?

    var mode: String
    private var dragging = false
    private var dragStart: CGPoint = .zero
    private var dragCurrent: CGPoint = .zero
    private var hoveredWindow: SCWindow?
    private var hoveredLocalRect: CGRect?
    private var trackingAreaRef: NSTrackingArea?

    init(
        frame: CGRect,
        screen: NSScreen,
        mode: String,
        primaryHeight: CGFloat,
        coordinator: OverlayPickerCoordinator
    ) {
        self.screenRef = screen
        self.mode = mode
        self.primaryHeight = primaryHeight
        self.coordinator = coordinator
        super.init(frame: frame)
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area = trackingAreaRef { removeTrackingArea(area) }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseMoved, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingAreaRef = area
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func refreshHover() {
        let mouse = NSEvent.mouseLocation
        guard screenRef.frame.contains(mouse) else {
            hoveredWindow = nil
            hoveredLocalRect = nil
            return
        }
        if let (win, akRect) = coordinator?.windowUnder(appKitPoint: mouse) {
            hoveredWindow = win
            hoveredLocalRect = CGRect(
                x: akRect.origin.x - screenRef.frame.origin.x,
                y: akRect.origin.y - screenRef.frame.origin.y,
                width: akRect.width,
                height: akRect.height
            )
        } else {
            hoveredWindow = nil
            hoveredLocalRect = nil
        }
    }

    override func mouseMoved(with event: NSEvent) {
        if !dragging {
            refreshHover()
            needsDisplay = true
        }
    }

    override func mouseDown(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        if mode == "window" {
            refreshHover()
            if let win = hoveredWindow {
                coordinator?.finishWindow(win)
            }
            return
        }
        dragging = true
        dragStart = pt
        dragCurrent = pt
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard dragging else { return }
        dragCurrent = convert(event.locationInWindow, from: nil)
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        guard dragging else { return }
        dragging = false
        dragCurrent = convert(event.locationInWindow, from: nil)
        let localRect = normalizedRect(dragStart, dragCurrent)
        if localRect.width >= 12 && localRect.height >= 12 {
            let globalAppKit = CGRect(
                x: screenRef.frame.origin.x + localRect.origin.x,
                y: screenRef.frame.origin.y + localRect.origin.y,
                width: localRect.width,
                height: localRect.height
            )
            coordinator?.finishRegion(appKitRect: globalAppKit, screen: screenRef)
        } else {
            // 极小误触不结束，留在当前界面让用户继续选
            needsDisplay = true
        }
    }

    override func rightMouseDown(with event: NSEvent) {
        coordinator?.cancel()
    }

    private func normalizedRect(_ a: CGPoint, _ b: CGPoint) -> CGRect {
        CGRect(
            x: min(a.x, b.x),
            y: min(a.y, b.y),
            width: abs(a.x - b.x),
            height: abs(a.y - b.y)
        ).intersection(bounds)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.saveGState()

        // 1) 半透明暗幕
        ctx.setFillColor(NSColor.black.withAlphaComponent(0.32).cgColor)
        ctx.fill(bounds)

        let scale = screenRef.backingScaleFactor
        var activeRect: CGRect?
        var badgeText: String?

        if dragging {
            let rect = normalizedRect(dragStart, dragCurrent)
            if rect.width >= 2 && rect.height >= 2 {
                activeRect = rect
                let pxW = Int((rect.width * scale).rounded())
                let pxH = Int((rect.height * scale).rounded())
                badgeText = "\(pxW) × \(pxH)"
            }
        } else if mode == "window", let wRect = hoveredLocalRect, let win = hoveredWindow {
            activeRect = wRect.intersection(bounds)
            let appName = win.owningApplication?.applicationName ?? "窗口"
            let title = (win.title ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let pxW = Int((wRect.width * scale).rounded())
            let pxH = Int((wRect.height * scale).rounded())
            badgeText = title.isEmpty ? "\(appName)  \(pxW) × \(pxH)" : "\(appName) · \(title.prefix(24))  \(pxW) × \(pxH)"
        }

        // 2) 挖空高亮选区 / 窗口
        if let rect = activeRect {
            ctx.setBlendMode(.clear)
            ctx.fill(rect)
            ctx.setBlendMode(.normal)

            // 窗口模式下叠加轻色调以便辨识
            if mode == "window" && !dragging {
                ctx.setFillColor(NSColor.controlAccentColor.withAlphaComponent(0.10).cgColor)
                ctx.fill(rect)
            }

            // 清晰双层描边（外黑微边 + 内白/强调色主边）
            ctx.setLineWidth(2.0)
            ctx.setStrokeColor(NSColor.white.withAlphaComponent(0.95).cgColor)
            ctx.stroke(rect.insetBy(dx: -1, dy: -1))

            if let text = badgeText {
                drawBadge(text: text, near: rect)
            }
        }

        // 3) 顶部极简操作提示条
        let hint = mode == "window"
            ? "点击选择窗口 · 空格切换自由框选 · Esc 取消"
            : "拖拽框选区域 · 空格切换窗口选择 · Esc 取消"
        drawTopHint(text: hint)

        ctx.restoreGState()
    }

    private func drawBadge(text: String, near rect: CGRect) {
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium),
            .foregroundColor: NSColor.white,
        ]
        let size = (text as NSString).size(withAttributes: attrs)
        let padX: CGFloat = 10
        let padY: CGFloat = 5
        let boxW = size.width + padX * 2
        let boxH = size.height + padY * 2

        var boxX = rect.minX
        if boxX + boxW > bounds.maxX - 12 { boxX = bounds.maxX - boxW - 12 }
        boxX = max(12, boxX)

        var boxY = rect.minY - boxH - 8
        if boxY < 12 { boxY = min(bounds.maxY - boxH - 12, rect.maxY + 8) }

        let pillRect = CGRect(x: boxX, y: boxY, width: boxW, height: boxH)
        let path = NSBezierPath(roundedRect: pillRect, xRadius: 7, yRadius: 7)
        NSColor.black.withAlphaComponent(0.78).setFill()
        path.fill()
        NSColor.white.withAlphaComponent(0.16).setStroke()
        path.lineWidth = 1
        path.stroke()

        (text as NSString).draw(at: CGPoint(x: boxX + padX, y: boxY + padY), withAttributes: attrs)
    }

    private func drawTopHint(text: String) {
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 12.5, weight: .medium),
            .foregroundColor: NSColor.white.withAlphaComponent(0.94),
        ]
        let size = (text as NSString).size(withAttributes: attrs)
        let padX: CGFloat = 14
        let padY: CGFloat = 7
        let w = size.width + padX * 2
        let h = size.height + padY * 2
        let rect = CGRect(x: (bounds.width - w) / 2, y: bounds.height - h - 42, width: w, height: h)
        let path = NSBezierPath(roundedRect: rect, xRadius: h / 2, yRadius: h / 2)
        NSColor.black.withAlphaComponent(0.72).setFill()
        path.fill()
        NSColor.white.withAlphaComponent(0.16).setStroke()
        path.lineWidth = 1
        path.stroke()
        (text as NSString).draw(at: CGPoint(x: rect.minX + padX, y: rect.minY + padY), withAttributes: attrs)
    }
}

// MARK: - 倒计时浮层（在目标屏幕 / 选区居中显示 3 - 2 - 1）

@MainActor
final class CountdownOverlay {
    private var panel: NSPanel?
    private var label: NSTextField?
    private var timer: Timer?
    private var remaining: Int = 0
    private var keyMonitor: Any?
    private var onComplete: ((Bool) -> Void)?

    func run(seconds: Int, anchorAppKitRect: CGRect, completion: @escaping (Bool) -> Void) {
        guard seconds > 0 else {
            completion(true)
            return
        }
        self.remaining = seconds
        self.onComplete = completion

        let size: CGFloat = 96
        let origin = CGPoint(
            x: anchorAppKitRect.midX - size / 2,
            y: anchorAppKitRect.midY - size / 2
        )
        let win = NSPanel(
            contentRect: CGRect(origin: origin, size: CGSize(width: size, height: size)),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        win.level = .screenSaver
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = true
        win.ignoresMouseEvents = true
        win.sharingType = .none
        win.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        let bg = NSVisualEffectView(frame: CGRect(x: 0, y: 0, width: size, height: size))
        bg.material = .hudWindow
        bg.state = .active
        bg.wantsLayer = true
        bg.layer?.cornerRadius = size / 2
        bg.layer?.masksToBounds = true
        bg.layer?.borderWidth = 1
        bg.layer?.borderColor = NSColor.white.withAlphaComponent(0.22).cgColor

        let field = NSTextField(labelWithString: "\(remaining)")
        field.font = NSFont.monospacedDigitSystemFont(ofSize: 44, weight: .semibold)
        field.textColor = .white
        field.alignment = .center
        field.frame = CGRect(x: 0, y: (size - 52) / 2, width: size, height: 52)
        bg.addSubview(field)

        win.contentView = bg
        win.orderFrontRegardless()
        self.panel = win
        self.label = field

        self.keyMonitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { [weak self] event in
            if event.keyCode == 53 {
                DispatchQueue.main.async { self?.finish(proceed: false) }
            }
        }

        self.timer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            DispatchQueue.main.async {
                guard let self = self else { return }
                self.remaining -= 1
                if self.remaining <= 0 {
                    self.finish(proceed: true)
                } else {
                    self.label?.stringValue = "\(self.remaining)"
                }
            }
        }
    }

    private func finish(proceed: Bool) {
        timer?.invalidate()
        timer = nil
        if let monitor = keyMonitor {
            NSEvent.removeMonitor(monitor)
            keyMonitor = nil
        }
        panel?.orderOut(nil)
        panel?.close()
        panel = nil
        let cb = onComplete
        onComplete = nil
        cb?(proceed)
    }
}
