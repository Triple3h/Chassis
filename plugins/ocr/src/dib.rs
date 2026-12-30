//! Windows 剪贴板 DIB（设备无关位图）解析与解码。
//!
//! 剪贴板里的 `CF_DIB` / `CF_DIBV5` 没有 14 字节 BMP 文件头，且位图头有五种版本：
//!
//! | 头长度 | 类型 | 颜色掩码位置 |
//! |---|---|---|
//! | 40 | BITMAPINFOHEADER | `BI_BITFIELDS`(3) / `BI_ALPHABITFIELDS`(6) 时在头后外置 |
//! | 52 | BITMAPV2INFOHEADER | 头内嵌 RGB 掩码 |
//! | 56 | BITMAPV3INFOHEADER | 头内嵌 RGBA 掩码 |
//! | 108 | BITMAPV4HEADER | 头内嵌 |
//! | 124 | BITMAPV5HEADER | 头内嵌 |
//!
//! 旧实现不看头版本，只要 `compression == 3` 就再加 12 字节掩码偏移，导致内嵌掩码的
//! DIBV5 像素起点被推后 12 字节而解码失败。这里先统一解析出精确布局（含溢出/长度/像素预算校验），
//! 再由两种消费方使用：
//! - `decode_dib`：直接解码为 RGBA（支持掩码位域、调色板、正向/倒置、透明通道）；
//! - `dib_to_bmp`：补 BMP 文件头（掩码位域输出为自包含的 V3 头，避开 V4/V5 头内嵌歧义）。

use image::{DynamicImage, RgbaImage};

pub const DIB_MAX_PIXELS: u64 = 60_000_000;
const DIB_MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;

const HEADER_INFO: usize = 40;
const HEADER_V2: usize = 52;
const HEADER_V3: usize = 56;
const HEADER_V4: usize = 108;
const HEADER_V5: usize = 124;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DibHeaderKind {
    Info,
    V2,
    V3,
    V4,
    V5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DibLayout {
    pub header_size: usize,
    pub header_kind: DibHeaderKind,
    pub width: u32,
    pub height: i32,
    pub top_down: bool,
    pub bit_count: u16,
    pub compression: u32,
    pub clr_used: u32,
    pub size_image: u32,
    pub palette_entries: usize,
    /// 解析后的 RGBA 掩码（仅 `BI_BITFIELDS` / `BI_ALPHABITFIELDS` 使用；无 alpha 时为 0）。
    pub masks: [u32; 4],
    pub palette_offset: usize,
    pub pixel_offset: usize,
    pub stride: usize,
    pub pixel_bytes: usize,
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_i32(bytes: &[u8], offset: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn header_kind(size: usize) -> Option<DibHeaderKind> {
    match size {
        HEADER_INFO => Some(DibHeaderKind::Info),
        HEADER_V2 => Some(DibHeaderKind::V2),
        HEADER_V3 => Some(DibHeaderKind::V3),
        HEADER_V4 => Some(DibHeaderKind::V4),
        HEADER_V5 => Some(DibHeaderKind::V5),
        _ => None,
    }
}

/// 解析 DIB 头并计算各段偏移；所有加法/乘法都做溢出检查。
pub fn parse_dib_layout(dib: &[u8]) -> Result<DibLayout, String> {
    if dib.len() < HEADER_INFO {
        return Err("DIB 数据过短，缺少完整的 BITMAPINFOHEADER".to_string());
    }
    let header_size = read_u32(dib, 0).ok_or_else(|| "无法读取 DIB 头长度".to_string())? as usize;
    let kind = header_kind(header_size)
        .ok_or_else(|| format!("不支持的 DIB 位图头长度：{header_size}"))?;
    if dib.len() < header_size {
        return Err(format!("DIB 位图头不完整（声明 {header_size} 字节）"));
    }
    let width_i = read_i32(dib, 4).ok_or_else(|| "无法读取 DIB 宽度".to_string())?;
    let height_i = read_i32(dib, 8).ok_or_else(|| "无法读取 DIB 高度".to_string())?;
    if width_i <= 0 || height_i == 0 {
        return Err("DIB 宽度或高度无效".to_string());
    }
    let width = width_i as u32;
    let (height_abs, top_down) = if height_i < 0 {
        (height_i.unsigned_abs(), true)
    } else {
        (height_i as u32, false)
    };
    if width > 100_000 || height_abs > 100_000 {
        return Err("DIB 尺寸超出安全范围".to_string());
    }
    let planes = read_u16(dib, 12).unwrap_or(1);
    if planes != 1 {
        return Err(format!("DIB 平面数异常：{planes}"));
    }
    let bit_count = read_u16(dib, 14).ok_or_else(|| "无法读取 DIB 位深".to_string())?;
    let compression = read_u32(dib, 16).unwrap_or(0);
    if compression != BI_RGB && compression != BI_BITFIELDS && compression != BI_ALPHABITFIELDS {
        return Err(format!("不支持的 DIB 压缩类型：{compression}（仅支持 BI_RGB / BI_BITFIELDS / BI_ALPHABITFIELDS）"));
    }
    let size_image = read_u32(dib, 20).unwrap_or(0);
    let clr_used = read_u32(dib, 32).unwrap_or(0);
    if !matches!(bit_count, 1 | 2 | 4 | 8 | 16 | 24 | 32) {
        return Err(format!("不支持的 DIB 位深：{bit_count}"));
    }
    if matches!(compression, BI_BITFIELDS | BI_ALPHABITFIELDS) && !matches!(bit_count, 16 | 32) {
        return Err(format!("位域压缩只支持 16/32 位，当前为 {bit_count} 位"));
    }
    if top_down && compression != BI_RGB && compression != BI_BITFIELDS {
        // 规范上倒置位图仅允许 BI_RGB / BI_BITFIELDS；BI_ALPHABITFIELDS 倒置按不支持处理
        return Err("倒置 DIB 不支持该压缩类型".to_string());
    }

    // 不同位图头的颜色掩码规则：
    // - V3/V4/V5：RGBA 四掩码内嵌；
    // - V2：RGB 三掩码内嵌；
    // - Info(40)：仅 BI_BITFIELDS(12 字节) / BI_ALPHABITFIELDS(16 字节) 外置。
    let mut masks = [0u32; 4];
    let mut external_masks = 0usize;
    if matches!(compression, BI_BITFIELDS | BI_ALPHABITFIELDS) {
        match kind {
            DibHeaderKind::Info => {
                let count = if compression == BI_ALPHABITFIELDS {
                    4
                } else {
                    3
                };
                external_masks = count * 4;
                let mask_base = header_size;
                if dib.len() < mask_base + external_masks {
                    return Err("DIB 颜色掩码数据不完整".to_string());
                }
                for (index, slot) in masks.iter_mut().take(count).enumerate() {
                    *slot = read_u32(dib, mask_base + index * 4).unwrap_or(0);
                }
            }
            DibHeaderKind::V2 => {
                for (index, slot) in masks.iter_mut().take(3).enumerate() {
                    *slot = read_u32(dib, 40 + index * 4).unwrap_or(0);
                }
            }
            DibHeaderKind::V3 | DibHeaderKind::V4 | DibHeaderKind::V5 => {
                for (index, slot) in masks.iter_mut().enumerate() {
                    *slot = read_u32(dib, 40 + index * 4).unwrap_or(0);
                }
            }
        }
        if masks[0] == 0 && masks[1] == 0 && masks[2] == 0 {
            return Err("DIB 位域颜色掩码缺失".to_string());
        }
    }

    let palette_entries = if clr_used > 0 {
        clr_used as usize
    } else if bit_count <= 8 {
        1usize << bit_count
    } else {
        0
    };
    if palette_entries > 65_536 {
        return Err("DIB 调色板条目数异常".to_string());
    }
    if bit_count <= 8 && palette_entries > (1usize << bit_count) {
        return Err("DIB 调色板条目数超过位深允许上限".to_string());
    }
    let palette_offset = header_size
        .checked_add(external_masks)
        .ok_or_else(|| "DIB 调色板偏移溢出".to_string())?;
    let palette_bytes = palette_entries
        .checked_mul(4)
        .ok_or_else(|| "DIB 调色板长度溢出".to_string())?;
    let pixel_offset = palette_offset
        .checked_add(palette_bytes)
        .ok_or_else(|| "DIB 像素偏移溢出".to_string())?;
    if pixel_offset > dib.len() {
        return Err("DIB 调色板数据不完整".to_string());
    }

    let row_bits = (width as usize)
        .checked_mul(bit_count as usize)
        .ok_or_else(|| "DIB 行宽溢出".to_string())?;
    let stride = row_bits
        .checked_add(31)
        .ok_or_else(|| "DIB 行宽溢出".to_string())?
        / 32
        * 4;
    let rows = height_abs as usize;
    let pixel_bytes = stride
        .checked_mul(rows)
        .ok_or_else(|| "DIB 像素数据长度溢出".to_string())?;
    let end = pixel_offset
        .checked_add(pixel_bytes)
        .ok_or_else(|| "DIB 像素数据偏移溢出".to_string())?;
    if end > dib.len() {
        return Err(format!(
            "DIB 像素数据不完整：需要 {pixel_bytes} 字节，实际只有 {}",
            dib.len().saturating_sub(pixel_offset)
        ));
    }
    let pixels = (width as u64)
        .checked_mul(height_abs as u64)
        .ok_or_else(|| "DIB 像素数量溢出".to_string())?;
    if pixels > DIB_MAX_PIXELS {
        return Err(format!(
            "DIB 像素数量过大（{pixels}，上限 {DIB_MAX_PIXELS}）"
        ));
    }
    if pixels.saturating_mul(4) > DIB_MAX_DECODE_BYTES {
        return Err("DIB 解码内存超出预算".to_string());
    }

    Ok(DibLayout {
        header_size,
        header_kind: kind,
        width,
        height: height_i,
        top_down,
        bit_count,
        compression,
        clr_used,
        size_image,
        palette_entries,
        masks,
        palette_offset,
        pixel_offset,
        stride,
        pixel_bytes,
    })
}

#[derive(Debug, Clone, Copy)]
struct BitField {
    mask: u32,
    shift: u32,
    max: u32,
}

impl BitField {
    fn from_mask(mask: u32) -> Result<Option<Self>, String> {
        if mask == 0 {
            return Ok(None);
        }
        let shift = mask.trailing_zeros();
        let width = (mask >> shift).count_ones();
        if width == 0 || width > 32 {
            return Err("DIB 颜色掩码无效".to_string());
        }
        let normalized = mask >> shift;
        if width < 32 && normalized & (normalized + 1) != 0 {
            return Err("DIB 颜色掩码不是连续位域".to_string());
        }
        let max = if width >= 32 {
            u32::MAX
        } else {
            (1u32 << width) - 1
        };
        Ok(Some(Self { mask, shift, max }))
    }

    fn extract(self, raw: u32) -> u8 {
        let value = ((raw & self.mask) >> self.shift) as u64;
        let max = self.max as u64;
        (((value * 255 + max / 2) / max) as u8).min(255)
    }
}

fn default_rgb555_fields() -> [BitField; 3] {
    [
        BitField {
            mask: 0x7C00,
            shift: 10,
            max: 31,
        },
        BitField {
            mask: 0x03E0,
            shift: 5,
            max: 31,
        },
        BitField {
            mask: 0x001F,
            shift: 0,
            max: 31,
        },
    ]
}

fn decode_masked_pixel(
    raw: u32,
    r: BitField,
    g: BitField,
    b: BitField,
    a: Option<BitField>,
    out: &mut [u8],
) {
    out[0] = r.extract(raw);
    out[1] = g.extract(raw);
    out[2] = b.extract(raw);
    out[3] = a.map_or(255, |field| field.extract(raw));
}

/// 按布局把 DIB 解码为 RGBA；支持调色板、24/32 位、16/32 位颜色掩码与透明通道。
pub fn decode_dib(dib: &[u8]) -> Result<RgbaImage, String> {
    let layout = parse_dib_layout(dib)?;
    let width = layout.width as usize;
    let rows = layout.height.unsigned_abs() as usize;
    let mut pixels = vec![0u8; width * rows * 4];
    let palette_base = layout.palette_offset;
    let pixel_base = layout.pixel_offset;

    let fields = if matches!(layout.compression, BI_BITFIELDS | BI_ALPHABITFIELDS) {
        let r = BitField::from_mask(layout.masks[0])?.ok_or_else(|| "缺少红色掩码".to_string())?;
        let g = BitField::from_mask(layout.masks[1])?.ok_or_else(|| "缺少绿色掩码".to_string())?;
        let b = BitField::from_mask(layout.masks[2])?.ok_or_else(|| "缺少蓝色掩码".to_string())?;
        let a = BitField::from_mask(layout.masks[3])?;
        Some((r, g, b, a))
    } else {
        None
    };

    let mut all_alpha_zero = layout.bit_count == 32 && layout.compression == BI_RGB;
    for y in 0..rows {
        let src_row = if layout.top_down { y } else { rows - 1 - y };
        let row_start = pixel_base + src_row * layout.stride;
        let row = &dib[row_start..row_start + layout.stride];
        for x in 0..width {
            let out_index = (y * width + x) * 4;
            let out = &mut pixels[out_index..out_index + 4];
            match (layout.compression, layout.bit_count) {
                (BI_RGB, 24) => {
                    let offset = x * 3;
                    out[0] = row[offset + 2];
                    out[1] = row[offset + 1];
                    out[2] = row[offset];
                    out[3] = 255;
                }
                (BI_RGB, 32) => {
                    let offset = x * 4;
                    out[0] = row[offset + 2];
                    out[1] = row[offset + 1];
                    out[2] = row[offset];
                    out[3] = row[offset + 3];
                    if out[3] != 0 {
                        all_alpha_zero = false;
                    }
                }
                (BI_RGB, 16) => {
                    let raw = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                    let [r, g, b] = default_rgb555_fields();
                    decode_masked_pixel(raw, r, g, b, None, out);
                }
                (BI_RGB, bits @ (1 | 2 | 4 | 8)) => {
                    let per_byte = 8 / bits as usize;
                    let byte = row[x / per_byte];
                    let shift = 8 - bits as usize * (x % per_byte + 1);
                    let mask = (1u32 << bits) - 1;
                    let index = ((byte as u32) >> shift) & mask;
                    let index = index as usize;
                    if index >= layout.palette_entries {
                        return Err(format!("DIB 调色板索引越界：{index}"));
                    }
                    let entry = palette_base + index * 4;
                    out[0] = dib[entry + 2];
                    out[1] = dib[entry + 1];
                    out[2] = dib[entry];
                    out[3] = 255;
                }
                (BI_BITFIELDS | BI_ALPHABITFIELDS, 32) => {
                    let offset = x * 4;
                    let raw = u32::from_le_bytes([
                        row[offset],
                        row[offset + 1],
                        row[offset + 2],
                        row[offset + 3],
                    ]);
                    let (r, g, b, a) = fields.expect("bitfields parsed above");
                    decode_masked_pixel(raw, r, g, b, a, out);
                }
                (BI_BITFIELDS | BI_ALPHABITFIELDS, 16) => {
                    let raw = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                    let (r, g, b, a) = fields.expect("bitfields parsed above");
                    decode_masked_pixel(raw, r, g, b, a, out);
                }
                _ => {
                    return Err(format!(
                        "不支持的 DIB 组合：compression={} bits={}",
                        layout.compression, layout.bit_count
                    ))
                }
            }
        }
    }

    // 很多 32 位 BI_RGB 剪贴板位图把保留字节写成 0（实为 XRGB）：全 0 时按不透明处理
    if all_alpha_zero {
        for pixel in pixels.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    RgbaImage::from_raw(layout.width, layout.height.unsigned_abs(), pixels)
        .ok_or_else(|| "DIB 解码结果尺寸不一致".to_string())
}

/// 为 DIB 补上 BMP 文件头（剪贴板 DIB → 可交给图像库的 BMP）。
///
/// - `BI_RGB`：输出标准 40 字节 `BITMAPINFOHEADER`；
/// - 掩码位域（含 V2/V3/V4/V5 内嵌掩码 / `BI_ALPHABITFIELDS`）：输出自包含的 56 字节
///   `BITMAPV3INFOHEADER`（4 个掩码均在头内），不额外追加 12 字节偏移；
/// - 调色板与像素数据原样搬运，`bfOffBits` 按实际布局计算。
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let layout = parse_dib_layout(dib).ok()?;
    let use_v3 = matches!(layout.compression, BI_BITFIELDS | BI_ALPHABITFIELDS);
    let out_header_size = if use_v3 { HEADER_V3 } else { HEADER_INFO };
    let palette_bytes = layout.pixel_offset.checked_sub(layout.palette_offset)?;
    let mask_bytes = 0usize; // 掩码内嵌在 V3 头（或 BI_RGB 无需掩码）
    let offset = 14usize
        .checked_add(out_header_size)?
        .checked_add(mask_bytes)?
        .checked_add(palette_bytes)?;
    let file_size = offset.checked_add(layout.pixel_bytes)?;
    let mut out = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(offset as u32).to_le_bytes());

    // 公共前 40 字节
    out.extend_from_slice(&(out_header_size as u32).to_le_bytes());
    out.extend_from_slice(&layout.width.to_le_bytes());
    out.extend_from_slice(&layout.height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&layout.bit_count.to_le_bytes());
    let out_compression = if use_v3 { BI_BITFIELDS } else { BI_RGB };
    out.extend_from_slice(&out_compression.to_le_bytes());
    out.extend_from_slice(&(layout.pixel_bytes.min(u32::MAX as usize) as u32).to_le_bytes());
    out.extend_from_slice(&read_i32(dib, 24).unwrap_or(0).to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&read_i32(dib, 28).unwrap_or(0).to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&layout.clr_used.to_le_bytes());
    out.extend_from_slice(&read_u32(dib, 36).unwrap_or(0).to_le_bytes());
    if use_v3 {
        for mask in layout.masks {
            out.extend_from_slice(&mask.to_le_bytes());
        }
    }
    out.extend_from_slice(&dib[layout.palette_offset..layout.pixel_offset]);
    out.extend_from_slice(&dib[layout.pixel_offset..layout.pixel_offset + layout.pixel_bytes]);
    Some(out)
}

/// DIB 解码为动态图像（供剪贴板读取路径使用）。
pub fn dib_to_image(dib: &[u8]) -> Result<DynamicImage, String> {
    decode_dib(dib).map(DynamicImage::ImageRgba8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_bytes(size: usize, width: i32, height: i32, bits: u16, compression: u32) -> Vec<u8> {
        let mut dib = vec![0u8; size];
        dib[0..4].copy_from_slice(&(size as u32).to_le_bytes());
        dib[4..8].copy_from_slice(&width.to_le_bytes());
        dib[8..12].copy_from_slice(&height.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&bits.to_le_bytes());
        dib[16..20].copy_from_slice(&compression.to_le_bytes());
        dib
    }

    fn rgb24_dib(top_down: bool) -> Vec<u8> {
        // 2x2：像素顺序（输出左上→右下）红、绿 / 蓝、白
        let mut dib = header_bytes(40, 2, if top_down { -2 } else { 2 }, 24, BI_RGB);
        let rows: [[[u8; 3]; 2]; 2] = if top_down {
            [[[0, 0, 255], [0, 255, 0]], [[255, 0, 0], [255, 255, 255]]]
        } else {
            // 倒置位图存储行序自下而上：先存底行（蓝、白），再存顶行（红、绿）
            [[[255, 0, 0], [255, 255, 255]], [[0, 0, 255], [0, 255, 0]]]
        };
        for row in rows {
            for pixel in row {
                dib.extend_from_slice(&pixel);
            }
            dib.extend_from_slice(&[0, 0]); // 2 像素 * 24 位 = 6 字节，补齐到 8 字节行宽
        }
        dib
    }

    fn rgba32_v5_dib(alpha: u8, top_down: bool) -> Vec<u8> {
        // V5：头内嵌 BGRA 掩码；2x1 像素：红、半透蓝
        let mut dib = header_bytes(124, 2, if top_down { -1 } else { 1 }, 32, BI_BITFIELDS);
        dib[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes()); // R
        dib[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes()); // G
        dib[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes()); // B
        dib[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes()); // A
                                                                    // BGRA：红(0,0,255,255)、蓝(255,0,0,alpha)
        dib.extend_from_slice(&[0, 0, 255, 255]);
        dib.extend_from_slice(&[255, 0, 0, alpha]);
        dib
    }

    #[test]
    fn parses_24bit_top_down_and_bottom_up() {
        for top_down in [false, true] {
            let dib = rgb24_dib(top_down);
            let layout = parse_dib_layout(&dib).unwrap();
            assert_eq!(layout.header_kind, DibHeaderKind::Info);
            assert_eq!(layout.width, 2);
            assert_eq!(layout.top_down, top_down);
            assert_eq!(layout.stride, 8);
            assert_eq!(layout.pixel_offset, 40);
            assert_eq!(layout.pixel_bytes, 16);
            let image = decode_dib(&dib).unwrap();
            assert_eq!(image.dimensions(), (2, 2));
            assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);
            assert_eq!(image.get_pixel(1, 0).0, [0, 255, 0, 255]);
            assert_eq!(image.get_pixel(0, 1).0, [0, 0, 255, 255]);
            assert_eq!(image.get_pixel(1, 1).0, [255, 255, 255, 255]);
        }
    }

    #[test]
    fn dibv5_embedded_masks_do_not_add_external_mask_offset() {
        let dib = rgba32_v5_dib(128, false);
        let layout = parse_dib_layout(&dib).unwrap();
        assert_eq!(layout.header_kind, DibHeaderKind::V5);
        assert_eq!(
            layout.masks,
            [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000]
        );
        assert_eq!(
            layout.pixel_offset, 124,
            "V5 掩码内嵌，像素必须紧跟 124 字节头"
        );
        assert_eq!(layout.pixel_bytes, 8);
        let image = decode_dib(&dib).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [0, 0, 255, 128], "透明通道保留");

        // 生成的 BMP 交给图像库也应能正确解码（RGB 顺序与尺寸正确）
        let bmp = dib_to_bmp(&dib).unwrap();
        let decoded = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(0, 0).0[0..3], [255, 0, 0]);
        assert_eq!(decoded.get_pixel(1, 0).0[0..3], [0, 0, 255]);
    }

    #[test]
    fn v2_v3_v4_v5_headers_use_embedded_masks() {
        for (size, expect_kind) in [
            (52, DibHeaderKind::V2),
            (56, DibHeaderKind::V3),
            (108, DibHeaderKind::V4),
            (124, DibHeaderKind::V5),
        ] {
            let mut dib = header_bytes(size, 1, 1, 32, BI_BITFIELDS);
            dib[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
            dib[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
            dib[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
            if size >= 56 {
                dib[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
            }
            dib.extend_from_slice(&[10, 20, 30, 255]); // 1 个 32 位像素
            let layout = parse_dib_layout(&dib).unwrap();
            assert_eq!(layout.header_kind, expect_kind);
            // 旧实现会错误地把像素偏移再加 12
            assert_eq!(layout.pixel_offset, size, "header size {size}");
        }
    }

    #[test]
    fn info_header_bitfields_and_alphabitfields_external_masks() {
        // BI_BITFIELDS：40 字节头后跟 12 字节掩码
        let mut dib = header_bytes(40, 1, 1, 32, BI_BITFIELDS);
        dib.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib.extend_from_slice(&[10, 20, 30, 40]); // B,G,R,A
        let layout = parse_dib_layout(&dib).unwrap();
        assert_eq!(layout.pixel_offset, 52);
        let image = decode_dib(&dib).unwrap();
        assert_eq!(
            image.get_pixel(0, 0).0,
            [30, 20, 10, 255],
            "无 alpha 掩码时按不透明处理"
        );

        // BI_ALPHABITFIELDS：40 字节头后跟 16 字节 RGBA 掩码
        let mut dib = header_bytes(40, 1, 1, 32, BI_ALPHABITFIELDS);
        dib.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // R（最低字节）
        dib.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // G
        dib.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // B
        dib.extend_from_slice(&0xFF00_0000u32.to_le_bytes()); // A
        dib.extend_from_slice(&[30, 20, 10, 128]); // R=30,G=20,B=10,A=128 (little-endian bytes R,G,B,A)
                                                   // 注意 BI_ALPHABITFIELDS 掩码定义 R 在低字节：像素字节 = R,G,B,A
        let layout = parse_dib_layout(&dib).unwrap();
        assert_eq!(layout.pixel_offset, 56);
        let image = decode_dib(&dib).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [30, 20, 10, 128]);
    }

    #[test]
    fn rgb32_bi_rgb_with_zero_alpha_is_opaque_and_bmp_roundtrip() {
        // 32 位 BI_RGB：2x1，BGRX（alpha 字节为 0）
        let mut dib = header_bytes(40, 2, 1, 32, BI_RGB);
        dib.extend_from_slice(&[255, 0, 0, 0]); // 蓝
        dib.extend_from_slice(&[0, 255, 0, 0]); // 绿
        let image = decode_dib(&dib).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [0, 255, 0, 255]);

        let bmp = dib_to_bmp(&dib).unwrap();
        let decoded = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(0, 0).0[0..3], [0, 0, 255]);
        assert_eq!(decoded.get_pixel(1, 0).0[0..3], [0, 255, 0]);
    }

    #[test]
    fn palette_indexed_and_palette_offset() {
        // 8 位调色板：2 个条目，行宽 2 字节补齐到 4
        let mut dib = header_bytes(40, 2, 1, 8, BI_RGB);
        dib[32..36].copy_from_slice(&2u32.to_le_bytes()); // clrUsed=2
        dib.extend_from_slice(&[0, 0, 255, 0]); // 索引 0 = 红 (BGR)
        dib.extend_from_slice(&[255, 0, 0, 0]); // 索引 1 = 蓝
        dib.extend_from_slice(&[0, 1, 0, 0]); // 像素：索引 0、1 + 2 字节行填充
        let layout = parse_dib_layout(&dib).unwrap();
        assert_eq!(layout.palette_entries, 2);
        assert_eq!(layout.palette_offset, 40);
        assert_eq!(layout.pixel_offset, 48);
        let image = decode_dib(&dib).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn rejects_truncated_overflow_and_oversized_dib() {
        let mut dib = rgb24_dib(false);
        dib.truncate(dib.len() - 1);
        assert!(parse_dib_layout(&dib).is_err(), "数据长度不足必须拒绝");

        let bad_header = header_bytes(64, 1, 1, 32, BI_RGB);
        assert!(parse_dib_layout(&bad_header).is_err(), "未知头长度必须拒绝");

        let mut too_wide = header_bytes(40, i32::MAX, 1, 32, BI_RGB);
        too_wide.extend_from_slice(&[0; 8]);
        assert!(parse_dib_layout(&too_wide).is_err(), "异常宽度必须拒绝");

        let mut huge = header_bytes(40, 20_000, 20_000, 24, BI_RGB);
        huge.extend_from_slice(&[0; 4]);
        assert!(
            parse_dib_layout(&huge).is_err(),
            "像素数量上限必须在解码前拦截"
        );

        let mut bad_masks = header_bytes(40, 1, 1, 32, BI_BITFIELDS);
        bad_masks.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        bad_masks.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        bad_masks.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        bad_masks.extend_from_slice(&[0; 4]);
        let mut noncontiguous = bad_masks.clone();
        noncontiguous[40..44].copy_from_slice(&0x00F0_00F0u32.to_le_bytes());
        assert!(decode_dib(&noncontiguous).is_err(), "非连续掩码必须拒绝");

        assert!(dib_to_bmp(&bad_masks[..10]).is_none());
    }
}
