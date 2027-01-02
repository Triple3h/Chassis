//! 内核装配（v1 `apps/kernel/src/kernel.ts`；requirements §4.2 / §5）。
//!
//! 各组件之间用 `Weak<Kernel>` 做**延迟求值**（v1 用 `this.plugins?.xxx` 达到同样效果）：
//! exec 比 plugins 先构造、hostUi 要回调 kernel 的隐藏方法 …… 全都靠 `Arc::new_cyclic`。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, Weak};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::audit::AuditLog;
use crate::bridge::{BridgeDeps, BridgeDispatcher};
use crate::config::ConfigStore;
use crate::contract::{ActionResult, ResultItem};
use crate::error::{KernelError, Result};
use crate::events::{names, EventBus};
use crate::exec::{BoxFuture, RuntimeOptions, ScriptRuntime};
use crate::history::{HistoryEntry, HistoryStore};
use crate::hot::middleware::HotMiddlewareCtx;
use crate::hot::{spec::HotSpec, HotUpdate};
use crate::http::plugin_servers::PluginServerPool;
use crate::http::server::{serve, InfraState, LogFn, ServerOptions, SseHub, UiServer};
use crate::legacy::legacy_id_to_current;
use crate::overrides::OverrideStore;
use crate::pipeline::Pipeline;
use crate::plugin::admin::{PluginAdmin, PluginAdminDeps};
use crate::plugin::manager::{PluginManager, PluginManagerDeps};
use crate::plugin_settings::PluginSettingStore;
use crate::registry::{CommandRegistry, SearchResultHub, SetMode};
use crate::search::{plugin_key_of, SearchDeps, SearchEngine};
use crate::services::host_ui::HostUiBridge;
use crate::services::primitives::{HotkeyResult, Primitives};
use crate::services::quicklink::QuicklinkStore;
use crate::services::settings::{SettingsHost, SettingsService};
use crate::services::storage::PluginStorage;
use crate::services::system_stats::{ShellAppUsage, SystemStatsSampler};
use crate::session::SessionManager;
use crate::types::ExecContext;
use crate::util::fsx::plugin_data_path;
use crate::util::text::item_key;
use crate::window_visibility::{VisibilityPrimitives, WindowVisibility};

/// 唤出时带入的选中文本长度上限。
///
/// 用户在前台选了一整篇文档再按热键时，把它塞进搜索框只会变成一次必然搜不到的查询，
/// 还得手动删掉 —— 所以宁可当作「没有选中文本」。
pub const SELECTION_MAX_CHARS: usize = 400;

/// plugin-spec §8.1：剪贴板变化驱动的固定命令名（宿主 `exec.run(pluginId, 'record')`）。
pub const RECORD_COMMAND: &str = "record";
/// `record` 的超时：读一次剪贴板 + 落盘，5s 足够（默认 10s 会让异常插件多占一个进程槽）
const RECORD_TIMEOUT_MS: u64 = 5_000;

/// 应用（壳）更新的通道插件：检查索引 / 下载 / 代理降级 / 白名单 / sha256 全在它那侧。
const APP_UPDATE_STORE_PLUGIN: &str = "internal-store";

/// 启动后先等这么久再判定是否需要首轮检查：把启动时的 IO 让给窗口与插件加载。
const UPDATE_CHECK_FIRST_DELAY: std::time::Duration = std::time::Duration::from_secs(90);
/// 后台常态检查周期：12 小时一次（并落盘上次检查时间，未满 12h 重启不重复请求）。
const UPDATE_CHECK_INTERVAL_MS: i64 = 12 * 60 * 60 * 1000;
/// 守护时钟轮询步长：每 15 分钟看一眼挂钟时间戳，避免电脑休眠唤醒后长 sleep 漂移。
const UPDATE_CHECK_TICK: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// 离线或全通道失败后的冷却退避（1 小时），避免断网时频繁重试。
const UPDATE_CHECK_RETRY_MS: i64 = 60 * 60 * 1000;
/// 持久化文件名（位于 `<dataRoot>/hot/`）。
const UPDATE_STATE_FILE: &str = "update-state.json";
/// 交给 internal-store 命令的超时：索引 30s；下载（十几 MB）给 3 分钟。
const APP_UPDATE_CHECK_TIMEOUT_MS: u64 = 30_000;
const APP_UPDATE_DOWNLOAD_TIMEOUT_MS: u64 = 180_000;

/// 托盘「进行中会话」区（plugin-spec §3.6）的状态行 id 前缀：`session:<pluginId>:<action>`。
const SESSION_PREFIX: &str = "session:";
/// 本地走字的节拍：时长每秒跳一次，但**不**每秒去 spawn 插件（那是拿进程换秒表）
const SESSION_TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// 每隔几拍向插件要一次**真状态**（录制可能自己到头 / 被系统收走，托盘不能一直显示在录）
const SESSION_PROBE_EVERY: u32 = 2;
/// 状态命令的超时：读状态文件 + 验进程身份，2s 给得很宽
const SESSION_STATUS_TIMEOUT_MS: u64 = 2_000;
/// 托盘上的暂停 / 结束动作：结束要等录制进程收尾写完文件（macOS 8s / Windows 15s）
const SESSION_ACTION_TIMEOUT_MS: u64 = 20_000;

pub struct KernelOptions {
    pub data_root: PathBuf,
    /// 出厂插件根目录（可多个；开发态默认就是仓库根的 `plugins/`）
    pub builtin_roots: Vec<PathBuf>,
    pub ui_dist_dir: Option<PathBuf>,
    pub ui_dev_url: Option<String>,
    pub version: String,
    /// 壳 ↔ 内核 stdio JSON-RPC 的写入端（main 提供 `println!`；测试可注入假写入）
    pub link_writer: crate::link::OutputFn,
}

pub struct Kernel {
    opts: KernelOptions,
    pub bus: EventBus,
    pub config: Arc<ConfigStore>,
    pub audit: Arc<AuditLog>,
    pub history: Arc<HistoryStore>,
    pub overrides: Arc<OverrideStore>,
    pub plugin_settings: Arc<PluginSettingStore>,
    pub registry: Arc<CommandRegistry>,
    pub hub: Arc<SearchResultHub>,
    pub sessions: Arc<SessionManager>,
    pub pipeline: Arc<Pipeline>,
    pub servers: Arc<PluginServerPool>,
    pub link: crate::link::ShellLink,
    pub storage: Arc<PluginStorage>,
    pub quicklinks: Arc<QuicklinkStore>,
    pub primitives: Arc<Primitives>,
    pub host_ui: Arc<HostUiBridge>,
    pub exec: Arc<ScriptRuntime>,
    pub plugins: Arc<PluginManager>,
    pub search: Arc<SearchEngine>,
    pub bridge: Arc<BridgeDispatcher>,
    pub visibility: Arc<WindowVisibility>,
    pub stats: Arc<SystemStatsSampler>,
    pub admin: Arc<PluginAdmin>,
    /// 内核热更新（v0.1.0）：路由 / 中间件 / 事件订阅的 generation 切换 + 二进制热替换。
    pub hot: Arc<HotUpdate>,
    pub sse: SseHub,
    log: LogFn,
    ui: Mutex<Option<UiServer>>,
    ui_port: AtomicU16,
    ready: AtomicBool,
    quitting: AtomicBool,
    started: AtomicBool,
    /// 剪贴板监听的**当前实际状态**（plugin-spec §8.1）：幂等地开/关，避免每次插件变动都打扰壳
    clipboard_watch: AtomicBool,
    /// 三通道更新摘要缓存（应用 / 内核 / 出厂插件，落盘于 `<dataRoot>/hot/update-state.json`）：
    /// 供主界面底栏轻胶囊、托盘菜单与设置页共用；绝不自动下载 / 替换 / 重启。
    update_summary: std::sync::RwLock<UpdateSummaryCache>,
    /// 应用更新执行中（防重入：托盘与「关于」页可能同时触发）
    app_update_busy: AtomicBool,
    /// 托盘「进行中会话」区：插件 id → 最近一次采样（走字靠内核本地时钟，见 `probe_sessions`）
    tray_sessions: Mutex<std::collections::HashMap<String, SessionRuntime>>,
    /// 状态采样在飞（防重入：命令执行的钩子与守护拍子可能撞上）
    session_probing: AtomicBool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSummaryCache {
    #[serde(default)]
    checked_at: i64,
    #[serde(default)]
    app: Option<Value>,
    #[serde(default)]
    kernel: Option<Value>,
    #[serde(default)]
    plugins: Vec<Value>,
}

impl UpdateSummaryCache {
    fn total_count(&self) -> usize {
        usize::from(self.app.is_some()) + usize::from(self.kernel.is_some()) + self.plugins.len()
    }

    fn signature(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(latest) = self.app.as_ref().and_then(|v| v.get("latest")).and_then(Value::as_str) {
            parts.push(format!("app:{latest}"));
        }
        if let Some(latest) = self.kernel.as_ref().and_then(|v| v.get("latest")).and_then(Value::as_str) {
            parts.push(format!("kernel:{latest}"));
        }
        let mut plugin_parts: Vec<String> = self
            .plugins
            .iter()
            .filter_map(|item| {
                let id = item.get("id").and_then(Value::as_str)?;
                let latest = item.get("latest").and_then(Value::as_str)?;
                Some(format!("{id}@{latest}"))
            })
            .collect();
        plugin_parts.sort();
        if !plugin_parts.is_empty() {
            parts.push(format!("plugins:{}", plugin_parts.join(",")));
        }
        parts.join("|")
    }

    fn to_json(&self, busy: bool) -> Value {
        json!({
            "checkedAt": self.checked_at,
            "busy": busy,
            "totalCount": self.total_count(),
            "signature": self.signature(),
            "app": self.app,
            "kernel": self.kernel,
            "plugins": self.plugins,
        })
    }
}

/// 托盘里一段进行中的会话（plugin-spec §3.6）。
///
/// 内核只知道四件事：插件给的**有效时长**、是否暂停、能不能暂停 / 结束、动作是否在飞。
/// 时长之外的语义全在插件那侧 —— 内核不认识「录屏」这两个字。
#[derive(Debug, Clone)]
struct SessionRuntime {
    /// 采样时刻的有效录制时长（暂停期间不涨）
    active_ms: u64,
    paused: bool,
    /// 状态词（插件自定义，如「录制中」/「录制暂停」）；缺省用内核的通用词
    state: Option<String>,
    can_pause: bool,
    can_stop: bool,
    /// 采样时刻：两次采样之间由本地时钟接着走，省掉每秒一次 spawn
    sampled_at: std::time::Instant,
    /// 暂停 / 结束动作在飞：托盘里禁点（连点 = 堆一串进程）
    busy: bool,
}

impl SessionRuntime {
    /// 此刻该显示的时长（暂停中 = 停住）
    fn active_ms_now(&self) -> u64 {
        if self.paused {
            self.active_ms
        } else {
            self.active_ms + self.sampled_at.elapsed().as_millis() as u64
        }
    }
}

/// 托盘会话区的一行（渲染与测试共用的纯数据）
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionRow {
    plugin: String,
    label: String,
    paused: bool,
    can_pause: bool,
    can_stop: bool,
    busy: bool,
}

/// 管理面特权服务的宿主实现（v1 `services/settingsHost.ts`）。
pub struct KernelSettingsHost {
    kernel: Arc<Kernel>,
}

impl SettingsHost for KernelSettingsHost {
    fn get_config(&self) -> Value {
        serde_json::to_value(self.kernel.config.get()).unwrap_or(Value::Null)
    }

    fn patch_config(&self, patch: Value) -> BoxFuture<Result<Value>> {
        let kernel = self.kernel.clone();
        Box::pin(async move { kernel.patch_config(patch).await })
    }

    fn set_autostart(&self, enabled: bool) -> BoxFuture<Result<()>> {
        let kernel = self.kernel.clone();
        Box::pin(async move {
            kernel.patch_config(json!({ "autostart": enabled })).await?;
            Ok(())
        })
    }

    fn set_history_limit(&self, limit: i64) -> BoxFuture<Result<()>> {
        let kernel = self.kernel.clone();
        Box::pin(async move {
            kernel.patch_config(json!({ "historyLimit": limit })).await?;
            Ok(())
        })
    }

    fn list_plugins(&self) -> BoxFuture<Result<Vec<Value>>> {
        let plugins = self.kernel.plugins.clone();
        Box::pin(async move { Ok(plugins.info()) })
    }

    fn plugin_action(&self, action: String, payload: Value) -> BoxFuture<Result<Value>> {
        let kernel = self.kernel.clone();
        Box::pin(async move { kernel.plugin_action(&action, &payload).await })
    }

    fn export_logs(&self, scope: String) -> BoxFuture<Result<Value>> {
        let kernel = self.kernel.clone();
        Box::pin(async move { kernel.export_logs(&scope).await })
    }

    fn query_audit(&self, limit: usize) -> Vec<Value> {
        self.kernel
            .audit
            .query(None, None, None, limit)
            .into_iter()
            .map(|record| serde_json::to_value(record).unwrap_or(Value::Null))
            .collect()
    }

    fn clear_audit(&self) {
        self.kernel.audit.clear();
    }

    fn clear_history(&self) {
        self.kernel.history.clear_history();
        self.kernel.bus.emit(names::HISTORY_CHANGED, &json!({}));
    }

    fn open_data_dir(&self) -> BoxFuture<Result<()>> {
        let primitives = self.kernel.primitives.clone();
        let data_root = self.kernel.opts.data_root.clone();
        Box::pin(async move { primitives.shell_open_path("kernel", &data_root.to_string_lossy()).await })
    }

    fn reveal_path(&self, target: String) -> BoxFuture<Result<()>> {
        let primitives = self.kernel.primitives.clone();
        Box::pin(async move { primitives.shell_reveal("kernel", &target).await })
    }

    fn host_info(&self) -> Value {
        json!({
            "version": self.kernel.version(),
            // 内核热更新机制版本（v0.1.0）：插件侧用它判断「这个更新包我装不装得了」
            "hotVersion": crate::hot::HOT_UPDATE_VERSION,
            "platform": platform_string(),
            "dataRoot": self.kernel.data_root(),
            // v2 没有 Node 运行时：字段保留（UI「关于」面板在显示它），值给「—」
            "node": "—",
        })
    }
}

impl Kernel {
    pub fn new(opts: KernelOptions) -> Arc<Self> {
        let log: LogFn = Arc::new(|level, message| crate::logging::emit(level, message));
        Arc::new_cyclic(|weak: &Weak<Kernel>| {
            let data_root = opts.data_root.clone();
            let version = opts.version.clone();

            let bus = EventBus::new();
            let config = Arc::new(ConfigStore::new(&data_root));
            let audit = Arc::new(AuditLog::new(&data_root));
            let history = Arc::new(HistoryStore::new(&data_root));
            let overrides = Arc::new(OverrideStore::new(&data_root));
            let plugin_settings = Arc::new(PluginSettingStore::new(&data_root));
            let registry = Arc::new(CommandRegistry::new());
            let hub = Arc::new(SearchResultHub::new());
            let sessions = Arc::new(SessionManager::new());
            let pipeline = Arc::new(Pipeline::new());
            let storage = Arc::new(PluginStorage::new(&data_root, audit.clone()));
            let quicklinks = Arc::new(QuicklinkStore::new(&data_root, audit.clone()));
            let servers = Arc::new(PluginServerPool::new(log.clone()));
            let link = crate::link::ShellLink::new(opts.link_writer.clone());
            let primitives = Arc::new(Primitives::new(link.clone(), audit.clone()));
            let sse = SseHub::new(256);

            // 壳的显隐回调：hostUi 的 hide 要落到「广播 + 等回执 + 兜底」
            let host_ui = {
                let weak = weak.clone();
                let hide: Arc<dyn Fn() -> BoxFuture<Result<()>> + Send + Sync> = Arc::new(move || {
                    let weak = weak.clone();
                    Box::pin(async move {
                        match weak.upgrade() {
                            Some(kernel) => kernel.hide_window_animated().await,
                            None => Ok(()),
                        }
                    })
                });
                Arc::new(HostUiBridge::new(bus.clone(), audit.clone(), hide))
            };

            // 状态条要「启动台一共占多少」：壳那一半得点名要（app.usage）
            let stats = {
                let primitives = primitives.clone();
                Arc::new(SystemStatsSampler::new(Arc::new(move || {
                    let primitives = primitives.clone();
                    Box::pin(async move {
                        primitives.app_usage().await.map(|usage| ShellAppUsage { rss: usage.rss, cpu_ms: usage.cpu_ms })
                    }) as BoxFuture<Option<ShellAppUsage>>
                })))
            };

            let exec = {
                let weak_for_caps = weak.clone();
                let weak_for_dir = weak.clone();
                let weak_for_settings = weak.clone();
                let weak_for_failure = weak.clone();
                let weak_for_success = weak.clone();
                let weak_for_rpc = weak.clone();
                let storage_for_rpc = storage.clone();
                let root_for_data = data_root.clone();
                Arc::new(ScriptRuntime::new(RuntimeOptions {
                    capabilities_of: Arc::new(move |id| {
                        weak_for_caps.upgrade().map(|kernel| kernel.plugins.capabilities_of(id)).unwrap_or_default()
                    }),
                    data_root: data_root.clone(),
                    resolve_plugin_dir: Arc::new(move |plugin_id| {
                        weak_for_dir.upgrade().and_then(|kernel| kernel.plugins.dir_of(plugin_id))
                    }),
                    data_path_for: Arc::new(move |plugin_id| plugin_data_path(&root_for_data, plugin_id)),
                    settings_for: Arc::new(move |plugin_id| {
                        weak_for_settings.upgrade().map(|kernel| kernel.plugins.settings_of(plugin_id)).unwrap_or_default()
                    }),
                    handle_rpc: Arc::new(move |plugin_id: String, method: String, params: Value| {
                        let weak = weak_for_rpc.clone();
                        let storage = storage_for_rpc.clone();
                        Box::pin(async move {
                            let Some(rest) = method.strip_prefix("storage.") else {
                                return Err(KernelError::not_found(format!("未知脚本 RPC：{method}")));
                            };
                            let Some(kernel) = weak.upgrade() else {
                                return Err(KernelError::new("INTERNAL", "内核已释放"));
                            };
                            // 转发与 view 桥共用同一实现（PluginStorage.call），这里只做能力校验
                            if !kernel.plugins.capabilities_of(&plugin_id).contains("storage") {
                                return Err(KernelError::new("CAPABILITY_DENIED", "未声明能力：storage"));
                            }
                            storage.call(&plugin_id, "script", rest, &params).await
                        }) as BoxFuture<Result<Value>>
                    }),
                    on_failure: Arc::new(move |plugin_id: &str, command: &str| {
                        if let Some(kernel) = weak_for_failure.upgrade() {
                            kernel.plugins.note_failure(plugin_id, command);
                        }
                    }),
                    on_success: Arc::new(move |plugin_id: &str| {
                        if let Some(kernel) = weak_for_success.upgrade() {
                            kernel.plugins.note_success(plugin_id);
                        }
                    }),
                    // 预算超时后才回来的搜索结果：写进 hub 并补位推送（v1 在这里丢弃）
                    on_late_result: {
                        let weak = weak.clone();
                        Arc::new(move |plugin_id: &str, token: u64, raw: Vec<Value>| {
                            let Some(kernel) = weak.upgrade() else { return };
                            let items: Vec<ResultItem> = raw
                                .into_iter()
                                .filter_map(|value| serde_json::from_value(value).ok())
                                .collect();
                            if items.is_empty() {
                                return;
                            }
                            if !kernel.hub.accept(Some(token), plugin_id, items, SetMode::Set) {
                                return;
                            }
                            kernel.search.emit_results(token);
                        })
                    },
                }))
            };

            let plugins = {
                let weak_for_changed = weak.clone();
                let exec_for_entry = exec.clone();
                Arc::new(PluginManager::new(PluginManagerDeps {
                    data_root: data_root.clone(),
                    builtin_roots: opts.builtin_roots.clone(),
                    config: config.clone(),
                    overrides: overrides.clone(),
                    plugin_settings: plugin_settings.clone(),
                    audit: audit.clone(),
                    bus: bus.clone(),
                    registry: registry.clone(),
                    sessions: sessions.clone(),
                    servers: servers.clone(),
                    exec: exec.clone(),
                    resolve_entry: Arc::new(move |plugin_id, command| exec_for_entry.resolve_entry(plugin_id, command)),
                    log: log.clone(),
                    on_changed: Arc::new(move || {
                        if let Some(kernel) = weak_for_changed.upgrade() {
                            // 托盘菜单随插件状态刷新（v1 的 `onChanged: () => void this.registerTray()`）
                            tokio::spawn(async move { kernel.refresh_tray().await });
                        }
                    }),
                }))
            };

            {
                // 底座基础能力（essential）的调用不进审计：等价于底座自身行为，且调用量大
                let plugins = plugins.clone();
                audit.set_exempt(move |plugin_id| plugins.is_essential(plugin_id));
            }

            let search = {
                let plugins_for_title = plugins.clone();
                let sources = plugins.clone();
                let plugins_for_base = plugins.clone();
                let plugins_for_alive = plugins.clone();
                Arc::new(SearchEngine::new(SearchDeps {
                    is_primary: Arc::new(move |id| sources.is_declared_essential(id)),
                    registry: registry.clone(),
                    hub: hub.clone(),
                    history: history.clone(),
                    exec: exec.clone(),
                    bus: bus.clone(),
                    config: config.clone(),
                    sessions: sessions.clone(),
                    plugin_title_of: Arc::new(move |plugin_id| plugins_for_title.title_of(plugin_id)),
                    plugin_base_url: Arc::new(move |plugin_id| plugins_for_base.base_url_for(plugin_id)),
                    is_result_alive: Arc::new(move |plugin_id, command| plugins_for_alive.is_result_alive(plugin_id, command)),
                }))
            };

            let bridge = {
                let weak_for_invoke = weak.clone();
                let weak_for_settings = weak.clone();
                let plugins_for_caps = plugins.clone();
                Arc::new(BridgeDispatcher::new(BridgeDeps {
                    sessions: sessions.clone(),
                    registry: registry.clone(),
                    hub: hub.clone(),
                    audit: audit.clone(),
                    storage: storage.clone(),
                    primitives: primitives.clone(),
                    host_ui: host_ui.clone(),
                    quicklinks: quicklinks.clone(),
                    exec: exec.clone(),
                    version: version.clone(),
                    platform: platform_string(),
                    data_root: data_root.clone(),
                    invoke_command: Arc::new(move |id: String, args: Option<Value>, source: &'static str| {
                        let weak = weak_for_invoke.clone();
                        Box::pin(async move {
                            let Some(kernel) = weak.upgrade() else {
                                return Err(KernelError::new("INTERNAL", "内核已释放"));
                            };
                            Ok(serde_json::to_value(kernel.invoke(&id, args, source).await).unwrap_or(Value::Null))
                        }) as BoxFuture<Result<Value>>
                    }),
                    capabilities_of: Arc::new(move |plugin_id| plugins_for_caps.capabilities_of(plugin_id)),
                    settings_for: Some(Arc::new(move |plugin_id: &str| {
                        let kernel = weak_for_settings.upgrade()?;
                        Some(Arc::new(SettingsService::new(
                            Arc::new(KernelSettingsHost { kernel }) as Arc<dyn SettingsHost>,
                            plugin_id,
                        )))
                    })),
                }))
            };

            {
                let weak_for_invoker = weak.clone();
                registry.bind_invoker(Arc::new(move |id: String, args: Option<Value>, source: String| {
                    let weak = weak_for_invoker.clone();
                    Box::pin(async move {
                        match weak.upgrade() {
                            Some(kernel) => kernel.invoke(&id, args, &source).await,
                            None => ActionResult::failure("host", "INTERNAL", "内核已释放"),
                        }
                    }) as BoxFuture<ActionResult>
                }));
            }

            let visibility = WindowVisibility::new(
                Arc::new(primitives.clone()) as Arc<dyn VisibilityPrimitives>,
                bus.clone(),
            );

            let admin = Arc::new(PluginAdmin::new(PluginAdminDeps {
                plugins: plugins.clone(),
                overrides: overrides.clone(),
                plugin_settings: plugin_settings.clone(),
                config: config.clone(),
                primitives: primitives.clone(),
            }));

            // 热更新管理器：builder 走 Weak<Kernel>（装配期不能拿强引用 —— 会形成 Arc 环）
            let hot = {
                let weak = weak.clone();
                let dir = data_root.join("hot");
                let log = crate::hot::HotLog::new(&dir);
                let builder: crate::hot::TreeBuilder = Arc::new(move |spec: &HotSpec| {
                    let kernel = weak.upgrade().ok_or_else(|| KernelError::internal("内核已释放"))?;
                    kernel.build_hot_tree(spec)
                });
                Arc::new(HotUpdate::new(dir, log, bus.clone(), builder))
            };

            Kernel {
                opts,
                bus,
                config,
                audit,
                history,
                overrides,
                plugin_settings,
                registry,
                hub,
                sessions,
                pipeline,
                servers,
                link,
                storage,
                quicklinks,
                primitives,
                host_ui,
                exec,
                plugins,
                search,
                bridge,
                visibility,
                stats,
                admin,
                hot,
                sse,
                log,
                ui: Mutex::new(None),
                ui_port: AtomicU16::new(0),
                ready: AtomicBool::new(false),
                quitting: AtomicBool::new(false),
                started: AtomicBool::new(false),
                clipboard_watch: AtomicBool::new(false),
                update_summary: std::sync::RwLock::new(UpdateSummaryCache::default()),
                app_update_busy: AtomicBool::new(false),
                tray_sessions: Mutex::new(std::collections::HashMap::new()),
                session_probing: AtomicBool::new(false),
            }
        })
    }

    pub fn data_root(&self) -> String {
        self.opts.data_root.to_string_lossy().to_string()
    }

    pub fn data_root_path(&self) -> &Path {
        &self.opts.data_root
    }

    pub fn version(&self) -> String {
        self.opts.version.clone()
    }

    pub fn ui_port(&self) -> u16 {
        self.ui_port.load(Ordering::SeqCst)
    }

    pub fn log(&self, level: &'static str, message: &str) {
        (self.log)(level, message);
    }

    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::SeqCst);
        // 走到「就绪」= 本次启动成功：确认二进制热更新（清 pending 台账）
        if let Some(detail) = self.hot.mark_boot_success() {
            self.log("info", &detail);
        }
        // 壳执行过替换吗？（Windows 路线：换核发生在壳里 —— 不回执的话「成没成」在日志里是一片空白）
        if let Some(result) = self.hot.take_swap_result() {
            self.hot.log().append(json!({
                "type": "binary",
                "result": result.result,
                "stage": "shell-swap",
                "detail": result.detail,
                "at": result.at,
            }));
            self.log("info", &format!("[hot] 壳替换回执：{}（{}）", result.result, result.detail));
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// 管理面（internal 插件）特权服务。
    pub fn settings_service(self: &Arc<Self>, plugin_id: &str) -> Arc<SettingsService> {
        Arc::new(SettingsService::new(
            Arc::new(KernelSettingsHost { kernel: self.clone() }) as Arc<dyn SettingsHost>,
            plugin_id,
        ))
    }

    // ── 诊断日志导出（设置页「导出日志」）────────────────────────────

    /// 把内核日志 + 插件状态 + 审计摘要汇总成一个文本文件（用户可发给开发者 / AI 助手排查）。
    ///
    /// - `scope = "session"`：本次内核运行期（内存环形缓冲，最近 `RING_SIZE` 条）；
    /// - `scope = "all"`：`<dataRoot>/logs/kernel.log`（跨运行，含轮转的上一代）+ `audit-*.jsonl`。
    ///
    /// 文件落 `<dataRoot>/logs/exports/`（只保留最近 10 份），并尽量在访达 / 资源管理器中显示；
    /// `revealed = false` 只表示「没能帮你打开文件管理器」（壳未连接等），文件本身已经写好。
    pub async fn export_logs(self: &Arc<Self>, scope: &str) -> Result<Value> {
        let scope = if scope == "all" { "all" } else { "session" };
        let now = crate::util::now_ms();

        let (log_body, log_count, log_truncated) = self.collect_kernel_log(scope);
        let (audit_lines, audit_truncated) = self.collect_audit(scope);

        let plugins = self.plugins.info();
        let mut active = 0usize;
        let mut disabled = 0usize;
        let mut broken = 0usize;
        let mut plugin_lines: Vec<String> = Vec::with_capacity(plugins.len());
        for plugin in &plugins {
            let id = plugin.get("id").and_then(Value::as_str).unwrap_or("?");
            let version = plugin.get("version").and_then(Value::as_str).unwrap_or("?");
            let state = plugin.get("state").and_then(Value::as_str).unwrap_or("?");
            match state {
                "active" | "degraded" => active += 1,
                "disabled" => disabled += 1,
                _ => broken += 1,
            }
            let mut line = format!("{id} v{version} [{state}]");
            if let Some(error) = plugin.get("error").and_then(Value::as_str) {
                line.push_str(&format!(" —— {error}"));
            }
            plugin_lines.push(line);
        }

        let mut text = String::new();
        text.push_str("Chassis 内核诊断日志\n");
        text.push_str("====================\n");
        text.push_str(&format!("导出时间：{}\n", crate::logging::format_local(now)));
        text.push_str(&format!(
            "导出范围：{}\n",
            if scope == "all" {
                "全部日志（跨运行；单次导出最多取日志 2MB / 审计 3000 条）"
            } else {
                "最近一次会话（本次内核运行）"
            }
        ));
        text.push_str(&format!("内核版本：{}（热更新机制 {}）\n", self.version(), crate::hot::HOT_UPDATE_VERSION));
        text.push_str(&format!("平台：{} / {} · 内核 pid {}\n", platform_string(), std::env::consts::ARCH, std::process::id()));
        text.push_str(&format!("数据目录：{}\n", self.data_root()));
        text.push_str(&format!("本次会话开始：{}\n", crate::logging::format_local(crate::logging::session_start_ms())));
        if let Some(path) = crate::logging::log_path() {
            text.push_str(&format!("内核日志文件：{}\n", path.display()));
        }
        text.push_str(&format!("插件：{} 个（{active} 激活 / {disabled} 禁用 / {broken} 异常）\n", plugins.len()));
        text.push_str("说明：本文件由「设置 → 关于 → 导出日志」生成，含内核日志、插件状态与审计摘要；壳日志在同目录的 shell.log。\n");
        text.push_str("注意：内容可能包含本机路径与插件日志，请只发送给可信对象。\n");

        text.push_str("\n── 插件状态 ─────────────────────────────\n");
        text.push_str(&plugin_lines.join("\n"));
        text.push('\n');

        text.push_str(&format!(
            "\n── 内核日志（{log_count} 条{}）──────────────────\n",
            if log_truncated { "，已截断至最近一段" } else { "" }
        ));
        text.push_str(&log_body);
        if !text.ends_with('\n') {
            text.push('\n');
        }

        text.push_str(&format!(
            "\n── 审计日志（{} 条{}）──────────────────\n",
            audit_lines.len(),
            if scope == "all" { "，来自 audit-*.jsonl" } else { "，来自本次运行的内存缓冲" }
        ));
        if audit_truncated {
            text.push_str("（仅保留最近 3000 条）\n");
        }
        text.push_str(&audit_lines.join("\n"));
        text.push('\n');

        let filename = format!("chassis-logs-{scope}-{}.txt", crate::logging::format_stamp(now));
        let path = crate::logging::write_export_file(&filename, &text)
            .map_err(|err| KernelError::new("INTERNAL", format!("写入导出文件失败：{err}")))?;
        let revealed = self.primitives.shell_reveal("kernel", &path.to_string_lossy()).await.is_ok();

        Ok(json!({
            "ok": true,
            "scope": scope,
            "filename": filename,
            "path": path.to_string_lossy(),
            "bytes": text.len(),
            "entries": log_count,
            "auditEntries": audit_lines.len(),
            "truncated": log_truncated || audit_truncated,
            "revealed": revealed,
        }))
    }

    /// 内核日志正文：session = 内存环形缓冲；all = kernel.log（含轮转的 kernel.log.1）。
    fn collect_kernel_log(&self, scope: &str) -> (String, usize, bool) {
        if scope == "all" {
            let (content, truncated) = crate::logging::read_log_file(crate::logging::EXPORT_READ_MAX_BYTES);
            if !content.trim().is_empty() {
                let count = content.lines().count();
                return (content, count, truncated);
            }
            // 文件不可用（未 init / 权限问题）时回落到本次会话，别导出空内容
        }
        let (lines, truncated) = crate::logging::session_lines();
        let count = lines.len();
        (lines.join("\n"), count, truncated)
    }

    /// 审计摘要：session = 内存环形缓冲；all = `audit-*.jsonl`（滚动 7 天，按日期升序拼接）。
    fn collect_audit(&self, scope: &str) -> (Vec<String>, bool) {
        if scope != "all" {
            let records = self.audit.query(None, None, None, crate::audit::RING_SIZE);
            return (records.iter().map(Self::audit_line).collect(), false);
        }
        const MAX_LINES: usize = 3000;
        let Ok(entries) = std::fs::read_dir(self.data_root_path().join("logs")) else {
            return (Vec::new(), false);
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                name.starts_with("audit-") && name.ends_with(".jsonl")
            })
            .collect();
        files.sort();
        let mut lines: Vec<String> = Vec::new();
        for path in files {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            for raw in text.lines() {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<crate::contract::AuditRecord>(trimmed) {
                    Ok(record) => lines.push(Self::audit_line(&record)),
                    Err(_) => lines.push(format!("（无法解析的审计行）{}", trimmed.chars().take(200).collect::<String>())),
                }
            }
        }
        let truncated = lines.len() > MAX_LINES;
        if truncated {
            lines.drain(0..lines.len() - MAX_LINES);
        }
        (lines, truncated)
    }

    fn audit_line(record: &crate::contract::AuditRecord) -> String {
        let mut line = format!(
            "{} [{}] {} · {}ms · {}",
            crate::logging::format_local(record.ts),
            record.plugin_id,
            record.method,
            record.ms,
            if record.ok { "ok" } else { "err" }
        );
        if !record.capability.is_empty() {
            line.push_str(&format!(" · 需要能力 {}", record.capability));
        }
        if let Some(error) = &record.error {
            line.push_str(&format!(" —— {}：{}", error.code, error.message));
        }
        line
    }

    // ── 生命周期 ────────────────────────────────────────────────

    pub async fn start(self: &Arc<Self>) -> Result<()> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        self.config.init().map_err(|err| KernelError::new("INTERNAL", err.to_string()))?;
        let config = self.config.load();
        // 覆盖层要在插件装配（plugins.init）之前就位，否则首轮注册拿不到用户别名
        self.overrides.load();
        // 设置值同理：搜索子进程的预热在装配期就发生，晚加载会让首个子进程读到空设置
        self.plugin_settings.load();
        self.audit.init();
        self.history.load(config.history_limit);
        // 插件改过 id：历史 / 固定项里的旧 pluginId 与 key 前缀一次性迁移
        let (history_migrated, pinned_migrated) = self.history.migrate_plugin_ids(&legacy_id_to_current());
        if history_migrated > 0 || pinned_migrated > 0 {
            self.log(
                "info",
                &format!("历史 / 固定项插件 id 迁移：历史 {history_migrated} 条、固定 {pinned_migrated} 条"),
            );
        }

        self.host_ui.set_theme(if config.theme == "light" { "light" } else { "dark" });

        // 落盘循环：历史 / 固定（500ms 合并）与插件存储（200ms 合并）——
        // 两处写入都只标脏，没有这两个循环就永远不会落盘
        {
            let history = self.history.clone();
            tokio::spawn(async move { history.flush_loop().await });
        }
        tokio::spawn(self.storage.clone().flush_loop());

        // 热更新：先加载持久化的 spec（current.json）建成第 1 代，UI 服务才有路由树可挂
        self.hot.boot().map_err(|err| KernelError::new("INTERNAL", format!("热更新初始化失败：{}", err.message)))?;
        self.start_ui_server().await?;
        self.plugins.init().await;
        self.plugins.start_watcher();
        // 插件已装配完：现在才知道有没有人订阅剪贴板（plugin-spec §8.1）
        self.sync_clipboard_watch().await;

        // 清单声明 `history: false` 的插件（底座自身入口）：光「以后不写」不够 ——
        // 界面上那条旧记录会一直留着，看起来就是「改了没生效」
        let dropped = self.history.drop_history_by(|plugin_id| self.plugins.excludes_history(plugin_id));
        if dropped > 0 {
            self.log("info", &format!("最近使用清理：摘掉 {dropped} 条「不计入历史」插件的条目"));
        }

        // 会话回收：关闭时把理由一起广播给 UI（`reload` ⇒ 重载完成后重开页面，其余 ⇒ 卸载 iframe）。
        // disper 不保存：订阅活到进程结束（drop 句柄不会取消订阅）
        {
            let bus = self.bus.clone();
            let primitives = self.primitives.clone();
            let _disposer = self.sessions.on(Arc::new(move |session, kind, reason| {
                if kind != crate::session::SessionEvent::Close {
                    return;
                }
                // 会话结束 ⇒ 对应的独立窗口也收掉（用户关窗那条路反过来：窗口关 → 会话关）。
                // 幂等：窗口不存在时壳直接返回成功。
                let sid = session.sid.clone();
                let primitives = primitives.clone();
                tokio::spawn(async move {
                    let _ = primitives.close_detached(&sid).await;
                });
                bus.emit(
                    names::SESSION_CLOSED,
                    &json!({
                        "sid": session.sid,
                        "pluginId": session.plugin_id,
                        "command": session.command,
                        "reason": reason.map(|value| value.as_str()).unwrap_or("close"),
                    }),
                );
            }));
        }

        self.load_update_state();
        self.refresh_tray().await;
        self.apply_hotkey(&config).await;
        if config.autostart {
            let _ = self.primitives.set_autostart(true).await;
        }

        // 状态条第一次被读到时就能给出有意义的差分（否则首个 CPU 读数只能是 0）
        self.stats.warmup().await;

        self.log("info", &format!("内核就绪：UI http://127.0.0.1:{}，数据目录 {}", self.ui_port(), self.data_root()));

        // 三通道（应用 / 内核 / 出厂插件）更新检查守护：启动 90s 后按 12h 周期判定。
        // **只检查并提示**（展开态底栏轻胶囊 + 托盘 + 设置页），更新由用户手动确认（默认开，见 config.autoUpdateCheck）
        self.spawn_app_update_check();
        self.spawn_session_watch();
        Ok(())
    }

    fn server_options(&self) -> ServerOptions {
        ServerOptions {
            ui_dist_dir: self.opts.ui_dist_dir.clone(),
            ui_dev_url: self.opts.ui_dev_url.clone(),
            allowed_origins: self.opts.ui_dev_url.as_deref().and_then(origin_of).into_iter().collect(),
            port: 0,
        }
    }

    /// 构建一整棵热更新路由树（业务路由 + 扩展路由 + infra 静态 + CORS + 热中间件）。
    ///
    /// 由 `HotUpdate` 的 builder 回调调用：**每次 apply 都重新构建**（含新的中间件配置），
    /// 构建 / 自检失败都不会动当前代。
    pub fn build_hot_tree(self: &Arc<Self>, spec: &HotSpec) -> Result<axum::Router> {
        let options = self.server_options();
        let infra = InfraState::new(self.sse.clone(), &options);
        let policy = crate::api::RoutePolicy::from_spec(spec);
        // CORS 必须挂在整个 merge 完的树上（业务路由在 api::router_with 里，挂 infra_router 上覆盖不到）
        let router = crate::api::router_with(&policy, spec)
            .merge(crate::http::server::infra_router::<Arc<Kernel>>(infra.clone()));
        let router = crate::http::server::with_cors(router, infra);
        let ctx = HotMiddlewareCtx {
            inflight: self.hot.inflight_counter(),
            log: self.hot.log().clone(),
            config: spec.middleware.clone(),
        };
        let router = router.layer(axum::middleware::from_fn_with_state(ctx, crate::hot::middleware::hot_middleware));
        Ok(router.with_state(self.clone()))
    }

    async fn start_ui_server(self: &Arc<Self>) -> Result<u16> {
        let options = self.server_options();

        // bus → SSE（UI 与插件页的事件都从这里扇出）
        {
            let sse = self.sse.clone();
            self.bus.set_sink(Arc::new(move |event, payload| sse.broadcast(event, payload)));
        }

        // listener 上挂**分发层**（不是某一棵具体的树）：热更新换代时 listener 不用动，
        // 每个请求由分发层现取当前代 —— 这才让路由 / 中间件的热替换真正生效。
        let router = crate::hot::dispatch_router(self.hot.clone());
        let server = serve(router, self.sse.clone(), options, self.log.clone()).await?;
        self.ui_port.store(server.port, Ordering::SeqCst);
        *self.ui.lock().unwrap_or_else(|err| err.into_inner()) = Some(server);
        Ok(self.ui_port())
    }

    pub async fn stop(self: &Arc<Self>) {
        // 收尾时把还没落地的隐藏丢掉：否则定时器会在 UI 服务停掉之后再去敲壳
        self.cancel_pending_hide().await;
        self.plugins.dispose().await;
        self.exec.shutdown().await;
        self.servers.stop_all().await;
        self.history.flush();
        self.storage.flush_all();
        let server = self.ui.lock().unwrap_or_else(|err| err.into_inner()).take();
        if let Some(mut server) = server {
            server.stop().await;
        }
        self.started.store(false, Ordering::SeqCst);
    }

    /// 退出内核的**唯一收口**：托盘「退出」、`/api/app/quit`、壳的 `app/shutdown` 全走这里。
    ///
    /// 统一为：广播退出（UI 先知道）→ 收尾 → 回请壳退出（壳发起的退出不必回请）→
    /// 延迟 120ms 让在途响应写出去再 exit。
    pub async fn quit(self: &Arc<Self>, quit_shell: bool) {
        if self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        self.bus.emit(names::SHELL_VISIBILITY, &json!({ "visible": false }));
        self.bus.emit(names::APP_QUIT, &json!({}));
        self.stop().await;
        if quit_shell {
            let _ = self.primitives.quit().await;
        }
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            std::process::exit(0);
        });
    }

    /// 热更新收尾：排空在途请求 → 通知壳 → 优雅退出（壳 `supervise` 会拉起新二进制）。
    ///
    /// 「不中断正在处理的请求」在这里落地：先 `drain`（等在途请求跑完，最长 3s），
    /// 再停服务退出 —— SSE 长连接不计入在途（否则永远等不到 0）。
    pub async fn hot_restart(self: &Arc<Self>, reason: &str) {
        if self.quitting.swap(true, Ordering::SeqCst) {
            return;
        }
        let payload = json!({
            "reason": reason,
            "version": self.version(),
            "pid": std::process::id(),
            "hotVersion": crate::hot::HOT_UPDATE_VERSION,
        });
        self.bus.emit(names::HOT_RESTARTING, &payload);
        self.link.notify("kernel/restarting", Some(payload.clone()));
        self.log("info", &format!("内核热更新重启：{reason}（等待在途请求排空…）"));

        let drained = self.hot.drain(std::time::Duration::from_secs(3)).await;
        if !drained {
            self.log("warn", &format!("在途请求未能排空（剩余 {}），继续重启", self.hot.inflight()));
        }
        // 兜底：stop() 可能被未断开的 SSE 长连接拖住；数据已在 stop() 里 flush 过
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            std::process::exit(0);
        });
        self.stop().await;
    }

    // ── 窗口显隐（状态机在 `WindowVisibility`，这里是薄转发）────────

    pub async fn show_window_animated(self: &Arc<Self>, focus: bool) -> Result<()> {
        let selection = self.visibility.show(focus).await?;
        self.apply_selection(selection.as_deref());
        Ok(())
    }

    /// 唤出时把前台选中的文本带进搜索框（requirements §3.1）。
    ///
    /// 只填**搜索框为空**时的：用户已经开始打字（或开了「保留上次输入」）时覆盖输入是最伤人的
    /// 行为 —— 选中文本大多只是「顺带的上下文」，而正在输的内容是明确意图。
    pub fn apply_selection(&self, text: Option<&str>) -> bool {
        let Some(text) = text else { return false };
        let value = text.trim();
        if value.is_empty() || value.chars().count() > SELECTION_MAX_CHARS {
            return false;
        }
        if !self.host_ui.search_content().trim().is_empty() {
            return false;
        }
        self.host_ui.set_query(value);
        self.bus.emit(names::UI_SEARCH_CONTENT, &json!({ "value": value, "source": "selection" }));
        true
    }

    pub async fn emit_visible_animated(&self, host: Option<Value>) {
        self.visibility.emit_visible_with_host(host).await;
    }

    pub async fn hide_window_animated(self: &Arc<Self>) -> Result<()> {
        self.visibility.hide().await
    }

    /// UI 回执：离场动画的最后一帧已经画出来了 —— 现在可以落地了。
    pub async fn finish_window_hide(self: &Arc<Self>) {
        self.visibility.finish_hide().await;
    }

    pub async fn cancel_pending_hide(&self) {
        self.visibility.cancel_pending_hide().await;
    }

    // ── 命令执行 ────────────────────────────────────────────────

    /// 执行命令（入口：UI / 插件 / 宿主）。
    pub async fn invoke(self: &Arc<Self>, id: &str, args: Option<Value>, source: &str) -> ActionResult {
        let Some(entry) = self.registry.get(id) else {
            return ActionResult::failure("host", "NOT_FOUND", format!("命令不存在：{id}"));
        };
        // 规范 §4.3：插件不能通过公共命令入口调用内部脚本。
        if source == "plugin" && entry.decl.mode == crate::manifest::CommandMode::Script {
            return ActionResult::failure("host", "CAPABILITY_DENIED", "不能直接调用内部脚本");
        }
        if !self.plugins.is_active(&entry.plugin_id) {
            return ActionResult::failure("host", "NOT_FOUND", format!("插件未启用：{}", entry.plugin_id));
        }
        let ctx = ExecContext {
            id: id.to_string(),
            plugin_id: entry.plugin_id.clone(),
            command: entry.decl.name.clone(),
            mode: entry.decl.mode,
            args: args.clone(),
            session: None,
            source: source.to_string(),
            meta: Default::default(),
        };

        let terminal: crate::pipeline::Next = {
            let ctx = ctx.clone();
            let kernel = self.clone();
            Arc::new(move || {
                let ctx = ctx.clone();
                let kernel = kernel.clone();
                Box::pin(async move { kernel.execute(&ctx).await }) as BoxFuture<ActionResult>
            })
        };

        let result = self.pipeline.run(ctx, terminal).await;
        // 会话类命令跑完立刻重采一次：用户在面板里起的录，托盘要马上出现控制项
        // （状态命令自己不用触发 —— 面板轮询它时不必再跟着采一遍）
        if let Some(decl) = self.plugins.session_of(&entry.plugin_id) {
            if decl.status != entry.decl.name {
                self.probe_sessions().await;
                let _ = self.refresh_tray().await;
            }
        }
        // `history: false` 的插件（底座自身入口）不进「最近使用」—— 它们一用就占满整个分区
        if result.ok && result.kind != "host" && !self.plugins.excludes_history(&entry.plugin_id) {
            let key = item_key(&entry.plugin_id, &entry.decl.name, args.as_ref());
            self.history.record(HistoryEntry {
                key: key.clone(),
                plugin_id: entry.plugin_id.clone(),
                command: entry.decl.name.clone(),
                snapshot: crate::contract::ItemSnapshot {
                    title: entry.decl.title.clone(),
                    subtitle: entry.decl.subtitle.clone(),
                    icon: entry.decl.icon.clone(),
                    args: args.clone(),
                    action: None,
                },
            });
            self.bus.emit(names::HISTORY_CHANGED, &json!({ "key": key }));
        }
        result
    }

    async fn execute(self: &Arc<Self>, ctx: &ExecContext) -> ActionResult {
        if self.registry.get(&ctx.id).is_none() {
            return ActionResult::failure("host", "NOT_FOUND", "命令已消失");
        }
        if ctx.mode == crate::manifest::CommandMode::View {
            return self.open_session(&ctx.plugin_id, &ctx.command, ctx.args.clone()).await;
        }
        let timeout_ms = self.plugins.command_timeout_ms(&ctx.plugin_id, &ctx.command);
        match self.exec.run(&ctx.plugin_id, &ctx.command, ctx.args.clone(), timeout_ms).await {
            Ok(data) => ActionResult::with_data("script", data),
            Err(err) => ActionResult::failure("script", &err.code, err.message),
        }
    }

    /// 打开 view 会话（每次打开 = 新会话；生产用插件 listener，开发用 dev server）。
    pub async fn open_session(&self, plugin_id: &str, command: &str, args: Option<Value>) -> ActionResult {
        let (Some(base), Some(origin)) = (self.plugins.base_url_for(plugin_id), self.plugins.session_origin_for(plugin_id))
        else {
            return ActionResult::failure("view", "NOT_FOUND", format!("插件页不可用：{plugin_id}"));
        };
        let port = origin.rsplit(':').next().and_then(|value| value.parse::<u16>().ok()).unwrap_or(0);
        let session = self.sessions.create(plugin_id, command, port);

        let mut params = vec![
            ("sid".to_string(), session.sid.clone()),
            ("cmd".to_string(), command.to_string()),
            ("theme".to_string(), self.host_ui.theme()),
            // 用户主题色：插件页与启动台同色（plugin-spec §5.3）。`#` 由 url_encode 编成 %23。
            // 插件侧自己校验格式，非法值当没给（不能让 URL 上的脏数据写进 CSS 变量）。
            ("accent".to_string(), self.config.get().accent),
            ("token".to_string(), session.token.clone()),
        ];
        if let Some(args) = args.as_ref() {
            if let Ok(serialized) = serde_json::to_string(args) {
                params.push(("args".to_string(), serialized));
            }
        }
        let query: String = params
            .into_iter()
            .map(|(key, value)| format!("{key}={}", url_encode(&value)))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!("{base}/index.html?{query}");
        self.sessions.set_url(&session.sid, &url);

        // 插件页体量声明：透传完整 windowSize Size Hint 供壳层按当前屏 Work Area 动态求解，
        // 同时保留 width / height 参考回退值兼容无壳开发态与历史测试。
        let window_size_decl = self.plugins.window_size_decl_of(plugin_id);
        let (width, height) = window_size_decl.map(|decl| decl.fallback_dimensions()).unwrap_or((720.0, 560.0));
        let keep_alive = self.plugins.command_keep_alive(plugin_id, command);
        let mut payload = json!({
            "sid": session.sid,
            "url": url,
            "pluginId": plugin_id,
            "command": command,
            "title": self.plugins.title_of(plugin_id),
            "width": width,
            "height": height,
            "keepAlive": keep_alive,
        });
        if let Some(decl) = window_size_decl {
            if let Ok(value) = serde_json::to_value(decl) {
                payload["windowSize"] = value;
            }
        }
        let mut result = ActionResult::with_data("view", payload);
        // view 命令保持窗口可见：启动台切换到插件视图（requirements §3.2 二级面板）
        result.hide_launcher = Some(false);
        result
    }

    /// 把某个已打开的插件页移到独立窗口（requirements §3.1「独立窗口」）。
    ///
    /// 会话沿用不重建：宿主只是把 iframe 交出去，独立窗口的 UI 接着用同一个 sid / token。
    /// 窗口 URL 由内核拼（壳不认识 UI 路由，只负责建一个原生窗口）。
    pub async fn detach_session(self: &Arc<Self>, sid: &str) -> Result<Value> {
        let Some(session) = self.sessions.get(sid) else {
            return Err(KernelError::new("NOT_FOUND", "会话不存在（插件页可能已关闭）"));
        };
        let title = self.plugins.title_of(&session.plugin_id);
        let override_size = self
            .config
            .get()
            .window_sizes
            .get(&session.plugin_id)
            .map(|size| (size.width, size.height));
        let window_size_decl = self.plugins.window_size_decl_of(&session.plugin_id);
        let size_hint = window_size_decl.and_then(|decl| serde_json::to_value(decl).ok());
        // 参考尺寸：用户保存值优先，其次清单参考尺寸，最后 720×560；真壳侧会复用 Size Hint + overrideSize 求解器
        let (width, height) = override_size
            .map(|(w, h)| (w as f64, h as f64))
            .or_else(|| window_size_decl.map(|decl| decl.fallback_dimensions()))
            .unwrap_or((720.0, 560.0));
        let url = format!(
            "http://127.0.0.1:{}/?detached=1&sid={}&plugin={}&command={}&title={}&theme={}&view={}",
            self.ui_port(),
            url_encode(sid),
            url_encode(&session.plugin_id),
            url_encode(&session.command),
            url_encode(&title),
            url_encode(&self.host_ui.theme()),
            url_encode(&session.url),
        );
        self.primitives
            .detach_window(sid, &url, &title, width, height, size_hint, override_size)
            .await?;
        Ok(json!({ "ok": true, "sid": sid }))
    }

    /// 执行结果项的 ActionDecl（UI 点击 / Enter）。
    pub async fn run_action(self: &Arc<Self>, action: &Value, source: (&str, &str)) -> ActionResult {
        let plugin_id = source.0;
        let capabilities = self.plugins.capabilities_of(plugin_id);
        let action_type = action.get("type").and_then(Value::as_str).unwrap_or_default();
        match action_type {
            "command" => {
                let command = action.get("command").and_then(Value::as_str).unwrap_or_default();
                let args = action.get("args").cloned();
                self.invoke(&format!("{plugin_id}:{command}"), args, "ui").await
            }
            "invoke" => {
                let target = action.get("pluginId").and_then(Value::as_str).unwrap_or_default();
                let command = action.get("command").and_then(Value::as_str).unwrap_or_default();
                self.invoke(&format!("{target}:{command}"), action.get("args").cloned(), "ui").await
            }
            "open" => {
                if !capabilities.contains("shell.open") {
                    return ActionResult::failure("open", "CAPABILITY_DENIED", "插件未声明 shell.open");
                }
                let target = action.get("target").and_then(Value::as_str).unwrap_or_default();
                let target_kind = action.get("targetKind").and_then(Value::as_str).unwrap_or("url");
                let outcome = if target_kind == "path" || target_kind == "app" {
                    self.primitives.shell_open_path(plugin_id, target).await
                } else {
                    self.primitives.shell_open_url(plugin_id, target).await
                };
                match outcome {
                    Ok(()) => {
                        let mut result = ActionResult::ok("open");
                        result.hide_launcher = Some(true);
                        result
                    }
                    Err(err) => ActionResult::failure("open", &err.code, err.message),
                }
            }
            "copy" => {
                if !capabilities.contains("clipboard.write") {
                    return ActionResult::failure("copy", "CAPABILITY_DENIED", "插件未声明 clipboard.write");
                }
                let text = action.get("text").and_then(Value::as_str).unwrap_or_default();
                match self.primitives.clipboard_write_text(plugin_id, "ui", text).await {
                    Ok(()) => {
                        let mut result = ActionResult::ok("copy");
                        result.hide_launcher = Some(true);
                        result
                    }
                    Err(err) => ActionResult::failure("copy", &err.code, err.message),
                }
            }
            "host" => {
                let method = action.get("method").and_then(Value::as_str).unwrap_or_default();
                if method == "hostUi.setSearchContent" {
                    let value = action.get("value").and_then(Value::as_str).unwrap_or_default();
                    self.host_ui.set_query(value);
                    self.bus.emit(names::UI_SEARCH_CONTENT, &json!({ "value": value }));
                    return ActionResult::ok("host");
                }
                if method == "hostUi.hide" {
                    let _ = self.hide_window_animated().await;
                    let mut result = ActionResult::ok("host");
                    result.hide_launcher = Some(true);
                    return result;
                }
                ActionResult::failure("host", "NOT_FOUND", format!("未知 host 方法：{method}"))
            }
            _ => ActionResult::failure("host", "BAD_ARGS", "未知动作类型"),
        }
    }

    /// 把一个结果项转换为可执行动作（列表项默认动作）。
    pub async fn execute_item(
        self: &Arc<Self>,
        plugin_id: &str,
        item: &ResultItem,
        args: Option<Value>,
        command: Option<&str>,
    ) -> ActionResult {
        let action_type = item.action.get("type").and_then(Value::as_str).unwrap_or_default();
        let action_command = item.action.get("command").and_then(Value::as_str).unwrap_or_default();
        let target_command = command.unwrap_or(if action_type == "command" { action_command } else { "" });

        let mut action = item.action.clone();
        if let Some(args) = args.as_ref() {
            if let Value::Object(object) = &mut action {
                object.insert("args".to_string(), args.clone());
            }
        }
        if !target_command.is_empty() && action_type == "command" && !action_command.is_empty() {
            let args = args.or_else(|| action.get("args").cloned());
            return self.invoke(&format!("{plugin_id}:{action_command}"), args, "ui").await;
        }
        let result = self.run_action(&action, (plugin_id, target_command)).await;
        self.remember_item_result(plugin_id, item, &action, &result);
        result
    }

    /// 非命令结果项（应用 / 文件 / 网址）执行成功也写历史 —— 否则「最近使用」永远只有命令（§7.5）。
    /// key 与搜索侧 `rankPluginItem` 完全一致，最近使用才能和最佳匹配对上号。
    fn remember_item_result(&self, plugin_id: &str, item: &ResultItem, action: &Value, result: &ActionResult) {
        if !result.ok || result.kind == "host" {
            return;
        }
        if self.plugins.excludes_history(plugin_id) {
            return;
        }
        let command = plugin_key_of(item);
        let key = item_key(plugin_id, &command, Some(item.action.get("args").unwrap_or(&item.action)));
        self.history.record(HistoryEntry {
            key: key.clone(),
            plugin_id: plugin_id.to_string(),
            command,
            snapshot: crate::contract::ItemSnapshot {
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                icon: item.icon.clone(),
                args: None,
                action: Some(action.clone()),
            },
        });
        self.bus.emit(names::HISTORY_CHANGED, &json!({ "key": key }));
    }

    /// 供 UI 查询：命令 + 固定 / 最近（空输入的本地快照）。
    pub fn snapshot(&self) -> Value {
        let commands: Vec<Value> = self
            .registry
            .list()
            .iter()
            .filter(|entry| entry.decl.hidden != Some(true))
            .map(|entry| {
                let mut value = json!({
                    "id": entry.id,
                    "pluginId": entry.plugin_id,
                    "pluginTitle": entry.plugin_title,
                    "title": entry.decl.title,
                    "mode": entry.decl.mode.as_str(),
                });
                if let Some(subtitle) = &entry.decl.subtitle {
                    value["subtitle"] = json!(subtitle);
                }
                if let Some(icon) = &entry.decl.icon {
                    value["icon"] = json!(icon);
                }
                if let Some(placeholder) = &entry.decl.placeholder {
                    value["placeholder"] = json!(placeholder);
                }
                value
            })
            .collect();
        json!({
            "commands": commands,
            "pinned": self.history.pinned_list(),
            "recent": self.history.recent(50),
        })
    }

    // ── 配置 / 插件管理 / 托盘 ──────────────────────────────────

    /// 配置写入的**唯一收口**：落盘 → 副作用（历史上限 / 自启 / 热键）→ 广播 `config/changed`。
    ///
    /// 主题 / 主题色 / 密度只有启动台 UI 知道怎么落到 CSS 变量上，漏一次广播 = 用户看到
    /// 「改了没反应」，而配置文件其实早写进去了。别再在调用点上补，收在这里。
    pub async fn patch_config(&self, patch: Value) -> Result<Value> {
        let before = self.config.get();
        let config = self
            .config
            .patch(&patch)
            .map_err(|err| KernelError::new("INTERNAL", err.to_string()))?;
        if config.history_limit != before.history_limit {
            self.history.set_history_limit(config.history_limit);
        }
        if before.extended_search && !config.extended_search {
            for entry in self.registry.contributors() {
                if !self.plugins.is_declared_essential(&entry.plugin_id) {
                    self.exec.release_plugin(&entry.plugin_id).await;
                }
            }
        }
        self.bus.emit(names::CONFIG_CHANGED, &json!({ "config": config }));

        if let Some(enabled) = patch.get("autostart").and_then(Value::as_bool) {
            if config.autostart != before.autostart {
                let _ = self.primitives.set_autostart(enabled).await;
            }
        }
        if patch.get("hotkey").is_some() && config.hotkey.accelerator != before.hotkey.accelerator {
            let hotkey = self.apply_hotkey(&config).await;
            return Ok(json!({ "config": config, "hotkey": hotkey }));
        }
        Ok(json!({ "config": config }))
    }

    /// 插件管理动作（托盘、设置面板、HTTP API 共用同一条路径）。
    pub async fn plugin_action(self: &Arc<Self>, action: &str, payload: &Value) -> Result<Value> {
        // 内核自身的热更新动作：只对 `internal-` 插件开放（`ctx.settings` 的注入闸门见 plugin-spec §3.4）
        if action == "applyKernelUpdate" {
            return self.apply_kernel_update(payload).await;
        }
        // 应用（壳）自更新：同一条闸门。替换与重启全在壳侧（内核不做宿主之外的编排）
        if action == "applyShellUpdate" {
            return self.apply_shell_update(payload).await;
        }
        // 壳自身信息（版本 / 安装位置 / 能否自更新）：更新页决定给不给「更新应用」
        if action == "shellInfo" {
            return Ok(self.shell_info().await);
        }
        // 管理面视图互通（设置 / 插件管理 / 更新中心）：复用与托盘菜单同一条 invoke → ui/openView 链路，
        // 非管理面目标仅允许出厂基础插件已注册的视图。调用方仍由 SettingsService::guard 限制。
        if action == "openView" {
            let command = payload
                .get("command")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            let essential_view = self.registry.get(command).is_some_and(|entry| {
                entry.decl.mode == crate::manifest::CommandMode::View && self.plugins.is_essential(&entry.plugin_id)
            });
            if !command.contains(':') || !(command.starts_with("internal-") || essential_view) {
                return Err(KernelError::bad_args("仅允许管理面命令或基础插件视图"));
            }
            let result = self.invoke(command, None, "host").await;
            let value = serde_json::to_value(&result)
                .map_err(|err| KernelError::internal(format!("序列化视图结果失败：{err}")))?;
            if !result.ok {
                let message = result
                    .error
                    .as_ref()
                    .map(|e| e.message.clone())
                    .unwrap_or_else(|| format!("打开视图失败：{command}"));
                return Err(KernelError::new("OPEN_VIEW_FAILED", message));
            }
            self.bus.emit(names::UI_OPEN_VIEW, &value);
            return Ok(json!({ "ok": true, "command": command }));
        }
        // 更新提示与摘要（托盘菜单、主界面底栏、设置页与更新中心共用）：
        // **一律不自动执行**：检查只负责把可用更新摆在用户面前，下载与替换都等用户确认。
        if action == "appUpdateStatus" {
            return Ok(self.app_update_status());
        }
        if action == "updateSummary" {
            return Ok(self.update_summary());
        }
        if action == "syncUpdateSummary" {
            return Ok(self.sync_update_summary(payload).await);
        }
        if action == "checkAppUpdate" {
            return self.check_app_update().await;
        }
        if action == "applyAppUpdate" {
            return self.apply_app_update(payload).await;
        }
        let result = self.admin.run(action, payload).await;
        // 启用 / 禁用 / 安装 / 卸载都会改变「谁在订阅剪贴板」
        self.sync_clipboard_watch().await;
        result
    }

    /// 应用内核热更新（`internal-store` 的「内核更新」发起）：stage 自检 → 备份 → 原子替换（含 UI）→ 优雅重启。
    ///
    /// 与 `POST /api/hot/binary` 同一条底层路径；**必须由 view 发起**（重启会杀掉正在执行命令的子进程，
    /// 与插件更新的分工完全一致：下载在逻辑层、安装由 view 调 `ctx.settings.pluginAction` 发起）。
    async fn apply_kernel_update(self: &Arc<Self>, payload: &Value) -> Result<Value> {
        let path = payload
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| KernelError::bad_args("path 必填（候选内核二进制的本地路径）"))?
            .to_string();
        let version = payload.get("version").and_then(Value::as_str).unwrap_or_default().to_string();
        let ui = payload.get("uiPath").and_then(Value::as_str).map(std::path::PathBuf::from);
        let restart = payload.get("restart").and_then(Value::as_bool).unwrap_or(true);
        let dir = self.hot.dir().to_path_buf();

        let (staged, report) = match crate::hot::binary::stage(&dir, std::path::Path::new(&path), &version) {
            Ok(value) => value,
            Err(err) => {
                self.hot.log().append(json!({
                    "type": "binary", "result": "rejected", "stage": "probe",
                    "source": format!("pluginAction:{path}"), "detail": err.message,
                }));
                return Err(err);
            }
        };
        let ui_path = crate::hot::binary::peer_ui(ui.as_deref(), &staged);
        // 与 `/api/hot/binary` 同一条判定：执行者看壳自报的能力（Windows 上交给壳在重启间隙换）
        let owner = crate::hot::binary::swap_owner_for(self.shell_can_swap().await);
        let pending = match crate::hot::binary::apply(&dir, &staged, &self.version(), &report.version, ui_path.as_deref(), owner) {
            Ok(pending) => pending,
            Err(err) => {
                self.hot.log().append(json!({
                    "type": "binary", "result": "rejected", "stage": "apply",
                    "source": format!("pluginAction:{path}"), "detail": err.message,
                }));
                return Err(err);
            }
        };
        self.hot.log().append(json!({
            "type": "binary",
            "result": "applied",
            "source": format!("pluginAction:{path}"),
            "from": pending.from_version,
            "to": pending.to_version,
            "ui": pending.ui_target.is_some(),
        }));
        if restart {
            let kernel = self.clone();
            tokio::spawn(async move { kernel.hot_restart("kernel-update").await });
        }
        Ok(json!({
            "ok": true,
            "pending": pending,
            "restartScheduled": restart,
            "note": "内核会优雅重启（等在途请求排空）；新版本若连续两次启动未就绪，下一次启动自动回滚",
        }))
    }

    /// 壳自身信息（`pluginAction('shellInfo')`）：更新页与「能否自更新」判断的唯一来源。
    ///
    /// 壳未连接 ⇒ `{ available: false }`：UI 显示「不可用」，不要拿内核版本凑数
    /// （那会让更新页拿错版本去比对应用通道）。
    /// 壳有没有把「内核换核」交给它执行的能力（`app.info.kernelSwap`，见 `hot::binary::SwapOwner`）。
    ///
    /// 用**壳自报的能力**而不是平台判断：老壳不认识替换台账，必须退回内核自换
    /// （Windows 上会给出明确错误，好过写一份没人执行的台账）。
    pub(crate) async fn shell_can_swap(&self) -> bool {
        self.primitives
            .shell_info()
            .await
            .and_then(|info| info.get("kernelSwap").and_then(Value::as_bool))
            .unwrap_or(false)
    }

    async fn shell_info(&self) -> Value {
        match self.primitives.shell_info().await {
            Some(info) => json!({
                "available": true,
                "version": info.get("shellVersion").and_then(Value::as_str).unwrap_or_default(),
                "hotVersion": info.get("shellHotVersion").and_then(Value::as_str).unwrap_or_default(),
                "platform": info.get("platform").cloned().unwrap_or(Value::Null),
                "arch": info.get("arch").cloned().unwrap_or(Value::Null),
                "bundlePath": info.get("bundlePath").cloned().unwrap_or(Value::Null),
                "updateFailure": info.get("updateFailure").and_then(Value::as_str),
                "canSelfUpdate": info.get("canSelfUpdate").and_then(Value::as_bool).unwrap_or(false),
            }),
            None => json!({ "available": false }),
        }
    }

    /// 应用（壳）自更新（更新页的「更新应用」、托盘与「关于」页的确认更新都汇到这条）：
    /// 把候选安装目录交给壳（macOS `.app` / Windows 绿色版目录，由壳按平台判定）。
    ///
    /// 与内核对侧的分工：下载 / 校验 / 解压在逻辑层（`internal-store` 的 `download-app`，
    /// 审计因此记在它名下），校验候选包 / 备份 / 替换 / 重启在壳侧。壳会在回执之后退出重启 ——
    /// **内核跟着一起重启**（壳退出会停掉内核，新壳再拉起新内核），所以这里不需要额外收尾。
    async fn apply_shell_update(self: &Arc<Self>, payload: &Value) -> Result<Value> {
        let app_path = payload
            .get("appPath")
            .and_then(Value::as_str)
            .ok_or_else(|| KernelError::bad_args("appPath 必填（候选安装目录的本地路径：macOS .app / Windows 绿色版目录）"))?;
        let expected = payload.get("version").and_then(Value::as_str);
        let result = self.primitives.shell_apply_update("internal-store", app_path, expected).await?;
        self.log("info", &format!("应用自更新已交壳执行：{app_path}（即将重启应用）"));
        Ok(result)
    }

    /// 三通道（应用 / 内核 / 出厂插件）更新**检查**的后台守护：
    /// 启动 90s 后核对持久化时间戳，之后按 12 小时周期一轮（每 15 分钟看一眼挂钟避免休眠漂移）。
    ///
    /// 只检查、只提示（展开态底栏轻胶囊 + 托盘菜单 + 设置页）——**不下载、不替换、不重启**。
    /// 所有索引获取、验签与比对全委托给 `internal-store:update` 命令，保持内核零能力。
    pub fn spawn_app_update_check(self: &Arc<Self>) {
        let kernel = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(UPDATE_CHECK_FIRST_DELAY).await;
            let mut last_attempt_ms: i64 = 0;
            loop {
                let now = crate::util::now_ms();
                let last_checked = kernel.update_summary.read().map(|guard| guard.checked_at).unwrap_or(0);
                let interval_due = last_checked == 0 || now.saturating_sub(last_checked) >= UPDATE_CHECK_INTERVAL_MS;
                let retry_due = last_attempt_ms == 0 || now.saturating_sub(last_attempt_ms) >= UPDATE_CHECK_RETRY_MS;
                if interval_due && retry_due {
                    last_attempt_ms = now;
                    if let Err(err) = kernel.try_check_all_updates().await {
                        crate::log_warn!("后台更新检查跳过：{}", err.message);
                    }
                }
                tokio::time::sleep(UPDATE_CHECK_TICK).await;
            }
        });
    }

    fn update_state_path(&self) -> PathBuf {
        self.hot.dir().join(UPDATE_STATE_FILE)
    }

    /// 启动时从 `<dataRoot>/hot/update-state.json` 恢复上一次检查摘要，并剔除已升级到目标版本的过期条目。
    fn load_update_state(&self) {
        let path = self.update_state_path();
        if !path.exists() {
            return;
        }
        let mut cache = crate::util::fsx::read_json::<UpdateSummaryCache>(&path, UpdateSummaryCache::default());
        let running_kernel = self.version();
        if cache
            .kernel
            .as_ref()
            .and_then(|value| value.get("latest"))
            .and_then(Value::as_str)
            == Some(running_kernel.as_str())
        {
            cache.kernel = None;
        }
        let installed_versions: std::collections::HashMap<String, String> = self
            .plugins
            .info()
            .into_iter()
            .filter_map(|item| {
                let id = item.get("id").and_then(Value::as_str)?.to_string();
                let ver = item.get("version").and_then(Value::as_str)?.to_string();
                Some((id, ver))
            })
            .collect();
        cache.plugins.retain(|item| {
            let Some(id) = item.get("id").and_then(Value::as_str) else { return false };
            let Some(latest) = item.get("latest").and_then(Value::as_str) else { return false };
            match installed_versions.get(id) {
                Some(current) => current != latest,
                None => false,
            }
        });
        if let Ok(mut guard) = self.update_summary.write() {
            *guard = cache;
        }
    }

    fn save_update_state(&self, cache: &UpdateSummaryCache) {
        let _ = crate::util::fsx::write_json_atomic(&self.update_state_path(), cache);
    }

    /// 收集当前已装的非基础出厂插件（与更新中心 `collectInstalled` 同口径）。
    fn installed_updatable_plugins(&self) -> Vec<Value> {
        self.plugins
            .info()
            .into_iter()
            .filter(|item| {
                item.get("builtin").and_then(Value::as_bool) == Some(true)
                    && item.get("essential").and_then(Value::as_bool) != Some(true)
            })
            .filter_map(|item| {
                let id = item.get("id").and_then(Value::as_str)?;
                let version = item.get("version").and_then(Value::as_str)?;
                Some(json!({ "id": id, "version": version }))
            })
            .collect()
    }

    /// 一轮三通道后台检查（守护路径）：受 `autoUpdateCheck` 与插件可用性约束；单通道失败不影响其余通道。
    async fn try_check_all_updates(self: &Arc<Self>) -> Result<()> {
        let config = self.config.get();
        if !config.auto_update_check {
            return Ok(());
        }
        if config.disabled.iter().any(|id| id == APP_UPDATE_STORE_PLUGIN) {
            return Ok(());
        }
        if self.exec.resolve_entry(APP_UPDATE_STORE_PLUGIN, "update").is_none() {
            return Ok(());
        }

        let (app_res, kernel_res, plugins_res) = tokio::join!(
            self.probe_app_update(),
            self.probe_kernel_update(),
            self.probe_plugins_update()
        );

        let mut any_ok = false;
        let (changed, snapshot) = {
            let mut guard = match self.update_summary.write() {
                Ok(guard) => guard,
                Err(_) => return Ok(()),
            };
            let prev_sig = guard.signature();
            if let Ok(app_hint) = app_res {
                guard.app = app_hint;
                any_ok = true;
            }
            if let Ok(kernel_hint) = kernel_res {
                guard.kernel = kernel_hint;
                any_ok = true;
            }
            if let Ok(plugin_hints) = plugins_res {
                guard.plugins = plugin_hints;
                any_ok = true;
            }
            if any_ok {
                guard.checked_at = crate::util::now_ms();
            }
            let changed = prev_sig != guard.signature();
            (changed, guard.clone())
        };

        if !any_ok {
            return Err(KernelError::new("UPDATE_CHECK_FAILED", "三条更新通道均暂不可达"));
        }
        self.save_update_state(&snapshot);
        if changed {
            self.refresh_tray().await;
            let total = snapshot.total_count();
            if total > 0 {
                self.log("info", &format!("后台更新检查：发现 {total} 项可用更新（等待用户确认）"));
            }
        }
        self.bus.emit(names::UPDATE_SUMMARY, &snapshot.to_json(self.app_update_busy.load(Ordering::SeqCst)));
        Ok(())
    }

    async fn probe_app_update(self: &Arc<Self>) -> Result<Option<Value>> {
        let Some(info) = self.primitives.shell_info().await else {
            return Ok(None);
        };
        if info.get("canSelfUpdate").and_then(Value::as_bool) != Some(true) {
            return Ok(None);
        }
        let current = info.get("shellVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        let hot = info.get("shellHotVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        if current.is_empty() {
            return Ok(None);
        }
        let checked = self
            .exec
            .run(
                APP_UPDATE_STORE_PLUGIN,
                "update",
                Some(json!({ "mode": "check-app", "current": current, "shellHotVersion": hot })),
                Some(APP_UPDATE_CHECK_TIMEOUT_MS),
            )
            .await?;
        if checked.get("ok").and_then(Value::as_bool) != Some(true) {
            let detail = checked.get("error").and_then(Value::as_str).unwrap_or("应用索引不可用");
            return Err(KernelError::new("UPDATE_CHECK_FAILED", detail.to_string()));
        }
        Ok(checked.get("update").filter(|value| !value.is_null()).map(|update| {
            json!({
                "current": update.get("current").cloned().unwrap_or(Value::Null),
                "latest": update.get("latest").cloned().unwrap_or(Value::Null),
                "sha256": update.pointer("/asset/sha256").and_then(Value::as_str),
                "notes": update.get("notes").cloned().unwrap_or(Value::Null),
                "hotOk": update.get("hotOk").cloned().unwrap_or(Value::Bool(true)),
                "checkedAt": crate::util::now_ms(),
            })
        }))
    }

    async fn probe_kernel_update(self: &Arc<Self>) -> Result<Option<Value>> {
        let current = self.version();
        if current.is_empty() {
            return Ok(None);
        }
        let checked = self
            .exec
            .run(
                APP_UPDATE_STORE_PLUGIN,
                "update",
                Some(json!({
                    "mode": "check-kernel",
                    "current": current,
                    "hotVersion": crate::hot::HOT_UPDATE_VERSION,
                })),
                Some(APP_UPDATE_CHECK_TIMEOUT_MS),
            )
            .await?;
        if checked.get("ok").and_then(Value::as_bool) != Some(true) {
            let detail = checked.get("error").and_then(Value::as_str).unwrap_or("内核索引不可用");
            return Err(KernelError::new("UPDATE_CHECK_FAILED", detail.to_string()));
        }
        Ok(checked.get("update").filter(|value| !value.is_null()).map(|update| {
            json!({
                "current": update.get("current").cloned().unwrap_or(Value::Null),
                "latest": update.get("latest").cloned().unwrap_or(Value::Null),
                "notes": update.get("notes").cloned().unwrap_or(Value::Null),
                "hotOk": update.get("hotOk").cloned().unwrap_or(Value::Bool(true)),
            })
        }))
    }

    async fn probe_plugins_update(self: &Arc<Self>) -> Result<Vec<Value>> {
        let installed = self.installed_updatable_plugins();
        if installed.is_empty() {
            return Ok(Vec::new());
        }
        let checked = self
            .exec
            .run(
                APP_UPDATE_STORE_PLUGIN,
                "update",
                Some(json!({
                    "mode": "check",
                    "installed": installed,
                    "kernel": self.version(),
                })),
                Some(APP_UPDATE_CHECK_TIMEOUT_MS),
            )
            .await?;
        if checked.get("ok").and_then(Value::as_bool) != Some(true) {
            let detail = checked.get("error").and_then(Value::as_str).unwrap_or("插件索引不可用");
            return Err(KernelError::new("UPDATE_CHECK_FAILED", detail.to_string()));
        }
        let updatable = checked
            .get("plugins")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter(|item| item.get("hasUpdate").and_then(Value::as_bool) == Some(true))
                    .map(|item| {
                        json!({
                            "id": item.get("id").cloned().unwrap_or(Value::Null),
                            "title": item.get("title").cloned().unwrap_or(Value::Null),
                            "current": item.get("current").cloned().unwrap_or(Value::Null),
                            "latest": item.get("latest").cloned().unwrap_or(Value::Null),
                            "minKernelOk": item.get("minKernelOk").cloned().unwrap_or(Value::Bool(true)),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(updatable)
    }

    /// 检查应用更新（供「关于」页的「仅检查应用」调用）。
    ///
    /// 只做三件事：问壳（版本 / 能否自更新）→ 查索引 → 把结果缓存进 `update_summary.app`
    /// 并刷新托盘提示与广播 `update/summary`。**不下载** —— 下载在用户确认后的 `run_app_update` 里。
    pub async fn check_app_update(self: &Arc<Self>) -> Result<Value> {
        let Some(info) = self.primitives.shell_info().await else {
            return Ok(self.set_app_update_hint(None, "shell-unavailable").await);
        };
        if info.get("canSelfUpdate").and_then(Value::as_bool) != Some(true) {
            return Ok(self.set_app_update_hint(None, "not-self-updatable").await);
        }
        let current = info.get("shellVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        let hot = info.get("shellHotVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        if current.is_empty() {
            return Ok(self.set_app_update_hint(None, "no-version").await);
        }

        let checked = self
            .exec
            .run(
                APP_UPDATE_STORE_PLUGIN,
                "update",
                Some(json!({ "mode": "check-app", "current": current, "shellHotVersion": hot })),
                Some(APP_UPDATE_CHECK_TIMEOUT_MS),
            )
            .await?;
        if checked.get("ok").and_then(Value::as_bool) != Some(true) {
            let detail = checked.get("error").and_then(Value::as_str).unwrap_or("索引不可用");
            return Err(KernelError::new("UPDATE_CHECK_FAILED", detail.to_string()));
        }

        let hint = checked.get("update").filter(|value| !value.is_null()).map(|update| {
            json!({
                "current": update.get("current").cloned().unwrap_or(Value::Null),
                "latest": update.get("latest").cloned().unwrap_or(Value::Null),
                "sha256": update.pointer("/asset/sha256").and_then(Value::as_str),
                "notes": update.get("notes").cloned().unwrap_or(Value::Null),
                "hotOk": update.get("hotOk").cloned().unwrap_or(Value::Bool(true)),
                "checkedAt": crate::util::now_ms(),
            })
        });
        if let Some(update) = &hint {
            let latest = update.get("latest").and_then(Value::as_str).unwrap_or_default();
            if update.get("hotOk").and_then(Value::as_bool) == Some(false) {
                self.log(
                    "warn",
                    &format!("应用有新版本 {latest}，但当前壳的自更新机制版本过低：请手动换包（App 通道 v*）"),
                );
            } else {
                self.log("info", &format!("应用有新版本 {current} → {latest}（等待用户确认更新）"));
            }
        }
        Ok(self.set_app_update_hint(hint, "ok").await)
    }

    /// 落应用提示状态 + 刷新托盘 + 广播 `update/summary`。
    async fn set_app_update_hint(self: &Arc<Self>, hint: Option<Value>, reason: &str) -> Value {
        let (changed, snapshot) = {
            let mut guard = match self.update_summary.write() {
                Ok(guard) => guard,
                Err(_) => return self.app_update_status(),
            };
            let prev_sig = guard.signature();
            guard.app = hint;
            if reason == "ok" {
                guard.checked_at = crate::util::now_ms();
            }
            let changed = prev_sig != guard.signature();
            (changed, guard.clone())
        };
        if reason == "ok" {
            self.save_update_state(&snapshot);
        }
        if changed {
            self.refresh_tray().await;
        }
        self.bus.emit(names::UPDATE_SUMMARY, &snapshot.to_json(self.app_update_busy.load(Ordering::SeqCst)));
        let mut status = self.app_update_status();
        if let Some(object) = status.as_object_mut() {
            object.insert("reason".to_string(), Value::String(reason.to_string()));
        }
        status
    }

    /// 接收更新中心（`internal-store`）手动检查 / 更新完成后的最新摘要，即时同步托盘与主界面提醒。
    pub async fn sync_update_summary(&self, payload: &Value) -> Value {
        let (changed, snapshot) = {
            let mut guard = match self.update_summary.write() {
                Ok(guard) => guard,
                Err(_) => return self.update_summary(),
            };
            let prev_sig = guard.signature();
            if let Some(app_val) = payload.get("app") {
                guard.app = if app_val.is_object() {
                    Some(json!({
                        "current": app_val.get("current").cloned().unwrap_or(Value::Null),
                        "latest": app_val.get("latest").cloned().unwrap_or(Value::Null),
                        "sha256": app_val.get("sha256").and_then(Value::as_str),
                        "notes": app_val.get("notes").cloned().unwrap_or(Value::Null),
                        "hotOk": app_val.get("hotOk").cloned().unwrap_or(Value::Bool(true)),
                        "checkedAt": crate::util::now_ms(),
                    }))
                } else {
                    None
                };
            }
            if let Some(kernel_val) = payload.get("kernel") {
                guard.kernel = if kernel_val.is_object() {
                    Some(json!({
                        "current": kernel_val.get("current").cloned().unwrap_or(Value::Null),
                        "latest": kernel_val.get("latest").cloned().unwrap_or(Value::Null),
                        "notes": kernel_val.get("notes").cloned().unwrap_or(Value::Null),
                        "hotOk": kernel_val.get("hotOk").cloned().unwrap_or(Value::Bool(true)),
                    }))
                } else {
                    None
                };
            }
            if let Some(list) = payload.get("plugins").and_then(Value::as_array) {
                guard.plugins = list
                    .iter()
                    .filter(|item| item.is_object())
                    .filter_map(|item| {
                        let id = item.get("id").and_then(Value::as_str)?;
                        let latest = item.get("latest").and_then(Value::as_str)?;
                        Some(json!({
                            "id": id,
                            "title": item.get("title").and_then(Value::as_str).unwrap_or(id),
                            "current": item.get("current").and_then(Value::as_str).unwrap_or_default(),
                            "latest": latest,
                            "minKernelOk": item.get("minKernelOk").and_then(Value::as_bool).unwrap_or(true),
                        }))
                    })
                    .collect();
            }
            if let Some(checked_at) = payload.get("checkedAt").and_then(Value::as_i64) {
                guard.checked_at = checked_at;
            } else if payload.get("app").is_some()
                || payload.get("kernel").is_some()
                || payload.get("plugins").is_some()
            {
                guard.checked_at = crate::util::now_ms();
            }
            let changed = prev_sig != guard.signature();
            (changed, guard.clone())
        };
        self.save_update_state(&snapshot);
        if changed {
            self.refresh_tray().await;
        }
        let summary = snapshot.to_json(self.app_update_busy.load(Ordering::SeqCst));
        self.bus.emit(names::UPDATE_SUMMARY, &summary);
        summary
    }

    /// 全通道更新摘要（只读缓存，不触发网络检查）。
    pub fn update_summary(&self) -> Value {
        let busy = self.app_update_busy.load(Ordering::SeqCst);
        let cache = self.update_summary.read().ok().map(|guard| guard.clone()).unwrap_or_default();
        cache.to_json(busy)
    }

    /// 应用更新提示的当前状态（只读缓存，不触发检查）—— 保持与既有契约一致。
    pub fn app_update_status(&self) -> Value {
        let busy = self.app_update_busy.load(Ordering::SeqCst);
        match self.update_summary.read().ok().and_then(|guard| guard.app.clone()) {
            Some(update) => {
                let mut value = update;
                if let Some(object) = value.as_object_mut() {
                    object.insert("available".to_string(), Value::Bool(true));
                    object.insert("busy".to_string(), Value::Bool(busy));
                }
                value
            }
            None => json!({ "available": false, "busy": busy }),
        }
    }

    /// 执行应用更新（**用户确认后**才走到这里）：下载 → 交壳替换 → 重启整个应用。
    ///
    /// 与更新页的手动链路同一套（下载 / 校验在 `internal-store`，替换 / 回滚在壳的 helper）；
    /// 触发者只有两处：更新页与「关于」页的「立即更新」按钮（托盘只负责打开更新页）。
    /// 执行中先把托盘菜单标成
    /// 「正在更新…」；失败复位 busy 并恢复提示（下载 / 校验失败发生在落盘之前，
    /// 替换失败由壳侧回滚兜底 —— 任何失败都保持旧版本原样）。
    async fn apply_app_update(self: &Arc<Self>, selection: &Value) -> Result<Value> {
        if self.app_update_busy.swap(true, Ordering::SeqCst) {
            return Err(KernelError::bad_args("应用更新已在进行中"));
        }
        self.refresh_tray().await;
        let result = self.run_app_update(selection).await;
        if let Err(err) = &result {
            self.app_update_busy.store(false, Ordering::SeqCst);
            self.refresh_tray().await;
            self.log("warn", &format!("应用更新失败：{}", err.message));
        }
        result
    }

    /// 下载 + 交壳（`apply_app_update` 的主体；成功路径上壳会退出重启，本进程随之结束）。
    async fn run_app_update(self: &Arc<Self>, selection: &Value) -> Result<Value> {
        let Some(info) = self.primitives.shell_info().await else {
            return Err(KernelError::new("UPDATE_FAILED", "壳未连接：无法自更新"));
        };
        if info.get("canSelfUpdate").and_then(Value::as_bool) != Some(true) {
            return Err(KernelError::new("UPDATE_FAILED", "当前壳不可自更新（开发态 / 只读安装位置）"));
        }
        let current = info.get("shellVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        let hot = info.get("shellHotVersion").and_then(Value::as_str).unwrap_or_default().to_string();
        if current.is_empty() {
            return Err(KernelError::new("UPDATE_FAILED", "拿不到壳版本"));
        }

        let mut args = json!({ "mode": "download-app", "current": current, "shellHotVersion": hot });
        for key in ["expectedVersion", "expectedSha256"] {
            if let Some(value) = selection.get(key) {
                args[key] = value.clone();
            }
        }
        self.log("info", "应用更新（用户确认）：开始下载…");
        let downloaded = self
            .exec
            .run(
                APP_UPDATE_STORE_PLUGIN,
                "update",
                Some(args),
                Some(APP_UPDATE_DOWNLOAD_TIMEOUT_MS),
            )
            .await?;
        if downloaded.get("ok").and_then(Value::as_bool) != Some(true) {
            let detail = downloaded.get("error").and_then(Value::as_str).unwrap_or("下载失败");
            return Err(KernelError::new("UPDATE_FAILED", detail.to_string()));
        }
        let Some(app_path) = downloaded.get("appPath").and_then(Value::as_str) else {
            return Err(KernelError::new("UPDATE_FAILED", "下载结果缺少 appPath"));
        };
        let latest = downloaded.get("version").and_then(Value::as_str).unwrap_or_default().to_string();
        if latest.is_empty() || selection.get("expectedVersion").is_some_and(|v| v.as_str() != Some(&latest)) {
            return Err(KernelError::new("UPDATE_FAILED", "下载版本与确认版本不一致，请重新检查更新"));
        }
        if let Some(expected) = selection.get("expectedSha256").and_then(Value::as_str) {
            if !downloaded.get("sha256").and_then(Value::as_str).is_some_and(|hash| hash.eq_ignore_ascii_case(expected)) {
                return Err(KernelError::new("UPDATE_FAILED", "下载摘要与确认摘要不一致，请重新检查更新"));
            }
        }
        self.log("info", &format!("应用更新就绪：正在重启换上 v{latest}"));
        self.apply_shell_update(&json!({ "appPath": app_path, "version": latest })).await
    }

    // ── 剪贴板监听（plugin-spec §8.1）───────────────────────────

    /// 有插件订阅才向壳开监听，一个都不剩就关掉。
    ///
    /// 幂等：状态没变就不打扰壳（插件启停很频繁，而壳侧开/关要动一个线程）。
    /// 壳不支持（非 Windows）时按「已同步」记账 —— 平台在进程生命周期内不会变，
    /// 反复重试只会把同一条降级日志刷一遍又一遍。
    pub async fn sync_clipboard_watch(&self) {
        let wanted = !self.plugins.plugins_with_capability("clipboard.watch").is_empty();
        if wanted == self.clipboard_watch.load(Ordering::SeqCst) {
            return;
        }
        let ok = self.primitives.clipboard_watch(wanted).await;
        self.clipboard_watch.store(wanted, Ordering::SeqCst);
        if wanted && !ok {
            self.log(
                "warn",
                "剪贴板监听未开启（壳不支持或调用失败）：声明 clipboard.watch 的插件不会收到变化事件",
            );
        }
    }

    /// 壳通报剪贴板变化 → 拉起订阅插件的 `record` 命令（一次性：spawn → done → 回收）。
    ///
    /// 每个插件各跑一次、互不等待：读不读、记不记由插件自己决定，失败只记日志 ——
    /// 「一次复制没记上」不值得打断用户，更不该让一个插件的失败拖住其它订阅者。
    pub async fn on_clipboard_changed(&self, params: &Value) {
        let args = json!({
            "changeCount": params.get("changeCount").and_then(Value::as_u64).unwrap_or(0),
            "kinds": params.get("kinds").cloned().unwrap_or_else(|| json!([])),
        });
        for plugin_id in self.plugins.plugins_with_capability("clipboard.watch") {
            if self.registry.get(&format!("{plugin_id}:{RECORD_COMMAND}")).is_none() {
                self.log("warn", &format!("插件 {plugin_id} 声明了 clipboard.watch 却没有 {RECORD_COMMAND} 命令，跳过"));
                continue;
            }
            let exec = self.exec.clone();
            let id = plugin_id.clone();
            let args = args.clone();
            tokio::spawn(async move {
                if let Err(err) = exec.run(&id, RECORD_COMMAND, Some(args), Some(RECORD_TIMEOUT_MS)).await {
                    crate::log_warn!("剪贴板记录失败（{id}）：{}", err.message);
                }
            });
        }
    }

    /// 注册全局热键。壳在被占用时会自动回退到候选键 —— 这里把**实际生效的键**写回配置，
    /// 这样下次启动就能直接用可用的那个。
    pub async fn apply_hotkey(&self, config: &crate::config::Config) -> HotkeyResult {
        let requested = config.hotkey.accelerator.clone();
        let result = self.primitives.register_hotkey(&requested).await;
        if result.ok {
            if let Some(accelerator) = result.accelerator.clone() {
                if accelerator != requested {
                    let _ = self.config.patch(&json!({ "hotkey": { "accelerator": accelerator } }));
                    self.log("warn", &format!("热键 {requested} 不可用，已改用 {accelerator}（已写回配置）"));
                    self.bus.emit(
                        names::PLUGIN_STATE,
                        &json!({ "hotkey": { "accelerator": accelerator, "fallback": true } }),
                    );
                }
            }
        } else {
            self.log(
                "warn",
                &format!("全局热键注册失败（{requested}）：{}", result.reason.clone().unwrap_or_else(|| "可能被占用".to_string())),
            );
            self.bus.emit(names::PLUGIN_STATE, &json!({ "hotkey": { "accelerator": requested, "ok": false } }));
        }
        result
    }

    /// 托盘菜单由内核提供（便于插件加项），壳只负责渲染。
    ///
    /// 「检查更新…」是**常驻**第一项（`handle_tray_menu("app-update")`）：点击打开更新页，
    /// 更新由用户在那页上决定；有新版时标签带上版本号，执行中变「正在更新…」并禁用。
    /// 这是「不自动更新」策略的提示入口之一（另一个是「关于」页的更新卡片）。
    pub async fn refresh_tray(&self) {
        let summary = self.update_summary.read().ok().map(|guard| guard.clone()).unwrap_or_default();
        let items = tray_items(&summary, self.app_update_busy.load(Ordering::SeqCst), &self.session_rows());
        let _ = self.primitives.set_tray_menu(Value::Array(items)).await;
    }

    /// 托盘会话区的当前行（声明了 `session`、且真的在跑的插件；没有就是空）。
    ///
    /// 纯读：不动插件、不发 IPC —— 1s 一拍的重渲染走这里，每秒只花一次哈希表遍历。
    fn session_rows(&self) -> Vec<SessionRow> {
        let Ok(tray_sessions) = self.tray_sessions.lock() else { return Vec::new() };
        let mut plugin_ids: Vec<&String> = tray_sessions.keys().collect();
        plugin_ids.sort();
        plugin_ids
            .into_iter()
            .filter_map(|plugin_id| {
                let session = tray_sessions.get(plugin_id)?;
                Some(SessionRow {
                    plugin: plugin_id.clone(),
                    label: format!(
                        "{} · {} {}",
                        self.plugins.title_of(plugin_id),
                        session
                            .state
                            .clone()
                            .unwrap_or_else(|| if session.paused { "已暂停".to_string() } else { "进行中".to_string() }),
                        format_duration(session.active_ms_now())
                    ),
                    paused: session.paused,
                    can_pause: session.can_pause,
                    can_stop: session.can_stop,
                    busy: session.busy,
                })
            })
            .collect()
    }

    /// 托盘会话区守护（plugin-spec §3.6）：1s 一拍本地走字，每 `SESSION_PROBE_EVERY` 拍要一次真状态。
    ///
    /// 空转的代价 = 一次哈希表判空：没有会话时它什么都不做，也**不** spawn 任何进程。
    pub fn spawn_session_watch(self: &Arc<Self>) {
        let kernel = Arc::clone(self);
        tokio::spawn(async move {
            let mut tick: u32 = 0;
            loop {
                tokio::time::sleep(SESSION_TICK).await;
                if kernel.tray_sessions.lock().map(|guard| guard.is_empty()).unwrap_or(true) {
                    tick = 0;
                    continue;
                }
                tick += 1;
                if tick % SESSION_PROBE_EVERY == 0 {
                    kernel.probe_sessions().await;
                }
                let _ = kernel.refresh_tray().await;
            }
        });
    }

    /// 向声明了 `session` 的插件要一次**真状态**：还在跑吗？多久了？暂停了吗？
    ///
    /// 状态命令是插件自己的脚本（内核不猜它的语义）；查不到 / 报没在跑 = 这段会话结束
    /// —— 宁可少显示一行，也不能让托盘一直挂着一段早就结束的录制（那正是「假成功」的翻版）。
    pub async fn probe_sessions(self: &Arc<Self>) {
        if self.session_probing.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut next: std::collections::HashMap<String, SessionRuntime> = std::collections::HashMap::new();
        for plugin_id in self.plugins.session_plugins() {
            let Some(decl) = self.plugins.session_of(&plugin_id) else { continue };
            let status = self
                .exec
                .run(&plugin_id, &decl.status, None, Some(SESSION_STATUS_TIMEOUT_MS))
                .await;
            let Ok(data) = status else {
                crate::log_debug!("会话状态查询失败（{plugin_id}:{}）", decl.status);
                continue;
            };
            if !data.get("active").and_then(Value::as_bool).unwrap_or(false) {
                continue;
            }
            let previous = self.tray_sessions.lock().ok().and_then(|guard| guard.get(&plugin_id).cloned());
            next.insert(
                plugin_id,
                SessionRuntime {
                    active_ms: data.get("activeMs").and_then(Value::as_u64).unwrap_or(0),
                    paused: data.get("paused").and_then(Value::as_bool).unwrap_or(false),
                    state: data.get("state").and_then(Value::as_str).map(str::to_string),
                    can_pause: decl.pause.is_some(),
                    can_stop: decl.stop.is_some(),
                    sampled_at: std::time::Instant::now(),
                    busy: previous.map(|session| session.busy).unwrap_or(false),
                },
            );
        }
        if let Ok(mut tray_sessions) = self.tray_sessions.lock() {
            *tray_sessions = next;
        }
        self.session_probing.store(false, Ordering::SeqCst);
    }

    /// 托盘会话区的一项被点：`session:<pluginId>:<action>` → 拉起插件自己声明的命令。
    ///
    /// 动作在飞时托盘里禁点：一次「结束录制」会 spawn 一个等到收尾写完文件的进程，
    /// 连点就是堆一串。动作完立刻重采一次状态，不等下一拍。
    async fn handle_session_action(self: &Arc<Self>, id: &str) {
        let mut parts = id.splitn(3, ':');
        let _prefix = parts.next();
        let (Some(plugin_id), Some(action)) = (parts.next(), parts.next()) else { return };
        let Some(decl) = self.plugins.session_of(plugin_id) else { return };
        let command = match action {
            "pause" => decl.pause.clone(),
            "stop" => decl.stop.clone(),
            _ => None,
        };
        let Some(command) = command else { return };

        let already_busy = self
            .tray_sessions
            .lock()
            .ok()
            .and_then(|mut guard| guard.get_mut(plugin_id).map(|session| std::mem::replace(&mut session.busy, true)))
            .unwrap_or(false);
        if already_busy {
            return;
        }
        let _ = self.refresh_tray().await;

        if let Err(err) = self.exec.run(plugin_id, &command, None, Some(SESSION_ACTION_TIMEOUT_MS)).await {
            self.log("warn", &format!("托盘会话动作失败（{plugin_id}:{command}）：{}", err.message));
        }
        if let Ok(mut tray_sessions) = self.tray_sessions.lock() {
            if let Some(session) = tray_sessions.get_mut(plugin_id) {
                session.busy = false;
            }
        }
        self.probe_sessions().await;
        let _ = self.refresh_tray().await;
    }

    pub async fn handle_tray_menu(self: &Arc<Self>, id: &str) {
        if id.starts_with(SESSION_PREFIX) {
            self.handle_session_action(id).await;
            return;
        }
        match id {
            "show" => {
                let _ = self.show_window_animated(true).await;
            }
            // 三个「打开某个页面」的入口：先唤出窗口，再 invoke 拿会话，最后广播 ui/openView。
            // `app-update` 打开的是更新页（应用 / 内核 / 插件三条通道都在那一页）—— 托盘
            // **不再直接执行更新**：它只把用户送到那一页，更不更由用户在那里决定（下载 +
            // 替换 + 重启可能花几十秒，放在托盘点击路径上还会堵住后续消息）。
            // 这三条命令在清单里都声明了 `hidden`（首页与搜索都不出现），托盘 / 齿轮 /
            // ⌘, 就是它们的固定入口。
            "settings" | "plugins" | "app-update" => {
                // 托盘点菜单时窗口多半藏着：先唤出，再打开对应页面。
                let _ = self.show_window_animated(true).await;
                let command = match id {
                    "settings" => "internal-settings:settings".to_string(),
                    "plugins" => "internal-settings:manage".to_string(),
                    _ => format!("{APP_UPDATE_STORE_PLUGIN}:updates"),
                };
                let result = self.invoke(&command, None, "host").await;
                // UI 打开插件页靠的是 invoke 的返回值（HTTP 路径由调用方处理）；
                // 托盘这条路没有调用方，结果不广播 = 点了没反应。带上完整
                // ActionResult 广播，UI 端复用同一条 handleResult（失败也能 toast）。
                if let Ok(value) = serde_json::to_value(&result) {
                    self.bus.emit(names::UI_OPEN_VIEW, &value);
                }
            }
            "reload" => self.plugins.reload_all().await,
            "quit" => self.quit(true).await,
            _ => {}
        }
    }
}

/// 托盘菜单 items。
///
/// 「检查更新…」是**常驻**第一项（2026-09-20 起）：点击打开更新页（`internal-store:updates`），
/// 由用户在那页决定要不要更 —— 托盘不再自己执行更新；有新版时标签带上版本号，
/// 执行中变「正在更新…」并禁点（防重入）。
///
/// **进行中会话区**（`sessions`，plugin-spec §3.6）排在最前面：录制这类事有时效性，
/// 用户点开托盘第一眼就得看到「录了多久 / 暂停 / 结束」，而不是先翻过一排应用入口。
/// 没有会话时这一段整个不出现（空闲的托盘保持原样）。
///
/// 抽成纯函数是为了单测 —— 这是「用户手动决定更新」策略的主要提示入口，错一天用户就看不到更新；
/// 会话区的 id 与文案同理（拼错了托盘就是死的）。
fn tray_items(summary: &UpdateSummaryCache, busy: bool, sessions: &[SessionRow]) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    for session in sessions {
        items.push(json!({
            "id": format!("{SESSION_PREFIX}{}:status", session.plugin),
            "label": session.label,
            "enabled": false,
        }));
        // 动作文案用**通用**词（会话上方那一行已经写明是哪个插件在干什么）：
        // 内核不该硬写「录制」—— 会话可以是更新、导出、转码……
        if session.can_pause {
            items.push(json!({
                "id": format!("{SESSION_PREFIX}{}:pause", session.plugin),
                "label": if session.paused { "继续" } else { "暂停" },
                "enabled": !session.busy,
            }));
        }
        if session.can_stop {
            items.push(json!({
                "id": format!("{SESSION_PREFIX}{}:stop", session.plugin),
                "label": "结束",
                "enabled": !session.busy,
            }));
        }
        items.push(json!({ "id": format!("sep-{}", session.plugin), "label": "", "type": "separator" }));
    }
    let total = summary.total_count();
    if busy {
        items.push(json!({ "id": "app-update", "label": "正在更新应用…（完成后自动重启）", "enabled": false }));
    } else if total == 1 && summary.app.is_some() {
        let latest = summary
            .app
            .as_ref()
            .and_then(|value| value.get("latest"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        items.push(json!({ "id": "app-update", "label": format!("发现新版本 v{latest} · 打开更新页…") }));
    } else if total == 1 && summary.kernel.is_some() {
        let latest = summary
            .kernel
            .as_ref()
            .and_then(|value| value.get("latest"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        items.push(json!({ "id": "app-update", "label": format!("发现内核新版本 v{latest} · 打开更新页…") }));
    } else if total > 0 {
        items.push(json!({ "id": "app-update", "label": format!("发现 {total} 项更新 · 打开更新页…") }));
    } else {
        items.push(json!({ "id": "app-update", "label": "检查更新…" }));
    }
    items.push(json!({ "id": "sep-update", "label": "", "type": "separator" }));
    items.push(json!({ "id": "show", "label": "唤出启动台" }));
    items.push(json!({ "id": "separator-1", "label": "", "type": "separator" }));
    items.push(json!({ "id": "settings", "label": "设置…" }));
    items.push(json!({ "id": "plugins", "label": "插件管理…" }));
    items.push(json!({ "id": "reload", "label": "重载全部插件" }));
    items.push(json!({ "id": "separator-2", "label": "", "type": "separator" }));
    items.push(json!({ "id": "quit", "label": "退出" }));
    items
}

/// 秒表文案：`00:12`，超过一小时才带小时位（`1:02:03`）
fn format_duration(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn platform_string() -> String {
    // 与 v1 的 `process.platform` 保持同一套取值（UI / 契约里可能有判断）
    match std::env::consts::OS {
        "macos" => "darwin".to_string(),
        "windows" => "win32".to_string(),
        other => other.to_string(),
    }
}

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split('/').next()?;
    Some(format!("{scheme}://{authority}"))
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: &[Value]) -> Vec<String> {
        items
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
            .collect()
    }

    /// 托盘是「用户手动决定更新」策略的主入口：更新项**常驻**（点击打开更新页），
    /// 有新版时按全通道汇总展示，执行中禁点。
    #[test]
    fn tray_items_always_surface_update_entry() {
        let empty = UpdateSummaryCache::default();
        let idle = tray_items(&empty, false, &[]);
        assert_eq!(idle[0].get("id").and_then(Value::as_str), Some("app-update"), "无更新时更新项也在（常驻）");
        let idle_label = idle[0].get("label").and_then(Value::as_str).unwrap_or_default();
        assert!(idle_label.contains("检查更新"), "无更新时文案要说清是「检查更新」：{idle_label}");

        let app_only = UpdateSummaryCache { app: Some(json!({ "latest": "0.2.0" })), ..Default::default() };
        let hinted = tray_items(&app_only, false, &[]);
        assert_eq!(hinted[0].get("id").and_then(Value::as_str), Some("app-update"), "有提示时更新项置顶");
        let label = hinted[0].get("label").and_then(Value::as_str).unwrap_or_default();
        assert!(label.contains("0.2.0"), "文案要带版本号：{label}");
        assert!(label.contains("更新页"), "点击是打开更新页，文案要说出来：{label}");

        let kernel_only = UpdateSummaryCache { kernel: Some(json!({ "latest": "0.1.18" })), ..Default::default() };
        let kernel_label = tray_items(&kernel_only, false, &[])[0]
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(kernel_label.contains("内核") && kernel_label.contains("0.1.18"), "仅内核更新应明确写出版本号：{kernel_label}");

        let multi = UpdateSummaryCache {
            app: Some(json!({ "latest": "0.2.0" })),
            kernel: Some(json!({ "latest": "0.1.18" })),
            plugins: vec![json!({ "id": "json-tools", "latest": "0.4.6" })],
            ..Default::default()
        };
        let multi_label = tray_items(&multi, false, &[])[0]
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(multi_label.contains("3 项更新"), "多通道更新应汇总数量：{multi_label}");

        // 执行中：仍然常驻，但禁点（防重入）
        let busy = tray_items(&app_only, true, &[]);
        assert_eq!(busy[0].get("id").and_then(Value::as_str), Some("app-update"), "执行中该项还在");
        assert_eq!(busy[0].get("enabled").and_then(Value::as_bool), Some(false), "执行中该项要禁点（防重入）");
        for id in ["show", "settings", "plugins", "reload", "quit"] {
            assert!(ids(&busy).contains(&id.to_string()), "基础项 {id} 不能丢：{:?}", ids(&busy));
        }
    }

    fn session(plugin: &str, paused: bool, busy: bool) -> SessionRow {
        SessionRow {
            plugin: plugin.to_string(),
            label: format!("{} {}", if paused { "已暂停" } else { "进行中" }, format_duration(12_000)),
            paused,
            can_pause: true,
            can_stop: true,
            busy,
        }
    }

    /// 会话区（plugin-spec §3.6）：**排在最前**、有实时时长、暂停 / 结束两个动作可点，
    /// 动作在飞时禁点；没有会话时**整个不出现**（空闲托盘保持原样）。
    #[test]
    fn tray_sessions_lead_the_menu_with_actions() {
        let empty = UpdateSummaryCache::default();
        let idle = tray_items(&empty, false, &[]);
        assert!(
            !ids(&idle).iter().any(|id| id.starts_with("session:")),
            "没有会话时不该出现会话项：{:?}",
            ids(&idle)
        );

        let running = tray_items(&empty, false, &[session("screen-recorder", false, false)]);
        assert_eq!(
            ids(&running)[..3],
            ["session:screen-recorder:status", "session:screen-recorder:pause", "session:screen-recorder:stop"]
        );
        assert_eq!(running[0].get("enabled").and_then(Value::as_bool), Some(false), "状态行只是显示，点不动");
        let label = running[0].get("label").and_then(Value::as_str).unwrap_or_default();
        assert!(label.contains("00:12"), "状态行要带实时时长：{label}");
        assert_eq!(running[1].get("label").and_then(Value::as_str), Some("暂停"));
        assert_eq!(running[2].get("label").and_then(Value::as_str), Some("结束"));
        // 会话区后面跟着分隔线，再才是原来的常驻项
        assert_eq!(running[3].get("type").and_then(Value::as_str), Some("separator"));
        assert!(ids(&running).contains(&"app-update".to_string()), "常驻项不能因为会话区而丢");
        assert!(ids(&running).contains(&"quit".to_string()));

        // 暂停中：计时停住，动作变「继续」
        let paused = tray_items(&empty, false, &[session("screen-recorder", true, false)]);
        assert_eq!(paused[1].get("label").and_then(Value::as_str), Some("继续"));
        assert!(paused[0]
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .contains("已暂停"));

        // 动作在飞：两个动作都禁点（连点 = 往插件堆进程）
        let busy = tray_items(&empty, false, &[session("screen-recorder", false, true)]);
        assert_eq!(busy[1].get("enabled").and_then(Value::as_bool), Some(false));
        assert_eq!(busy[2].get("enabled").and_then(Value::as_bool), Some(false));
    }

    /// 会话区是秒表：`mm:ss`，过小时才带小时位。
    #[test]
    fn format_duration_reads_like_a_stopwatch() {
        assert_eq!(format_duration(0), "00:00");
        assert_eq!(format_duration(999), "00:00", "不足一秒不进位");
        assert_eq!(format_duration(12_000), "00:12");
        assert_eq!(format_duration(59_999), "00:59");
        assert_eq!(format_duration(60_000), "01:00");
        assert_eq!(format_duration(3_599_000), "59:59");
        assert_eq!(format_duration(3_661_000), "1:01:01");
    }

    /// 会话行只由内核本地时钟走字：采样后过一会儿，显示的时长要跟着涨
    /// （否则 1s 一拍的托盘会显示一个冻住的秒表）。
    #[test]
    fn session_row_ticks_between_samples() {
        let runtime = SessionRuntime {
            active_ms: 5_000,
            paused: false,
            state: None,
            can_pause: true,
            can_stop: true,
            sampled_at: std::time::Instant::now(),
            busy: false,
        };
        assert!(runtime.active_ms_now() >= 5_000);
        let paused = SessionRuntime { paused: true, ..runtime.clone() };
        assert_eq!(paused.active_ms_now(), 5_000, "暂停中计时停住");
    }
}
