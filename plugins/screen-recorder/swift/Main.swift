import AppKit
import AVFoundation
import CoreGraphics
import Foundation

@main
enum RecEngineMain {
    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        guard let subcommand = args.first else {
            StateIO.logErr("用法：rec-engine <probe|record|shot|export|self-test> [--config <json>]")
            exit(2)
        }

        switch subcommand {
        case "probe":
            runEnvProbe()
        case "self-test":
            runSelfTest()
        case "export":
            guard let cfgPath = valueAfter("--config", in: args),
                  let config = StateIO.readJSON(ExportConfig.self, from: URL(fileURLWithPath: cfgPath)) else {
                StateIO.printJSON(EngineResult(ok: false, code: "INVALID_ARGS", error: "缺少或无法解析 export 配置文件"))
                exit(2)
            }
            let sem = DispatchSemaphore(value: 0)
            Task {
                await GifAndTrimEngine.handleExport(config: config)
                sem.signal()
            }
            sem.wait()
            exit(0)
        case "record":
            guard let cfgPath = valueAfter("--config", in: args),
                  let config = StateIO.readJSON(RecordConfig.self, from: URL(fileURLWithPath: cfgPath)) else {
                StateIO.logErr("缺少或无法解析 record 配置文件")
                exit(2)
            }
            runApp {
                let controller = RecordingSessionController(config: config)
                controller.launch()
                return controller
            }
        case "shot":
            guard let cfgPath = valueAfter("--config", in: args),
                  let config = StateIO.readJSON(ShotConfig.self, from: URL(fileURLWithPath: cfgPath)) else {
                StateIO.printJSON(EngineResult(ok: false, code: "INVALID_ARGS", error: "缺少或无法解析 shot 配置文件"))
                exit(2)
            }
            runApp {
                let engine = ScreenshotEngine(config: config)
                engine.run()
                return engine
            }
        default:
            StateIO.logErr("未知子命令：\(subcommand)")
            exit(2)
        }
    }

    private static func valueAfter(_ flag: String, in args: [String]) -> String? {
        guard let idx = args.firstIndex(of: flag), idx + 1 < args.count else { return nil }
        return args[idx + 1]
    }

    private static func runEnvProbe() {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        let versionStr = "\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)"
        let sckOk = (v.majorVersion > 12) || (v.majorVersion == 12 && v.minorVersion >= 3)
        let sysAudioOk = v.majorVersion >= 13
        let screenGranted = CGPreflightScreenCaptureAccess()
        let micStatus: String
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: micStatus = "authorized"
        case .denied: micStatus = "denied"
        case .restricted: micStatus = "restricted"
        case .notDetermined: micStatus = "not_determined"
        @unknown default: micStatus = "unknown"
        }
        StateIO.printJSON(
            EnvProbeResult(
                ok: true,
                macosVersion: versionStr,
                sckAvailable: sckOk,
                systemAudioAvailable: sysAudioOk,
                screenRecordingGranted: screenGranted,
                micStatus: micStatus
            )
        )
        exit(0)
    }

    /// 无头纯逻辑自检：校验坐标转换、偶数像素对齐与外框扩展（不依赖 GUI / 权限）
    private static func runSelfTest() {
        let ak = CGRect(x: 100, y: 200, width: 400, height: 300)
        let cg = CaptureGeometry.appKitToCG(ak, primaryScreenHeight: 900)
        precondition(cg == CGRect(x: 100, y: 400, width: 400, height: 300), "appKitToCG 转换错误")
        let back = CaptureGeometry.cgToAppKit(cg, primaryScreenHeight: 900)
        precondition(back == ak, "cgToAppKit 往返不一致")

        let local = CaptureGeometry.displayLocalSourceRect(
            globalCGRect: CGRect(x: 1500, y: 100, width: 300, height: 200),
            displayFrame: CGRect(x: 1440, y: 0, width: 1920, height: 1080)
        )
        precondition(local == CGRect(x: 60, y: 100, width: 300, height: 200), "多屏局部坐标计算错误")

        let px = CaptureGeometry.evenPixelSize(pointSize: CGSize(width: 301.5, height: 200.5), scale: 2.0)
        precondition(px.width % 2 == 0 && px.height % 2 == 0, "偶数像素约束失败")

        let border = CaptureGeometry.outerBorderRect(for: ak, borderWidth: 2, margin: 2)
        precondition(border.minX == 96 && border.width == 408, "外框应画在选区外侧")

        StateIO.printJSON(EngineResult(ok: true))
        exit(0)
    }

    private static func runApp(_ start: @MainActor @escaping () -> AnyObject) {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory) // 不占 Dock 图标、不抢主菜单栏
        let holder = AppBootstrapDelegate(start: start)
        app.delegate = holder
        app.run()
    }
}

private final class AppBootstrapDelegate: NSObject, NSApplicationDelegate {
    private let start: @MainActor () -> AnyObject
    private var retainedController: AnyObject?

    init(start: @MainActor @escaping () -> AnyObject) {
        self.start = start
        super.init()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        MainActor.assumeIsolated {
            self.retainedController = self.start()
        }
    }
}
