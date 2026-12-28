//! 密码库（keepass）逻辑层：只做文件读写，不碰密码学。
//!
//! KDBX 的解密 / 加密 / 解析全部在 View 侧（kdbxweb + hash-wasm），主密码与明文只留在插件页内存。
//! 这一层能读整块磁盘、能覆盖文件，边界必须自己收紧：
//!   1. 只接受绝对路径、拒绝符号链接、只认 KDBX 魔数 —— 不给人「借密码库插件覆盖任意文件」的口子；
//!   2. 写盘前必须比对调用方给的 sha256（外部改过就拒绝），并先把原文件复制成 `<path>.bak`；
//!   3. 分块上传 → 同目录临时文件 → fsync → rename，写一半断电也不会留下半截密码库
//!      （整库塞进 exec 参数会撞上 argv 长度上限：Windows 32KB / Linux 128KB）；
//!   4. 单文件大小上限，读也要分块（宿主单行 NDJSON 上限 1MB）。

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// 单次读回的上限：base64 后约 683KB，低于宿主 1MB 的单行上限。
pub const READ_MAX_CHUNK: u64 = 512 * 1024;
pub const KDBX_MAGIC: [u8; 8] = [0x03, 0xD9, 0xA2, 0x9A, 0x67, 0xFB, 0x4B, 0xB5];

/// 文件类型：`Kdbx` 走魔数校验（密码库读写）；`Any` 不做魔数检查（密钥文件 / CSV / XML 导出）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Kdbx,
    Any,
}

impl Kind {
    pub fn parse(value: &str) -> Result<Kind, OpError> {
        match value {
            "" | "kdbx" => Ok(Kind::Kdbx),
            "any" => Ok(Kind::Any),
            other => Err(OpError::new("BAD_ARGS", format!("未知文件类型：{other}（kdbx / any）"))),
        }
    }

    fn check(self, bytes: &[u8]) -> Result<(), OpError> {
        match self {
            Kind::Kdbx => ensure_magic(bytes),
            Kind::Any => Ok(()),
        }
    }
}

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

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultMeta {
    pub path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub sha256: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedVault {
    pub path: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub sha256: String,
    pub backup_path: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn file_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn resolve(path: &str) -> Result<PathBuf, OpError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(OpError::new("BAD_ARGS", "密码库路径为空"));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(OpError::new("BAD_ARGS", "密码库路径必须是绝对路径"));
    }
    Ok(path)
}

fn mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn ensure_magic(bytes: &[u8]) -> Result<(), OpError> {
    if bytes.len() < KDBX_MAGIC.len() || bytes[..KDBX_MAGIC.len()] != KDBX_MAGIC {
        return Err(OpError::new("NOT_KDBX", "这不是 KeePass KDBX 密码库（文件头不符）"));
    }
    Ok(())
}

fn vault_metadata(path: &Path) -> Result<VaultMeta, OpError> {
    file_metadata(path, false)
}

fn file_metadata(path: &Path, allow_empty: bool) -> Result<VaultMeta, OpError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|err| OpError::new("NOT_FOUND", format!("读不到密码库文件：{err}")))?;
    if metadata.file_type().is_symlink() {
        return Err(OpError::new("BAD_ARGS", "不接受符号链接，请填写真实文件路径"));
    }
    if !metadata.is_file() {
        return Err(OpError::new("BAD_ARGS", "这个路径不是文件"));
    }
    if metadata.len() == 0 && !allow_empty {
        return Err(OpError::new("NOT_KDBX", "文件是空的"));
    }
    if metadata.len() > MAX_BYTES {
        return Err(OpError::new("TOO_LARGE", format!("文件太大（上限 {} MB）", MAX_BYTES / 1024 / 1024)));
    }
    Ok(VaultMeta {
        path: path.to_string_lossy().to_string(),
        size: metadata.len(),
        mtime_ms: mtime_ms(path),
        sha256: String::new(),
    })
}

pub fn stat_vault(path: &str) -> Result<VaultMeta, OpError> {
    let path = resolve(path)?;
    let mut meta = vault_metadata(&path)?;
    meta.sha256 = file_sha256(&path).map_err(io_err)?;
    Ok(meta)
}

/// 读取第 `offset` 字节起的一段。offset = 0 时整块读入并计算全程 sha256（大文件仍只交回前一段）。
pub fn read_chunk(path: &str, offset: u64, length: u64, kind: Kind) -> Result<(VaultMeta, Vec<u8>), OpError> {
    let path = resolve(path)?;
    let mut meta = file_metadata(&path, kind == Kind::Any)?;
    if offset >= meta.size {
        return Err(OpError::new("BAD_ARGS", "读取偏移超出文件长度"));
    }
    let want = length.clamp(1, READ_MAX_CHUNK);

    if offset == 0 {
        let bytes = fs::read(&path).map_err(io_err)?;
        kind.check(&bytes)?;
        meta.sha256 = sha256_hex(&bytes);
        let end = (want as usize).min(bytes.len());
        return Ok((meta, bytes[..end].to_vec()));
    }

    let mut file = File::open(&path).map_err(io_err)?;
    file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
    let want = want.min(meta.size - offset) as usize;
    let mut buf = vec![0u8; want];
    file.read_exact(&mut buf).map_err(io_err)?;
    Ok((meta, buf))
}

fn check_upload_id(upload_id: &str) -> Result<(), OpError> {
    let ok = (8..=32).contains(&upload_id.len())
        && upload_id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !ok {
        return Err(OpError::new("BAD_ARGS", "上传句柄不合法"));
    }
    Ok(())
}

fn temp_path(path: &Path, upload_id: &str) -> Result<PathBuf, OpError> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| OpError::new("BAD_ARGS", "路径缺少文件名"))?;
    let dir = path.parent().ok_or_else(|| OpError::new("BAD_ARGS", "路径缺少目录"))?;
    Ok(dir.join(format!(".{name}.keepass-{upload_id}.part")))
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_string_lossy().to_string();
    name.push_str(".bak");
    PathBuf::from(name)
}

fn new_upload_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|value| value.as_nanos()).unwrap_or(0);
    format!("{:016x}{:08x}", nanos as u64, std::process::id())
}

/// 开始一次写入。
///
/// - `create = false`：覆盖已有密码库 —— 必须存在、魔数正确、sha 未变（外部改过就拒绝）。
/// - `create = true`：新建 / 导出 —— 目标不存在直接写；已存在则必须 `overwrite`，并按 sha 防并发覆盖。
pub fn write_begin(
    path: &str,
    expected_sha256: &str,
    create: bool,
    overwrite: bool,
    kind: Kind,
) -> Result<(String, String), OpError> {
    let path = resolve(path)?;
    let exists = match fs::symlink_metadata(&path) {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => return Err(io_err(err)),
    };

    let mut current = String::new();
    if exists {
        if create && !overwrite {
            return Err(OpError::new("EXISTS", "目标文件已存在"));
        }
        file_metadata(&path, kind == Kind::Any)?;
        let bytes = fs::read(&path).map_err(io_err)?;
        kind.check(&bytes)?;
        current = sha256_hex(&bytes);

        if !expected_sha256.is_empty() && expected_sha256 != current {
            return Err(OpError::new(
                "STALE",
                "密码库在打开后被其它程序修改过。为免覆盖别人的改动，本次保存已停止。",
            ));
        }
    } else if !create {
        return Err(OpError::new("NOT_FOUND", "读不到密码库文件"));
    }

    let upload_id = new_upload_id();
    let temp = temp_path(&path, &upload_id)?;
    let file = OpenOptions::new().write(true).create_new(true).open(&temp).map_err(io_err)?;
    // 沿用原文件权限（通常是 0600）
    if let Ok(metadata) = fs::metadata(&path) {
        let _ = fs::set_permissions(&temp, metadata.permissions());
    }
    drop(file);
    Ok((upload_id, current))
}

pub fn write_chunk(path: &str, upload_id: &str, data: &[u8]) -> Result<u64, OpError> {
    let path = resolve(path)?;
    check_upload_id(upload_id)?;
    let temp = temp_path(&path, upload_id)?;
    let existing = fs::metadata(&temp)
        .map_err(|_| OpError::new("BAD_ARGS", "上传会话不存在或已过期"))?
        .len();
    if existing.saturating_add(data.len() as u64) > MAX_BYTES {
        return Err(OpError::new("TOO_LARGE", "写入内容超过大小上限"));
    }
    let mut file = OpenOptions::new().append(true).open(&temp).map_err(io_err)?;
    file.write_all(data).map_err(io_err)?;
    Ok(existing + data.len() as u64)
}

/// 提交：校验大小 / 内容完整（KDBX 还要魔数），备份已有文件，再原子替换。
pub fn write_commit(path: &str, upload_id: &str, size: u64, kind: Kind) -> Result<SavedVault, OpError> {
    let path = resolve(path)?;
    check_upload_id(upload_id)?;
    let temp = temp_path(&path, upload_id)?;
    let result = commit_inner(&path, &temp, size, kind);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn commit_inner(path: &Path, temp: &Path, size: u64, kind: Kind) -> Result<SavedVault, OpError> {
    let metadata = fs::symlink_metadata(temp).map_err(|_| OpError::new("BAD_ARGS", "上传会话不存在或已过期"))?;
    if !metadata.is_file() {
        return Err(OpError::new("BAD_ARGS", "临时文件异常"));
    }
    if metadata.len() != size {
        return Err(OpError::new("BAD_ARGS", format!("写入不完整：期望 {size} 字节，实际 {}", metadata.len())));
    }

    let bytes = fs::read(temp).map_err(io_err)?;
    kind.check(&bytes)?;
    let sha = sha256_hex(&bytes);

    // 目标已存在才备份；新建文件没有「上一版」可备份。
    let backup = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() {
                return Err(OpError::new("BAD_ARGS", "目标路径不是文件"));
            }
            let backup = backup_path(path);
            fs::copy(path, &backup).map_err(|err| {
                OpError::new("IO", format!("原文件备份失败，已放弃写入：{err}"))
            })?;
            Some(backup)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(io_err(err)),
    };

    {
        let file = File::options().write(true).open(temp).map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
    }
    fs::rename(temp, path).map_err(io_err)?;
    if let Some(dir) = path.parent() {
        if let Ok(handle) = File::open(dir) {
            let _ = handle.sync_all();
        }
    }

    Ok(SavedVault {
        path: path.to_string_lossy().to_string(),
        size,
        mtime_ms: mtime_ms(path),
        sha256: sha,
        backup_path: backup.map(|path| path.to_string_lossy().to_string()),
    })
}

pub fn write_abort(path: &str, upload_id: &str) -> Result<(), OpError> {
    let path = resolve(path)?;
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
        let dir = std::env::temp_dir().join(format!("keepass-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample(extra: usize) -> Vec<u8> {
        let mut bytes = KDBX_MAGIC.to_vec();
        bytes.extend(std::iter::repeat(b'x').take(extra));
        bytes
    }

    #[test]
    fn read_returns_whole_file_when_small() {
        let dir = tmp("read");
        let file = dir.join("vault.kdbx");
        let bytes = sample(100);
        fs::write(&file, &bytes).unwrap();

        let (meta, chunk) = read_chunk(&file.to_string_lossy(), 0, READ_MAX_CHUNK, Kind::Kdbx).unwrap();
        assert_eq!(meta.size, bytes.len() as u64);
        assert_eq!(meta.sha256, sha256_hex(&bytes));
        assert_eq!(chunk, bytes);

        // 第二段只交回请求的字节
        let (_, tail) = read_chunk(&file.to_string_lossy(), 8, 16, Kind::Kdbx).unwrap();
        assert_eq!(tail, bytes[8..24].to_vec());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_rejects_bad_inputs() {
        let dir = tmp("read-bad");
        let text = dir.join("notes.txt");
        fs::write(&text, b"hello world").unwrap();
        assert_eq!(read_chunk(&text.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "NOT_KDBX");

        let empty = dir.join("empty.kdbx");
        fs::write(&empty, b"").unwrap();
        assert_eq!(read_chunk(&empty.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "NOT_KDBX");

        assert_eq!(read_chunk(&dir.join("missing.kdbx").to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "NOT_FOUND");
        assert_eq!(read_chunk("relative.kdbx", 0, 16, Kind::Kdbx).unwrap_err().code, "BAD_ARGS");
        assert_eq!(read_chunk(&dir.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "BAD_ARGS");

        let file = dir.join("v.kdbx");
        fs::write(&file, sample(8)).unwrap();
        assert_eq!(read_chunk(&file.to_string_lossy(), 99, 1, Kind::Kdbx).unwrap_err().code, "BAD_ARGS");

        #[cfg(unix)]
        {
            let link = dir.join("link.kdbx");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(read_chunk(&link.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "BAD_ARGS");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_round_trip_with_backup() {
        let dir = tmp("write");
        let file = dir.join("vault.kdbx");
        let original = sample(1000);
        fs::write(&file, &original).unwrap();

        let original_sha = sha256_hex(&original);
        let (upload_id, current) = write_begin(&file.to_string_lossy(), &original_sha, false, false, Kind::Kdbx).unwrap();
        assert_eq!(current, original_sha);

        let next = sample(20_000);
        let (head, tail) = next.split_at(12_000);
        write_chunk(&file.to_string_lossy(), &upload_id, head).unwrap();
        write_chunk(&file.to_string_lossy(), &upload_id, tail).unwrap();

        let saved = write_commit(&file.to_string_lossy(), &upload_id, next.len() as u64, Kind::Kdbx).unwrap();
        assert_eq!(saved.sha256, sha256_hex(&next));
        assert_eq!(fs::read(&file).unwrap(), next);

        let backup = dir.join("vault.kdbx.bak");
        assert_eq!(fs::read(&backup).unwrap(), original, "备份必须是写盘前的内容");
        assert_eq!(saved.backup_path.as_deref(), Some(backup.to_string_lossy().as_ref()));
        // 临时文件不残留
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_detects_external_change() {
        let dir = tmp("stale");
        let file = dir.join("vault.kdbx");
        let original = sample(64);
        fs::write(&file, &original).unwrap();

        let err = write_begin(&file.to_string_lossy(), &sha256_hex(b"other"), false, false, Kind::Kdbx).unwrap_err();
        assert_eq!(err.code, "STALE");
        assert!(!dir.join("vault.kdbx.bak").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "拒绝时不应留下临时文件");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_abort_removes_temp() {
        let dir = tmp("abort");
        let file = dir.join("vault.kdbx");
        let original = sample(32);
        fs::write(&file, &original).unwrap();

        let (upload_id, _) = write_begin(&file.to_string_lossy(), &sha256_hex(&original), false, false, Kind::Kdbx).unwrap();
        write_chunk(&file.to_string_lossy(), &upload_id, &sample(10)).unwrap();
        write_abort(&file.to_string_lossy(), &upload_id).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_rejects_bad_payloads() {
        let dir = tmp("commit-bad");
        let file = dir.join("vault.kdbx");
        let original = sample(32);
        fs::write(&file, &original).unwrap();

        let (upload_id, _) = write_begin(&file.to_string_lossy(), &sha256_hex(&original), false, false, Kind::Kdbx).unwrap();
        write_chunk(&file.to_string_lossy(), &upload_id, b"not a kdbx").unwrap();
        assert_eq!(
            write_commit(&file.to_string_lossy(), &upload_id, 10, Kind::Kdbx).unwrap_err().code,
            "NOT_KDBX"
        );
        assert_eq!(fs::read(&file).unwrap(), original, "失败时原文件必须原样保留");

        // 大小不符
        let (upload_id, _) = write_begin(&file.to_string_lossy(), &sha256_hex(&original), false, false, Kind::Kdbx).unwrap();
        write_chunk(&file.to_string_lossy(), &upload_id, &sample(10)).unwrap();
        assert_eq!(
            write_commit(&file.to_string_lossy(), &upload_id, 99, Kind::Kdbx).unwrap_err().code,
            "BAD_ARGS"
        );
        assert!(fs::read_dir(&dir).unwrap().all(|entry| !entry.unwrap().file_name().to_string_lossy().ends_with(".part")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn size_limit_is_enforced() {
        let dir = tmp("size");
        let file = dir.join("vault.kdbx");
        // MAX_BYTES + 1 的稀疏文件：metadata 就能触发上限，不必真写 64MB
        let handle = File::create(&file).unwrap();
        handle.set_len(MAX_BYTES + 1).unwrap();
        drop(handle);
        assert_eq!(read_chunk(&file.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "TOO_LARGE");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn any_kind_reads_non_kdbx() {
        let dir = tmp("read-any");
        let csv = dir.join("entries.csv");
        fs::write(&csv, b"Title,UserName\nGitHub,alice\n").unwrap();
        let (meta, bytes) = read_chunk(&csv.to_string_lossy(), 0, READ_MAX_CHUNK, Kind::Any).unwrap();
        assert_eq!(bytes, fs::read(&csv).unwrap());
        assert_eq!(meta.sha256, sha256_hex(&bytes));
        // 同一文件按 KDBX 读仍必须被魔数挡住
        assert_eq!(read_chunk(&csv.to_string_lossy(), 0, 16, Kind::Kdbx).unwrap_err().code, "NOT_KDBX");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_writes_new_file_without_backup() {
        let dir = tmp("create");
        let file = dir.join("export.csv");
        let payload = b"Title,UserName\nGitHub,alice\n".to_vec();

        let (upload_id, current) =
            write_begin(&file.to_string_lossy(), "", true, false, Kind::Any).unwrap();
        assert!(current.is_empty(), "新建文件没有上一版 sha");
        write_chunk(&file.to_string_lossy(), &upload_id, &payload).unwrap();
        let saved = write_commit(&file.to_string_lossy(), &upload_id, payload.len() as u64, Kind::Any).unwrap();

        assert_eq!(fs::read(&file).unwrap(), payload);
        assert_eq!(saved.backup_path, None, "新文件不该凭空产生 .bak");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_refuses_existing_without_overwrite() {
        let dir = tmp("create-exists");
        let file = dir.join("export.csv");
        fs::write(&file, b"old").unwrap();
        let err = write_begin(&file.to_string_lossy(), "", true, false, Kind::Any).unwrap_err();
        assert_eq!(err.code, "EXISTS");
        assert_eq!(fs::read(&file).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_overwrite_backs_up() {
        let dir = tmp("create-overwrite");
        let file = dir.join("export.csv");
        fs::write(&file, b"old").unwrap();
        let payload = b"new".to_vec();

        let (_upload_id, current) = write_begin(&file.to_string_lossy(), "", true, true, Kind::Any).unwrap();
        assert_eq!(current, sha256_hex(b"old"));
        write_chunk(&file.to_string_lossy(), &_upload_id, &payload).unwrap();
        let saved = write_commit(&file.to_string_lossy(), &_upload_id, payload.len() as u64, Kind::Any).unwrap();
        assert_eq!(fs::read(&file).unwrap(), payload);
        assert_eq!(fs::read(dir.join("export.csv.bak")).unwrap(), b"old");
        assert!(saved.backup_path.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn kdbx_kind_still_requires_magic_on_commit() {
        let dir = tmp("create-magic");
        let file = dir.join("new.kdbx");
        let (upload_id, _) = write_begin(&file.to_string_lossy(), "", true, false, Kind::Kdbx).unwrap();
        write_chunk(&file.to_string_lossy(), &upload_id, b"not a kdbx").unwrap();
        assert_eq!(
            write_commit(&file.to_string_lossy(), &upload_id, 10, Kind::Kdbx).unwrap_err().code,
            "NOT_KDBX"
        );
        assert!(!file.exists(), "失败的写入不能留下半截文件");
        let _ = fs::remove_dir_all(&dir);
    }
}
