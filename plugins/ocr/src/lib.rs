//! 文字识别（ocr）逻辑层：跨平台纯逻辑 + 平台后端分派。
//!
//! **两端后端（编译期决定，对外契约一致）**
//!
//! | | macOS | Windows |
//! |---|---|---|
//! | OCR | 系统 Vision Framework（Swift 辅助程序 `dist/ocr-engine`） | WinRT `Windows.Media.Ocr.OcrEngine` |
//! | 剪贴板 | 辅助程序 `NSPasteboard` | Win32 剪贴板（PNG / CF_DIB） |
//! | 权限 | 仅「截图识字」需要屏幕录制（由壳的 `screenshot` 原语触发） | 无系统级授权；依赖系统已安装的 OCR 语言包 |
//!
//! **设计约束**
//! - 不引入 Tesseract / 第三方 OCR SDK / 离线模型 / 远程资源。
//! - 识别结果行级返回，受宿主 1,000,000 字节单行上限约束：超限时截断并置 `metadata.truncated = true`。
//! - 可变文件只写 `dataPath/tmp/ocr-*.png`；不写 `pluginPath`；日志不打印识别文本与图片内容。
//! - 业务失败统一 `{ ok: false, code, message, hint? }`，由 UI 转成可操作引导。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub mod dib;
pub mod image_input;
pub use dib::{decode_dib, dib_to_bmp, dib_to_image};
pub use image_input::load_image_file;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub mod unsupported;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "macos")]
pub use macos as backend;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub use unsupported as backend;
#[cfg(target_os = "windows")]
pub use windows as backend;

// ── 常量与错误码 ─────────────────────────────────────────────────────

pub const ENGINE_VISION: &str = "vision";
pub const ENGINE_WINRT: &str = "winrt";
pub const ENGINE_UNSUPPORTED: &str = "unsupported";

/// 宿主协议单行上限 1,000,000 字节（超限直接丢弃，不是截断）—— 留出安全余量。
pub const MAX_RESULT_BYTES: usize = 900_000;
/// 单文件输入上限 20MB（与产品约定一致）。
pub const MAX_INPUT_BYTES: u64 = 20 * 1024 * 1024;
/// 预览缩略图最长边（px）与 JPEG 质量。
pub const PREVIEW_MAX_EDGE: u32 = 640;
pub const PREVIEW_JPEG_QUALITY: u8 = 78;
/// 预览 data URL 的硬上限（字符数），避免挤占识别结果预算。
pub const MAX_PREVIEW_CHARS: usize = 180_000;
/// 临时图最长保留 24 小时；会话租约 15 分钟（后台/隐藏页面心跳受节流或系统休眠时避免误删活跃会话）。
pub const TEMP_TTL_MS: u128 = 24 * 60 * 60 * 1000;
pub const TEMP_SESSION_STALE_MS: u128 = 15 * 60 * 1000;
pub const TEMP_PREFIX: &str = "ocr-";
const TEMP_MARKER_PREFIX: &str = "ocr-session-";
const TEMP_MARKER_SUFFIX: &str = ".json";

pub const ERR_BAD_ARGS: &str = "BAD_ARGS";
pub const ERR_ENGINE_MISSING: &str = "ENGINE_MISSING";
pub const ERR_UNSUPPORTED_PLATFORM: &str = "UNSUPPORTED_PLATFORM";
pub const ERR_LANGUAGE_MISSING: &str = "LANGUAGE_MISSING";
pub const ERR_PERMISSION_DENIED: &str = "PERMISSION_DENIED";
pub const ERR_CLIPBOARD_NO_IMAGE: &str = "CLIPBOARD_NO_IMAGE";
pub const ERR_CLIPBOARD_UNCHANGED: &str = "CLIPBOARD_UNCHANGED";
pub const ERR_FILE_NOT_FOUND: &str = "FILE_NOT_FOUND";
pub const ERR_FILE_TOO_LARGE: &str = "FILE_TOO_LARGE";
pub const ERR_UNSUPPORTED_FORMAT: &str = "UNSUPPORTED_FORMAT";
pub const ERR_INVALID_IMAGE: &str = "INVALID_IMAGE";
pub const ERR_CANCELLED: &str = "CANCELLED";
pub const ERR_TIMEOUT: &str = "TIMEOUT";
pub const ERR_OCR_FAILED: &str = "OCR_FAILED";
pub const ERR_BITMAP_FAILED: &str = "BITMAP_FAILED";
pub const ERR_TEMP_FAILED: &str = "TEMP_FAILED";

/// 统一的业务错误：UI 根据 `code` 给主操作，`message`/`hint` 为可读中文。
pub fn err(code: &str, message: impl Into<String>) -> OcrError {
    OcrError {
        code: code.to_string(),
        message: message.into(),
        hint: None,
    }
}

pub fn with_hint(mut error: OcrError, hint: impl Into<String>) -> OcrError {
    error.hint = Some(hint.into());
    error
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

pub fn error_response(error: &OcrError) -> Value {
    let mut map = Map::new();
    map.insert("ok".into(), Value::Bool(false));
    map.insert("code".into(), Value::String(error.code.clone()));
    map.insert("message".into(), Value::String(error.message.clone()));
    if let Some(hint) = &error.hint {
        map.insert("hint".into(), Value::String(hint.clone()));
    }
    Value::Object(map)
}

// ── 结果结构（与 TS `OcrResult` 对齐）───────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BoundingBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounding_box: Option<BoundingBox>,
}

/// 后端返回的原始行（尚未做空白清理/排序/裁剪）。
#[derive(Debug, Clone)]
pub struct RawLine {
    pub text: String,
    pub confidence: Option<f64>,
    pub bounding_box: Option<BoundingBox>,
}

impl RawLine {
    pub fn new(
        text: impl Into<String>,
        confidence: Option<f64>,
        bounding_box: Option<BoundingBox>,
    ) -> Self {
        Self {
            text: text.into(),
            confidence,
            bounding_box,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageOption {
    /// 可回传给引擎的原生语言标签（如 `zh-Hans` / `zh-Hans-CN` / `en-US`）。
    pub tag: String,
    /// 展示名（系统名或内置常用名）。
    pub name: String,
    /// 归一后的语言（如 `zh-Hans` / `en`）。
    pub canonical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenPermission {
    pub supported: bool,
    pub granted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendStatus {
    pub engine: String,
    pub available: bool,
    pub languages: Vec<LanguageOption>,
    pub screen_permission: ScreenPermission,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<OcrError>,
}

impl BackendStatus {
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("ok".into(), Value::Bool(true));
        map.insert("engine".into(), Value::String(self.engine.clone()));
        map.insert("available".into(), Value::Bool(self.available));
        map.insert(
            "languages".into(),
            serde_json::to_value(&self.languages).unwrap_or_else(|_| json!([])),
        );
        map.insert(
            "screenPermission".into(),
            serde_json::to_value(&self.screen_permission).unwrap_or_else(|_| json!({})),
        );
        if let Some(error) = &self.error {
            map.insert("error".into(), error_response(error));
        }
        Value::Object(map)
    }
}

/// 后端 OCR 输出（统一后由 `build_response` 组装并裁剪体积）。
#[derive(Debug, Clone)]
pub struct BackendOcr {
    pub engine: String,
    pub language: Option<String>,
    pub lines: Vec<RawLine>,
    pub metadata: Map<String, Value>,
}

/// 剪贴板取图结果：临时 PNG 已写入 `out`。
#[derive(Debug, Clone, Copy)]
pub struct ClipboardGrab {
    pub token: u64,
    pub bytes: u64,
}

// ── 文本清理 / 行归一 ────────────────────────────────────────────────

fn is_wide_script(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11FF
            | 0x2E80..=0x2FFF
            | 0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x31A0..=0x31BF
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
    )
}

fn is_punct_like(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c as u32, 0x2010..=0x2027 | 0x2030..=0x205E | 0x3001..=0x3003 | 0x3008..=0x3011 | 0x3014..=0x301F | 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65)
}

/// 清理单行识别文本：
/// - 去零宽字符；控制字符/连续空白折叠成单个空格；
/// - 去掉 CJK 字符之间、以及 CJK 与相邻标点之间被 OCR 插入的空格；
/// - 保留英文单词间与中英之间正常空格。
pub fn clean_line(raw: &str) -> String {
    let mut chars: Vec<char> = Vec::with_capacity(raw.chars().count());
    for c in raw.chars() {
        match c {
            '\u{200B}' | '\u{FEFF}' | '\u{00AD}' => continue,
            c if c.is_whitespace() => {
                if chars.last().is_some_and(|ch| *ch != ' ') {
                    chars.push(' ');
                }
            }
            c if c.is_control() => {
                if chars.last().is_some_and(|ch| *ch != ' ') {
                    chars.push(' ');
                }
            }
            _ => chars.push(c),
        }
    }
    while chars.first() == Some(&' ') {
        chars.remove(0);
    }
    while chars.last() == Some(&' ') {
        chars.pop();
    }
    let mut out = String::with_capacity(raw.len());
    for (index, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let prev = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
            let next = chars.get(index + 1).copied();
            let drop_space = match (prev, next) {
                (Some(p), Some(n)) => {
                    (is_wide_script(p) && (is_wide_script(n) || is_punct_like(n)))
                        || (is_punct_like(p) && is_wide_script(n))
                        || (p.is_ascii_digit() && n.is_ascii_digit())
                }
                _ => false,
            };
            if drop_space {
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn sanitize_box(b: BoundingBox) -> BoundingBox {
    let clamp = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let x = clamp(b.x);
    let y = clamp(b.y);
    let width = clamp(b.width).min(1.0 - x);
    let height = clamp(b.height).min(1.0 - y);
    BoundingBox {
        x,
        y,
        width,
        height,
    }
}

/// 行级归一：清理空白、丢弃空行、裁剪坐标；所有行都有坐标时按自上而下/自左向右排序，否则保留引擎顺序。
pub fn normalize_lines(raw: Vec<RawLine>) -> Vec<OcrLine> {
    let mut items: Vec<(usize, OcrLine)> = Vec::new();
    for (index, line) in raw.into_iter().enumerate() {
        let text = clean_line(&line.text);
        if text.is_empty() {
            continue;
        }
        let confidence = line
            .confidence
            .filter(|c| c.is_finite())
            .map(|c| (c.clamp(0.0, 1.0) * 1000.0).round() / 1000.0);
        let bounding_box = line.bounding_box.map(sanitize_box);
        items.push((
            index,
            OcrLine {
                text,
                confidence,
                bounding_box,
            },
        ));
    }
    if items.iter().all(|(_, line)| line.bounding_box.is_some()) {
        items.sort_by(|(ia, a), (ib, b)| {
            let ba = a.bounding_box.as_ref().expect("checked above");
            let bb = b.bounding_box.as_ref().expect("checked above");
            ba.y.total_cmp(&bb.y)
                .then_with(|| ba.x.total_cmp(&bb.x))
                .then_with(|| ia.cmp(ib))
        });
    }
    items.into_iter().map(|(_, line)| line).collect()
}

/// 字符数加权的整体置信度；任一行缺置信度则跳过该行；全无则 `None`（Windows）。
pub fn overall_confidence(lines: &[OcrLine]) -> Option<f64> {
    let mut chars = 0usize;
    let mut weighted = 0.0f64;
    let mut any = false;
    for line in lines {
        let Some(confidence) = line.confidence else {
            continue;
        };
        let count = line.text.chars().count().max(1);
        weighted += confidence.clamp(0.0, 1.0) * count as f64;
        chars += count;
        any = true;
    }
    if !any || chars == 0 {
        return None;
    }
    Some((weighted / chars as f64 * 1000.0).round() / 1000.0)
}

/// 组装统一结果：`{ ok, engine, language?, text, lines, metadata }`。
///
/// `metadata` 会补入 `confidence` 与 `truncated`；若序列化后超过 `MAX_RESULT_BYTES`，
/// 从末尾逐行丢弃（或截断唯一一行），避免宿主丢弃整条协议行。
pub fn build_response(
    engine: &str,
    language: Option<&str>,
    raw_lines: Vec<RawLine>,
    metadata: Map<String, Value>,
) -> Value {
    let lines = normalize_lines(raw_lines);
    let overall = overall_confidence(&lines);
    let assembled = |kept: &[OcrLine], truncated: bool| -> Value {
        let text = kept
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let mut meta = metadata.clone();
        meta.insert(
            "confidence".into(),
            overall.map(Value::from).unwrap_or(Value::Null),
        );
        meta.insert("truncated".into(), Value::Bool(truncated));
        let mut map = Map::new();
        map.insert("ok".into(), Value::Bool(true));
        map.insert("engine".into(), Value::String(engine.to_string()));
        if let Some(language) = language.filter(|value| !value.is_empty()) {
            map.insert("language".into(), Value::String(language.to_string()));
        }
        map.insert("text".into(), Value::String(text));
        map.insert(
            "lines".into(),
            serde_json::to_value(kept).unwrap_or_else(|_| json!([])),
        );
        map.insert("metadata".into(), Value::Object(meta));
        Value::Object(map)
    };

    let mut kept = lines;
    let mut truncated = false;
    // 快速按估算体积裁剪，避免上万行时反复整包序列化
    let base_len = serde_json::to_vec(&assembled(&[], false))
        .map(|v| v.len())
        .unwrap_or(0);
    let mut budget = MAX_RESULT_BYTES.saturating_sub(base_len + 64);
    let mut fitted: Vec<OcrLine> = Vec::new();
    for line in kept.drain(..) {
        let line_len =
            serde_json::to_vec(&line).map(|v| v.len()).unwrap_or(0) + line.text.len() + 2;
        if line_len > budget {
            if fitted.is_empty() {
                // 第一行就超预算：按字符截断，尽量保留内容
                let mut cut = String::new();
                let mut used = 0usize;
                for ch in line.text.chars() {
                    let size = ch.len_utf8();
                    if used + size + 64 > budget {
                        break;
                    }
                    cut.push(ch);
                    used += size;
                }
                fitted.push(OcrLine {
                    text: cut,
                    confidence: line.confidence,
                    bounding_box: line.bounding_box,
                });
            }
            truncated = true;
            break;
        }
        budget -= line_len;
        fitted.push(line);
    }
    kept = fitted;
    if kept.is_empty() && truncated {
        // 极端情况：预算连截断后的单行都放不下，返回空文本并明确标记
        kept.clear();
    }
    let mut value = assembled(&kept, truncated);
    // 精确复核：估算偏差时再逐行收缩，保证序列化字节数硬约束
    while serde_json::to_vec(&value)
        .map(|v| v.len())
        .unwrap_or(usize::MAX)
        > MAX_RESULT_BYTES
    {
        if kept.is_empty() {
            break;
        }
        if kept.len() == 1 {
            let confidence = kept[0].confidence;
            let bounding_box = kept[0].bounding_box.clone();
            let chars: Vec<char> = kept[0].text.chars().collect();
            let mut low = 0usize;
            let mut high = chars.len();
            let mut best: Option<OcrLine> = None;
            let mut best_value: Option<Value> = None;
            while low < high {
                let mid = (low + high + 1) / 2;
                let candidate = OcrLine {
                    text: chars[..mid].iter().collect(),
                    confidence,
                    bounding_box: bounding_box.clone(),
                };
                let next = assembled(&[candidate.clone()], true);
                if serde_json::to_vec(&next)
                    .map(|v| v.len())
                    .unwrap_or(usize::MAX)
                    <= MAX_RESULT_BYTES
                {
                    best = Some(candidate);
                    best_value = Some(next);
                    low = mid;
                } else {
                    high = mid - 1;
                }
            }
            match (best, best_value) {
                (Some(line), Some(next)) => {
                    kept = vec![line];
                    value = next;
                }
                _ => {
                    kept.clear();
                    value = assembled(&kept, true);
                }
            }
        } else {
            kept.pop();
            value = assembled(&kept, true);
        }
    }
    value
}

// ── 语言归一与选择 ───────────────────────────────────────────────────

/// 归一语言标签：中文区分简繁，常见语言收敛到主标签，其余保留 BCP-47 原样。
pub fn normalize_language_tag(raw: &str) -> String {
    let cleaned = raw.trim().replace('_', "-");
    if cleaned.is_empty() {
        return String::new();
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower == "zh" || lower.starts_with("zh-") {
        if lower.contains("hant")
            || lower.starts_with("zh-tw")
            || lower.starts_with("zh-hk")
            || lower.starts_with("zh-mo")
        {
            return "zh-Hant".to_string();
        }
        return "zh-Hans".to_string();
    }
    if lower == "en" || lower.starts_with("en-") {
        return "en".to_string();
    }
    if lower == "ja" || lower.starts_with("ja-") {
        return "ja".to_string();
    }
    if lower == "ko" || lower.starts_with("ko-") {
        return "ko".to_string();
    }
    cleaned
}

/// 语言展示名：优先系统提供的名字，没有则使用内置常用名/原标签。
pub fn display_name_for(tag: &str) -> String {
    let lower = tag.trim().replace('_', "-").to_ascii_lowercase();
    let known = if lower == "zh-hans"
        || lower.starts_with("zh-hans-")
        || lower == "zh-cn"
        || lower == "zh-sg"
    {
        Some("简体中文")
    } else if lower == "zh-hant"
        || lower.starts_with("zh-hant-")
        || matches!(lower.as_str(), "zh-tw" | "zh-hk" | "zh-mo")
    {
        Some("繁體中文")
    } else if lower == "en" || lower.starts_with("en-") {
        Some("English")
    } else if lower == "ja" || lower.starts_with("ja-") {
        Some("日本語")
    } else if lower == "ko" || lower.starts_with("ko-") {
        Some("한국어")
    } else if lower == "fr" || lower.starts_with("fr-") {
        Some("Français")
    } else if lower == "de" || lower.starts_with("de-") {
        Some("Deutsch")
    } else if lower == "es" || lower.starts_with("es-") {
        Some("Español")
    } else if lower == "it" || lower.starts_with("it-") {
        Some("Italiano")
    } else if lower == "pt" || lower.starts_with("pt-") {
        Some("Português")
    } else if lower == "ru" || lower.starts_with("ru-") {
        Some("Русский")
    } else {
        None
    };
    known
        .map(str::to_string)
        .unwrap_or_else(|| tag.trim().to_string())
}

pub fn make_language_option(tag: &str, name: Option<String>) -> LanguageOption {
    let tag = tag.trim().to_string();
    let canonical = normalize_language_tag(&tag);
    let name = name
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| display_name_for(&tag));
    LanguageOption {
        tag,
        name,
        canonical,
    }
}

/// 自动模式的语言偏好顺序（按归一标签匹配）。
pub const AUTO_LANGUAGE_PREFERENCE: &[&str] = &["zh-Hans", "zh-Hant", "en"];

#[derive(Debug, Clone, PartialEq)]
pub struct LanguageChoice {
    /// 实际交给引擎的主语言原生标签。
    pub primary: String,
    /// 引擎可接受的语言列表（macOS 可一次传多个；Windows 只用第一个）。
    pub tags: Vec<String>,
    /// 自动模式下未命中中文优先项（用于 UI 提示语言包缺失）。
    pub fallback: bool,
}

pub fn language_missing_hint(available: &[LanguageOption]) -> String {
    let names = if available.is_empty() {
        "无".to_string()
    } else {
        available
            .iter()
            .map(|item| format!("{}（{}）", item.name, item.tag))
            .collect::<Vec<_>>()
            .join("、")
    };
    format!(
        "当前系统没有可用的目标 OCR 语言。系统已安装：{names}。Windows 可在「设置 → 时间和语言 → 语言和区域 → 语言选项 → 可选功能」中为目标语言安装「光学字符识别 (OCR)」；macOS 请确认系统语言资源可用。"
    )
}

/// 按用户选择或自动偏好选出语言。
///
/// - 显式 `requested`：必须命中系统可用语言，否则 `LANGUAGE_MISSING`（不静默换语言）。
/// - 自动：按 `zh-Hans → zh-Hant → en` 找可用项并收集同类语言（供 Vision 多语言识别）；
///   都不可用时回退首个可用语言并标记 `fallback = true`。
pub fn choose_language(
    available: &[LanguageOption],
    requested: Option<&str>,
) -> Result<LanguageChoice, OcrError> {
    if available.is_empty() {
        return Err(with_hint(
            err(ERR_LANGUAGE_MISSING, "系统没有可用的 OCR 识别语言"),
            language_missing_hint(available),
        ));
    }
    if let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) {
        let exact = available
            .iter()
            .find(|item| item.tag.eq_ignore_ascii_case(requested));
        let matched = exact.or_else(|| {
            let wanted = normalize_language_tag(requested);
            let mut hits = available.iter().filter(|item| item.canonical == wanted);
            let first = hits.next()?;
            if hits.next().is_some() {
                None
            } else {
                Some(first)
            }
        });
        let Some(item) = matched else {
            return Err(with_hint(
                err(
                    ERR_LANGUAGE_MISSING,
                    format!("未安装所选的 OCR 语言：{}", display_name_for(requested)),
                ),
                language_missing_hint(available),
            ));
        };
        return Ok(LanguageChoice {
            primary: item.tag.clone(),
            tags: vec![item.tag.clone()],
            fallback: false,
        });
    }
    let mut tags: Vec<String> = Vec::new();
    let mut saw_preferred = false;
    for wanted in AUTO_LANGUAGE_PREFERENCE {
        for item in available.iter().filter(|item| item.canonical == *wanted) {
            let is_preferred_script = wanted == &"zh-Hans" || wanted == &"zh-Hant";
            if is_preferred_script {
                saw_preferred = true;
            }
            if !tags.iter().any(|tag| tag.eq_ignore_ascii_case(&item.tag)) {
                tags.push(item.tag.clone());
            }
        }
    }
    if tags.is_empty() {
        let first = &available[0];
        return Ok(LanguageChoice {
            primary: first.tag.clone(),
            tags: vec![first.tag.clone()],
            fallback: true,
        });
    }
    let primary = tags[0].clone();
    let primary_canonical = normalize_language_tag(&primary);
    let fallback =
        !saw_preferred && primary_canonical != "zh-Hans" && primary_canonical != "zh-Hant";
    Ok(LanguageChoice {
        primary,
        tags,
        fallback,
    })
}

/// 把多个语言归一标签用 `+` 连接（去重、保持顺序）。
pub fn join_canonical_languages(tags: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let canonical = normalize_language_tag(tag);
        if !canonical.is_empty() && !out.iter().any(|item| item == &canonical) {
            out.push(canonical);
        }
    }
    out.join("+")
}

// ── 临时文件（只写 dataPath/tmp，按会话 manifest 严格校验归属）────

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempCleanupMode {
    /// 只清理当前会话：只处理当前会话 manifest 中登记的归属文件；无 keep 时清理全部并移除 manifest，
    /// 有 keep 时必须保留的是当前会话已登记的合法文件。
    Session,
    /// 启动/后台清理：清理异常残留、过期/失联会话文件；**保护所有活跃会话（含当前会话）的归属文件**。
    Sweep,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TempCleanupReport {
    /// 成功删除的 `ocr-*.png` 临时图数量（会话标记/锁文件不计入）。
    pub removed: usize,
    /// 删除失败的临时图数量。
    pub failed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TempFileInfo {
    session: String,
    created_ms: u128,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionManifest {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    session: String,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    files: Vec<String>,
}

struct SessionLock {
    path: PathBuf,
}

impl SessionLock {
    /// 会话级文件锁：避免 heartbeat 与新建/清理并发写 manifest 互相覆盖。
    fn acquire(dir: &Path, session: &str) -> Result<Self, OcrError> {
        let path = dir.join(format!(".ocr-{session}.lock"));
        let started = std::time::Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    // 持锁进程异常退出会留下锁文件：超过 30s 视为陈旧锁清理
                    if let Ok(meta) = std::fs::symlink_metadata(&path) {
                        if let Ok(modified) = meta.modified() {
                            if modified
                                .elapsed()
                                .map(|age| age.as_secs() >= 30)
                                .unwrap_or(false)
                            {
                                let _ = std::fs::remove_file(&path);
                                continue;
                            }
                        }
                    }
                    if started.elapsed() >= std::time::Duration::from_millis(1500) {
                        return Err(err(ERR_TEMP_FAILED, "临时会话正忙，请稍后重试"));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => {
                    return Err(err(ERR_TEMP_FAILED, format!("创建临时会话锁失败：{error}")))
                }
            }
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn temp_dir(data_path: &Path) -> PathBuf {
    data_path.join("tmp")
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

/// 会话标识只允许 6–32 位小写字母/数字：直接进入临时文件名，不能带路径分隔符。
pub fn validate_session(session: &str) -> Result<(), OcrError> {
    let valid = (6..=32).contains(&session.len())
        && session
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if valid {
        Ok(())
    } else {
        Err(err(
            ERR_BAD_ARGS,
            "session 参数无效（需 6–32 位小写字母/数字）",
        ))
    }
}

/// 解析新格式临时图文件名：`ocr-<session>-<millis>-<seq>.png`。
fn parse_temp_name(name: &str) -> Option<TempFileInfo> {
    let stem = name.strip_prefix(TEMP_PREFIX)?.strip_suffix(".png")?;
    let mut parts = stem.split('-');
    let session = parts.next()?;
    let millis = parts.next()?;
    let seq = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    validate_session(session).ok()?;
    if millis.is_empty() || !millis.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if seq.is_empty() || !seq.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(TempFileInfo {
        session: session.to_string(),
        created_ms: millis.parse().ok()?,
    })
}

/// 是否为本插件生成的合法新格式临时图文件名。
pub fn is_temp_png_name(name: &str) -> bool {
    parse_temp_name(name).is_some()
}

/// 本插件前缀的 PNG（包括旧版/异常残留命名）；只用于识别自己留下的残留，不用于误删其它文件。
fn is_own_png_name(name: &str) -> bool {
    name.starts_with(TEMP_PREFIX)
        && name.ends_with(".png")
        && name.len() > TEMP_PREFIX.len() + 4
        && !name.contains('/')
        && !name.contains('\\')
}

fn marker_name(session: &str) -> String {
    format!("{TEMP_MARKER_PREFIX}{session}{TEMP_MARKER_SUFFIX}")
}

fn parse_marker_session(name: &str) -> Option<&str> {
    let session = name
        .strip_prefix(TEMP_MARKER_PREFIX)?
        .strip_suffix(TEMP_MARKER_SUFFIX)?;
    validate_session(session).ok()?;
    Some(session)
}

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

fn ensure_temp_dir(data_path: &Path) -> Result<PathBuf, OcrError> {
    if data_path.as_os_str().is_empty() {
        return Err(err(ERR_TEMP_FAILED, "缺少插件数据目录，无法保存临时图片"));
    }
    let dir = temp_dir(data_path);
    std::fs::create_dir_all(&dir)
        .map_err(|e| err(ERR_TEMP_FAILED, format!("创建临时目录失败：{e}")))?;
    let meta = std::fs::symlink_metadata(&dir)
        .map_err(|e| err(ERR_TEMP_FAILED, format!("检查临时目录失败：{e}")))?;
    if !meta.is_dir() || is_reparse_or_symlink(&meta) {
        return Err(err(
            ERR_TEMP_FAILED,
            "临时目录异常（不是普通目录），已拒绝访问",
        ));
    }
    Ok(dir)
}

/// 校验临时目录内的普通文件：拒绝目录穿越名、符号链接 / 目录联接 / 非普通文件。
fn safe_owned_file(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return None;
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || is_reparse_or_symlink(&meta) {
        return None;
    }
    Some(path)
}

fn read_manifest(dir: &Path, session: &str) -> Option<SessionManifest> {
    let text = std::fs::read_to_string(dir.join(marker_name(session))).ok()?;
    let mut manifest: SessionManifest = serde_json::from_str(&text).ok()?;
    if !manifest.session.is_empty() && manifest.session != session {
        return None;
    }
    manifest.version = 1;
    manifest.session = session.to_string();
    manifest.files.retain(|name| {
        parse_temp_name(name).is_some_and(|info| info.session == session)
            && !name.contains('/')
            && !name.contains('\\')
    });
    manifest.files.sort();
    manifest.files.dedup();
    Some(manifest)
}

fn write_manifest_atomic(
    dir: &Path,
    session: &str,
    files: Vec<String>,
    updated_at: u128,
) -> Result<(), OcrError> {
    let mut files: Vec<String> = files
        .into_iter()
        .filter(|name| parse_temp_name(name).is_some_and(|info| info.session == session))
        .collect();
    files.sort();
    files.dedup();
    let manifest = SessionManifest {
        version: 1,
        session: session.to_string(),
        updated_at: updated_at.min(u64::MAX as u128) as u64,
        files,
    };
    let body = serde_json::to_string(&manifest)
        .map_err(|error| err(ERR_TEMP_FAILED, format!("序列化会话清单失败：{error}")))?;
    let marker = dir.join(marker_name(session));
    let tmp = dir.join(format!(
        ".ocr-manifest-{session}-{}-{}.tmp",
        std::process::id(),
        ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, body)
        .map_err(|error| err(ERR_TEMP_FAILED, format!("写入会话清单失败：{error}")))?;
    if let Err(error) = std::fs::rename(&tmp, &marker) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err(ERR_TEMP_FAILED, format!("提交会话清单失败：{error}")));
    }
    Ok(())
}

/// 刷新会话心跳（保留 manifest 中登记的归属文件列表）。
pub fn touch_session(data_path: &Path, session: &str) -> Result<(), OcrError> {
    validate_session(session)?;
    let dir = ensure_temp_dir(data_path)?;
    let _lock = SessionLock::acquire(&dir, session)?;
    let files = read_manifest(&dir, session)
        .map(|manifest| manifest.files)
        .unwrap_or_default();
    write_manifest_atomic(&dir, session, files, now_millis())
}

/// 从脚本 args 中读取并校验 `session`（必填）。
pub fn session_from_args(args: &Value) -> Result<String, OcrError> {
    let session = args.get("session").and_then(Value::as_str).unwrap_or("");
    validate_session(session)?;
    Ok(session.to_string())
}

/// 该路径是否当前会话**登记在册**的临时图（规范化路径位于 tmp 内、普通文件、文件名与清单归属一致）。
pub fn is_session_temp_path(data_path: &Path, session: &str, path: &Path) -> bool {
    if validate_session(session).is_err() {
        return false;
    }
    let dir = temp_dir(data_path);
    let Ok(dir_meta) = std::fs::symlink_metadata(&dir) else {
        return false;
    };
    if !dir_meta.is_dir() || is_reparse_or_symlink(&dir_meta) {
        return false;
    }
    let Ok(canon_dir) = std::fs::canonicalize(&dir) else {
        return false;
    };
    let Some(name) = path.file_name().and_then(|part| part.to_str()) else {
        return false;
    };
    let Some(info) = parse_temp_name(name) else {
        return false;
    };
    if info.session != session {
        return false;
    }
    let Ok(canon_path) = std::fs::canonicalize(path) else {
        return false;
    };
    if canon_path.parent() != Some(canon_dir.as_path()) {
        return false;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.is_file() || is_reparse_or_symlink(&meta) {
        return false;
    }
    read_manifest(&dir, session)
        .map(|manifest| manifest.files.iter().any(|file| file == name))
        .unwrap_or(false)
}

/// 生成 `dataPath/tmp/ocr-<session>-<millis>-<seq>.png` 并登记到当前会话 manifest。
pub fn new_temp_png_path(data_path: &Path, session: &str) -> Result<PathBuf, OcrError> {
    validate_session(session)?;
    let dir = ensure_temp_dir(data_path)?;
    let lock = SessionLock::acquire(&dir, session)?;
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!("{TEMP_PREFIX}{session}-{}-{seq}.png", now_millis());
    let mut files = read_manifest(&dir, session)
        .map(|manifest| manifest.files)
        .unwrap_or_default();
    files.push(name.clone());
    write_manifest_atomic(&dir, session, files, now_millis())?;
    drop(lock);
    Ok(dir.join(name))
}

/// 读取其它会话 marker 的新鲜度与登记文件：
/// - `(false, None)`：失联/过期；
/// - `(true, Some(files))`：manifest 合法且新鲜，只保护登记文件（严格归属）；
/// - `(true, None)`：manifest 解析失败但文件 mtime 仍新鲜，保守保护该会话全部文件。
fn marker_status(path: &Path, session: &str, now: u128) -> (bool, Option<HashSet<String>>) {
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(manifest) = serde_json::from_str::<SessionManifest>(&text) {
            let session_ok = manifest.session.is_empty() || manifest.session == session;
            let fresh = session_ok
                && manifest.updated_at > 0
                && now.saturating_sub(manifest.updated_at as u128) < TEMP_SESSION_STALE_MS;
            if !fresh {
                return (false, None);
            }
            let files: HashSet<String> = manifest
                .files
                .into_iter()
                .filter(|name| parse_temp_name(name).is_some_and(|info| info.session == session))
                .collect();
            return (true, Some(files));
        }
    }
    let fresh = std::fs::symlink_metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .map(|age| age.as_millis() < TEMP_SESSION_STALE_MS)
        .unwrap_or(false);
    (fresh, None)
}

struct TempDirEntry {
    path: PathBuf,
    name: String,
    regular: bool,
}

fn scan_temp_dir(dir: &Path) -> Result<Vec<TempDirEntry>, OcrError> {
    let mut entries = Vec::new();
    let read = std::fs::read_dir(dir);
    let read = match read {
        Ok(iter) => iter,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
        Err(error) => return Err(err(ERR_TEMP_FAILED, format!("读取临时目录失败：{error}"))),
    };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let regular = meta.is_file() && !is_reparse_or_symlink(&meta);
        entries.push(TempDirEntry {
            path,
            name,
            regular,
        });
    }
    Ok(entries)
}

fn cleanup_session(
    dir: &Path,
    session: &str,
    keep: Option<&Path>,
) -> Result<TempCleanupReport, OcrError> {
    let _lock = SessionLock::acquire(dir, session)?;
    let manifest = read_manifest(dir, session);
    let files = manifest
        .as_ref()
        .map(|item| item.files.clone())
        .unwrap_or_default();
    let marker = dir.join(marker_name(session));

    let keep_name: Option<String> = match keep {
        Some(path) => {
            let name = path
                .file_name()
                .and_then(|part| part.to_str())
                .ok_or_else(|| err(ERR_BAD_ARGS, "keep 参数不是有效的临时图片名"))?;
            let info = parse_temp_name(name)
                .ok_or_else(|| err(ERR_BAD_ARGS, "keep 参数不是本插件生成的临时图片名"))?;
            if info.session != session {
                return Err(err(ERR_BAD_ARGS, "keep 参数不属于当前会话"));
            }
            if !files.iter().any(|file| file == name) {
                return Err(err(ERR_BAD_ARGS, "keep 参数不是当前会话登记拥有的临时图片"));
            }
            if safe_owned_file(dir, name).is_none() {
                return Err(err(ERR_TEMP_FAILED, "要保留的临时图片不存在或不是普通文件"));
            }
            Some(name.to_string())
        }
        None => None,
    };

    let mut report = TempCleanupReport::default();
    let mut remaining: Vec<String> = Vec::new();
    for name in &files {
        if keep_name.as_deref() == Some(name.as_str()) {
            remaining.push(name.clone());
            continue;
        }
        let Some(path) = safe_owned_file(dir, name) else {
            // 文件已不存在 / 被替换成非普通文件：只从清单摘除，绝不删除非普通文件
            if dir.join(name).exists() || std::fs::symlink_metadata(dir.join(name)).is_ok() {
                remaining.push(name.clone());
            }
            continue;
        };
        match std::fs::remove_file(&path) {
            Ok(()) => report.removed += 1,
            Err(_) => {
                report.failed += 1;
                remaining.push(name.clone());
            }
        }
    }

    if keep_name.is_some() || !remaining.is_empty() {
        write_manifest_atomic(dir, session, remaining, now_millis())?;
    } else if manifest.is_some() {
        let _ = std::fs::remove_file(&marker);
    }
    Ok(report)
}

fn sweep_temp(dir: &Path, session: &str, now: u128) -> Result<TempCleanupReport, OcrError> {
    // 当前会话心跳先刷新，并只保护 manifest 中登记的文件（未登记残留仍会被清理）
    let _ = touch_session_for_dir(dir, session, now);
    let own_files: HashSet<String> = read_manifest(dir, session)
        .map(|manifest| manifest.files.into_iter().collect())
        .unwrap_or_default();
    let entries = scan_temp_dir(dir)?;

    // 先读取所有其它会话 marker 的新鲜度与登记归属；新鲜会话（含后台/当前）受保护
    let mut active_other: HashMap<String, Option<HashSet<String>>> = HashMap::new();
    for entry in &entries {
        let Some(owner) = parse_marker_session(&entry.name) else {
            continue;
        };
        if owner == session {
            continue;
        }
        if entry.regular {
            let (fresh, files) = marker_status(&entry.path, owner, now);
            if fresh {
                active_other.insert(owner.to_string(), files);
            }
        }
    }

    let mut report = TempCleanupReport::default();
    let mut failed_sessions: HashSet<String> = HashSet::new();
    for entry in &entries {
        if !is_own_png_name(&entry.name) {
            continue;
        }
        let should_keep = match parse_temp_name(&entry.name) {
            Some(info) if info.session == session => own_files.contains(&entry.name),
            Some(info) => match active_other.get(&info.session) {
                // 合法 manifest 只保护登记在册的文件（严格归属）
                Some(Some(files)) => files.contains(&entry.name),
                // marker 解析失败但仍在租约内：保守保护该会话文件
                Some(None) => true,
                None => false,
            },
            None => false,
        };
        if should_keep {
            continue;
        }
        if !entry.regular {
            continue;
        }
        match std::fs::remove_file(&entry.path) {
            Ok(()) => report.removed += 1,
            Err(_) => {
                report.failed += 1;
                if let Some(info) = parse_temp_name(&entry.name) {
                    failed_sessions.insert(info.session);
                }
            }
        }
    }

    // 清理失联/异常会话 marker（当前会话与仍新鲜的其它会话保留；删除失败的会话保留待重试）
    for entry in &entries {
        let Some(owner) = parse_marker_session(&entry.name) else {
            continue;
        };
        if owner == session || active_other.contains_key(owner) || failed_sessions.contains(owner) {
            continue;
        }
        if entry.regular {
            let _ = std::fs::remove_file(&entry.path);
        }
    }
    Ok(report)
}

fn touch_session_for_dir(dir: &Path, session: &str, now: u128) -> Result<(), OcrError> {
    let _lock = SessionLock::acquire(dir, session)?;
    let files = read_manifest(dir, session)
        .map(|manifest| manifest.files)
        .unwrap_or_default();
    write_manifest_atomic(dir, session, files, now)
}

/// 清理临时图。
///
/// - `Session`：只处理当前会话 manifest 登记的文件；`keep` 必须是已登记的同会话合法临时图；
/// - `Sweep`：清理异常残留 / 失联会话 / 过期文件，保护所有新鲜心跳会话（含后台会话）与当前会话归属文件。
pub fn cleanup_temp_files(
    data_path: &Path,
    session: &str,
    keep: Option<&Path>,
    mode: TempCleanupMode,
) -> Result<TempCleanupReport, OcrError> {
    validate_session(session)?;
    let dir = ensure_temp_dir(data_path)?;
    match mode {
        TempCleanupMode::Session => cleanup_session(&dir, session, keep),
        TempCleanupMode::Sweep => {
            if keep.is_some() {
                return Err(err(ERR_BAD_ARGS, "sweep 不支持 keep 参数"));
            }
            sweep_temp(&dir, session, now_millis())
        }
    }
}

/// 手动清理：先做活跃会话保护的 sweep，再按用户明确操作清空当前会话临时图。
pub fn clean_temp_files(data_path: &Path, session: &str) -> Result<TempCleanupReport, OcrError> {
    let sweep = cleanup_temp_files(data_path, session, None, TempCleanupMode::Sweep)?;
    let own = cleanup_temp_files(data_path, session, None, TempCleanupMode::Session)?;
    Ok(TempCleanupReport {
        removed: sweep.removed + own.removed,
        failed: sweep.failed + own.failed,
    })
}

/// 剪贴板格式逐级降级：PNG → CF_DIBV5 → CF_DIB。
///
/// 某个格式虽然存在但内容损坏/解码失败时，继续尝试下一种可用格式；
/// 全都没有时返回 `Ok(None)`（剪贴板无图），全部损坏时返回明确错误。
pub fn decode_clipboard_image_candidates(
    png: Option<&[u8]>,
    dibv5: Option<&[u8]>,
    dib: Option<&[u8]>,
) -> Result<Option<image::DynamicImage>, OcrError> {
    if png.is_none() && dibv5.is_none() && dib.is_none() {
        return Ok(None);
    }
    let mut failures: Vec<String> = Vec::new();
    if let Some(bytes) = png {
        match image_input::decode_png_image(bytes) {
            Ok(image) => return Ok(Some(image)),
            Err(error) => failures.push(format!("PNG：{}", error.message)),
        }
    }
    if let Some(bytes) = dibv5 {
        match dib_to_image(bytes) {
            Ok(image) => return Ok(Some(image)),
            Err(message) => failures.push(format!("CF_DIBV5：{message}")),
        }
    }
    if let Some(bytes) = dib {
        match dib_to_image(bytes) {
            Ok(image) => return Ok(Some(image)),
            Err(message) => failures.push(format!("CF_DIB：{message}")),
        }
    }
    Err(err(
        ERR_BITMAP_FAILED,
        format!("剪贴板图片损坏或格式不受支持（{}）", failures.join("；")),
    ))
}

// DIB 解析 / 解码 / 补 BMP 文件头见 `dib` 模块（支持 V2–V5 内嵌掩码与 BI_ALPHABITFIELDS）。

// ── 测试 ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(x: f64, y: f64, width: f64, height: f64) -> BoundingBox {
        BoundingBox {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn clean_line_collapses_whitespace_and_joins_cjk() {
        assert_eq!(clean_line("  Hello   world \t"), "Hello world");
        assert_eq!(clean_line("你 好 世 界"), "你好世界");
        assert_eq!(clean_line("你 好 , 世 界"), "你好,世界");
        assert_eq!(clean_line("Hello 世界"), "Hello 世界");
        assert_eq!(clean_line("世界 Hello"), "世界 Hello");
        assert_eq!(clean_line("第一行\r\n\u{200B}第二行"), "第一行第二行");
        assert_eq!(clean_line("   \t  "), "");
        assert_eq!(clean_line("2 0 2 6 年"), "2026 年");
    }

    #[test]
    fn normalize_language_tag_variants() {
        assert_eq!(normalize_language_tag("zh_CN"), "zh-Hans");
        assert_eq!(normalize_language_tag("zh-Hans-CN"), "zh-Hans");
        assert_eq!(normalize_language_tag("zh-Hant-TW"), "zh-Hant");
        assert_eq!(normalize_language_tag("zh-HK"), "zh-Hant");
        assert_eq!(normalize_language_tag("en_US"), "en");
        assert_eq!(normalize_language_tag("en-GB"), "en");
        assert_eq!(normalize_language_tag("ja-JP"), "ja");
        assert_eq!(normalize_language_tag("fr-FR"), "fr-FR");
        assert_eq!(normalize_language_tag(""), "");
    }

    #[test]
    fn normalize_lines_cleans_sorts_and_drops_empty() {
        let raw = vec![
            RawLine::new(" 第二 行 ", Some(0.8), Some(bbox(0.2, 0.5, 0.3, 0.1))),
            RawLine::new("   ", Some(0.9), None),
            RawLine::new("First  line", Some(0.9), Some(bbox(0.1, 0.1, 0.5, 0.1))),
            RawLine::new("第一 行", Some(1.5), Some(bbox(-0.1, 0.49, 1.4, 0.2))),
        ];
        let lines = normalize_lines(raw);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[0].confidence, Some(0.9));
        assert_eq!(lines[1].text, "第一行");
        assert_eq!(lines[2].text, "第二行");
        let clamped = lines[1].bounding_box.clone().unwrap();
        assert_eq!(clamped.x, 0.0);
        assert!((clamped.width - 1.0).abs() < 1e-9);
        assert_eq!(lines[1].confidence, Some(1.0));
    }

    #[test]
    fn normalize_lines_keeps_order_without_bboxes() {
        let lines = normalize_lines(vec![
            RawLine::new("b", None, None),
            RawLine::new("a", None, None),
        ]);
        assert_eq!(
            lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert!(lines
            .iter()
            .all(|l| l.bounding_box.is_none() && l.confidence.is_none()));
    }

    #[test]
    fn overall_confidence_is_char_weighted() {
        let lines = vec![
            OcrLine {
                text: "abcd".into(),
                confidence: Some(1.0),
                bounding_box: None,
            },
            OcrLine {
                text: "a".into(),
                confidence: Some(0.0),
                bounding_box: None,
            },
        ];
        assert_eq!(overall_confidence(&lines), Some(0.8));
        let no_conf = vec![OcrLine {
            text: "abc".into(),
            confidence: None,
            bounding_box: None,
        }];
        assert_eq!(overall_confidence(&no_conf), None);
    }

    #[test]
    fn build_response_serializes_unified_shape() {
        let meta = Map::new();
        let value = build_response(
            ENGINE_VISION,
            Some("zh-Hans"),
            vec![RawLine::new(
                " 你 好 ",
                Some(0.95),
                Some(bbox(0.1, 0.2, 0.3, 0.1)),
            )],
            meta,
        );
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["engine"], json!("vision"));
        assert_eq!(value["language"], json!("zh-Hans"));
        assert_eq!(value["text"], json!("你好"));
        assert_eq!(value["lines"][0]["text"], json!("你好"));
        assert_eq!(value["lines"][0]["confidence"], json!(0.95));
        assert_eq!(value["lines"][0]["boundingBox"]["x"], json!(0.1));
        assert_eq!(value["metadata"]["confidence"], json!(0.95));
        assert_eq!(value["metadata"]["truncated"], json!(false));
    }

    #[test]
    fn build_response_omits_missing_confidence_and_language() {
        let value = build_response(
            ENGINE_WINRT,
            None,
            vec![RawLine::new("abc", None, None)],
            Map::new(),
        );
        assert!(value.get("language").is_none());
        assert!(value["lines"][0].get("confidence").is_none());
        assert_eq!(value["metadata"]["confidence"], Value::Null);
    }

    #[test]
    fn build_response_truncates_to_line_budget() {
        let mut raw = Vec::new();
        for i in 0..15000 {
            raw.push(RawLine::new(
                format!("第{i}行：这是一段用于体积测试的识别文本 content-{i}，额外填充内容让总长度稳定超过预算上限"),
                Some(0.9),
                None,
            ));
        }
        let value = build_response(ENGINE_VISION, Some("zh-Hans"), raw, Map::new());
        let bytes = serde_json::to_vec(&value).unwrap().len();
        assert!(bytes <= MAX_RESULT_BYTES, "结果字节数 {bytes} 应不超过上限");
        assert_eq!(value["metadata"]["truncated"], json!(true));
        assert!(!value["lines"].as_array().unwrap().is_empty());
    }

    #[test]
    fn build_response_truncates_single_huge_line() {
        let huge = "字".repeat(400_000);
        let value = build_response(
            ENGINE_VISION,
            Some("zh-Hans"),
            vec![RawLine::new(huge, None, None)],
            Map::new(),
        );
        let bytes = serde_json::to_vec(&value).unwrap().len();
        assert!(bytes <= MAX_RESULT_BYTES, "单行截断后 {bytes} 仍应在上限内");
        assert_eq!(value["metadata"]["truncated"], json!(true));
        assert!(!value["text"].as_str().unwrap().is_empty());
    }

    #[test]
    fn choose_language_prefers_chinese_then_english() {
        let available = vec![
            make_language_option("ja-JP", None),
            make_language_option("en-US", None),
            make_language_option("zh-Hant-TW", None),
            make_language_option("zh-Hans-CN", None),
        ];
        let choice = choose_language(&available, None).unwrap();
        assert_eq!(choice.primary, "zh-Hans-CN");
        assert_eq!(choice.tags, vec!["zh-Hans-CN", "zh-Hant-TW", "en-US"]);
        assert!(!choice.fallback);
        assert_eq!(choice.primary, "zh-Hans-CN");
        assert_eq!(join_canonical_languages(&choice.tags), "zh-Hans+zh-Hant+en");
    }

    #[test]
    fn choose_language_explicit_and_missing() {
        let available = vec![
            make_language_option("zh-Hans-CN", None),
            make_language_option("en-US", None),
        ];
        let exact = choose_language(&available, Some("en-US")).unwrap();
        assert_eq!(exact.tags, vec!["en-US"]);
        let canonical = choose_language(&available, Some("zh_CN")).unwrap();
        assert_eq!(canonical.primary, "zh-Hans-CN");

        let missing = choose_language(&available, Some("ja-JP")).unwrap_err();
        assert_eq!(missing.code, ERR_LANGUAGE_MISSING);
        assert!(missing.hint.unwrap().contains("简体中文"));

        let empty = choose_language(&[], None).unwrap_err();
        assert_eq!(empty.code, ERR_LANGUAGE_MISSING);
    }

    #[test]
    fn choose_language_falls_back_when_no_chinese() {
        let available = vec![
            make_language_option("ja-JP", None),
            make_language_option("en-US", None),
        ];
        let choice = choose_language(&available, None).unwrap();
        // en 命中偏好，但中文缺席 ⇒ fallback 仍标记为 true 由 UI 提示
        assert_eq!(choice.primary, "en-US");
        assert!(choice.fallback);

        let only_ja = vec![make_language_option("ja-JP", None)];
        let choice = choose_language(&only_ja, None).unwrap();
        assert_eq!(choice.primary, "ja-JP");
        assert!(choice.fallback);
    }

    #[test]
    fn temp_png_name_filter_is_strict() {
        assert!(is_temp_png_name("ocr-abcdef12-1798462497085-0.png"));
        assert!(
            !is_temp_png_name("ocr-123-4-0.png"),
            "旧格式 / 短会话名不合法"
        );
        assert!(!is_temp_png_name("ocr-.png"));
        assert!(!is_temp_png_name("other.png"));
        assert!(!is_temp_png_name("ocr-1.png"));
        assert!(!is_temp_png_name("../ocr-abcdef12-1798462497085-0.png"));
        assert!(
            !is_temp_png_name("ocr-ABCDEF12-1798462497085-0.png"),
            "会话名大小写必须严格"
        );
        assert!(!is_temp_png_name("ocr-1.jpg"));
    }

    fn sample_24bit_dib() -> Vec<u8> {
        // 1x1 红色像素：40 字节头 + BGR(0,0,255) + 1 字节行填充
        let mut dib = vec![0u8; 44];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib[40..43].copy_from_slice(&[0, 0, 255]);
        dib
    }

    fn sample_v5_dib() -> Vec<u8> {
        let mut dib = vec![0u8; 128];
        dib[0..4].copy_from_slice(&124u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[16..20].copy_from_slice(&3u32.to_le_bytes());
        dib[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        dib[124..128].copy_from_slice(&[0, 0, 255, 128]); // B,G,R,A -> 红、半透明
        dib
    }

    fn transparent_png() -> Vec<u8> {
        use image::{ImageBuffer, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([255, 0, 0, 128])
            } else {
                Rgba([0, 255, 0, 255])
            }
        });
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn clipboard_decode_falls_back_from_corrupt_png_to_dibv5_and_dib() {
        // 损坏 PNG + 有效 V5：跳过 PNG，读 V5，颜色与透明度正确
        let v5 = sample_v5_dib();
        let image = decode_clipboard_image_candidates(Some(b"not a png"), Some(&v5), None)
            .unwrap()
            .expect("应降级到 DIBV5");
        assert_eq!(image.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 128]);

        // 损坏 PNG + 损坏 V5 + 有效 DIB：继续降级到 CF_DIB
        let dib = sample_24bit_dib();
        let image = decode_clipboard_image_candidates(Some(b"bad"), Some(b"bad v5"), Some(&dib))
            .unwrap()
            .expect("应降级到 CF_DIB");
        assert_eq!(image.to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 255]);

        // 透明 PNG 优先且保留 alpha
        let png = transparent_png();
        let image = decode_clipboard_image_candidates(Some(&png), Some(&v5), Some(&dib))
            .unwrap()
            .expect("应优先使用 PNG");
        let rgba = image.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 0).0, [255, 0, 0, 128]);
        assert_eq!(rgba.get_pixel(1, 0).0, [0, 255, 0, 255]);
    }

    #[test]
    fn clipboard_decode_reports_error_when_all_formats_corrupt_or_none() {
        assert!(decode_clipboard_image_candidates(None, None, None)
            .unwrap()
            .is_none());
        let error = decode_clipboard_image_candidates(Some(b"bad"), Some(b"bad"), Some(b"bad"))
            .unwrap_err();
        assert_eq!(error.code, ERR_BITMAP_FAILED);
        assert!(
            error.message.contains("PNG")
                && error.message.contains("CF_DIBV5")
                && error.message.contains("CF_DIB")
        );
    }

    #[test]
    fn temp_lifecycle_is_scoped_by_session_and_cleans_residuals() {
        let base = std::env::temp_dir().join(format!(
            "ocr-tmp-life-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let data_path = base.join("data");
        let s1 = "aaaaaa1111";
        let s2 = "bbbbbb2222";
        let s3 = "cccccc3333";
        let dir = temp_dir(&data_path);

        let old = new_temp_png_path(&data_path, s1).unwrap();
        let keep = new_temp_png_path(&data_path, s1).unwrap();
        let other = new_temp_png_path(&data_path, s2).unwrap();
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&keep, b"keep").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let foreign = dir.join("notes.txt");
        std::fs::write(&foreign, b"foreign").unwrap();

        // 识别新图片成功：只保留当前会话的新临时图，旧图释放；其它会话不受影响
        let report =
            cleanup_temp_files(&data_path, s1, Some(&keep), TempCleanupMode::Session).unwrap();
        assert_eq!(
            report,
            TempCleanupReport {
                removed: 1,
                failed: 0
            }
        );
        assert!(!old.exists());
        assert!(keep.exists());
        assert!(other.exists(), "不能删除其它会话正在使用的图片");
        assert!(foreign.exists(), "不能删除非本插件文件");

        // 清空当前结果：清理本会话全部临时图；其它会话仍保留
        let report = cleanup_temp_files(&data_path, s1, None, TempCleanupMode::Session).unwrap();
        assert_eq!(
            report,
            TempCleanupReport {
                removed: 1,
                failed: 0
            }
        );
        assert!(!keep.exists());
        assert!(other.exists());

        // 非法 keep（路径穿越 / 别的会话文件）必须拒绝，不能仅凭前端路径删文件
        let traversal = cleanup_temp_files(
            &data_path,
            s1,
            Some(Path::new("../other.png")),
            TempCleanupMode::Session,
        )
        .unwrap_err();
        assert_eq!(traversal.code, ERR_BAD_ARGS);
        let cross_session =
            cleanup_temp_files(&data_path, s1, Some(&other), TempCleanupMode::Session).unwrap_err();
        assert_eq!(cross_session.code, ERR_BAD_ARGS);
        assert!(other.exists());

        // 启动 Sweep：清理旧格式 / 异常残留，保留活跃会话（s2）的临时图
        let legacy = dir.join("ocr-123-4-0.png");
        std::fs::write(&legacy, b"legacy").unwrap();
        let stale_name = format!(
            "{TEMP_PREFIX}{s3}-{}-0.png",
            now_millis().saturating_sub(TEMP_TTL_MS + 1000)
        );
        let stale = dir.join(stale_name);
        std::fs::write(&stale, b"stale").unwrap();
        let sweep = cleanup_temp_files(&data_path, s3, None, TempCleanupMode::Sweep).unwrap();
        assert!(sweep.removed >= 2, "旧格式与过期文件都应清理：{sweep:?}");
        assert!(!legacy.exists());
        assert!(!stale.exists());
        assert!(other.exists(), "活跃的其它会话应被保留");

        // 模拟 s2 异常退出（会话心跳过期）：下次 Sweep 清理其残留
        let marker = dir.join(marker_name(s2));
        std::fs::write(
            &marker,
            format!(
                "{{\"updatedAt\":{}}}",
                now_millis() - TEMP_SESSION_STALE_MS - 1000
            ),
        )
        .unwrap();
        cleanup_temp_files(&data_path, s1, None, TempCleanupMode::Sweep).unwrap();
        assert!(!other.exists(), "心跳过期的会话残留应在下次启动被清理");
        assert!(!marker.exists(), "过期会话标记应被清理");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn temp_ownership_is_strict_and_active_other_sessions_are_protected() {
        let base = std::env::temp_dir().join(format!(
            "ocr-tmp-own-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let data_path = base.join("data");
        let s1 = "owner111111";
        let s2 = "owner222222";
        let dir = temp_dir(&data_path);

        let owned = new_temp_png_path(&data_path, s1).unwrap();
        std::fs::write(&owned, b"owned").unwrap();
        assert!(is_session_temp_path(&data_path, s1, &owned));

        // 同名文件放到 dataPath 根目录（不在 tmp）不能被认作会话临时图
        let outside = data_path.join(owned.file_name().unwrap());
        std::fs::create_dir_all(&data_path).unwrap();
        std::fs::write(&outside, b"outside").unwrap();
        assert!(!is_session_temp_path(&data_path, s1, &outside));

        // tmp 内同名但未登记到 manifest 的文件不属于当前会话：keep 必须拒绝，不能凭文件名删/留
        let unowned_name = format!("{TEMP_PREFIX}{s1}-{}-999.png", now_millis());
        let unowned = dir.join(&unowned_name);
        std::fs::write(&unowned, b"unowned").unwrap();
        assert!(!is_session_temp_path(&data_path, s1, &unowned));
        let rejected = cleanup_temp_files(&data_path, s1, Some(&unowned), TempCleanupMode::Session)
            .unwrap_err();
        assert_eq!(rejected.code, ERR_BAD_ARGS);
        assert!(
            unowned.exists(),
            "未登记文件不得被 keep 当作归属文件，也不得被误删"
        );

        // 另一个活跃会话 sweep：本会话归属文件保留；未登记残留被清理
        let s2_owned = new_temp_png_path(&data_path, s2).unwrap();
        std::fs::write(&s2_owned, b"other").unwrap();
        let sweep = cleanup_temp_files(&data_path, s2, None, TempCleanupMode::Sweep).unwrap();
        assert_eq!(sweep.failed, 0);
        assert!(owned.exists(), "活跃会话 s1 的归属文件必须保留");
        assert!(s2_owned.exists(), "当前活跃会话自己的文件也必须保留");
        assert!(!unowned.exists(), "未登记残留应被清理");
        assert!(outside.exists(), "tmp 之外的正常用户文件不能被碰");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn temp_heartbeat_and_manifest_updates_are_atomic_under_concurrency() {
        let base = std::env::temp_dir().join(format!(
            "ocr-tmp-hb-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let data_path = base.join("data");
        let session = "heartbeat1234";
        let dir = temp_dir(&data_path);
        let first = new_temp_png_path(&data_path, session).unwrap();
        std::fs::write(&first, b"first").unwrap();

        // 并发新建临时图 + 心跳刷新：会话锁 + 原子替换 manifest，不能丢登记、不能写坏 JSON
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let data = data_path.clone();
                let name = session.to_string();
                std::thread::spawn(move || {
                    let mut names = Vec::new();
                    for _ in 0..12 {
                        let path = new_temp_png_path(&data, &name).unwrap();
                        std::fs::write(&path, b"x").unwrap();
                        names.push(path.file_name().unwrap().to_string_lossy().to_string());
                        touch_session(&data, &name).unwrap();
                    }
                    names
                })
            })
            .collect();
        let mut created: Vec<String> =
            vec![first.file_name().unwrap().to_string_lossy().to_string()];
        for handle in handles {
            created.extend(handle.join().unwrap());
        }
        let manifest = read_manifest(&dir, session).expect("manifest 应始终是合法 JSON");
        assert!(
            created.iter().all(|name| manifest.files.contains(name)),
            "并发登记不能丢失：missing={}",
            created
                .iter()
                .filter(|name| !manifest.files.contains(name))
                .count()
        );
        assert!(now_millis().saturating_sub(manifest.updated_at as u128) < TEMP_SESSION_STALE_MS);

        // 活跃会话（含后台）心跳续约后，另一个会话 sweep 不删除其图片
        let other = "heartbeatother";
        let sweep = cleanup_temp_files(&data_path, other, None, TempCleanupMode::Sweep).unwrap();
        assert_eq!(sweep.removed, 0);
        assert!(first.exists());

        let report =
            cleanup_temp_files(&data_path, session, None, TempCleanupMode::Session).unwrap();
        assert_eq!(report.removed, created.len());
        assert_eq!(report.failed, 0);
        assert!(
            !dir.join(marker_name(session)).exists(),
            "清空会话后移除 manifest"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn temp_dead_session_manifest_files_are_swept_but_active_ones_survive() {
        let base = std::env::temp_dir().join(format!(
            "ocr-tmp-dead-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let data_path = base.join("data");
        let dead = "deadsession99";
        let active = "activesess88";
        let dir = temp_dir(&data_path);
        let dead_file = new_temp_png_path(&data_path, dead).unwrap();
        std::fs::write(&dead_file, b"dead").unwrap();
        let active_file = new_temp_png_path(&data_path, active).unwrap();
        std::fs::write(&active_file, b"active").unwrap();

        // 模拟 dead 会话异常退出：manifest 仍在、更新时间为过去
        let stale = json!({
            "version": 1,
            "session": dead,
            "updatedAt": now_millis().saturating_sub(TEMP_SESSION_STALE_MS + 1000) as u64,
            "files": [dead_file.file_name().unwrap().to_string_lossy().to_string()],
        });
        std::fs::write(dir.join(marker_name(dead)), stale.to_string()).unwrap();

        let sweep =
            cleanup_temp_files(&data_path, "sweeper0001", None, TempCleanupMode::Sweep).unwrap();
        assert_eq!(sweep.removed, 1);
        assert!(!dead_file.exists(), "失联会话的登记文件应被清理");
        assert!(
            !dir.join(marker_name(dead)).exists(),
            "失联会话 manifest 应被清理"
        );
        assert!(active_file.exists(), "仍有心跳的活跃会话文件必须保留");
        assert!(dir.join(marker_name(active)).exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn error_response_has_readable_fields() {
        let value = error_response(&with_hint(
            err(ERR_ENGINE_MISSING, "OCR 引擎不可用"),
            "请重新安装",
        ));
        assert_eq!(value["ok"], json!(false));
        assert_eq!(value["code"], json!("ENGINE_MISSING"));
        assert_eq!(value["message"], json!("OCR 引擎不可用"));
        assert_eq!(value["hint"], json!("请重新安装"));
    }
}
