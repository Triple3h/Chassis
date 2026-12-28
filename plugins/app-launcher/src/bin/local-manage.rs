//! 本地启动管理。写操作由管理页使用自己的 storage 完成。
use launcher_plugin_app_launcher::{local, runtime, IconCache};
use launcher_plugin_sdk::{json, Context, Result};

fn main() {
    launcher_plugin_sdk::run(dispatch)
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args();
    match args["op"].as_str() {
        Some("inspect") => {
            let icons = IconCache::new(ctx.data_path().join("icons"));
            let mut results = Vec::new();
            for path in args["paths"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .take(16)
            {
                let valid = local::valid(path);
                let icon = if valid {
                    runtime().block_on(icons.data_url(local::icon_source(path).as_deref()))
                } else {
                    None
                };
                results.push(json!({
                    "path": path, "valid": valid, "icon": icon,
                    "directory": std::path::Path::new(path).is_dir(),
                    "exe": local::is_exe(path)
                }));
            }
            ctx.done(json!(results))
        }
        Some("scan") => {
            let Some(mut config) = local::load(&ctx.storage()) else {
                return ctx.fail("无法读取本地启动配置");
            };
            let report = config.scan();
            ctx.done(json!({ "config": config, "report": report }))
        }
        #[cfg(windows)]
        Some("launch") => {
            // 启动参数和工作目录只从本插件已保存的记录获取，禁止调用者传入任意命令行。
            let Some(config) = local::load(&ctx.storage()).filter(|value| value.enabled) else {
                return ctx.fail("本地启动未开启");
            };
            let Some(item) = config.items.iter().find(|item| {
                item.enabled && Some(item.path.as_str()) == args["path"].as_str() && local::is_exe(&item.path)
            }) else {
                return ctx.fail("启动项已变更，请重新搜索");
            };
            let path = std::path::Path::new(&item.path);
            if !path.is_absolute() || !path.is_file() {
                return ctx.fail("程序路径已失效");
            }
            let cwd = if item.working_directory.is_empty() {
                path.parent().unwrap()
            } else {
                std::path::Path::new(&item.working_directory)
            };
            if !cwd.is_absolute() || !cwd.is_dir() {
                return ctx.fail("工作目录已失效");
            }
            match launcher_plugin_app_launcher::windows::launch_exe(path, &item.arguments, cwd) {
                Ok(()) => ctx.done(json!({"ok":true})),
                Err(message) => ctx.fail(message),
            }
        }
        _ => ctx.fail("未知操作"),
    }
}
