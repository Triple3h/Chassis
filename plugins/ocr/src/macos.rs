//! macOS 后端：驱动随插件编译的原生 Swift 辅助程序 `dist/ocr-engine`。
//!
//! 辅助程序只做系统能力封装（Vision OCR / NSPasteboard / 屏幕录制权限预检），
//! 不含任何第三方 OCR SDK 或模型；非 macOS 平台不会编译本模块。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::{
    choose_language, err, join_canonical_languages, make_language_option, with_hint, BackendOcr,
    BackendStatus, ClipboardGrab, LanguageOption, OcrError, OcrLine, RawLine, ScreenPermission,
    ENGINE_VISION, ERR_CLIPBOARD_NO_IMAGE, ERR_CLIPBOARD_UNCHANGED, ERR_ENGINE_MISSING,
    ERR_LANGUAGE_MISSING, ERR_OCR_FAILED, ERR_TIMEOUT,
};

const ENGINE_BIN: &str = "ocr-engine";
/// 辅助程序单次调用上限（UI 的 exec 超时 60s；提前收口以便回收子进程）。
const ENGINE_TIMEOUT: Duration = Duration::from_secs(55);
const SCREEN_HINT: &str = "未获得屏幕录制权限：到 系统设置 → 隐私与安全性 → 屏幕录制 中勾选 Chassis 并重新打开启动台；期间仍可选择图片或读取剪贴板识字。";

/// 定位原生引擎：优先当前可执行文件同目录（打包后 `dist/recognize` 与 `dist/ocr-engine` 同级），
/// 开发态回退到插件工程 `dist/ocr-engine`。
pub fn detect_engine() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(ENGINE_BIN);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("dist")
        .join(ENGINE_BIN);
    dev.is_file().then_some(dev)
}

fn engine_missing() -> OcrError {
    with_hint(
        err(
            ERR_ENGINE_MISSING,
            "找不到 macOS OCR 辅助程序 ocr-engine，无法执行系统文字识别",
        ),
        "请重新构建或重新安装「文字识别」插件（构建时会在 macOS 上编译并生成 dist/ocr-engine）。",
    )
}

fn run_engine(args: &[String]) -> Result<Value, OcrError> {
    let Some(engine) = detect_engine() else {
        return Err(engine_missing());
    };
    let mut child = Command::new(&engine)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| engine_missing())?;
    // 并发读取 stdout / stderr，避免大输出填满管道导致子进程阻塞
    let stdout_reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
            buf
        })
    });
    let stderr_reader = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
            buf
        })
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= ENGINE_TIMEOUT {
                    // 超时必须回收 Swift 子进程，不能留下孤儿进程（读线程随管道关闭自然退出）
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(with_hint(
                        err(ERR_TIMEOUT, "macOS OCR 辅助程序执行超时"),
                        "请重试；若图片过大可先压缩或裁剪后再识别。",
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err(
                    ERR_OCR_FAILED,
                    format!("等待 macOS OCR 辅助程序失败：{error}"),
                ));
            }
        }
    };
    let stdout_bytes = stdout_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_reader
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
    let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
    let parsed = serde_json::from_str::<Value>(&stdout).ok();
    if let Some(value) = parsed {
        if value.get("ok").and_then(Value::as_bool) == Some(false) {
            let code = value
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or(ERR_OCR_FAILED)
                .to_string();
            let message = value
                .get("message")
                .or_else(|| value.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("macOS OCR 引擎返回失败")
                .to_string();
            return Err(err(&code, message));
        }
        return Ok(value);
    }
    let detail = if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else {
        "未返回任何内容".to_string()
    };
    let detail: String = detail.chars().take(300).collect();
    if status.code() == Some(127) || detail.contains("No such file") {
        return Err(engine_missing());
    }
    Err(err(
        ERR_OCR_FAILED,
        format!("macOS OCR 辅助程序返回了无法解析的结果：{detail}"),
    ))
}

fn sort_languages(languages: &mut [LanguageOption]) {
    fn rank(canonical: &str) -> u8 {
        match canonical {
            "zh-Hans" => 0,
            "zh-Hant" => 1,
            "en" => 2,
            "ja" => 3,
            "ko" => 4,
            _ => 9,
        }
    }
    languages.sort_by(|a, b| {
        rank(&a.canonical)
            .cmp(&rank(&b.canonical))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.tag.cmp(&b.tag))
    });
}

pub fn status() -> BackendStatus {
    match run_engine(&["status".to_string()]) {
        Ok(value) => {
            let mut languages: Vec<LanguageOption> = Vec::new();
            if let Some(items) = value.get("languages").and_then(Value::as_array) {
                for item in items {
                    let Some(tag) = item.as_str().map(str::trim).filter(|tag| !tag.is_empty())
                    else {
                        continue;
                    };
                    if languages
                        .iter()
                        .any(|existing| existing.tag.eq_ignore_ascii_case(tag))
                    {
                        continue;
                    }
                    languages.push(make_language_option(tag, None));
                }
            }
            sort_languages(&mut languages);
            let granted = value.get("screenRecordingGranted").and_then(Value::as_bool);
            let screen_permission = ScreenPermission {
                supported: true,
                granted,
                hint: if granted == Some(false) {
                    Some(SCREEN_HINT.to_string())
                } else {
                    None
                },
            };
            let error = if languages.is_empty() {
                Some(with_hint(
                    err(ERR_LANGUAGE_MISSING, "系统没有可用的 Vision OCR 识别语言"),
                    "请确认 macOS 系统语言资源完整；仍可选择其它可用语言或更新系统后重试。",
                ))
            } else {
                None
            };
            BackendStatus {
                engine: ENGINE_VISION.to_string(),
                available: error.is_none(),
                languages,
                screen_permission,
                error,
            }
        }
        Err(error) => BackendStatus {
            engine: ENGINE_VISION.to_string(),
            available: false,
            languages: Vec::new(),
            screen_permission: ScreenPermission {
                supported: true,
                granted: None,
                hint: Some(SCREEN_HINT.to_string()),
            },
            error: Some(error),
        },
    }
}

pub fn recognize(
    path: &Path,
    _image: &image::DynamicImage,
    language: Option<&str>,
) -> Result<BackendOcr, OcrError> {
    let status = status();
    if let Some(error) = &status.error {
        // 引擎缺失/语言为空：直接返回明确错误，不继续拉起辅助程序
        return Err(error.clone());
    }
    let choice = choose_language(&status.languages, language)?;
    let languages_arg = choice.tags.join(",");
    let value = run_engine(&[
        "recognize".to_string(),
        "--input".to_string(),
        path.to_string_lossy().to_string(),
        "--languages".to_string(),
        languages_arg,
    ])?;

    let lines: Vec<RawLine> = value
        .get("lines")
        .cloned()
        .map(serde_json::from_value::<Vec<OcrLine>>)
        .transpose()
        .map_err(|e| err(ERR_OCR_FAILED, format!("无法解析 Vision 识别结果：{e}")))?
        .unwrap_or_default()
        .into_iter()
        .map(|line| RawLine {
            text: line.text,
            confidence: line.confidence,
            bounding_box: line.bounding_box,
        })
        .collect();
    let canonical = join_canonical_languages(&choice.tags);
    let mut metadata = Map::new();
    metadata.insert(
        "recognitionLanguages".into(),
        Value::Array(choice.tags.iter().cloned().map(Value::String).collect()),
    );
    metadata.insert("fallback".into(), Value::Bool(choice.fallback));
    Ok(BackendOcr {
        engine: ENGINE_VISION.to_string(),
        language: (!canonical.is_empty()).then_some(canonical),
        lines,
        metadata,
    })
}

pub fn clipboard_token() -> Result<u64, OcrError> {
    let value = run_engine(&[
        "clipboard".to_string(),
        "--op".to_string(),
        "token".to_string(),
    ])?;
    value
        .get("token")
        .and_then(Value::as_u64)
        .ok_or_else(|| err(ERR_OCR_FAILED, "macOS 剪贴板计数无效"))
}

fn grab_error(code: &str, message: &str) -> OcrError {
    match code {
        ERR_CLIPBOARD_UNCHANGED => with_hint(
            err(
                code,
                if message.is_empty() {
                    "剪贴板没有新的变化，可能已取消截图"
                } else {
                    message
                },
            ),
            "未检测到新截图：可重新点击「截图识字」，或改用「选择图片 / 读取剪贴板图片」。",
        ),
        ERR_CLIPBOARD_NO_IMAGE => with_hint(
            err(
                code,
                if message.is_empty() {
                    "剪贴板里没有图片"
                } else {
                    message
                },
            ),
            "请先截图或复制一张图片，再点击「读取剪贴板图片」。",
        ),
        _ => err(
            code,
            if message.is_empty() {
                "读取剪贴板图片失败"
            } else {
                message
            },
        ),
    }
}

pub fn grab_clipboard_image(
    out: &Path,
    since: Option<u64>,
    wait_ms: u64,
) -> Result<ClipboardGrab, OcrError> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| err(crate::ERR_TEMP_FAILED, format!("创建临时目录失败：{e}")))?;
    }
    let wait = wait_ms.min(5_000).to_string();
    let since_arg = since
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-1".to_string());
    let value = run_engine(&[
        "clipboard".to_string(),
        "--op".to_string(),
        "grab".to_string(),
        "--out".to_string(),
        out.to_string_lossy().to_string(),
        "--since".to_string(),
        since_arg,
        "--wait-ms".to_string(),
        wait,
    ])
    .map_err(|error| {
        if error.code == ERR_ENGINE_MISSING || error.code == ERR_OCR_FAILED {
            error
        } else {
            grab_error(&error.code, &error.message)
        }
    })?;
    let token = value.get("token").and_then(Value::as_u64).unwrap_or(0);
    let bytes = std::fs::metadata(out).map(|meta| meta.len()).unwrap_or(0);
    if bytes == 0 {
        return Err(err(ERR_OCR_FAILED, "剪贴板图片落盘失败"));
    }
    Ok(ClipboardGrab { token, bytes })
}
