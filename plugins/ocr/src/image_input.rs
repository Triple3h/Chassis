//! 图片输入校验、解码与预览缩略图（跨平台，不依赖任何 OCR 引擎）。
//!
//! 安全口径：
//! - 只接受普通文件，路径必须为绝对路径（UI 只传 `dialog.pick` 的返回值或 `dataPath/tmp` 临时图）；
//! - 单文件 ≤ 20MB，先看文件头与尺寸再解码，避免压缩炸弹；
//! - 支持 PNG / JPEG / BMP / WebP / GIF（首帧）；HEIC / SVG / PDF 等给明确 `UNSUPPORTED_FORMAT`；
//! - 预览只生成小尺寸 JPEG data URL（≤ `MAX_PREVIEW_CHARS`），绝不把原图 base64 回传。

use std::io::Cursor;
use std::path::Path;

use base64::Engine as _;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageFormat, ImageReader};

use crate::{
    err, OcrError, ERR_BAD_ARGS, ERR_FILE_NOT_FOUND, ERR_FILE_TOO_LARGE, ERR_INVALID_IMAGE,
    ERR_UNSUPPORTED_FORMAT, MAX_INPUT_BYTES, MAX_PREVIEW_CHARS, PREVIEW_JPEG_QUALITY,
    PREVIEW_MAX_EDGE,
};

/// 解码上限：6000 万像素（20MB 压缩图也足以覆盖常见截图/扫描件，同时挡住异常解压炸弹）。
const MAX_PIXELS: u64 = 60_000_000;

#[derive(Debug, Clone)]
pub struct LoadedImage {
    /// 原始文件/PNG 字节数（不是解码后的像素大小）。
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub image: DynamicImage,
    /// 小尺寸 JPEG data URL；极端情况下可能为 `None`（UI 正常降级为无预览）。
    pub preview: Option<String>,
}

fn allowed_format(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Bmp
            | ImageFormat::WebP
            | ImageFormat::Gif
    )
}

fn format_label(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Bmp => "BMP",
        ImageFormat::WebP => "WebP",
        ImageFormat::Gif => "GIF",
        _ => "未知格式",
    }
}

/// 从已读取的字节解码图片并生成预览（纯内存，便于单测）。
pub fn load_image_bytes(bytes: &[u8]) -> Result<LoadedImage, OcrError> {
    if bytes.is_empty() {
        return Err(err(ERR_INVALID_IMAGE, "图片内容为空"));
    }
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(err(
            ERR_FILE_TOO_LARGE,
            "图片超过 20MB 上限，请压缩或裁剪后再试",
        ));
    }
    let format = image::guess_format(bytes).map_err(|_| {
        err(
            ERR_UNSUPPORTED_FORMAT,
            "无法识别图片格式，仅支持 PNG / JPEG / BMP / WebP / GIF",
        )
    })?;
    if !allowed_format(format) {
        return Err(err(
            ERR_UNSUPPORTED_FORMAT,
            format!(
                "暂不支持 {} 格式，仅支持 PNG / JPEG / BMP / WebP / GIF",
                format_label(format)
            ),
        ));
    }
    let reader = ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|e| err(ERR_INVALID_IMAGE, format!("图片文件头损坏或无法读取：{e}")))?;
    if width == 0 || height == 0 {
        return Err(err(ERR_INVALID_IMAGE, "图片尺寸无效"));
    }
    if (width as u64).saturating_mul(height as u64) > MAX_PIXELS {
        return Err(err(
            ERR_INVALID_IMAGE,
            "图片像素尺寸过大（超过 6000 万像素），请缩小后再试",
        ));
    }
    let image = image::load_from_memory_with_format(bytes, format).map_err(|e| {
        err(
            ERR_INVALID_IMAGE,
            format!("图片解码失败，文件可能已损坏：{e}"),
        )
    })?;
    let preview = make_preview(&image);
    Ok(LoadedImage {
        bytes: bytes.len() as u64,
        width,
        height,
        format,
        image,
        preview,
    })
}

/// 读取用户选择/剪贴板落盘的本地图片；只认绝对路径、普通文件。
pub fn load_image_file(path: &Path) -> Result<LoadedImage, OcrError> {
    if path.as_os_str().is_empty() {
        return Err(err(ERR_BAD_ARGS, "缺少图片路径"));
    }
    if !path.is_absolute() {
        return Err(err(ERR_BAD_ARGS, "图片路径必须是绝对路径"));
    }
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(err(
                ERR_FILE_NOT_FOUND,
                "找不到所选图片（可能已被移动或删除）",
            ));
        }
        Err(error) => {
            return Err(err(
                ERR_FILE_NOT_FOUND,
                format!("无法读取图片信息：{error}"),
            ))
        }
    };
    if !meta.is_file() {
        return Err(err(ERR_FILE_NOT_FOUND, "所选路径不是图片文件"));
    }
    if meta.len() == 0 {
        return Err(err(ERR_INVALID_IMAGE, "图片文件为空"));
    }
    if meta.len() > MAX_INPUT_BYTES {
        return Err(err(
            ERR_FILE_TOO_LARGE,
            "图片超过 20MB 上限，请压缩或裁剪后再试",
        ));
    }
    let bytes =
        std::fs::read(path).map_err(|e| err(ERR_FILE_NOT_FOUND, format!("读取图片失败：{e}")))?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(err(
            ERR_FILE_TOO_LARGE,
            "图片超过 20MB 上限，请压缩或裁剪后再试",
        ));
    }
    load_image_bytes(&bytes)
}

/// 剪贴板 PNG 解码：先查尺寸/像素上限再解码，避免损坏文件或解压炸弹。
pub fn decode_png_image(bytes: &[u8]) -> Result<DynamicImage, OcrError> {
    if bytes.is_empty() {
        return Err(err(ERR_INVALID_IMAGE, "PNG 内容为空"));
    }
    let reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|e| err(ERR_INVALID_IMAGE, format!("PNG 文件头损坏或无法读取：{e}")))?;
    if width == 0 || height == 0 {
        return Err(err(ERR_INVALID_IMAGE, "PNG 尺寸无效"));
    }
    if (width as u64).saturating_mul(height as u64) > MAX_PIXELS {
        return Err(err(ERR_INVALID_IMAGE, "PNG 像素尺寸过大"));
    }
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map_err(|e| err(ERR_INVALID_IMAGE, format!("PNG 解码失败：{e}")))
}

fn encode_preview(image: &DynamicImage, edge: u32, quality: u8) -> Option<String> {
    let thumb = image.thumbnail(edge, edge);
    let rgb = thumb.to_rgb8();
    let mut buffer = Vec::new();
    let mut cursor = Cursor::new(&mut buffer);
    let mut encoder = JpegEncoder::new_with_quality(&mut cursor, quality);
    encoder.encode_image(&rgb).ok()?;
    drop(encoder);
    Some(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(buffer)
    ))
}

fn make_preview(image: &DynamicImage) -> Option<String> {
    for (edge, quality) in [
        (PREVIEW_MAX_EDGE, PREVIEW_JPEG_QUALITY),
        (480, 72),
        (320, 65),
    ] {
        if let Some(preview) = encode_preview(image, edge, quality) {
            if preview.chars().count() <= MAX_PREVIEW_CHARS {
                return Some(preview);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(width, height, |x, y| {
            Rgba([(x * 40) as u8, (y * 60) as u8, 200, 255])
        });
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn load_png_bytes_generates_preview() {
        let bytes = sample_png(800, 600);
        let loaded = load_image_bytes(&bytes).unwrap();
        assert_eq!((loaded.width, loaded.height), (800, 600));
        assert_eq!(loaded.format, ImageFormat::Png);
        assert_eq!(loaded.bytes, bytes.len() as u64);
        let preview = loaded.preview.unwrap();
        assert!(preview.starts_with("data:image/jpeg;base64,"));
        assert!(preview.chars().count() <= MAX_PREVIEW_CHARS);
    }

    #[test]
    fn rejects_empty_and_unknown_bytes() {
        assert_eq!(load_image_bytes(&[]).unwrap_err().code, ERR_INVALID_IMAGE);
        assert_eq!(
            load_image_bytes(b"not an image at all").unwrap_err().code,
            ERR_UNSUPPORTED_FORMAT
        );
        assert_eq!(
            load_image_bytes(b"%PDF-1.7 fake pdf").unwrap_err().code,
            ERR_UNSUPPORTED_FORMAT
        );
    }

    #[test]
    fn rejects_relative_or_missing_file() {
        assert_eq!(
            load_image_file(Path::new("relative.png")).unwrap_err().code,
            ERR_BAD_ARGS
        );
        let missing = std::env::temp_dir().join(format!("ocr-missing-{}.png", std::process::id()));
        assert_eq!(
            load_image_file(&missing).unwrap_err().code,
            ERR_FILE_NOT_FOUND
        );
    }

    #[test]
    fn rejects_file_over_size_limit() {
        let dir = std::env::temp_dir().join(format!("ocr-size-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.png");
        // 建一个稀疏大文件：metadata 先被大小上限拦下，不需要真的分配 20MB 内存
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_INPUT_BYTES + 1).unwrap();
        drop(file);
        assert_eq!(load_image_file(&path).unwrap_err().code, ERR_FILE_TOO_LARGE);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
