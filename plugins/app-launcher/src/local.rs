//! 用户指定的本地启动项。扫描目录只负责发现候选，绝不运行候选。
use crate::AppEntry;
use launcher_plugin_sdk::Storage;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const KEY: &str = "local-launch-v1";
pub const MAX_ITEMS: usize = 500;
pub const MAX_CONFIG_BYTES: usize = 220_000;

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub path: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub working_directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub customized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Config {
    pub enabled: bool,
    pub roots: Vec<String>,
    pub ignored: Vec<String>,
    pub items: Vec<Item>,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: true, roots: Vec::new(), ignored: Vec::new(), items: Vec::new() }
    }
}

pub fn load(storage: &Storage) -> Option<Config> {
    serde_json::from_value(storage.get(KEY).ok()??).ok()
}

pub fn key(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.to_owned()
    }
}

pub fn is_exe(path: &str) -> bool {
    cfg!(windows) && path.to_lowercase().ends_with(".exe")
}

pub fn valid(path: &str) -> bool {
    let p = Path::new(path);
    p.is_absolute() && (p.is_file() || p.is_dir())
}

impl Config {
    pub fn merge(&self, apps: &mut Vec<AppEntry>) {
        if !self.enabled {
            return;
        }
        let mut paths = HashSet::new();
        let mut custom = Vec::new();
        for item in &self.items {
            if !item.enabled || !paths.insert(key(&item.path)) {
                continue;
            }
            custom.push(AppEntry {
                name: item.name.clone(),
                path: item.path.clone(),
                aliases: item.aliases.clone(),
                icon_file: icon_source(&item.path),
                acronym: None,
            });
        }
        apps.retain(|app| !paths.contains(&key(&app.path)));
        apps.extend(custom);
    }

    /// 重扫只补充新目标。失效项留下供修复，已移除的扫描项不会自行复活。
    pub fn scan(&mut self) -> ScanReport {
        let mut report = ScanReport::default();
        let mut known: HashSet<_> = self
            .items
            .iter()
            .map(|item| key(&item.path))
            .chain(self.ignored.iter().map(|path| key(path)))
            .collect();
        let roots = self.roots.clone();
        for root in &roots {
            let dir = Path::new(root);
            if !dir.is_absolute() || dir.parent().is_none() || !dir.is_dir() {
                report.unavailable.push(root.clone());
                continue;
            }
            let mut budget = 20_000;
            visit(
                dir,
                3,
                &mut budget,
                &mut |path| {
                    if self.items.len() >= MAX_ITEMS {
                        report.limited = true;
                        return false;
                    }
                    let Some(value) = path.to_str() else {
                        return true;
                    };
                    if known.insert(key(value)) {
                        self.items.push(Item {
                            path: value.to_owned(),
                            name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                            aliases: vec![],
                            enabled: true,
                            source: root.clone(),
                            arguments: vec![],
                            working_directory: String::new(),
                            kind: Some("file".to_owned()),
                            customized: false,
                        });
                        if serde_json::to_vec(self).map_or(true, |bytes| bytes.len() > MAX_CONFIG_BYTES) {
                            self.items.pop();
                            report.limited = true;
                            return false;
                        }
                    }
                    true
                },
                &mut report.skipped,
            );
            report.limited |= budget == 0;
        }
        report
    }
}

#[derive(Default, Serialize)]
pub struct ScanReport {
    pub unavailable: Vec<String>,
    pub skipped: usize,
    pub limited: bool,
}

pub fn icon_source(path: &str) -> Option<String> {
    (cfg!(windows) || path.to_lowercase().ends_with(".app")).then(|| path.to_owned())
}

fn candidate(name: &str, directory: bool) -> bool {
    if [
        "unins",
        "uninstall",
        "卸载",
        "setup",
        "installer",
        "updater",
        "update.exe",
        "helper.exe",
    ]
    .iter()
    .any(|word| name.contains(word))
    {
        return false;
    }
    if cfg!(windows) {
        !directory && (name.ends_with(".exe") || name.ends_with(".lnk"))
    } else {
        directory && name.ends_with(".app")
    }
}

fn visit(dir: &Path, depth: u8, budget: &mut usize, add: &mut impl FnMut(&Path) -> bool, skipped: &mut usize) -> bool {
    let Ok(entries) = dir.read_dir() else {
        *skipped += 1;
        return true;
    };
    for entry in entries.flatten() {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // Unix 上 `entry.metadata()` 会跟随符号链接导致 `is_symlink()` 恒为 false，
        // 必须先按 `file_type()`（底层 lstat / d_type）跳过符号链接。
        if file_type.is_symlink() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let path = entry.path();
        if candidate(&name, meta.is_dir()) {
            if !add(&path) {
                return false;
            }
        } else if meta.is_dir()
            && depth > 0
            && !name.ends_with(".app")
            && !visit(&path, depth - 1, budget, add, skipped)
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn rescan_preserves_edits_and_exclusions() {
        let root = std::env::temp_dir().join(format!("launcher-local-{}", std::process::id()));
        let sub = root.join("中文 软件");
        fs::create_dir_all(&sub).unwrap();
        let app = sub.join(if cfg!(windows) { "Demo.exe" } else { "Demo.app" });
        if cfg!(windows) {
            fs::write(&app, []).unwrap();
            fs::write(sub.join("unins000.exe"), []).unwrap();
        } else {
            fs::create_dir_all(&app).unwrap();
        }
        let mut cfg = Config {
            enabled: true,
            roots: vec![root.to_string_lossy().into_owned()],
            ignored: vec![],
            items: vec![],
        };
        cfg.scan();
        assert_eq!(cfg.items.len(), 1);
        cfg.items[0].aliases.push("portable".into());
        cfg.scan();
        let mut apps = vec![];
        cfg.merge(&mut apps);
        cfg.merge(&mut apps);
        assert_eq!(apps.len(), 1);
        assert_eq!(crate::search_apps(&apps, "portable", 1)[0].app.name, "Demo");
        cfg.items[0].enabled = false;
        let mut empty = vec![];
        cfg.merge(&mut empty);
        assert!(empty.is_empty());
        cfg.ignored.push(cfg.items.remove(0).path);
        cfg.scan();
        assert!(cfg.items.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn scan_skips_symlink_directories_on_unix() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("launcher-local-symlink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let real = root.join("real");
        let outside = root.join("outside");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(outside.join("Linked.app")).unwrap();
        fs::create_dir_all(real.join("Direct.app")).unwrap();
        symlink(&outside, real.join("loop-link")).unwrap();
        symlink(outside.join("Linked.app"), real.join("Alias.app")).unwrap();

        let mut cfg = Config {
            enabled: true,
            roots: vec![real.to_string_lossy().into_owned()],
            ignored: vec![],
            items: vec![],
        };
        cfg.scan();
        assert_eq!(cfg.items.len(), 1, "只应收录真实目录，跳过符号链接目录和符号链接应用");
        assert_eq!(cfg.items[0].name, "Direct");
        let _ = fs::remove_dir_all(&root);
    }
}
