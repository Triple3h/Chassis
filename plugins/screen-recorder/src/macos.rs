//! macOS 后端：优先驱动随包原生 Swift 引擎 `rec-engine`（ScreenCaptureKit + AVAssetWriter + AppKit 浮层），
//! 在 macOS < 12.3 或未找到 `rec-engine` 时自动降级回系统 `/usr/sbin/screencapture`。
//!
//! 两个子路径对外暴露完全一致的函数契约：
//! - **ScreenCaptureKit（macOS 12.3+，默认）**：
//!   全屏 / 区域 / 窗口录制（30/60/120fps，MP4 / GIF）、macOS 13+ 系统声音与麦克风实时混音、
//!   原生选区/选窗浮层 + 倒计时 + 录制外框与悬浮控制条（`SCContentFilter` 排除不入画面）、
//!   点击涟漪高亮、基于 `CMTime` 偏移的**真·无缝暂停/继续**，以及 `rec-export` 缩略图/裁剪/转 GIF。
//! - **Legacy `screencapture`（降级兜底）**：
//!   老系统或缺少 `rec-engine` 时仍能录制 `.mov` 与截图。

use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::{
    control_path, ensure_dir, file_info, last_result_path, make_file_name, now_millis, read_log_tail, read_state,
    write_control_action, write_state, ExportOptions, RecordOptions, RecordingState, ShotOptions, LOG_FILE,
};

pub const BACKEND_SCK: &str = "screencapturekit";
pub const BACKEND_LEGACY: &str = "screencapture";

/// 启动后的探活窗口：覆盖权限被拒 / 麦克风未授权这类立刻退出的失败。
const PROBE_MS: u64 = 1_500;
const PROBE_STEP_MS: u64 = 100;

/// 停止后等录制进程退场（长视频写 moov 或直录 GIF 编码会久一点）
pub const STOP_WAIT_MS: u64 = 10_000;
pub const STOP_WAIT_GIF_MS: u64 = 30_000;

// ── 系统版本与原生引擎探测 ──────────────────────────────────────────

/// 读取 macOS 主次版本号（如 `(15, 3)` / `(27, 0)`），零子进程开销。
pub fn macos_version() -> (u32, u32) {
    let key = CString::new("kern.osproductversion").unwrap();
    let mut size: libc::size_t = 0;
    let rc = unsafe { libc::sysctlbyname(key.as_ptr(), std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) };
    if rc != 0 || size == 0 || size > 64 {
        return (12, 0);
    }
    let mut buf = vec![0_u8; size];
    let rc = unsafe { libc::sysctlbyname(key.as_ptr(), buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    if rc != 0 {
        return (12, 0);
    }
    let text = String::from_utf8_lossy(&buf[..size]).trim_matches('\0').trim().to_string();
    parse_version(&text)
}

fn parse_version(text: &str) -> (u32, u32) {
    let mut parts = text.split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(12);
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor)
}

pub fn supports_sck() -> bool {
    let (major, minor) = macos_version();
    major > 12 || (major == 12 && minor >= 3)
}

pub fn supports_system_audio() -> bool {
    macos_version().0 >= 13
}

/// 定位原生 Swift 引擎 `rec-engine`：优先当前二进制同目录（打包版 / 远程更新覆盖目录都准确命中）。
pub fn detect_engine() -> Option<PathBuf> {
    if !supports_sck() {
        return None;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("rec-engine");
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    // 开发态（直接从 target/debug 或 target/release 跑）：检查插件 dist/rec-engine
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist").join("rec-engine");
    if dev.is_file() {
        return Some(dev);
    }
    None
}

// ── 后端自述 ─────────────────────────────────────────────────────────

pub fn backend_name() -> &'static str {
    if detect_engine().is_some() {
        BACKEND_SCK
    } else {
        BACKEND_LEGACY
    }
}

pub fn default_video_extension() -> &'static str {
    if detect_engine().is_some() {
        "mp4"
    } else {
        "mov"
    }
}

/// 依赖就绪度：有原生引擎走 ScreenCaptureKit，否则有系统自带 screencapture，永远就绪
pub fn readiness() -> (bool, String) {
    (true, String::new())
}

pub fn features() -> crate::Features {
    if detect_engine().is_some() {
        let sys_audio = supports_system_audio();
        let mut notes = vec![
            "采用 macOS 原生 ScreenCaptureKit 引擎：支持悬浮控制条、真·无缝暂停（暂停段不留冻结帧）与 MP4/GIF 导出".into(),
            "区域 / 窗口选框支持空格切换自由框选与窗口吸附，Esc 或右键取消；悬浮条与录制外框不会进入成片".into(),
        ];
        if sys_audio {
            notes.push("系统声音与麦克风可同时采集并实时混音（麦克风需在系统设置 → 隐私与安全性 → 麦克风授权）".into());
        } else {
            notes.push("系统声音内录需要 macOS 13.0 及以上版本，当前仅开放麦克风采集".into());
        }
        return crate::Features {
            audio: true,
            system_audio: sys_audio,
            clicks: true,
            cursor: true,
            window_recording: true,
            region_pick: true,
            delegated_shot: false,
            delay_in_interactive: true,
            fps_options: vec![30, 60, 120],
            gif_export: true,
            trim_export: true,
            floating_hud: true,
            true_pause: true,
            notes,
        };
    }

    crate::Features {
        audio: true,
        system_audio: false,
        clicks: true,
        cursor: true,
        window_recording: true,
        region_pick: true,
        delegated_shot: false,
        delay_in_interactive: false,
        fps_options: vec![],
        gif_export: false,
        trim_export: false,
        floating_hud: false,
        true_pause: false,
        notes: vec![
            "当前运行在系统 screencapture 降级路径（需 macOS 12.3+ 且存在 rec-engine 才启用原生引擎）".into(),
            "区域 / 窗口录制下延迟与光标由系统选择框接管；带麦克风需在系统设置授权".into(),
        ],
    }
}

// ── 录制 ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct StartInfo {
    pub state: RecordingState,
    pub args: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct StartError {
    pub code: String,
    pub message: String,
    /// 后端原始输出（诊断用）
    pub detail: String,
    /// 建议 UI 提供「改用无声录制」
    pub retry_without_audio: bool,
}

#[derive(Debug, Clone)]
pub struct StopOutcome {
    pub stopped: bool,
    pub still_alive: bool,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EngineResultJson {
    ok: bool,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    clipboard: Option<bool>,
    #[serde(default)]
    retry_without_audio: Option<bool>,
}

/// 老引擎 `screencapture` 参数（保留供降级与单测使用）
pub fn record_args(options: &RecordOptions, out: &Path) -> Vec<String> {
    let mut args: Vec<String> = vec!["-v".into(), "-x".into()];
    match options.mode.as_str() {
        "region" => {
            args.push("-i".into());
            args.push("-s".into());
            args.push("-J".into());
            args.push("video".into());
        }
        "window" => {
            args.push("-i".into());
            args.push("-w".into());
            args.push("-J".into());
            args.push("video".into());
        }
        _ => {
            if options.cursor {
                args.push("-C".into());
            }
            if options.delay_sec > 0 {
                args.push("-T".into());
                args.push(options.delay_sec.to_string());
            }
        }
    }
    if options.audio {
        args.push("-g".into());
    }
    if options.clicks {
        args.push("-k".into());
    }
    if let Some(seconds) = options.seconds {
        args.push("-V".into());
        args.push(seconds.to_string());
    }
    args.push(out.to_string_lossy().to_string());
    args
}

pub fn start(options: &RecordOptions, out: &Path, data_path: &Path) -> Result<StartInfo, StartError> {
    if let Some(parent) = out.parent() {
        if let Err(err) = ensure_dir(parent) {
            return Err(StartError {
                code: "DIR_FAILED".into(),
                message: format!("创建保存目录失败：{err}"),
                detail: String::new(),
                retry_without_audio: false,
            });
        }
    }
    if let Some(engine) = detect_engine() {
        return start_sck(&engine, options, out, data_path);
    }
    start_legacy(options, out, data_path)
}

fn start_sck(engine: &Path, options: &RecordOptions, out: &Path, data_path: &Path) -> Result<StartInfo, StartError> {
    if let Err(err) = ensure_dir(data_path) {
        return Err(StartError {
            code: "DIR_FAILED".into(),
            message: format!("创建插件数据目录失败：{err}"),
            detail: String::new(),
            retry_without_audio: false,
        });
    }

    let config_path = data_path.join("rec-config.json");
    let log_path = data_path.join(LOG_FILE);
    let _ = std::fs::remove_file(last_result_path(data_path));
    let _ = std::fs::remove_file(control_path(data_path));

    let cfg = serde_json::json!({
        "mode": options.mode,
        "delaySec": options.delay_sec,
        "seconds": options.seconds,
        "audio": options.audio,
        "systemAudio": options.system_audio && supports_system_audio(),
        "clicks": options.clicks,
        "cursor": options.cursor,
        "fps": options.fps,
        "format": options.format,
        "hud": options.hud,
        "outputPath": out.to_string_lossy(),
        "dataPath": data_path.to_string_lossy(),
    });
    if let Err(err) = std::fs::write(&config_path, cfg.to_string()) {
        return Err(StartError {
            code: "STATE_FAILED".into(),
            message: format!("写录制配置失败：{err}"),
            detail: String::new(),
            retry_without_audio: false,
        });
    }

    let log = std::fs::File::create(&log_path).map_err(spawn_failed)?;
    let args = vec!["record".to_string(), "--config".to_string(), config_path.to_string_lossy().to_string()];
    let mut child = Command::new(engine)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(spawn_failed)?;
    let pid = child.id() as i32;

    // 探活窗口：若引擎秒退（权限不足 / 麦克风未授权 / 用户立刻 Esc 取消），直接带回结构化原因
    let mut waited = 0;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                crate::clear_state(data_path);
                if let Some(err) = read_engine_failure(data_path) {
                    return Err(err);
                }
                return Err(failure_from_log(&log_path, options));
            }
            Ok(None) => {
                // 一旦原生引擎已经把自己的状态写盘，且过了极短稳定窗（400ms），立刻返回让界面响应丝滑
                if waited >= 400 && read_state(data_path).is_some_and(|s| s.pid == pid) {
                    break;
                }
            }
            Err(_) => {}
        }
        if waited >= PROBE_MS {
            break;
        }
        sleep(Duration::from_millis(PROBE_STEP_MS));
        waited += PROBE_STEP_MS;
    }

    let state = read_state(data_path).unwrap_or_else(|| {
        let phase = if options.interactive() {
            "picking"
        } else if options.delay_sec > 0 {
            "countdown"
        } else {
            "recording"
        };
        let fallback = RecordingState {
            pid,
            worker_pid: None,
            backend: BACKEND_SCK.to_string(),
            path: out.to_string_lossy().to_string(),
            started_at: now_millis(),
            mode: options.mode.clone(),
            interactive: options.interactive(),
            seconds: options.seconds,
            audio: options.audio,
            system_audio: options.system_audio && supports_system_audio(),
            clicks: options.clicks,
            fps: options.fps,
            format: options.format.clone(),
            phase: phase.to_string(),
            mic_muted: false,
            paused_at: None,
            paused_total_ms: 0,
        };
        let _ = write_state(data_path, &fallback);
        fallback
    });

    drop(child);
    Ok(StartInfo { state, args })
}

fn read_engine_failure(data_path: &Path) -> Option<StartError> {
    let text = std::fs::read_to_string(last_result_path(data_path)).ok()?;
    let res = serde_json::from_str::<EngineResultJson>(&text).ok()?;
    if res.ok {
        return None;
    }
    Some(StartError {
        code: res.code.unwrap_or_else(|| "START_FAILED".into()),
        message: res.error.unwrap_or_else(|| "原生录制引擎没能启动".into()),
        detail: res.detail.unwrap_or_default(),
        retry_without_audio: res.retry_without_audio.unwrap_or(false),
    })
}

fn start_legacy(options: &RecordOptions, out: &Path, data_path: &Path) -> Result<StartInfo, StartError> {
    let args = record_args(options, out);
    let log_path = data_path.join(LOG_FILE);

    let mut state = RecordingState {
        pid: 0,
        worker_pid: None,
        backend: BACKEND_LEGACY.to_string(),
        path: out.to_string_lossy().to_string(),
        started_at: now_millis(),
        mode: options.mode.clone(),
        interactive: options.interactive(),
        seconds: options.seconds,
        audio: options.audio,
        system_audio: false,
        clicks: options.clicks,
        fps: 30,
        format: "mov".to_string(),
        phase: if options.interactive() { "picking".into() } else { "recording".into() },
        mic_muted: false,
        paused_at: None,
        paused_total_ms: 0,
    };
    let _ = write_state(data_path, &state);

    let mut child = match spawn_screencapture(&args, &log_path) {
        Ok(child) => child,
        Err(err) => return Err(spawn_failed(err)),
    };
    let pid = child.id() as i32;
    state.pid = pid;
    if let Err(err) = write_state(data_path, &state) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(StartError {
            code: "STATE_FAILED".into(),
            message: format!("写录制状态失败：{err}"),
            detail: String::new(),
            retry_without_audio: false,
        });
    }

    let mut waited = 0;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Err(failure_from_log(&log_path, options)),
            Ok(None) => {}
            Err(_) => {}
        }
        if waited >= PROBE_MS {
            break;
        }
        sleep(Duration::from_millis(PROBE_STEP_MS));
        waited += PROBE_STEP_MS;
    }
    drop(child);
    Ok(StartInfo { state, args })
}

fn spawn_screencapture(args: &[String], log_path: &Path) -> std::io::Result<std::process::Child> {
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let log = std::fs::File::create(log_path)?;
    Command::new("/usr/sbin/screencapture")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
}

fn spawn_failed(err: std::io::Error) -> StartError {
    StartError {
        code: "SPAWN_FAILED".into(),
        message: format!("拉起录制引擎失败：{err}"),
        detail: String::new(),
        retry_without_audio: false,
    }
}

fn failure_from_log(log_path: &Path, options: &RecordOptions) -> StartError {
    let detail = read_log_tail(log_path, 400);
    let lower = detail.to_lowercase();
    if lower.contains("could not create image") || lower.contains("not authorized") || lower.contains("denied") {
        return StartError {
            code: "PERMISSION".into(),
            message: "系统没放行屏幕录制：到 系统设置 → 隐私与安全性 → 屏幕录制 里勾选 Chassis，然后重新打开启动台"
                .into(),
            detail,
            retry_without_audio: false,
        };
    }
    if options.audio {
        return StartError {
            code: "AUDIO_UNAVAILABLE".into(),
            message: "带麦克风录制没能起来：多半是 Chassis 还没有麦克风授权（系统设置 → 隐私与安全性 → 麦克风）"
                .into(),
            detail,
            retry_without_audio: true,
        };
    }
    StartError {
        code: "START_FAILED".into(),
        message: if detail.is_empty() {
            "录制引擎没能启动（这组参数不被当前系统接受）".to_string()
        } else {
            format!("录制引擎没能启动：{detail}")
        },
        detail,
        retry_without_audio: false,
    }
}

pub fn stop(state: &RecordingState, data_path: &Path) -> StopOutcome {
    let alive = crate::pid_alive(state.pid);
    if alive && !is_recorder_process(state.pid) {
        crate::clear_state(data_path);
        return StopOutcome { stopped: true, still_alive: false, error: None };
    }
    if alive {
        if state.backend == BACKEND_SCK {
            let _ = write_control_action(data_path, "stop");
        }
        if !send_interrupt(state.pid) {
            return StopOutcome {
                stopped: false,
                still_alive: true,
                error: Some("停止失败：录制进程已经不在了（或没有权限给它发信号）".to_string()),
            };
        }
    }

    let max_wait = if state.format == "gif" { STOP_WAIT_GIF_MS } else { STOP_WAIT_MS };
    let mut waited = 0;
    while crate::pid_alive(state.pid) && waited < max_wait {
        sleep(Duration::from_millis(150));
        waited += 150;
    }
    let still_alive = crate::pid_alive(state.pid);
    if !still_alive {
        crate::clear_state(data_path);
        let engine_err = read_engine_failure(data_path).map(|e| e.message);
        return StopOutcome { stopped: true, still_alive: false, error: engine_err };
    }
    StopOutcome {
        stopped: false,
        still_alive: true,
        error: Some("录制进程还没退场（长视频写盘或 GIF 转码会久一点，稍后再点一次停止）".to_string()),
    }
}

pub fn stop_orphans(data_path: &Path) -> usize {
    let pids = recorder_processes();
    let _ = write_control_action(data_path, "stop");
    for pid in &pids {
        send_interrupt(*pid);
    }
    let mut waited = 0;
    while waited < STOP_WAIT_MS && pids.iter().any(|pid| crate::pid_alive(*pid)) {
        sleep(Duration::from_millis(200));
        waited += 200;
    }
    pids.len()
}

/// 暂停 / 继续：
/// - 原生 ScreenCaptureKit 引擎：写 `control.json` + 发 `SIGUSR1`，引擎丢弃暂停帧并累计 `CMTime` 偏移（无冻结帧）；
/// - 降级 `screencapture`：沿用 `SIGSTOP` / `SIGCONT`。
pub fn apply_pause(state: &RecordingState, data_path: &Path, paused: bool) -> Result<(), String> {
    if state.backend == BACKEND_SCK || is_sck_engine(state.pid) {
        let action = if paused { "pause" } else { "resume" };
        write_control_action(data_path, action).map_err(|err| format!("写暂停控制命令失败：{err}"))?;
        if !send_signal(state.pid, libc::SIGUSR1) {
            return Err(if paused {
                "暂停失败：录制进程已经不在了".to_string()
            } else {
                "继续失败：录制进程已经不在了".to_string()
            });
        }
        return Ok(());
    }

    let signal = if paused { libc::SIGSTOP } else { libc::SIGCONT };
    if !send_signal(state.pid, signal) {
        return Err(if paused {
            "暂停失败：录制进程已经不在了".to_string()
        } else {
            "继续失败：录制进程已经不在了".to_string()
        });
    }
    Ok(())
}

fn send_signal(pid: i32, signal: i32) -> bool {
    if pid <= 0 || !is_recorder_process(pid) {
        return false;
    }
    unsafe { libc::kill(pid, signal) == 0 }
}

pub fn send_interrupt(pid: i32) -> bool {
    if pid <= 0 || !is_recorder_process(pid) {
        return false;
    }
    unsafe {
        libc::kill(pid, libc::SIGCONT);
        libc::kill(pid, libc::SIGINT) == 0
    }
}

fn is_sck_engine(pid: i32) -> bool {
    process_path(pid).is_some_and(|path| path.ends_with("/rec-engine"))
}

/// 这个 PID 现在真的是录制进程（`rec-engine` 或系统 `screencapture`）吗
pub fn is_recorder_process(pid: i32) -> bool {
    process_path(pid).is_some_and(|path| path.ends_with("/rec-engine") || path.ends_with("/screencapture"))
}

fn process_path(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    let mut buf = [0_u8; 4096];
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    String::from_utf8(buf[..len as usize].to_vec()).ok()
}

pub fn recorder_processes() -> Vec<i32> {
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0_i32; count as usize + 16];
    let bytes = unsafe {
        libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * std::mem::size_of::<i32>()) as i32)
    };
    if bytes <= 0 {
        return Vec::new();
    }
    let n = (bytes as usize) / std::mem::size_of::<i32>();
    pids.truncate(n);
    let self_pid = std::process::id() as i32;
    pids.into_iter().filter(|pid| *pid != self_pid && is_recorder_process(*pid)).collect()
}

// ── 截图 ─────────────────────────────────────────────────────────────

pub fn shot_args(mode: &str, delay_sec: u64, cursor: bool, out: &Path) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    match mode {
        "region" => args.push("-i".into()),
        "window" => args.push("-w".into()),
        "clipboard" => args.push("-c".into()),
        _ => {}
    }
    args.push("-x".into());
    if cursor && mode == "full" {
        args.push("-C".into());
    }
    if delay_sec > 0 && mode != "clipboard" {
        args.push("-T".into());
        args.push(delay_sec.to_string());
    }
    if mode != "clipboard" {
        args.push(out.to_string_lossy().to_string());
    }
    args
}

#[derive(Debug, Clone)]
pub struct ShotInfo {
    pub path: Option<PathBuf>,
    pub size: Option<u64>,
    pub clipboard: bool,
    pub args: Vec<String>,
    pub delegated: bool,
    pub note: Option<String>,
}

pub fn worker_entry() -> Option<i32> {
    None
}

pub fn shot(options: &ShotOptions, data_path: &Path) -> Result<ShotInfo, StartError> {
    let dir = options.target_dir();
    let clipboard_only = options.mode == "clipboard";
    if !clipboard_only {
        if let Err(err) = ensure_dir(&dir) {
            return Err(StartError {
                code: "DIR_FAILED".into(),
                message: format!("创建保存目录失败：{err}"),
                detail: String::new(),
                retry_without_audio: false,
            });
        }
    }
    let out = dir.join(make_file_name("截图", "png", SystemTime::now()));

    if let Some(engine) = detect_engine() {
        return shot_sck(&engine, options, &out, data_path);
    }
    shot_legacy(options, &out, data_path)
}

fn shot_sck(engine: &Path, options: &ShotOptions, out: &Path, data_path: &Path) -> Result<ShotInfo, StartError> {
    let _ = ensure_dir(data_path);
    let cfg_path = data_path.join("shot-config.json");
    let clipboard_only = options.mode == "clipboard";
    let cfg = serde_json::json!({
        "mode": options.mode,
        "delaySec": options.delay_sec,
        "cursor": options.cursor,
        "outputPath": if clipboard_only { serde_json::Value::Null } else { serde_json::Value::String(out.to_string_lossy().to_string()) },
        "copyToClipboard": options.copy_to_clipboard || clipboard_only,
    });
    std::fs::write(&cfg_path, cfg.to_string()).map_err(|err| StartError {
        code: "STATE_FAILED".into(),
        message: format!("写截图配置失败：{err}"),
        detail: String::new(),
        retry_without_audio: false,
    })?;

    let args = vec!["shot".to_string(), "--config".to_string(), cfg_path.to_string_lossy().to_string()];
    let output = Command::new(engine)
        .args(&args)
        .stdin(Stdio::null())
        .output()
        .map_err(spawn_failed)?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if let Ok(res) = serde_json::from_str::<EngineResultJson>(&stdout) {
        if res.ok {
            return Ok(ShotInfo {
                path: res.path.map(PathBuf::from),
                size: res.size,
                clipboard: res.clipboard.unwrap_or(clipboard_only),
                args,
                delegated: false,
                note: None,
            });
        }
        return Err(StartError {
            code: res.code.unwrap_or_else(|| "CAPTURE_FAILED".into()),
            message: res.error.unwrap_or_else(|| "截图失败".into()),
            detail: res.detail.unwrap_or(stderr),
            retry_without_audio: false,
        });
    }

    Err(StartError {
        code: "CAPTURE_FAILED".into(),
        message: "截图引擎未返回有效结果".into(),
        detail: if stderr.is_empty() { stdout } else { stderr },
        retry_without_audio: false,
    })
}

fn shot_legacy(options: &ShotOptions, out: &Path, data_path: &Path) -> Result<ShotInfo, StartError> {
    let clipboard = options.mode == "clipboard";
    let args = shot_args(&options.mode, options.delay_sec, options.cursor, out);
    let log_path = data_path.join(LOG_FILE);
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let log = std::fs::File::create(&log_path).map_err(spawn_failed)?;

    let status = Command::new("/usr/sbin/screencapture")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .status()
        .map_err(spawn_failed)?;

    if clipboard {
        if status.success() {
            return Ok(ShotInfo { path: None, size: None, clipboard: true, args, delegated: false, note: None });
        }
        return Err(failure_from_log(&log_path, &RecordOptions::default()));
    }

    let info = file_info(out);
    if info.is_none() {
        let mut err = failure_from_log(&log_path, &RecordOptions::default());
        if options.mode != "full" {
            err.code = "CANCELLED".into();
            err.message = "截图已取消".into();
        }
        return Err(err);
    }
    Ok(ShotInfo {
        path: Some(out.to_path_buf()),
        size: info.map(|(size, _)| size),
        clipboard: false,
        args,
        delegated: false,
        note: None,
    })
}

// ── 预览探测 / 裁剪 / GIF 导出 ───────────────────────────────────────

pub fn export(options: &ExportOptions, data_path: &Path) -> Result<serde_json::Value, String> {
    let Some(engine) = detect_engine() else {
        return Err("需要 macOS 12.3+ 原生引擎 rec-engine 才支持预览裁剪与 GIF 导出".to_string());
    };
    let _ = ensure_dir(data_path);
    let cfg_path = data_path.join("export-config.json");
    let out_path = (options.action != "probe").then(|| options.resolved_output_path().to_string_lossy().to_string());
    let cfg = serde_json::json!({
        "action": options.action,
        "inputPath": options.input_path,
        "outputPath": out_path,
        "startSec": options.start_sec,
        "endSec": options.end_sec,
        "fps": options.fps,
        "maxWidth": options.max_width,
    });
    std::fs::write(&cfg_path, cfg.to_string()).map_err(|err| format!("写导出配置失败：{err}"))?;

    let output = Command::new(&engine)
        .args(["export", "--config", &cfg_path.to_string_lossy()])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("拉起导出引擎失败：{err}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    serde_json::from_str::<serde_json::Value>(&stdout).map_err(|_| {
        if stderr.is_empty() {
            "导出引擎返回了无法解析的内容".to_string()
        } else {
            format!("导出失败：{stderr}")
        }
    })
}

// ── 屏幕录制权限（macOS TCC）─────────────────────────────────────────

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[derive(Debug, Clone)]
pub struct Permission {
    pub supported: bool,
    pub granted: bool,
    pub requested: bool,
    pub needs_manual: bool,
    pub hint: String,
    pub settings_url: String,
}

pub fn screen_capture_granted() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn request_screen_capture() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

pub fn permission(request: bool) -> Permission {
    let before = screen_capture_granted();
    let mut requested = false;
    let mut granted = before;
    if request && !before {
        requested = true;
        granted = request_screen_capture() || screen_capture_granted();
    }
    Permission {
        supported: true,
        granted,
        requested,
        needs_manual: requested && !granted,
        hint: if granted {
            String::new()
        } else {
            "到 系统设置 → 隐私与安全性 → 屏幕录制 里勾选 Chassis（勾完请退出并重新打开启动台）".into()
        },
        settings_url: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture".into(),
    }
}

pub fn microphone_settings_url() -> &'static str {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(mode: &str) -> RecordOptions {
        RecordOptions { mode: mode.to_string(), ..Default::default() }
    }

    #[test]
    fn parse_version_handles_major_minor_patch() {
        assert_eq!(parse_version("15.3.1"), (15, 3));
        assert_eq!(parse_version("27.0"), (27, 0));
        assert_eq!(parse_version("12.3"), (12, 3));
        assert_eq!(parse_version("invalid"), (12, 0));
    }

    #[test]
    fn full_mode_args_carry_delay_audio_clicks() {
        let mut opts = options("full");
        opts.delay_sec = 3;
        opts.audio = true;
        opts.clicks = true;
        opts.cursor = true;
        opts.seconds = Some(120);
        let args = record_args(&opts, Path::new("/tmp/a.mov"));
        assert_eq!(args, vec!["-v", "-x", "-C", "-T", "3", "-g", "-k", "-V", "120", "/tmp/a.mov"]);
    }

    #[test]
    fn region_and_window_use_interactive_video_style() {
        let region = record_args(&options("region"), Path::new("/tmp/r.mov"));
        assert_eq!(region, vec!["-v", "-x", "-i", "-s", "-J", "video", "/tmp/r.mov"]);
        let window = record_args(&options("window"), Path::new("/tmp/w.mov"));
        assert_eq!(window, vec!["-v", "-x", "-i", "-w", "-J", "video", "/tmp/w.mov"]);
    }

    #[test]
    fn interactive_modes_do_not_carry_delay_or_cursor_in_legacy_args() {
        let mut opts = options("region");
        opts.delay_sec = 10;
        opts.cursor = true;
        let args = record_args(&opts, Path::new("/tmp/r.mov"));
        assert!(!args.iter().any(|arg| arg == "-T"));
        assert!(!args.iter().any(|arg| arg == "-C"));
    }

    #[test]
    fn shot_args_cover_four_modes() {
        assert_eq!(shot_args("full", 0, true, Path::new("/tmp/s.png")), vec!["-x", "-C", "/tmp/s.png"]);
        assert_eq!(shot_args("region", 0, true, Path::new("/tmp/s.png")), vec!["-i", "-x", "/tmp/s.png"]);
        assert_eq!(shot_args("window", 0, false, Path::new("/tmp/s.png")), vec!["-w", "-x", "/tmp/s.png"]);
        assert_eq!(shot_args("clipboard", 5, false, Path::new("/tmp/s.png")), vec!["-c", "-x"]);
        assert_eq!(shot_args("full", 5, false, Path::new("/tmp/s.png")), vec!["-x", "-T", "5", "/tmp/s.png"]);
    }

    #[test]
    fn zombie_child_fools_liveness_check_so_the_probe_needs_try_wait() {
        let mut child = Command::new("/bin/sh").arg("-c").arg("exit 7").spawn().expect("拉起 sh");
        let pid = child.id() as i32;
        sleep(Duration::from_millis(250));
        assert!(crate::pid_alive(pid));
        let status = child.try_wait().expect("try_wait 不该出错").expect("进程已经退场了");
        assert_eq!(status.code(), Some(7));
    }

    #[test]
    fn interrupt_requires_the_right_process_identity() {
        assert!(!is_recorder_process(std::process::id() as i32));
        assert!(!send_interrupt(std::process::id() as i32));
        assert!(!send_interrupt(0));
        assert!(!send_interrupt(-1));
        assert!(!send_interrupt(1));
    }

    #[test]
    fn process_path_of_self_is_a_real_path() {
        let path = process_path(std::process::id() as i32).expect("自己的可执行路径应该读得到");
        assert!(path.starts_with('/'));
        assert!(process_path(-3).is_none());
        assert!(process_path(999_999).is_none());
    }

    #[test]
    fn recorder_processes_excludes_this_test_binary() {
        let pids = recorder_processes();
        assert!(!pids.contains(&(std::process::id() as i32)));
    }

    #[test]
    fn permission_reports_a_deep_link() {
        let state = permission(false);
        assert!(state.supported);
        assert!(!state.requested);
        assert!(state.settings_url.contains("Privacy_ScreenCapture"));
        assert!(microphone_settings_url().contains("Privacy_Microphone"));
    }
}
