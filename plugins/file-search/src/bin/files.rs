//! 文件搜索页专用的一次性查询，不注册全局搜索源。
use launcher_plugin_file_search::{icon_for, index, user_home, FileHit, SearchKind};
use launcher_plugin_sdk::{json, Context, Result, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const LIMIT: usize = 200;

fn main() {
    launcher_plugin_sdk::run(dispatch);
}

fn directories(value: &Value) -> std::result::Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for value in value.as_array().into_iter().flatten() {
        let dir = PathBuf::from(value.as_str().unwrap_or_default());
        if !dir.is_absolute() || !dir.is_dir() {
            return Err(format!("目录不可用：{}", dir.display()));
        }
        let resolved = dir
            .canonicalize()
            .map_err(|e| format!("无法解析目录：{e}"))?;
        if !paths.contains(&resolved) {
            paths.push(resolved);
        }
    }
    Ok(paths)
}

fn dispatch(ctx: &Context) -> Result<()> {
    let args = ctx.raw_args();
    if args["operation"] == "preview" {
        let path = args["path"].as_str().unwrap_or_default();
        return ctx.done(launcher_plugin_file_search::preview::panel(path));
    }
    if args["operation"] == "volumes" {
        #[cfg(windows)]
        let volumes = launcher_plugin_file_search::fixed_volumes();
        #[cfg(not(windows))]
        let volumes = Vec::<PathBuf>::new();
        return ctx.done(json!({"volumes":volumes}));
    }
    let query = args["query"].as_str().unwrap_or_default().trim();
    let Some(kind) = SearchKind::parse(args["kind"].as_str().unwrap_or("all")) else {
        return ctx.fail("未知文件类型");
    };
    let refresh = args["refresh"].as_bool().unwrap_or(false);
    let mut roots = match directories(&args["roots"]) {
        Ok(v) => v,
        Err(e) => return ctx.fail(e),
    };
    let excluded = match directories(&args["excluded"]) {
        Ok(v) => v,
        Err(e) => return ctx.fail(e),
    };
    if query.is_empty() && !refresh {
        return ctx.done(json!({"items":[]}));
    }
    if roots.is_empty() && excluded.is_empty() && !query.is_empty() {
        #[cfg(windows)]
        if let Some(hits) = launcher_plugin_file_search::everything::search(query, LIMIT, kind) {
            return ctx.done(response(hits, query, kind, "Everything", None));
        }
        #[cfg(target_os = "macos")]
        {
            use launcher_plugin_file_search::{runtime, search_files};
            let hits = runtime().block_on(search_files(query, LIMIT, kind));
            return ctx.done(response(hits, query, kind, "Spotlight", None));
        }
    }
    #[cfg(windows)]
    if roots.is_empty() && excluded.is_empty() {
        roots = launcher_plugin_file_search::candidate_roots()
            .into_iter()
            .filter_map(|path| path.canonicalize().ok())
            .collect();
    }
    if roots.is_empty() {
        let Some(home) = user_home() else {
            return ctx.fail("请先选择搜索目录");
        };
        let Ok(dir) = PathBuf::from(home).canonicalize() else {
            return ctx.fail("用户目录不可用，请选择搜索目录");
        };
        roots.push(dir);
    }
    // 范围指纹防止切换目录后复用上一次的索引。
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (&roots, &excluded).hash(&mut hasher);
    let cache = ctx
        .data_path()
        .join(format!("scope-{:x}.txt", hasher.finish()));
    let cached = (!refresh)
        .then(|| index::FileIndex::load(&cache))
        .flatten()
        .filter(|i| (0..index::FRESH_MS as i64).contains(&(index::now_ms() - i.scanned_at)));
    let idx = match cached {
        Some(index) => index,
        None => {
            let idx = index::FileIndex::scan_scope(&roots, &excluded, index::MAX_ENTRIES);
            if let Err(err) = idx.save(&cache) {
                return ctx.fail(format!("无法保存索引：{err}"));
            }
            idx
        }
    };
    let hits = idx.search_kind(query, LIMIT * 2, kind);
    ctx.done(response(hits, query, kind, "本地索引", Some(&idx)))
}

fn response(
    hits: Vec<FileHit>,
    query: &str,
    kind: SearchKind,
    backend: &str,
    idx: Option<&index::FileIndex>,
) -> Value {
    let needle = query.to_lowercase();
    let mut seen = HashSet::new();
    let rows: Vec<_> = hits
        .into_iter()
        .filter_map(|hit| {
            let path = Path::new(&hit.path);
            let name_lower = hit.name.to_lowercase();
            if !path.is_absolute()
                || !name_lower.contains(&needle)
                || !seen.insert(hit.path.clone())
            {
                return None;
            }
            let meta = path.metadata().ok()?;
            let folder = meta.is_dir();
            if !kind.matches(&name_lower, folder) {
                return None;
            }
            let modified = meta
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis() as u64;
            let icon = if folder {
                "folder"
            } else {
                icon_for(&hit.path)
            };
            let display_path = hit.path.as_str();
            #[cfg(windows)]
            let display_path = display_path
                .strip_prefix(r"\\?\")
                .filter(|local| local.as_bytes().get(1) == Some(&b':'))
                .unwrap_or(display_path);
            Some(json!({
                "name":hit.name, "path":display_path, "folder":folder, "icon":icon,
                "size":(!folder).then(||meta.len()), "modified":modified
            }))
        })
        .take(LIMIT)
        .collect();
    json!({"backend":backend,"items":rows,"indexed":idx.map(|i| i.len()),"limited":idx.is_some_and(|i| !i.complete)})
}
