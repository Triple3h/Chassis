//! Windows 后端：WinRT `Windows.Media.Ocr` + Win32 剪贴板读取（PNG / CF_DIB）。
//!
//! - OCR 语言来自系统已安装的 OCR 语言包（`OcrEngine::AvailableRecognizerLanguages`）；
//! - WinRT 异步用 `IAsyncOperation::get()` 阻塞等待，外层由 UI `exec.run` 超时兜底；
//! - WinRT OCR 不提供置信度，`lines[].confidence` 省略；
//! - 剪贴板按 PNG → CF_DIBV5 → CF_DIB 顺序逐级降级解码（任一格式损坏都会继续尝试下一种），结果落 `dataPath/tmp`。

use std::cell::Cell;
use std::io::Cursor;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::mixed::{combine, Row, Word};
use serde_json::{Map, Value};
use windows::core::{w, HSTRING};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

use crate::{
    choose_language, decode_clipboard_image_candidates, err, make_language_option, with_hint,
    BackendOcr, BackendStatus, BoundingBox, ClipboardGrab, LanguageOption, OcrError, RawLine,
    ScreenPermission, ENGINE_WINRT, ERR_BITMAP_FAILED, ERR_CLIPBOARD_NO_IMAGE,
    ERR_CLIPBOARD_UNCHANGED, ERR_ENGINE_MISSING, ERR_INVALID_IMAGE, ERR_LANGUAGE_MISSING,
    ERR_OCR_FAILED, ERR_TEMP_FAILED,
};

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const OCR_MIN_DIM: u32 = 40;
const MAX_CLIPBOARD_BYTES: usize = 64 * 1024 * 1024;

thread_local! {
    static COM_READY: Cell<bool> = const { Cell::new(false) };
}

fn init_com() {
    COM_READY.with(|ready| {
        if !ready.get() {
            unsafe {
                // 已初始化过会返回 RPC_E_CHANGED_MODE / S_FALSE，忽略即可
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            ready.set(true);
        }
    });
}

fn language_list() -> Result<Vec<LanguageOption>, OcrError> {
    init_com();
    let languages = OcrEngine::AvailableRecognizerLanguages().map_err(|error| {
        with_hint(
            err(
                ERR_ENGINE_MISSING,
                format!("无法读取 Windows OCR 语言列表：{error}"),
            ),
            "请确认系统为 Windows 10 1809 及以上，且 Windows OCR 组件可用。",
        )
    })?;
    let mut out: Vec<LanguageOption> = Vec::new();
    for language in &languages {
        let Ok(tag) = language.LanguageTag() else {
            continue;
        };
        let tag = tag.to_string();
        let tag = tag.trim();
        if tag.is_empty() || out.iter().any(|item| item.tag.eq_ignore_ascii_case(tag)) {
            continue;
        }
        let name = language.DisplayName().ok().map(|value| value.to_string());
        out.push(make_language_option(tag, name));
    }
    Ok(out)
}

pub fn status() -> BackendStatus {
    match language_list() {
        Ok(languages) => {
            let error = if languages.is_empty() {
                Some(with_hint(
                    err(ERR_LANGUAGE_MISSING, "系统没有安装任何 OCR 识别语言"),
                    "到「设置 → 时间和语言 → 语言和区域 → 语言选项 → 可选功能」安装对应语言的「光学字符识别 (OCR)」，例如中文(简体)。",
                ))
            } else {
                None
            };
            BackendStatus {
                engine: ENGINE_WINRT.to_string(),
                available: error.is_none(),
                languages,
                screen_permission: ScreenPermission {
                    supported: false,
                    granted: None,
                    hint: None,
                },
                error,
            }
        }
        Err(error) => BackendStatus {
            engine: ENGINE_WINRT.to_string(),
            available: false,
            languages: Vec::new(),
            screen_permission: ScreenPermission {
                supported: false,
                granted: None,
                hint: None,
            },
            error: Some(error),
        },
    }
}

/// 让图片适配 WinRT OCR 的尺寸限制：长边不超过 `max_dim`、短边不小于 40px（保持比例）。
fn fit_for_ocr(width: u32, height: u32, max_dim: u32) -> Result<(u32, u32), OcrError> {
    if width == 0 || height == 0 {
        return Err(err(ERR_INVALID_IMAGE, "图片尺寸无效"));
    }
    let max_dim = max_dim.max(OCR_MIN_DIM);
    let long = width.max(height);
    let short = width.min(height);
    if long <= max_dim && short >= OCR_MIN_DIM {
        return Ok((width, height));
    }
    let scale = if long > max_dim {
        max_dim as f64 / long as f64
    } else {
        OCR_MIN_DIM as f64 / short as f64
    };
    let new_width = ((width as f64 * scale).round() as u32).clamp(1, max_dim);
    let new_height = ((height as f64 * scale).round() as u32).clamp(1, max_dim);
    if new_width < OCR_MIN_DIM || new_height < OCR_MIN_DIM {
        return Err(err(
            ERR_INVALID_IMAGE,
            "图片尺寸过小或长宽比例过于极端，无法进行文字识别",
        ));
    }
    Ok((new_width, new_height))
}

/// 转成 WinRT OCR 需要的 BGRA8（预乘 alpha）。
fn to_bgra_premultiplied(source: &image::DynamicImage, width: u32, height: u32) -> Vec<u8> {
    let resized = (source.width() != width || source.height() != height)
        .then(|| source.resize_exact(width, height, image::imageops::FilterType::Lanczos3));
    let image = resized.as_ref().unwrap_or(source);
    // 只做一次像素缓冲分配：to_rgba8 得到 RGBA，再原地重排为预乘 BGRA（省掉一份完整拷贝）
    let mut raw = image.to_rgba8().into_raw();
    for pixel in raw.chunks_exact_mut(4) {
        let r = pixel[0] as u32;
        let g = pixel[1] as u32;
        let b = pixel[2] as u32;
        let a = pixel[3] as u32;
        pixel[0] = ((b * a + 127) / 255) as u8;
        pixel[1] = ((g * a + 127) / 255) as u8;
        pixel[2] = ((r * a + 127) / 255) as u8;
    }
    raw
}

fn create_engine(tag: &str) -> Result<OcrEngine, OcrError> {
    let language = Language::CreateLanguage(&HSTRING::from(tag)).map_err(|error| {
        with_hint(
            err(
                ERR_LANGUAGE_MISSING,
                format!("无法创建 Windows OCR 语言对象：{error}"),
            ),
            "请检查该语言的「光学字符识别 (OCR)」可选功能是否已完整安装。",
        )
    })?;
    OcrEngine::TryCreateFromLanguage(&language).map_err(|error| {
        with_hint(
            err(ERR_LANGUAGE_MISSING, format!("无法创建 Windows OCR 引擎（{tag}）：{error}")),
            "请到「设置 → 时间和语言 → 语言和区域 → 语言选项 → 可选功能」确认已安装该语言的「光学字符识别 (OCR)」，必要时移除后重新添加。",
        )
    })
}

/// 通过水平投影估计字高，只增强背景接近纯色的小字截图。
fn enhance_small_text(source: &image::DynamicImage, max_dim: u32) -> Option<image::DynamicImage> {
    let (w, h) = (source.width(), source.height());
    if w.max(h) >= max_dim || u64::from(w) * u64::from(h) > 4_000_000 {
        return None;
    }
    let mut gray = source.to_luma8();
    let mut tones = [0usize; 256];
    for &v in gray.as_raw() {
        tones[v as usize] += 1
    }
    let (bg, &count) = tones.iter().enumerate().max_by_key(|(_, n)| *n)?;
    if count < gray.len() / 3 || (65..190).contains(&bg) {
        return None;
    }
    let dark = bg < 65;
    let mut heights = Vec::new();
    let mut run = 0;
    for row in gray.rows() {
        if row.filter(|p| (p[0] as usize).abs_diff(bg) > 28).count() >= (w as usize / 200).max(2) {
            run += 1;
        } else {
            if run >= 4 {
                heights.push(run);
            }
            run = 0;
        }
    }
    if run >= 4 {
        heights.push(run);
    }
    if heights.is_empty() {
        return None;
    }
    heights.sort_unstable();
    let height = heights[heights.len() / 2];
    if height >= 27 {
        return None;
    }
    let factor = (30.0 / height as f64)
        .min(4.0)
        .min(max_dim as f64 / w.max(h) as f64)
        .min((5_000_000.0 / (w as f64 * h as f64)).sqrt());
    if factor < 1.2 {
        return None;
    }
    // 浅色链接取相对背景反差最大的通道，暗底反相。
    use image::GenericImageView;
    for (x, y, pixel) in gray.enumerate_pixels_mut() {
        let [r, g, b, a] = source.get_pixel(x, y).0;
        let v = if dark {
            r.max(g).max(b)
        } else {
            r.min(g).min(b)
        };
        let diff = if dark {
            v.saturating_sub(bg as u8)
        } else {
            (bg as u8).saturating_sub(v)
        };
        pixel[0] = 255
            - ((diff as u32 * a as u32) / bg.abs_diff(if dark { 255 } else { 0 }) as u32).min(255)
                as u8;
    }
    let gray = if height < 10 {
        image::imageops::unsharpen(&gray, 0.8, 4)
    } else {
        gray
    };
    Some(image::DynamicImage::ImageLuma8(image::imageops::resize(
        &gray,
        (w as f64 * factor).round() as u32,
        (h as f64 * factor).round() as u32,
        image::imageops::FilterType::Lanczos3,
    )))
}

fn run_ocr(
    engine: &OcrEngine,
    image: &image::DynamicImage,
    width: u32,
    height: u32,
) -> Result<Vec<Row>, OcrError> {
    let bgra = to_bgra_premultiplied(image, width, height);
    let writer = DataWriter::new()
        .map_err(|error| err(ERR_BITMAP_FAILED, format!("创建位图缓冲区失败：{error}")))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|error| err(ERR_BITMAP_FAILED, format!("写入位图缓冲区失败：{error}")))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|error| err(ERR_BITMAP_FAILED, format!("读取位图缓冲区失败：{error}")))?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|error| {
        err(
            ERR_BITMAP_FAILED,
            format!("转换 SoftwareBitmap 失败：{error}"),
        )
    })?;

    let operation = engine
        .RecognizeAsync(&bitmap)
        .map_err(|error| err(ERR_OCR_FAILED, format!("调用 WinRT OCR 失败：{error}")))?;
    let result = operation
        .get()
        .map_err(|error| err(ERR_OCR_FAILED, format!("WinRT OCR 识别失败：{error}")))?;
    let lines = result
        .Lines()
        .map_err(|error| err(ERR_OCR_FAILED, format!("读取 WinRT OCR 结果失败：{error}")))?;
    let mut out = Vec::new();
    for line in &lines {
        let mut tokens = Vec::new();
        let text = line
            .Text()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let mut bounding_box: Option<BoundingBox> = None;
        if let Ok(words) = line.Words() {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            let mut any = false;
            for word in &words {
                if let Ok(rect) = word.BoundingRect() {
                    if let Ok(value) = word.Text() {
                        tokens.push(Word {
                            text: value.to_string(),
                            left: rect.X,
                            right: rect.X + rect.Width,
                            height: rect.Height,
                        });
                    }
                    min_x = min_x.min(rect.X);
                    min_y = min_y.min(rect.Y);
                    max_x = max_x.max(rect.X + rect.Width);
                    max_y = max_y.max(rect.Y + rect.Height);
                    any = true;
                }
            }
            if any && width > 0 && height > 0 {
                let w = width as f64;
                let h = height as f64;
                bounding_box = Some(BoundingBox {
                    x: (min_x.max(0.0) as f64 / w).clamp(0.0, 1.0),
                    y: (min_y.max(0.0) as f64 / h).clamp(0.0, 1.0),
                    width: ((max_x - min_x).max(0.0) as f64 / w).clamp(0.0, 1.0),
                    height: ((max_y - min_y).max(0.0) as f64 / h).clamp(0.0, 1.0),
                });
            }
        }
        // WinRT 的词数据缺失时保留原始行，避免用不完整的单词重建内容。
        if !tokens
            .iter()
            .flat_map(|t| t.text.chars())
            .filter(|c| !c.is_whitespace())
            .eq(text.chars().filter(|c| !c.is_whitespace()))
        {
            tokens.clear();
        }
        out.push(Row {
            line: RawLine::new(text, None, bounding_box),
            words: tokens,
        });
    }
    let _ = bitmap.Close();
    Ok(out)
}

pub fn recognize(
    path: &Path,
    image: &image::DynamicImage,
    language: Option<&str>,
) -> Result<BackendOcr, OcrError> {
    let _ = path;
    let status = status();
    if let Some(error) = &status.error {
        return Err(error.clone());
    }
    let choice = choose_language(&status.languages, language)?;
    init_com();
    let engine = create_engine(&choice.primary)?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let enhanced = enhance_small_text(image, max_dim);
    let input = enhanced.as_ref().unwrap_or(image);
    let (width, height) = fit_for_ocr(input.width(), input.height(), max_dim)?;
    let primary = run_ocr(&engine, input, width, height)?;
    let raw = primary
        .iter()
        .map(|r| r.line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let mut tags = vec![choice.primary.clone()];
    let english = choice
        .tags
        .iter()
        .find(|tag| *tag != &choice.primary && crate::normalize_language_tag(tag) == "en")
        .and_then(|tag| {
            let rows = run_ocr(&create_engine(tag).ok()?, input, width, height).ok()?;
            tags.push(tag.clone());
            Some(rows)
        })
        .unwrap_or_default();
    let lines = if crate::normalize_language_tag(&choice.primary).starts_with("zh") {
        combine(primary, &english)
    } else {
        primary.into_iter().map(|r| r.line).collect()
    };

    let engine_language = engine
        .RecognizerLanguage()
        .ok()
        .and_then(|value| value.LanguageTag().ok())
        .map(|value| value.to_string())
        .unwrap_or_else(|| choice.primary.clone());
    let canonical = crate::join_canonical_languages(&tags);
    let mut metadata = Map::new();
    metadata.insert("recognitionLanguages".into(), serde_json::json!(tags));
    if serde_json::to_vec(&raw).is_ok_and(|bytes| bytes.len() <= 65536) {
        metadata.insert("rawText".into(), Value::String(raw));
    }
    metadata.insert("engineLanguage".into(), Value::String(engine_language));
    metadata.insert("fallback".into(), Value::Bool(choice.fallback));
    metadata.insert("ocrWidth".into(), Value::from(width));
    metadata.insert("ocrHeight".into(), Value::from(height));
    Ok(BackendOcr {
        engine: ENGINE_WINRT.to_string(),
        language: (!canonical.is_empty()).then_some(canonical),
        lines,
        metadata,
    })
}

// ── 剪贴板 ───────────────────────────────────────────────────────────

pub fn clipboard_token() -> Result<u64, OcrError> {
    Ok(unsafe { GetClipboardSequenceNumber() } as u64)
}

fn clipboard_no_image() -> OcrError {
    with_hint(
        err(ERR_CLIPBOARD_NO_IMAGE, "剪贴板里没有图片"),
        "请先截图或复制一张图片，再点击「读取剪贴板图片」。",
    )
}

fn clipboard_unchanged() -> OcrError {
    with_hint(
        err(
            ERR_CLIPBOARD_UNCHANGED,
            "剪贴板没有新的变化，可能已取消截图",
        ),
        "未检测到新截图：可重新点击「截图识字」，或改用「选择图片 / 读取剪贴板图片」。",
    )
}

fn open_clipboard() -> Result<(), OcrError> {
    for _ in 0..8 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(with_hint(
        err(ERR_CLIPBOARD_NO_IMAGE, "剪贴板正被其它程序占用"),
        "请稍后重试，或改用「选择图片」识别。",
    ))
}

unsafe fn clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    if format == 0 || IsClipboardFormatAvailable(format).is_err() {
        return None;
    }
    let handle = GetClipboardData(format).ok()?;
    let global = HGLOBAL(handle.0);
    let ptr = GlobalLock(global);
    if ptr.is_null() {
        return None;
    }
    let size = GlobalSize(global);
    if size == 0 || size > MAX_CLIPBOARD_BYTES {
        let _ = GlobalUnlock(global);
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
    let _ = GlobalUnlock(global);
    Some(bytes)
}

#[derive(Default)]
struct ClipboardCandidates {
    png: Option<Vec<u8>>,
    dibv5: Option<Vec<u8>>,
    dib: Option<Vec<u8>>,
}

impl ClipboardCandidates {
    fn is_empty(&self) -> bool {
        self.png.is_none() && self.dibv5.is_none() && self.dib.is_none()
    }
}

/// 一次性在剪贴板打开期间抓取所有可用候选格式，关闭后再逐个尝试解码。
/// 不能只看「某格式存在」就返回：内容可能损坏，必须在解码层逐级降级。
fn read_clipboard_raw() -> Result<ClipboardCandidates, OcrError> {
    open_clipboard()?;
    let raw = unsafe {
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        ClipboardCandidates {
            png: clipboard_bytes(png_format),
            dibv5: clipboard_bytes(CF_DIBV5),
            dib: clipboard_bytes(CF_DIB),
        }
    };
    unsafe {
        let _ = CloseClipboard();
    }
    Ok(raw)
}

fn read_clipboard_png() -> Result<Option<Vec<u8>>, OcrError> {
    let raw = read_clipboard_raw()?;
    if raw.is_empty() {
        return Ok(None);
    }
    let image = decode_clipboard_image_candidates(
        raw.png.as_deref(),
        raw.dibv5.as_deref(),
        raw.dib.as_deref(),
    )?;
    let Some(image) = image else { return Ok(None) };
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|error| err(ERR_BITMAP_FAILED, format!("剪贴板图片转 PNG 失败：{error}")))?;
    Ok(Some(png))
}

/// 读取剪贴板图片并写入 `out`（PNG）。
///
/// - `since = Some(token)`：等待剪贴板序号变化且出现图片，最长 `wait_ms`（上限 5000ms）；序号未变返回 `CLIPBOARD_UNCHANGED`。
/// - `since = None`：立即读取，无图返回 `CLIPBOARD_NO_IMAGE`。
pub fn grab_clipboard_image(
    out: &Path,
    since: Option<u64>,
    wait_ms: u64,
) -> Result<ClipboardGrab, OcrError> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| err(ERR_TEMP_FAILED, format!("创建临时目录失败：{error}")))?;
    }
    let deadline = Instant::now() + Duration::from_millis(wait_ms.min(5_000));
    let mut last_error: Option<OcrError> = None;
    loop {
        let token = clipboard_token()?;
        let changed = since.map_or(true, |previous| token != previous);
        if changed {
            match read_clipboard_png() {
                Ok(Some(png)) => {
                    std::fs::write(out, &png).map_err(|error| {
                        err(ERR_TEMP_FAILED, format!("保存临时图片失败：{error}"))
                    })?;
                    return Ok(ClipboardGrab {
                        token,
                        bytes: png.len() as u64,
                    });
                }
                Ok(None) => {
                    if since.is_none() {
                        return Err(clipboard_no_image());
                    }
                }
                Err(error) => {
                    if since.is_none() {
                        return Err(error);
                    }
                    last_error = Some(error);
                }
            }
        }
        if Instant::now() >= deadline {
            if since.is_some_and(|previous| token == previous) {
                return Err(clipboard_unchanged());
            }
            return Err(last_error.unwrap_or_else(clipboard_no_image));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enhance_small_colored_text_but_not_large_text() {
        let sample = |height: u32| {
            let mut gray = image::RgbImage::from_pixel(320, 60, image::Rgb([255, 255, 255]));
            for y in 4..4 + height {
                for x in 30..70 {
                    gray.put_pixel(x, y, image::Rgb([75, 150, 255]));
                }
            }
            image::DynamicImage::ImageRgb8(gray)
        };
        let enlarged = enhance_small_text(&sample(10), 1000).unwrap();
        assert_eq!((enlarged.width(), enlarged.height()), (960, 180));
        assert!(enhance_small_text(&sample(32), 1000).is_none());
        assert!(enhance_small_text(&sample(10), 320).is_none());
    }

    #[test]
    fn fit_for_ocr_scales_large_and_small_images() {
        assert_eq!(fit_for_ocr(800, 600, 2600).unwrap(), (800, 600));
        let (w, h) = fit_for_ocr(5200, 2600, 2600).unwrap();
        assert_eq!((w, h), (2600, 1300));
        let (w, h) = fit_for_ocr(20, 10, 2600).unwrap();
        assert_eq!((w, h), (80, 40));
        assert!(w >= OCR_MIN_DIM && h >= OCR_MIN_DIM);
    }

    #[test]
    fn fit_for_ocr_rejects_extreme_aspect() {
        let error = fit_for_ocr(20, 20000, 2600).unwrap_err();
        assert_eq!(error.code, ERR_INVALID_IMAGE);
        assert_eq!(
            fit_for_ocr(0, 10, 2600).unwrap_err().code,
            ERR_INVALID_IMAGE
        );
    }
}
