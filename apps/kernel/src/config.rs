//! 配置：`<dataRoot>/config.json`（字段与 v1 `apps/kernel/src/config.ts` 逐字段一致）。
//!
//! 语义要点：
//! - **宽容清洗**：任何脏值（类型不对 / 越界 / 非法枚举）都回落默认，绝不把脏值写回去
//! - **浅合并 patch**：`{...cache, ...patch}`（与 v1 一致；调用方要整体替换某个键就把整个对象给全）
//! - **原子写**：临时文件 + rename（`util::fsx::write_json_atomic`）

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::util::fsx::{read_json, write_json_atomic};

pub const CONFIG_VERSION: i64 = 1;

pub const MIN_WINDOW_WIDTH: i64 = 480;
pub const MIN_WINDOW_HEIGHT: i64 = 64;
pub const MAX_WINDOW_WIDTH: i64 = 2000;
pub const MAX_WINDOW_HEIGHT: i64 = 1400;
/// 窗口位置（屏幕物理坐标）的夹取范围：多屏时副屏在主屏左侧 / 上方 ⇒ 坐标可以是负数，
/// 但 ±5 万足够表达任何真实布局，更大的值一律当脏数据（防手改的 config 把窗口丢到屏幕外）
pub const MAX_WINDOW_POS: i64 = 50_000;
/// 插件页尺寸下限（与清单 `windowSize` 的校验范围一致）：折叠高度（74px）绝不进这里
pub const MIN_PLUGIN_WINDOW_HEIGHT: i64 = 240;

/// 用户「保存当前大小」留下的插件页尺寸（逻辑像素）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSizeOverride {
    pub width: i64,
    pub height: i64,
}

/// 搜索行快捷入口的推荐组合（应用启动器 / 文件搜索 / 备忘快贴）与上限。
/// 只在用户还没有任何固定项时作为圆钮的回退来源；有固定项时圆钮取固定项（前 4 个）。
pub const DEFAULT_PINNED_SHORTCUTS: [&str; 3] = ["app-launcher", "file-search", "snips"];
pub const MAX_PINNED_SHORTCUTS: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub accelerator: String,
}

/// 默认热键（分平台；必须与壳 `primitives/hotkey.rs::DEFAULT_ACCELERATOR` 一致）：
///  - macOS：`Alt+Space`（Spotlight / Raycast 一族的肌肉记忆）；
///  - Windows：`Alt+Space` 是**系统窗口菜单键**（永远抢不到），改用 `Ctrl+Shift+Space`。
pub fn default_accelerator() -> &'static str {
    if cfg!(target_os = "windows") {
        "Ctrl+Shift+Space"
    } else {
        "Alt+Space"
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self { accelerator: default_accelerator().to_string() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub version: i64,
    pub hotkey: HotkeyConfig,
    pub autostart: bool,
    pub hide_on_blur: bool,
    /// 唤出时保留上次输入
    pub keep_query: bool,
    /// 应用（壳）更新**检查**：后台定期查索引，有新版本时在托盘与「关于」页提示（默认开）。
    /// **不会自动下载 / 替换 / 重启** —— 更新由用户从提示处确认后才执行。
    /// 只有 macOS 打包态会真的检查 —— 开发态与只读安装位置由壳侧的 `canSelfUpdate` 挡掉。
    pub auto_update_check: bool,
    pub language: String,
    /// `system` | `light` | `dark`
    pub theme: String,
    pub accent: String,
    /// `comfortable` | `compact`
    pub density: String,
    /// 搜索行右侧的插件快捷入口（插件 id，按显示顺序；0–4 个）。
    /// 只在没有任何固定项时使用，否则圆钮来自固定项。
    pub pinned_shortcuts: Vec<String>,
    /// 历史上限 100–2000
    pub history_limit: i64,
    pub history_in_search: bool,
    #[serde(default)]
    pub extended_search: bool,
    /// 插件启用状态（缺省 = 启用）
    pub disabled: Vec<String>,
    /// 用户拒绝的高风险能力：pluginId → capability[]
    pub denied: HashMap<String, Vec<String>>,
    /// 开发模式插件：pluginId → devUrl
    pub dev_plugins: HashMap<String, String>,
    /// 用户显式保存的插件页尺寸：pluginId → 逻辑像素。
    /// 覆盖清单 `windowSize`；拖动本身不写这里（只有「保存当前大小」会），
    /// 「恢复默认大小」删除对应项。
    pub window_sizes: HashMap<String, WindowSizeOverride>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            hotkey: HotkeyConfig::default(),
            autostart: false,
            hide_on_blur: true,
            keep_query: false,
            auto_update_check: true,
            language: "zh-CN".to_string(),
            theme: "system".to_string(),
            accent: "#0a84ff".to_string(),
            density: "comfortable".to_string(),
            pinned_shortcuts: DEFAULT_PINNED_SHORTCUTS.iter().map(|id| id.to_string()).collect(),
            history_limit: 500,
            history_in_search: true,
            extended_search: false,
            disabled: Vec::new(),
            denied: HashMap::new(),
            dev_plugins: HashMap::new(),
            window_sizes: HashMap::new(),
        }
    }
}

/// 从任意 JSON 迁移到当前 Config：缺字段用默认、脏值回落、形状不对的容器整体丢弃。
pub fn migrate_config(raw: &Value) -> Config {
    let mut config = Config::default();
    config.version = CONFIG_VERSION;

    if let Some(accelerator) = raw.pointer("/hotkey/accelerator").and_then(Value::as_str) {
        if !accelerator.is_empty() {
            config.hotkey.accelerator = accelerator.to_string();
        }
    }
    if let Some(value) = raw.get("autostart").and_then(Value::as_bool) {
        config.autostart = value;
    }
    if let Some(value) = raw.get("hideOnBlur").and_then(Value::as_bool) {
        config.hide_on_blur = value;
    }
    // `autoUpdateCheck`（现名）与 `autoUpdateApp`（≤0.1.3 的旧键）都认：语义已收敛为
    // 「只检查、提示，不自动更新」，旧用户的取值沿用（默认开）。
    if let Some(value) = raw
        .get("autoUpdateCheck")
        .or_else(|| raw.get("autoUpdateApp"))
        .and_then(Value::as_bool)
    {
        config.auto_update_check = value;
    }
    if let Some(value) = raw.get("keepQuery").and_then(Value::as_bool) {
        config.keep_query = value;
    }
    if let Some(value) = raw.get("language").and_then(Value::as_str) {
        if !value.is_empty() {
            config.language = value.to_string();
        }
    }
    if let Some(value) = raw.get("theme").and_then(Value::as_str) {
        config.theme = value.to_string();
    }
    if let Some(value) = raw.get("accent").and_then(Value::as_str) {
        config.accent = value.to_string();
    }
    if let Some(value) = raw.get("density").and_then(Value::as_str) {
        config.density = value.to_string();
    }
    // 显式给了数组就以它为准（`[]` = 用户清空了快捷入口，不能回落成推荐组合）
    if let Some(list) = raw.get("pinnedShortcuts").and_then(Value::as_array) {
        config.pinned_shortcuts = normalize_pinned_shortcuts(
            list.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        );
    }
    if let Some(value) = raw.get("historyLimit").and_then(number_like) {
        config.history_limit = value.round() as i64;
    }
    // v1：`cfg.historyInSearch !== false` —— 只有显式 false 才是 false
    if let Some(value) = raw.get("historyInSearch").and_then(Value::as_bool) {
        config.history_in_search = value;
    }
    config.extended_search = raw.get("extendedSearch").and_then(Value::as_bool).unwrap_or(false);
    config.disabled = raw
        .get("disabled")
        .and_then(Value::as_array)
        .map(|list| {
            let mut seen = HashSet::new();
            list.iter()
                .filter_map(Value::as_str)
                .filter(|id| seen.insert(id.to_string()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    config.denied = map_of_string_lists(raw.get("denied"));
    config.dev_plugins = raw
        .get("devPlugins")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| value.as_str().map(|url| (key.clone(), url.to_string())))
                .collect()
        })
        .unwrap_or_default();
    config.window_sizes = sanitize_window_sizes(raw.get("windowSizes"));

    sanitize_config(config)
}

/// 值清洗（幂等；patch 与 migrate 都走这里）。
pub fn sanitize_config(config: Config) -> Config {
    let mut out = config;
    out.version = CONFIG_VERSION;
    out.history_limit = out.history_limit.clamp(100, 2000);
    if out.theme != "light" && out.theme != "dark" {
        out.theme = "system".to_string();
    }
    if out.density != "compact" {
        out.density = "comfortable".to_string();
    }
    if !is_valid_accent(&out.accent) {
        out.accent = Config::default().accent;
    }
    out.pinned_shortcuts = normalize_pinned_shortcuts(out.pinned_shortcuts);
    if out.hotkey.accelerator.is_empty() {
        out.hotkey = HotkeyConfig::default();
    }
    out
}

/// 快捷入口清洗：去空、去重、保留顺序、最多 6 个（插件是否存在由 UI / 设置页判断）。
fn normalize_pinned_shortcuts(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .filter(|id| seen.insert(id.clone()))
        .take(MAX_PINNED_SHORTCUTS)
        .collect()
}

/// 用户保存的插件页尺寸清洗：键必须是插件 id 形状；宽 480–2000、高 240–1400，
/// 越界 / 非数一律丢弃（宁可回到清单默认，也不把折叠高度或屏幕外的尺寸写进去）。
pub fn sanitize_window_sizes(raw: Option<&Value>) -> HashMap<String, WindowSizeOverride> {
    let mut out = HashMap::new();
    let Some(Value::Object(map)) = raw else { return out };
    for (key, entry) in map {
        if key.is_empty() || key.len() > 64 {
            continue;
        }
        if !key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
            continue;
        }
        let Some(entry) = entry.as_object() else { continue };
        let (Some(width), Some(height)) = (
            entry.get("width").and_then(number_like),
            entry.get("height").and_then(number_like),
        ) else {
            continue;
        };
        if !width.is_finite() || !height.is_finite() {
            continue;
        }
        let (width, height) = (width.round() as i64, height.round() as i64);
        if width < MIN_WINDOW_WIDTH || height < MIN_PLUGIN_WINDOW_HEIGHT {
            continue;
        }
        out.insert(
            key.clone(),
            WindowSizeOverride { width: width.min(MAX_WINDOW_WIDTH), height: height.min(MAX_WINDOW_HEIGHT) },
        );
    }
    out
}

/// 配置存储：内存缓存 + 原子落盘（与 v1 `ConfigStore` 等价；写是同步的，调用方在 async 里按需 spawn_blocking）。
pub struct ConfigStore {
    file: PathBuf,
    cache: Mutex<Config>,
}

impl ConfigStore {
    pub fn new(data_root: &Path) -> Self {
        Self { file: data_root.join("config.json"), cache: Mutex::new(Config::default()) }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn get(&self) -> Config {
        self.cache.lock().unwrap_or_else(|err| err.into_inner()).clone()
    }

    pub fn load(&self) -> Config {
        // 首次启动就把默认配置落到磁盘（v1 同款）：用户手改配置时有个现成的模板可参考
        let exists = self.file.exists();
        let raw = read_json::<Value>(&self.file, Value::Object(Default::default()));
        let config = migrate_config(&raw);
        if !exists {
            let _ = write_json_atomic(&self.file, &config);
        }
        *self.cache.lock().unwrap_or_else(|err| err.into_inner()) = config.clone();
        config
    }

    /// 浅合并 → 清洗 → 原子写 → 更新缓存。
    pub fn patch(&self, patch: &Value) -> io::Result<Config> {
        let current = serde_json::to_value(self.get()).unwrap_or_else(|_| Value::Object(Default::default()));
        let mut base = match current {
            Value::Object(map) => map,
            _ => Default::default(),
        };
        if let Value::Object(patch) = patch {
            for (key, value) in patch {
                base.insert(key.clone(), value.clone());
            }
        }
        let config = migrate_config(&Value::Object(base));
        write_json_atomic(&self.file, &config)?;
        *self.cache.lock().unwrap_or_else(|err| err.into_inner()) = config.clone();
        Ok(config)
    }

    pub fn init(&self) -> io::Result<()> {
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(())
    }
}

fn number_like(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn is_valid_accent(accent: &str) -> bool {
    let Some(hex) = accent.strip_prefix('#') else { return false };
    (3..=8).contains(&hex.len()) && hex.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn map_of_string_lists(raw: Option<&Value>) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    if let Some(Value::Object(map)) = raw {
        for (key, value) in map {
            if let Some(list) = value.as_array() {
                out.insert(
                    key.clone(),
                    list.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_matches_v1() {
        let config = Config::default();
        assert_eq!(config.version, 1);
        assert_eq!(config.hotkey.accelerator, default_accelerator(), "默认热键分平台（与壳一致）");
        assert!(!config.autostart);
        assert!(config.hide_on_blur);
        assert!(!config.keep_query);
        assert_eq!(config.language, "zh-CN");
        assert_eq!(config.theme, "system");
        assert_eq!(config.accent, "#0a84ff");
        assert_eq!(config.density, "comfortable");
        assert_eq!(config.pinned_shortcuts, vec!["app-launcher", "file-search", "snips"]);
        assert_eq!(config.history_limit, 500);
        assert!(config.history_in_search);
        assert!(config.disabled.is_empty());
        assert!(config.auto_update_check, "默认自动检查更新（只提示，不自动更新）");
    }

    /// 版本键迁移：`autoUpdateApp`（≤0.1.3）→ `autoUpdateCheck`（语义收敛为「只检查、提示」）。
    #[test]
    fn auto_update_check_migrates_from_legacy_key() {
        assert!(!migrate_config(&json!({ "autoUpdateApp": false })).auto_update_check, "旧键的关闭要沿用");
        assert!(migrate_config(&json!({ "autoUpdateApp": true })).auto_update_check);
        assert!(migrate_config(&json!({ "autoUpdateCheck": true })).auto_update_check);
        assert!(!migrate_config(&json!({ "autoUpdateCheck": false })).auto_update_check);
        assert!(
            migrate_config(&json!({ "autoUpdateApp": false, "autoUpdateCheck": true })).auto_update_check,
            "两个键都在时以新键为准"
        );
        assert!(migrate_config(&json!({})).auto_update_check, "都没给 = 默认开");
    }

    /// 快捷入口：显式数组优先（`[]` 保留为空），脏值去空去重、最多 6 个。
    #[test]
    fn pinned_shortcuts_migrate_and_sanitize() {
        assert_eq!(
            migrate_config(&json!({})).pinned_shortcuts,
            vec!["app-launcher", "file-search", "snips"],
            "没给字段 = 推荐组合"
        );
        assert!(migrate_config(&json!({ "pinnedShortcuts": [] })).pinned_shortcuts.is_empty(), "显式空数组 = 用户清空");
        assert_eq!(
            migrate_config(&json!({ "pinnedShortcuts": ["todo", "todo", " ", 3, "calc-pad"] })).pinned_shortcuts,
            vec!["todo", "calc-pad"],
            "去空、去重、保留顺序"
        );
        let many: Vec<&str> = vec!["a", "b", "c", "d", "e", "f", "g", "h"];
        assert_eq!(migrate_config(&json!({ "pinnedShortcuts": many })).pinned_shortcuts.len(), MAX_PINNED_SHORTCUTS);
    }

    #[test]
    fn migrate_sanitizes_dirty_values() {
        let raw = json!({
            "theme": "neon",
            "accent": "not-a-color",
            "density": "spacious",
            "historyLimit": 99999,
            "historyInSearch": false,
            "hotkey": { "accelerator": "" },
            "disabled": ["a", "a", 42, "b"],
            "denied": { "p": ["clipboard.read", 7] },
            "devPlugins": { "p": "http://127.0.0.1:5173" }
        });
        let config = migrate_config(&raw);
        assert_eq!(config.theme, "system");
        assert_eq!(config.accent, "#0a84ff");
        assert_eq!(config.density, "comfortable");
        assert_eq!(config.history_limit, 2000);
        assert!(!config.history_in_search);
        assert_eq!(config.hotkey.accelerator, default_accelerator(), "空热键回落默认值");
        assert_eq!(config.disabled, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(config.denied.get("p").unwrap(), &vec!["clipboard.read".to_string()]);
        assert_eq!(config.dev_plugins.get("p").unwrap(), "http://127.0.0.1:5173");
    }

    #[test]
    fn window_sizes_keep_only_usable_overrides() {
        let sizes = sanitize_window_sizes(Some(&json!({
            "keepass": { "width": 1080, "height": 720 },
            "internal-settings": { "width": 1100, "height": 760 },
            "tiny": { "width": 720, "height": 74 },
            "too-wide": { "width": 99999, "height": 800 },
            "half": { "width": 900 },
            "ghost!": { "width": 900, "height": 700 },
        })));
        assert_eq!(sizes.get("keepass").unwrap().width, 1080);
        assert_eq!(sizes.get("internal-settings").unwrap().height, 760);
        assert!(!sizes.contains_key("tiny"), "折叠高度不是可保存的尺寸");
        assert_eq!(sizes.get("too-wide").unwrap().width, MAX_WINDOW_WIDTH, "超上限夹住");
        assert!(!sizes.contains_key("half"), "半个尺寸直接丢弃");
        assert!(!sizes.contains_key("ghost!"), "键必须是插件 id 形状");

        let config = migrate_config(&json!({ "windowSizes": { "keepass": { "width": 1080, "height": 720 } } }));
        assert_eq!(config.window_sizes.get("keepass").unwrap().height, 720);
    }

    #[test]
    fn patch_merges_shallow_and_persists() {
        let dir = std::env::temp_dir().join(format!("config-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = ConfigStore::new(&dir);
        store.init().unwrap();
        store.load();

        let patched = store.patch(&json!({ "historyLimit": 800 })).unwrap();
        assert_eq!(patched.history_limit, 800);
        assert_eq!(patched.theme, "system", "未提到的键必须保持");

        let reloaded = ConfigStore::new(&dir);
        assert_eq!(reloaded.load().history_limit, 800, "落盘后重载必须读回新值");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
