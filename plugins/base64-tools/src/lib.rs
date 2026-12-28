//! Base64 工具箱（base64-tools）逻辑层：
//!   1. `file-io`：跨平台（macOS + Windows）分块读取与原子写入本地文件；
//!   2. `base64-eval`：启动台搜索框贡献型速算（`b64` / `b64d` / Data URI / JWT）。
//!
//! 为什么分块：宿主把脚本参数放进 `--launcher-context` 命令行参数（Windows 上限 32767 字符），
//! 返回值走 stdout NDJSON 单行（上限 1MB）。按 512KB 分块读、<= 16KB 分块写，
//! 25MB 以内的任意图片或二进制文件在 Windows 与 macOS 上都稳定无损。

pub mod preview;

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// 单文件读写上限：25 MB（转 Base64 后约 33.3 MB，兼顾常见高分辨率图与文档）。
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// 单次分块读取上限：512 KB（Base64 后约 683 KB，安全低于 1 MB NDJSON 单行上限）。
pub const READ_MAX_CHUNK: u64 = 512 * 1024;

#[derive(Debug, Clone)]
pub struct OpError {
    pub code: &'static str,
    pub message: String,
}

impl OpError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for OpError {}

fn io_err(err: std::io::Error) -> OpError {
    OpError::new("IO", err.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

/// 家目录：Windows 优先 `USERPROFILE`（Git Bash 下 `HOME` 可能是 MSYS 风格路径）。
fn home_dir() -> PathBuf {
    for key in ["USERPROFILE", "HOME"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    PathBuf::from("/")
}

/// 清洗用户粘贴进来的路径：去引号、展开 `~`、在非 Windows 上还原 `\ `。
pub fn normalize_path_input(input: &str) -> PathBuf {
    let mut text = input.trim().to_string();
    let quoted = (text.starts_with('"') && text.ends_with('"') && text.len() >= 2)
        || (text.starts_with('\'') && text.ends_with('\'') && text.len() >= 2);
    if quoted {
        text = text[1..text.len() - 1].trim().to_string();
    }
    if !cfg!(target_os = "windows") {
        text = text.replace("\\ ", " ");
    }
    if text == "~" {
        return home_dir();
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return home_dir().join(rest);
    }
    PathBuf::from(text)
}

fn resolve_abs(input: &str) -> Result<PathBuf, OpError> {
    if input.trim().is_empty() {
        return Err(OpError::new("BAD_ARGS", "文件路径为空"));
    }
    let path = normalize_path_input(input);
    if !path.is_absolute() {
        return Err(OpError::new("BAD_ARGS", "文件路径必须是绝对路径"));
    }
    Ok(path)
}

pub fn extension_of(file_path: &str) -> String {
    let name = file_path.rsplit(['/', '\\']).next().unwrap_or(file_path);
    match name.rfind('.') {
        Some(index) if index > 0 => name[index..].to_lowercase(),
        _ => String::new(),
    }
}

pub fn ext_mime(file_path: &str) -> Option<&'static str> {
    match extension_of(file_path).as_str() {
        ".png" => Some("image/png"),
        ".jpg" | ".jpeg" => Some("image/jpeg"),
        ".gif" => Some("image/gif"),
        ".webp" => Some("image/webp"),
        ".svg" => Some("image/svg+xml"),
        ".bmp" => Some("image/bmp"),
        ".ico" => Some("image/x-icon"),
        ".tif" | ".tiff" => Some("image/tiff"),
        ".avif" => Some("image/avif"),
        ".heic" | ".heif" => Some("image/heic"),
        ".pdf" => Some("application/pdf"),
        ".zip" => Some("application/zip"),
        ".gz" | ".gzip" => Some("application/gzip"),
        ".7z" => Some("application/x-7z-compressed"),
        ".rar" => Some("application/vnd.rar"),
        ".wasm" => Some("application/wasm"),
        ".json" => Some("application/json"),
        ".xml" => Some("application/xml"),
        ".html" | ".htm" => Some("text/html"),
        ".css" => Some("text/css"),
        ".js" | ".mjs" => Some("text/javascript"),
        ".ts" => Some("text/typescript"),
        ".md" => Some("text/markdown"),
        ".txt" | ".log" => Some("text/plain"),
        ".csv" => Some("text/csv"),
        ".mp3" => Some("audio/mpeg"),
        ".wav" => Some("audio/wav"),
        ".ogg" => Some("audio/ogg"),
        ".flac" => Some("audio/flac"),
        ".mp4" | ".m4v" => Some("video/mp4"),
        ".webm" => Some("video/webm"),
        ".woff" => Some("font/woff"),
        ".woff2" => Some("font/woff2"),
        ".ttf" => Some("font/ttf"),
        ".otf" => Some("font/otf"),
        _ => None,
    }
}

/// 按文件头魔数嗅探常见格式（优先于扩展名，防止改名文件误判）。
pub fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 2 && bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    if bytes.len() >= 4 && bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some("image/x-icon");
    }
    if bytes.len() >= 4
        && (bytes.starts_with(&[0x49, 0x49, 0x2A, 0x00]) || bytes.starts_with(&[0x4D, 0x4D, 0x00, 0x2A]))
    {
        return Some("image/tiff");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if brand == b"avif" || brand == b"avis" {
            return Some("image/avif");
        }
        if brand == b"heic" || brand == b"heix" || brand == b"mif1" {
            return Some("image/heic");
        }
        return Some("video/mp4");
    }
    if bytes.len() >= 5 && bytes.starts_with(b"%PDF-") {
        return Some("application/pdf");
    }
    if bytes.len() >= 4 && bytes.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
        return Some("application/zip");
    }
    if bytes.len() >= 2 && bytes.starts_with(&[0x1F, 0x8B]) {
        return Some("application/gzip");
    }
    if bytes.len() >= 6 && bytes.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some("application/x-7z-compressed");
    }
    if bytes.len() >= 4 && bytes.starts_with(&[0x00, 0x61, 0x73, 0x6D]) {
        return Some("application/wasm");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    if bytes.len() >= 4 && bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if bytes.len() >= 4 && bytes.starts_with(b"fLaC") {
        return Some("audio/flac");
    }
    if bytes.len() >= 4 && bytes.starts_with(b"wOF2") {
        return Some("font/woff2");
    }
    if bytes.len() >= 4 && bytes.starts_with(b"wOFF") {
        return Some("font/woff");
    }
    if bytes.len() >= 3 && bytes.starts_with(b"ID3") {
        return Some("audio/mpeg");
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let trimmed = text.trim_start_matches('\u{feff}').trim_start();
        if trimmed.starts_with("<svg")
            || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return Some("image/svg+xml");
        }
    }
    None
}

fn detect_mime(path: &Path, head: &[u8]) -> String {
    let path_str = path.to_string_lossy();
    // 若魔数命中非 ZIP，直接信任魔数（ZIP 可能是 docx/xlsx/jar，交给扩展名细分）
    if let Some(mime) = sniff_mime(head) {
        if mime != "application/zip" {
            return mime.to_string();
        }
        return ext_mime(&path_str).unwrap_or(mime).to_string();
    }
    ext_mime(&path_str).unwrap_or("application/octet-stream").to_string()
}

fn check_readable_file(path: &Path) -> Result<u64, OpError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| OpError::new("NOT_FOUND", format!("文件不存在或无权读取：{}", path.display())))?;
    if meta.file_type().is_symlink() {
        return Err(OpError::new("BAD_ARGS", "不支持直接读取符号链接，请选择真实文件"));
    }
    if !meta.is_file() {
        return Err(OpError::new("BAD_ARGS", "该路径不是普通文件"));
    }
    let size = meta.len();
    if size == 0 {
        return Err(OpError::new("EMPTY", "文件为空（0 字节）"));
    }
    if size > MAX_BYTES {
        return Err(OpError::new(
            "TOO_LARGE",
            format!("文件超过上限（{} MB），无法载入", MAX_BYTES / 1024 / 1024),
        ));
    }
    Ok(size)
}

pub fn stat_file(input_path: &str) -> Result<FileMeta, OpError> {
    let path = resolve_abs(input_path)?;
    let size = check_readable_file(&path)?;
    let mut file = File::open(&path).map_err(io_err)?;
    let mut head = vec![0u8; (size as usize).min(4096)];
    file.read_exact(&mut head).map_err(io_err)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mime = detect_mime(&path, &head);
    Ok(FileMeta { path: path.to_string_lossy().to_string(), name, size, mime })
}

pub fn read_chunk(input_path: &str, offset: u64, length: u64) -> Result<(FileMeta, Vec<u8>), OpError> {
    let path = resolve_abs(input_path)?;
    let size = check_readable_file(&path)?;
    if offset >= size {
        return Err(OpError::new("BAD_ARGS", "读取偏移超出文件长度"));
    }
    let want = length.clamp(1, READ_MAX_CHUNK).min(size - offset) as usize;
    let mut file = File::open(&path).map_err(io_err)?;
    if offset > 0 {
        file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
    }
    let mut buf = vec![0u8; want];
    file.read_exact(&mut buf).map_err(io_err)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mime = if offset == 0 {
        detect_mime(&path, &buf[..buf.len().min(4096)])
    } else {
        ext_mime(&path.to_string_lossy())
            .unwrap_or("application/octet-stream")
            .to_string()
    };
    Ok((FileMeta { path: path.to_string_lossy().to_string(), name, size, mime }, buf))
}

fn check_upload_id(upload_id: &str) -> Result<(), OpError> {
    let ok = (8..=32).contains(&upload_id.len())
        && upload_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !ok {
        return Err(OpError::new("BAD_ARGS", "写入会话句柄不合法"));
    }
    Ok(())
}

fn temp_path(path: &Path, upload_id: &str) -> Result<PathBuf, OpError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| OpError::new("BAD_ARGS", "保存路径缺少文件名"))?;
    let dir = path.parent().ok_or_else(|| OpError::new("BAD_ARGS", "保存路径缺少目录"))?;
    Ok(dir.join(format!(".{name}.b64-{upload_id}.part")))
}

fn new_upload_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    format!("{:016x}{:08x}", nanos as u64, std::process::id())
}

pub fn write_begin(input_path: &str) -> Result<String, OpError> {
    let path = resolve_abs(input_path)?;
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() {
            return Err(OpError::new("BAD_ARGS", "拒绝覆盖符号链接"));
        }
        if !meta.is_file() {
            return Err(OpError::new("BAD_ARGS", "目标路径不是普通文件"));
        }
    }
    let dir = path.parent().ok_or_else(|| OpError::new("BAD_ARGS", "保存路径缺少父目录"))?;
    if !dir.exists() {
        return Err(OpError::new("NOT_FOUND", "目标目录不存在"));
    }
    let upload_id = new_upload_id();
    let temp = temp_path(&path, &upload_id)?;
    let file = OpenOptions::new().write(true).create_new(true).open(&temp).map_err(io_err)?;
    drop(file);
    Ok(upload_id)
}

pub fn write_chunk(input_path: &str, upload_id: &str, data: &[u8]) -> Result<u64, OpError> {
    let path = resolve_abs(input_path)?;
    check_upload_id(upload_id)?;
    let temp = temp_path(&path, upload_id)?;
    let existing = fs::metadata(&temp)
        .map_err(|_| OpError::new("BAD_ARGS", "写入会话不存在或已过期"))?
        .len();
    if existing.saturating_add(data.len() as u64) > MAX_BYTES {
        return Err(OpError::new("TOO_LARGE", "写入大小超过上限（25 MB）"));
    }
    let mut file = OpenOptions::new().append(true).open(&temp).map_err(io_err)?;
    file.write_all(data).map_err(io_err)?;
    Ok(existing + data.len() as u64)
}

pub fn write_commit(input_path: &str, upload_id: &str, size: u64) -> Result<SavedFile, OpError> {
    let path = resolve_abs(input_path)?;
    check_upload_id(upload_id)?;
    let temp = temp_path(&path, upload_id)?;
    let result = commit_inner(&path, &temp, size);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn commit_inner(path: &Path, temp: &Path, size: u64) -> Result<SavedFile, OpError> {
    let meta = fs::symlink_metadata(temp)
        .map_err(|_| OpError::new("BAD_ARGS", "写入会话不存在或已过期"))?;
    if !meta.is_file() {
        return Err(OpError::new("BAD_ARGS", "临时文件异常"));
    }
    if meta.len() != size {
        return Err(OpError::new(
            "BAD_ARGS",
            format!("写入不完整：期望 {size} 字节，实际 {} 字节", meta.len()),
        ));
    }
    {
        let file = File::options().write(true).open(temp).map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
    }
    fs::rename(temp, path).map_err(io_err)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(SavedFile { path: path.to_string_lossy().to_string(), name, size })
}

pub fn write_abort(input_path: &str, upload_id: &str) -> Result<(), OpError> {
    let path = resolve_abs(input_path)?;
    check_upload_id(upload_id)?;
    let temp = temp_path(&path, upload_id)?;
    match fs::remove_file(&temp) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(io_err(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("b64-tools-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const PNG: [u8; 12] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    const PDF: [u8; 8] = *b"%PDF-1.7";

    #[test]
    fn sniffs_common_formats() {
        assert_eq!(sniff_mime(&PNG), Some("image/png"));
        assert_eq!(sniff_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_mime(b"GIF89a\x01\x00"), Some("image/gif"));
        assert_eq!(sniff_mime(b"RIFF\x00\x00\x00\x00WEBP"), Some("image/webp"));
        assert_eq!(sniff_mime(&PDF), Some("application/pdf"));
        assert_eq!(sniff_mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"), Some("image/svg+xml"));
        assert_eq!(sniff_mime(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]), Some("application/wasm"));
        assert_eq!(sniff_mime(b"plain text"), None);
    }

    #[test]
    fn normalizes_paths_cross_platform() {
        assert_eq!(normalize_path_input("  \"/tmp/a b.png\"  "), PathBuf::from("/tmp/a b.png"));
        assert_eq!(normalize_path_input("~/Desktop/x.png"), home_dir().join("Desktop/x.png"));
        #[cfg(not(windows))]
        assert_eq!(normalize_path_input("/tmp/my\\ file.png"), PathBuf::from("/tmp/my file.png"));
        #[cfg(windows)]
        assert_eq!(normalize_path_input("C:\\Users\\a\\x.png"), PathBuf::from("C:\\Users\\a\\x.png"));
    }

    #[test]
    fn chunked_read_and_write_roundtrip() {
        let dir = tmp("rw");
        let src = dir.join("sample.png");
        let mut payload = PNG.to_vec();
        payload.extend(std::iter::repeat(0xABu8).take(4096));
        fs::write(&src, &payload).unwrap();

        let meta = stat_file(&src.to_string_lossy()).unwrap();
        assert_eq!(meta.name, "sample.png");
        assert_eq!(meta.mime, "image/png");
        assert_eq!(meta.size, payload.len() as u64);

        let (_, head) = read_chunk(&src.to_string_lossy(), 0, 1024).unwrap();
        let (_, tail) = read_chunk(&src.to_string_lossy(), 1024, 10_000).unwrap();
        assert_eq!([head, tail].concat(), payload);

        let dst = dir.join("out.png");
        let uid = write_begin(&dst.to_string_lossy()).unwrap();
        write_chunk(&dst.to_string_lossy(), &uid, &payload[..1000]).unwrap();
        write_chunk(&dst.to_string_lossy(), &uid, &payload[1000..]).unwrap();
        let saved = write_commit(&dst.to_string_lossy(), &uid, payload.len() as u64).unwrap();
        assert_eq!(saved.size, payload.len() as u64);
        assert_eq!(fs::read(&dst).unwrap(), payload);

        // 覆盖已有文件也应成功且不残留 .part
        let uid2 = write_begin(&dst.to_string_lossy()).unwrap();
        write_chunk(&dst.to_string_lossy(), &uid2, b"replaced").unwrap();
        write_commit(&dst.to_string_lossy(), &uid2, 8).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"replaced");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_abort_and_error_cases() {
        let dir = tmp("err");
        assert_eq!(stat_file("relative.png").unwrap_err().code, "BAD_ARGS");
        assert_eq!(stat_file(&dir.join("missing.png").to_string_lossy()).unwrap_err().code, "NOT_FOUND");

        let empty = dir.join("empty.bin");
        fs::write(&empty, b"").unwrap();
        assert_eq!(stat_file(&empty.to_string_lossy()).unwrap_err().code, "EMPTY");

        let dst = dir.join("cancel.bin");
        let uid = write_begin(&dst.to_string_lossy()).unwrap();
        write_chunk(&dst.to_string_lossy(), &uid, b"1234").unwrap();
        write_abort(&dst.to_string_lossy(), &uid).unwrap();
        assert!(!dst.exists());

        let uid2 = write_begin(&dst.to_string_lossy()).unwrap();
        write_chunk(&dst.to_string_lossy(), &uid2, b"1234").unwrap();
        assert_eq!(write_commit(&dst.to_string_lossy(), &uid2, 99).unwrap_err().code, "BAD_ARGS");
        assert!(!dst.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
