//! 非 macOS / Windows 平台的占位后端：仅保证工作区能在其它平台编译与跑纯逻辑单测。
//! 插件清单已声明 `platforms: ["macos", "windows"]`，宿主扫描期会跳过其它平台。

use std::path::Path;

use crate::{
    err, BackendOcr, BackendStatus, ClipboardGrab, OcrError, ScreenPermission, ENGINE_UNSUPPORTED,
    ERR_UNSUPPORTED_PLATFORM,
};

fn unsupported() -> OcrError {
    err(
        ERR_UNSUPPORTED_PLATFORM,
        "文字识别目前仅支持 macOS 与 Windows",
    )
}

pub fn status() -> BackendStatus {
    BackendStatus {
        engine: ENGINE_UNSUPPORTED.to_string(),
        available: false,
        languages: Vec::new(),
        screen_permission: ScreenPermission {
            supported: false,
            granted: None,
            hint: None,
        },
        error: Some(unsupported()),
    }
}

pub fn recognize(
    _path: &Path,
    _image: &image::DynamicImage,
    _language: Option<&str>,
) -> Result<BackendOcr, OcrError> {
    Err(unsupported())
}

pub fn clipboard_token() -> Result<u64, OcrError> {
    Err(unsupported())
}

pub fn grab_clipboard_image(
    _out: &Path,
    _since: Option<u64>,
    _wait_ms: u64,
) -> Result<ClipboardGrab, OcrError> {
    Err(unsupported())
}
