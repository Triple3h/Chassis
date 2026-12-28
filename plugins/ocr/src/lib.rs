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

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub mod image_input;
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
/// 生成的临时图最长保留 24 小时，最多保留 32 张。
pub const TEMP_TTL_MS: u128 = 24 * 60 * 60 * 1000;
pub const MAX_TEMP_FILES: usize = 32;
pub const TEMP_PREFIX: &str = "ocr-";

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

// ── 临时文件（只写 dataPath/tmp）───────────────────────────────────

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn temp_dir(data_path: &Path) -> PathBuf {
    data_path.join("tmp")
}

pub fn is_temp_png_name(name: &str) -> bool {
    name.strip_prefix(TEMP_PREFIX)
        .and_then(|rest| rest.strip_suffix(".png"))
        .is_some_and(|stem| {
            stem.len() >= 5 && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// 生成 `dataPath/tmp/ocr-<millis>-<pid>-<seq>.png` 并确保目录存在（绝不写其它目录）。
pub fn new_temp_png_path(data_path: &Path) -> Result<PathBuf, OcrError> {
    if data_path.as_os_str().is_empty() {
        return Err(err(ERR_TEMP_FAILED, "缺少插件数据目录，无法保存临时图片"));
    }
    let dir = temp_dir(data_path);
    std::fs::create_dir_all(&dir)
        .map_err(|e| err(ERR_TEMP_FAILED, format!("创建临时目录失败：{e}")))?;
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        "{TEMP_PREFIX}{}-{}-{seq}.png",
        now_millis(),
        std::process::id()
    );
    Ok(dir.join(name))
}

/// 清理临时图：`all = true` 删除全部 `ocr-*.png`（保留 `keep`）；否则删除超过 24 小时或超出最近 32 张的旧图。
pub fn cleanup_temp_files(
    data_path: &Path,
    all: bool,
    keep: Option<&Path>,
) -> Result<usize, OcrError> {
    let dir = temp_dir(data_path);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(err(ERR_TEMP_FAILED, format!("读取临时目录失败：{error}"))),
    };
    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_temp_png_name(&name) {
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(UNIX_EPOCH);
        files.push((path, modified));
    }
    // 新 → 旧；保留最近的 MAX_TEMP_FILES 张
    files.sort_by(|a, b| b.1.cmp(&a.1));
    let mut removed = 0usize;
    let mut kept = 0usize;
    for (path, modified) in files {
        let is_keep = keep.is_some_and(|keep| keep == path);
        let fresh = now
            .duration_since(modified)
            .map(|age| age.as_millis() < TEMP_TTL_MS)
            .unwrap_or(true);
        let should_remove = if is_keep {
            false
        } else if all {
            true
        } else {
            !fresh || kept >= MAX_TEMP_FILES
        };
        if should_remove {
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        } else {
            kept += 1;
        }
    }
    Ok(removed)
}

// ── Windows DIB → BMP 文件头（纯函数，可跨平台单测）────────────────

/// 剪贴板 `CF_DIB(V5)` 没有 14 字节 BMP 文件头；补上后交给 `image` 解码。
/// 关键在 `bfOffBits`：调色板 / `BI_BITFIELDS` 掩码都要算进去，否则颜色错位。
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let le32 = |range: std::ops::Range<usize>| -> Option<u32> {
        Some(u32::from_le_bytes(dib.get(range)?.try_into().ok()?))
    };
    let header_size = le32(0..4)? as usize;
    if header_size < 40 || header_size > dib.len() {
        return None;
    }
    let bit_count = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = le32(16..20)?;
    let clr_used = le32(32..36)?;
    let palette = if clr_used > 0 {
        clr_used as usize * 4
    } else if bit_count <= 8 {
        (1usize << bit_count) * 4
    } else {
        0
    };
    let masks = if compression == 3 && (bit_count == 16 || bit_count == 32) {
        12
    } else {
        0
    };
    let offset = 14usize
        .checked_add(header_size)?
        .checked_add(palette)?
        .checked_add(masks)?;
    let total = 14usize.checked_add(dib.len())?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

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
        assert!(is_temp_png_name("ocr-123-4-0.png"));
        assert!(!is_temp_png_name("ocr-.png"));
        assert!(!is_temp_png_name("other.png"));
        assert!(!is_temp_png_name("ocr-1.png"));
        assert!(!is_temp_png_name("../ocr-1.png"));
        assert!(!is_temp_png_name("ocr-1.jpg"));
    }

    #[test]
    fn dib_to_bmp_builds_valid_header() {
        // 最小 40 字节 BITMAPINFOHEADER：宽 1、高 1、24 位、BI_RGB
        let mut dib = vec![0u8; 44];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&1i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        let bmp = dib_to_bmp(&dib).unwrap();
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(
            u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
            bmp.len()
        );
        assert_eq!(
            u32::from_le_bytes(bmp[10..14].try_into().unwrap()) as usize,
            54
        );
        assert!(dib_to_bmp(&dib[..20]).is_none());
    }

    #[test]
    fn temp_cleanup_only_removes_own_png_files() {
        let base = std::env::temp_dir().join(format!(
            "ocr-tmp-clean-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let data_path = base.join("data");
        let dir = temp_dir(&data_path);
        std::fs::create_dir_all(&dir).unwrap();
        let keep = dir.join("ocr-1000-1-0.png");
        let stale = dir.join("ocr-1000-1-1.png");
        let foreign = dir.join("notes.txt");
        std::fs::write(&keep, b"a").unwrap();
        std::fs::write(&stale, b"b").unwrap();
        std::fs::write(&foreign, b"c").unwrap();

        // 保留指定文件时只删其它 ocr-*.png，不碰无关文件
        let removed = cleanup_temp_files(&data_path, true, Some(&keep)).unwrap();
        assert_eq!(removed, 1);
        assert!(keep.exists());
        assert!(!stale.exists());
        assert!(foreign.exists());

        // 不保留时删掉剩余临时图
        assert_eq!(cleanup_temp_files(&data_path, true, None).unwrap(), 1);
        assert!(!keep.exists());
        assert!(foreign.exists());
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
