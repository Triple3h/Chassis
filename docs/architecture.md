# 内核实现细节与差异记录

> 读者：实现者、评审者 ｜ 需求源：`docs/launcher-requirements.md`（本文件不复制需求，只写"怎么实现"与"哪里不一样"）
> 最后更新：2026-12-16｜内核语言与协议见 §1，Windows 更新边界见 §11
> 约定：**遇到需求没写的行为，先补本文件再写代码。**

---

## 1. 进程拓扑

```
┌──────────── 壳（Rust / Tauri 2，apps/shell）────────────┐
│ main.rs → lib.rs：窗口 · 单实例 · 托盘 · 热键 · 失焦通知│
│ ipc.rs：stdio + newline JSON-RPC 2.0                    │
│ sidecar.rs：拉起/监督/重启/回收内核二进制               │
│ update.rs · kernel_swap.rs：壳自更新 / Windows 换核     │
│ primitives/{window,hotkey,tray,notify,clipboard,opener,  │
│             dialog,screenshot,selection,surface,usage}   │
└───────▲────────────────────────────────────┬────────────┘
        │ JSON-RPC（内核→壳：原语；壳→内核：通知）  │ spawn launcher-kernel
        │                                        ▼
┌──────────── 内核（Rust，apps/kernel）────────────────────┐
│ kernel.rs 装配 → api.rs 路由 → http/server.rs(UiServer)  │
│ registry · pipeline · plugin/* · search · history · audit│
│ bridge.rs · exec.rs · overrides.rs · plugin_settings.rs │
│ services/{storage,host_ui,primitives,quicklink,         │
│           settings,system_stats} + http/plugin_servers.rs│
└───▲────────────────▲───────────────────────┬─────────────┘
    │ HTTP + SSE      │ postMessage（经 UI 转发）│ 子进程 + NDJSON
    │                 │                        ▼
┌───┴──────────┐  ┌───┴──────────────┐  ┌─────────────────┐
│ 启动台 UI    │  │ 插件 view 页     │  │ 插件逻辑层命令  │
│ (uiPort)     │  │ (每插件一端口)   │  │ dist/<name>     │
└──────────────┘  └──────────────────┘  └─────────────────┘
```

- **壳 ↔ 内核**：`stdio + newline-delimited JSON-RPC 2.0`。第 1 条约定：**协议只走 stdout/stdin，内核所有日志走 stderr**（Rust 侧由 `logging.rs` 的宏固定打到 stderr）。
- **内核 ↔ UI**：HTTP `/api/*` + SSE `/api/events`（为什么由内核托管见 §6.1）。
- **内核 ↔ 插件页**：每插件一个 axum listener，端口 0 由系统分配后读回 ⇒ origin 天然隔离。
- **内核 ↔ 插件逻辑层**：**独立子进程 + NDJSON over stdio**（plugin-spec §4.4），上下文经启动参数注入（`command / args / pluginId / pluginPath / dataPath / dataRoot / mode`）。

**为什么是 Rust（M5，2026-09-17）**：主因是 **Windows 分发不能要求对方装 Node**，省内存是顺带收益（实测 Node 内核常驻 121MB、裸 Rust 进程 1.7MB）。对外协议字段级不变（M5 时清单：壳 ↔ 内核 21 个原语 + 5 个上报、UI ↔ 内核 28 个 HTTP 端点 + 12 个 SSE 事件、插件页桥三重校验），数据格式无迁移。逻辑层插件改为可执行产物（plugin-spec §4.4），**不做 JS 兼容层** —— 机器上没有 Node 是承诺，不是打折保证。
被否方案：内嵌 Node（+80–110MB，内存不省）、内嵌 V8（产物 +35MB，每 isolate 再 20–40MB）、QuickJS（Node API 全缺）、Rust dylib（无稳定 ABI，崩溃带崩内核）、WASM（+10–20MB、npm 生态作废，留作未来选项）。

## 2. 目录 → 模块映射

> 语言与协议的迁移取舍见 §1；下表是当前实现（Rust）落在哪里。

| 需求（§5/§7） | 实现 | 备注 |
|---|---|---|
| `main.ts` | `lib.rs` + `cli.rs` + `main.rs` | 参数解析、日志初始化、信号处理 |
| `config.ts` | `config.rs` | `Config` 类型在 `@launcher/plugin-manifest`（UI 也要用）与 `contract.rs`（Rust 侧），本文件有默认值 + 迁移 + 净化 |
| `context.ts` | `plugin/*` + `exec.rs` | 装配期裁剪 + 子进程上下文注入 |
| `registry.ts` | `registry.rs` | `CommandRegistry` + `SearchResultHub`（token 新鲜度） |
| `pipeline.ts` | `pipeline.rs` | 洋葱模型，中间件可来自插件 |
| `plugin.ts` | `plugin/manager.rs` + `plugin/admin.rs` | 扫描/加载/停用/热重载/崩溃/降级/安装/卸载 |
| `audit.ts` | `audit.rs` | 环形缓冲 500 + jsonl 滚动 7 天 + 敏感字段打码 |
| `history.ts` | `history.rs` + `legacy.rs` | 历史 + 固定（原子写）；插件改名的条目迁移 |
| `search.ts` | `search.rs` + `pinyin.rs` | 广播 / 合并 / 去重 / 稳定排序；拼音多读音变体（R1 校准） |
| `services/*` | `bridge.rs` + `services/{storage,host_ui,primitives,quicklink,settings,system_stats}.rs` | `bridge.rs` 负责插件桥与审计封装；`notify` / `screenshot` / `dialog` / `clipboard` / `open` 均收口在 `services/primitives.rs` 转发壳原语 |
| `http/server.ts` | `http/server.rs` + `http/plugin_servers.rs` | UI 宿主服务（含 SSE）与插件 listener 池分开 |
| `jsonrpc.ts` | `link.rs` | `ShellLink`（协议语义逐条对齐 v1） |
| 覆盖与设置 | `overrides.rs` + `plugin_settings.rs` | 别名覆盖与插件设置持久化 |
| 会话 / 显隐 | `session.rs` + `window_visibility.rs` | 会话状态机；显隐广播 + 隐藏回执（`HIDE_AT_MS`、兜底与撤销） |

> 需求 §5 的 `services/` 是功能清单，Rust 内核按职责落位：`bridge.rs`（桥转发与校验）、`exec.rs`（子进程运行）、`services/storage.rs` / `host_ui.rs` / `quicklink.rs` / `settings.rs` / `system_stats.rs`（各自服务），以及 `services/primitives.rs`（统一转发壳原语）；`kernel.rs` 负责内核级服务装配。

---

## 3. 服务总线与装配期裁剪（P5）

`createPluginContext()` 只挂载「插件声明 **且** 被授予」的服务：

| 服务 | 需要的能力 | 无授权时 |
|---|---|---|
| `storage` / `commands` / `searchResult` / `audit` / `host` / `pipeline` | 无 | 恒在 |
| `hostUi` | `hostUi` | 属性不存在 |
| `shell` | `shell.open` | 属性不存在 |
| `exec` | `exec.spawn` | 属性不存在 |
| `notify` | `notify.show` | 属性不存在 |
| `screenshot` | `screenshot` | 属性不存在 |
| `quicklink` | `quicklink` | 属性不存在 |
| `clipboard` | `clipboard.read` / `clipboard.write` | 两者都无 → 属性不存在；只有其一 → 另一方法抛 `CAPABILITY_DENIED` |
| `settings` | 仅 `internal-*` 插件（plugin-spec §3.4） | 属性不存在 |

裁剪同时写一条审计（`context.mount`, `ok:false`, `CAPABILITY_DENIED`），所以"拒绝授权"是可追溯的。

**注册即可逆（P4）**：`ctx.effect(fn, label)` 返回的 disposer 由内核按**注册逆序**回滚（`disposeContext`）；插件停用/热重载/卸载走同一条路径。

---

## 4. 搜索调度（含与需求 §7.6 的差异）

`config.extendedSearch` 默认为 false（旧配置缺省同样适用）。出厂基础身份和命令声明共同决定允许的动态来源；调度、预热、pending 与延迟补位均按相同范围过滤。精简模式仅从实时命中集合提取固定项，普通历史不参与召回，保留使用频次排序。

时序（一次输入）：

```
UI 输入 → debounce 80ms → POST /api/search
  → token = ++counter；hub.open(token)
  → ① 本地结果：searchable 命令（match 打分）+ pinned 命中 + history 命中（可被 config 关掉）
  → ② 广播 search/query
       · contributes + script → 常驻搜索 worker（200ms 预算）
       · contributes + view   → 活跃会话 postMessage
  → ③ 等待（预算 200ms + 30ms 宽限）
  → ④ 合并：按 `${pluginId}:${item.id}` 去重（保留高分）→ 排序
  → ⑤ 稳定排序：集合不变则保持上次顺序（避免列表抖动）
  → 返回 { token, groups:{pinned,best,recent}, pending }
```

**为什么贡献型搜索需要常驻载体**：`search.onQuery` 是插件页 API，而应用启动器必须在用户还没打开任何插件时就出结果 —— 此时没有 view 会话可广播。所以 `script + contributes` 由内核维护常驻子进程（空闲 5 分钟回收、并发上限 4），避免每次按键冷启动（约 30–50ms）。它不属于「no-view 命令不得长期驻留」的禁止范围：它不是用户触发的命令实例，而是搜索运行时。

打分（`apps/kernel/src/pinyin.rs`；多音字按**读音变体**展开，见 R1 校准）：

- `match`：标题前缀 1.0 / 包含 0.7 / 拼音全拼 0.6 / 首字母 0.5 / 副标题与 keywords 0.4（拼音索引只在查询串以 ASCII 为主时启用，避免中文误命中）
- `recency = exp(-Δh/72)`、`frequency = min(1, log2(count+1)/5)`
- 有历史：`score = 0.55*match + 0.30*recency + 0.15*frequency`；无历史：`score = 0.9*match`
- 插件自评：`final = 0.6*pluginScore + 0.4*kernelScore`
- 固定项恒在最前（按 `order`），不参与 `best` 排序

**性能红线**（§3.2 / §10）的落点：

- UI 侧立即用本地快照渲染（不闪空白），插件结果到达后替换 → `POST /api/search` 只做一次往返
- 同一 query 的并发请求合并（`SearchEngine.inFlight`）
- 结果网格 > 200 条启用虚拟滚动（`apps/launcher-ui/src/lib/virtual.ts`，按「一排格子」为单位定高）

---

## 5. 插件生命周期

```
discovered → validating → loading → active
                          ↘ disabled（用户禁用）
                          ↘ error（清单/产物/端口的错误）
active ⇄ disabled（用户启停）
active → crashed（view 页崩溃，UI 上报 /api/session/crashed）
active → degraded（脚本连续失败 3 次）
```

- **插件根识别**：若 `<dir>/dist/package.json` 存在，则 `<dir>/dist` 即插件根（源码工程形态）；否则 `<dir>` 本身（zip 安装后的形态）。`scan()` 与 `installFromDirectory()` 用同一条规则。
- **清单校验**：`@launcher/plugin-manifest` 的纯函数 `validateManifest()`（错误码：`MANIFEST_INVALID` / `API_VERSION_UNSUPPORTED` / `CAPABILITY_UNKNOWN`），产物校验用 `checkEntries()`（`ENTRY_MISSING`）。
- **目录变化**：按插件粒度重载（`<dataRoot>/extensions/` 的插件由管理面动作触发；重载**不动** history/pinned/storage）。
- **安装**：`installFromDirectory` / `installFromZip`（拒绝绝对路径、`..`、单文件 > 50MB、解压后 > 200MB；允许一层包裹目录）。
- **卸载**：禁用 → 删目录 → 清记录；出厂插件（`builtin: true`）拒绝卸载、允许禁用。

---

## 6. HTTP 拓扑

主窗口唤出时，壳仅读取剪贴板格式，将 `chassis:clipboard-kind` 事件发送给主窗口，值为 `text`、`image` 或空字符串。事件不含剪贴板数据。文本仅在用户点击时通过浏览器粘贴接口读取，图片交给有权限的文字识别页处理。进入插件前取消启动台高度动画并等候已发送的尺寸请求完成，避免旧帧覆盖插件尺寸。

主窗口将外观偏好解析成 `light` 或 `dark`，通过 `POST /api/ui/theme` 上报，跟随系统时也监听系统配色变化。独立窗口的初始原生标题栏使用其 URL 中的有效主题。后续上报通过 `window.setDetachedTheme` 同步 Windows 原生标题栏，通过 `ui/theme` 事件同步独立宿主页和插件内容，不重建窗口或重载插件。独立页建立或恢复事件连接时从 bootstrap 校正主题。

### 6.1 UI 宿主服务（`uiPort`，随机）

关闭 UI 服务时先关闭 SSE 发送端。已连接的客户端读完队列后结束，关闭期间的新订阅直接结束，避免常驻 WebView 阻塞退出或更新重启。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/bootstrap` | 配置 / 插件 / 命令快照 / 固定 / 最近 |
| POST | `/api/search` | `{ query }` → `{ token, groups, pending }` |
| POST | `/api/exec` | 执行结果项 / 指定命令 / ActionDecl |
| POST | `/api/invoke` | 按全局命令 id 执行（托盘、测试用） |
| GET | `/api/events` | SSE：`registry/changed`、`config/changed`、`plugin/state`、`plugin/reloaded`、`session/closed`、`history/changed`、`search/query`、`ui/*`、`shell/visibility`… |
| POST | `/api/bridge` | 插件页调用转发（token 校验 + 审计） |
| POST | `/api/session/close`、`/api/session/crashed` | 会话回收 / 崩溃上报 |
| POST | `/api/pinned/toggle`、`/api/pinned/reorder`、`/api/history/*` | 固定与历史 |
| POST | `/api/config`、`/api/ui/theme` | 配置与主题（配置写成功后广播 `config/changed`，UI 据此即时重设主题 / 主题色 / 密度） |
| POST | `/api/plugins/action` | 插件管理（与托盘、设置面板共用 `Kernel.pluginAction`） |
| POST | `/api/dev/register` | 开发模式把 devUrl 挂到内核 |
| POST | `/api/window/*`、`/api/app/*`、`/api/data/openDir` | 转发壳原语 |

`/api/*` 之外是 UI 静态资源（`--ui-dist`；`--ui-dev` 时 302 到 vite），SPA 兜底回 `index.html`。

**为什么由内核托管**：壳保持零业务 —— 若每条 UI 请求都经壳转发，壳将被迫理解搜索 / 历史 / 插件；HTTP + SSE 让测试可直接驱动（`tests/helpers/harness.ts` 不起壳）；打包只带一个 stub 页。开发态用 `?kernel=` 指定内核、`--ui-dev` 302 到 vite；内核未就绪时显示 stub，崩溃时把 stub 改写成错误面板（不白屏）。不采用：壳托管 + `invoke` 转发（违反零能力，壳重启连带 UI 不可用）、`file://`（iframe 不同源，postMessage 校验与 CSP 更难）、WebSocket（事件单向，SSE 足够）。

### 6.2 插件 listener（每插件一个端口）

- 只 `listen(0, '127.0.0.1')`（不绑 `0.0.0.0`，避免 macOS 防火墙弹窗）
- 只暴露插件目录（`resolveWithinRoot` 防穿越），响应头带 CSP：
  `default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self' https:; frame-src 'none'; object-src 'none'; base-uri 'none'`
  （`'wasm-unsafe-eval'` 只放行随包 wasm 的编译，JS 的 `eval` / `new Function` 仍被禁止）
- 会话 URL：`http://127.0.0.1:<port>/index.html?sid=&cmd=&theme=&token=[&args=]`

### 6.3 桥的三重校验

| 校验 | 在哪 |
|---|---|
| `event.source === iframe.contentWindow` | 启动台 UI（`PluginView.vue`，内核看不到 window 对象） |
| `event.origin === 该插件端口 origin` | 启动台 UI |
| `sid + token` 匹配、能力是否授予 | 内核（`BridgeDispatcher`） |

任一不符：丢弃 + 审计（`SESSION_INVALID` / `CAPABILITY_DENIED`）。

---

Windows 应用更新的 `shell.applyUpdate` 可附目标 `version`，必须与候选自报版本一致。独立助手在 `hot/shell/` 记录 failure.txt、swap.log 和绑定本次启动的就绪回执。失败不视为成功，更新中心通过 `shellInfo.updateFailure` 展示原因。详见 shell-hot-update.md。

## 7. 数据布局（`dataRoot`）

```
~/Library/Application Support/Chassis/          # Windows：%APPDATA%\Chassis
├── config.json                  # 配置（版本化，可迁移）
├── history.json  pinned.json    # 最近使用 / 已固定（debounce + 原子写）
├── quicklinks.json
├── plugin-settings.json         # 插件设置（清单 settings[] 的落点）
├── plugin-overrides.json        # 别名 / 关键词覆盖（undefined = 用清单值）
├── extensions/<pluginId>/       # 用户安装 / 覆盖的插件（可写、可卸载）
│   ├── .backup/<pluginId>/<版本>/   # 覆盖更新前的上一版本（只留 1 份）
│   └── .failed/                 # 装载失败留下的目录
├── plugins/<pluginId>/          # 插件数据目录（N2：插件唯一可写处）
│   ├── storage.json
│   ├── icons/                   # app-launcher 的图标缓存（其余插件自有文件同理）
│   └── …
├── kernel/                      # 打包版的内核外置副本（壳投放；热更新只动这里）
│   ├── launcher-kernel(.exe)
│   ├── ui/                      # 与内核同源的 UI（同一份台账，一起替换）
│   └── kernel.json              # 投放台账（sourceAppVersion；App 升级即重投）
├── hot/                         # 热更新状态（内核与应用各一处，互不干扰）
│   ├── current.json / previous.json / candidate.json
│   ├── hot-update.log           # JSONL：每次 stage / apply / rollback 一行
│   ├── bin/{staging,backup}/    # 内核二进制热替换的暂存与备份
│   └── shell/                   # 应用（壳）自更新
│       ├── pending.json         # 待验证台账（attempts ≥2 ⇒ 回滚）
│       ├── swap.sh / swap.ps1   # helper：壳退出后替换 / 回滚安装（macOS / Windows）
│       └── swap.log             # 每次替换 / 回滚一行
├── .staging/                    # zip / 目录安装的临时目录（装完即删）
└── logs/
    ├── kernel.log(.1)           # 内核日志（>2MB 启动时轮转）
    ├── shell.log                # 壳日志（含内核 stderr 的转发副本）
    ├── audit-YYYY-MM-DD.jsonl   # 插件调用审计（滚动 7 天）
    └── exports/                 # 「导出日志」的产物（保留最近 10 份）
```

开发态数据落仓库根的 `.dev-data/`（`LAUNCHER_DATA_ROOT` 可覆盖真实数据目录；macOS 上的旧目录 `Launcher/` 由壳一次性接手）。

出厂插件在 `<appRoot>/builtin-plugins/`（打包后是 `Contents/Resources/builtin-plugins`），只读、可禁用不可卸载。
源码全部住在 `plugins/`，一个目录里有两类工程（视图层 + 逻辑层）：

| 插件 | 视图层（`view` 命令） | 逻辑层（`no-view` / `script`） |
|---|---|---|
| 内置（web-open / internal-settings） | esbuild，无框架 | Rust crate（源码在插件目录的 `src/`，产物 `dist/<命令名>`） |
| Vue 插件（如 file-search / totp / host-manager / text-diff / json-tools） | Vite + Vue + Tailwind，共用工作区包 `@launcher/ui`（`packages/ui`：UI 积木 + 前端工具） | Rust crate（同上）；见 `plugins/README.md` |

开发态从仓库根加载：内核 `--builtin-plugins` 接受**逗号分隔的多个目录**（默认 `plugins/`），
壳的开发态回退指向同一处；打包时 `scripts/lib/resources.mjs` 把各插件的 `dist/` 拷进 `builtin-plugins/`。

---

本地启动的视图由 app-launcher 托管，设置的「搜索与历史」页负责跳转导航。选择面板透传 mode，壳在 folder 模式下打开原生目录选择器。主窗口与独立插件窗口均将原生拖放（enter / leave / drop）交给启动台 UI，由 UI 核对前台会话与权限后投递给对应 iframe，路径不写日志。

### Windows 本地开发与验收

仓库根运行 `pnpm win:doctor` 诊断 Node、pnpm、Rust MSVC、C++ 编译器、Windows SDK、WebView2 和可选的 NSIS。优先支持已配置的 Visual Studio 开发者环境，也可从 vswhere 找到 Build Tools，或加载本机项目内 `.dev-data/msvc/{VC/Tools/MSVC/<版本>,SDK}` 的 x64 工具。项目内工具路径只作用于本次命令和它启动的子进程。

| 命令 | 用途 |
|---|---|
| `pnpm win:dev` | 编译启动台与出厂插件，使用独立标识启动桌面调试版。默认快捷键 Ctrl+Alt+Shift+F9，首次创建配置时关闭自动检查更新 |
| `pnpm win:dev --local` | 仅构建调试所需的内核、UI、应用启动器和设置，用于快速验证本地启动 |
| `pnpm win:logs` | 显示调试实例最近的壳、内核和替换日志 |
| `pnpm win:build` | 使用已有 Windows 打包流程生成本地绿色版和 ZIP，NSIS 可用时生成安装包。不会推送或发版 |
| `pnpm win:deploy` | 重新构建并更新当前用户安装的 Windows 版。可用 `--migrate-local` 合并调试版手工启动项，用 `--skip-build` 部署已构建且版本一致的包 |
| `pnpm win:update-test` | 在独立临时目录执行本地替换及回滚，见 shell-hot-update.md |

Windows 打包在压缩前逐项核对源清单和组装结果。缺少出厂插件清单、视图入口或任意逻辑命令的 EXE 时应失败，避免与其他构建并发时生成缺件的更新包。

调试版数据固定在 `.dev-data/windows/dev/data`。重复运行前退出上一次调试版，日常版可保持运行。测试实例使用不同的 Tauri 标识、热键和数据目录。调试与更新测试只设置子进程环境，不更改 version.json、生产目录或更新源。`win:dev` 与 `win:update-test` 都支持 `--prepare-only`，仅构建并检查文件布局，不会启动桌面程序或执行替换。

## 8. 与 requirements 的差异清单

> 原则：实现偏离需求时，**先补这一段再写代码**（需求 §0 的使用说明）。

| # | 需求条目 | 实现 | 原因 |
|---|---|---|---|
| D1 | §4.1 UI 托管二选一 | 选方案 B（内核托管） | 理由见 §6.1 |
| D2 | §9.2 贡献型搜索只有 `search.onQuery`（UI 侧） | 增加「常驻搜索源」载体（v1：worker；v2：常驻子进程），逻辑层 SDK 增加 `on_query` | 理由见 §4（否则索引型插件无法工作） |
| D3 | §3.4 设置面板是 internal 插件，但 §8.6 API 表无配置读写 | 新增 `ctx.settings`，仅 `internal-*` 注入 | plugin-spec §3.4 |
| D4 | §5 写「`plugin-manifest` 用 zod 校验」 | 手写校验器（无运行时依赖） | 错误码要精确映射到 `MANIFEST_INVALID` / `CAPABILITY_UNKNOWN` / `API_VERSION_UNSUPPORTED`，且要产出人话消息；手写比 zod + 映射更直接，也少一个依赖 |
| D5 | §8.1 目录树是「安装后形态」（`<name>.mjs` 在插件根） | 增加「`<dir>/dist` 即插件根」的识别规则 | 源码工程与产物必须分离；否则出厂插件要么污染源码目录、要么无法扫描 |
| D6 | §3.3 动作菜单「打开插件所在目录」等固定动作 | 保持不变；另外把 `ActionDecl` 的能力边界写实：`open` 需要 `shell.open`、`copy` 需要 `clipboard.write` | 需求未规定，但不加约束的话"纯前端插件"可以靠结果项打开任意 URL，P5 会被绕过 |
| D7 | §3.2 `Enter` 执行默认动作、`⌘Enter/⇧Enter` 执行第二动作 | 一致；`→/←` 二级面板用 `ResultItem.detail` | — |
| D8 | §3.1「输入框内容保留上次的选中状态但默认清空（可配置）」 | `config.keepQuery`；UI 在离场动画落地隐藏后即复位到折叠搜索态（显示前兜底校验）：未开 `keepQuery` 就清空查询，所有插件页一律离开前台回到搜索态（声明了 `keepAlive` 的插件页停靠后台保留 iframe 与会话，再次打开复用原会话）；另保留 `ui/searchContent` 供插件回填 | 在窗口隐藏后立刻复位尺寸、展开态与原生玻璃表面，避免下次唤出时出现「从大变小」闪烁；热键连按打断离场的快速路径不复位 |
| D9 | §11 契约测试用 `echo-plugin` | 已实现（`tests/fixtures/echo-plugin` + `tests/contract/*.test.ts`，真 HTTP） | — |
| D10 | §10「主线程 > 50ms 的必须进 Worker」（拼音索引构建、大文件解析） | 拼音索引规模小（命令级），暂未进 Worker；历史文件 ≤ 2000 条，读取在毫秒级 | 记为待办：命令数量破千或历史破万时迁移 |
| D11 | §6.3 打包体积/冷启动指标 | 未做基准；自用版（`pnpm app:local`）已实机运行 | 需要真机 `tauri build` 才能量体积；自用不分发，暂不阻塞 |
| D12 | §8.10 与第三方旧宿主的兼容层 | **不做兼容**（2026-09-16 起）：桥只认原生信封 `__launcher: 1`，清单校验不放过 `apiVersion` / `capabilities` 缺省，旧布局数据迁移一并移除 | 半兼容的代价是长期维护两套语义，还会把"未实现的能力"伪装成"能用"；底座与插件同仓库，没有历史包袱要背 |
| D13 | §7.5 「拼音匹配」 | 用 `pinyin` crate（内置词典；多音字按读音变体展开，见 §4） | 需求 §12 风险对策明确要求"用成熟库" |
| D14 | 未规定 plist 读取方式 | v2 由 `plugins/app-launcher/src` 用 `plist` crate 读（binary + XML 只读）；v1 是自研 TS 解析器 | v1 的 `simple-plist` 内部是运行时 `require`，打不进自包含产物；v2 换 Rust 后由 crate 承担 |
| D15 | §7.6「插件在 200ms 内回结果」 | 插件激活后**延迟 800ms 预热**贡献型搜索 worker | 否则用户第一次输入必然吃一次 worker 冷启动 + 索引加载而超时（体验上就是"第一次搜不到"） |
| D16 | §8「出厂插件」只描述了 `plugins/` | 全部出厂插件（当时内置 4 个 + Vue 14 个，共 18 个；现清单见 `plugins/README.md`）都住在 `plugins/`，同出厂流程、工具链各自保留；`--builtin-plugins` 仍支持多目录 | 2026-09-16 收敛：取消 `presets/` 层 —— 插件从「两类来源」变成「一个目录、两套工具链」。旧数据目录由内核一次性接手（`LEGACY_PLUGIN_IDS`） |
| D17 | §3.1 只规定「隐藏」的触发条件，未规定显隐过程 | 窗口显隐拆成**广播 + 落地**两步：内核先 `emit('shell/visibility')` 让 UI 播动画，**等 UI 回执「离场最后一帧画出来了」再落地**（`HIDE_FALLBACK_MS`=500ms 兜底；壳侧另有 800ms 兜底防内核失联）；显隐的**裁决权仍在壳**（`window/toggled` 方向不变） | 见 [`motion.md`](motion.md)。透明无边框窗口的弹出感只能在 CSS 里做，而 UI 得先知道"要隐藏了"才播得了离场；固定时长会被不可控的广播延迟砍在淡出中途（半透明的一帧留在窗口里 = 下次唤出闪一下） |
| D18 | §6.1「壳只提供系统原语」 | **已下沉（2026-09-19）**：`screenshot.start` 由壳执行（`apps/shell/src/primitives/screenshot.rs`：macOS `screencapture -i -c` / Windows `explorer ms-screenclip:`），内核只做能力校验 + 审计 + 转发 —— 内核里**再无**任何直接执行系统命令的地方 | 原实现是内核直接 exec（唯一一处越界的系统调用，本表曾如实记录「先记录现状，等壳原语补全时一起下沉」）：交互式截图等用户操作可能几十秒，把「等用户」留在零能力层既越界、也说明该调用本就归属壳。下沉时顺带给壳的 `Link` 加了**延迟应答**（`ipc::Outcome::Later`）—— 读循环是单线程串行的，内联等截图会把壳的其它请求（热键唤出、窗口控制…）全部堵死；内核侧超时按 `SCREENSHOT_TIMEOUT`（300s）给足。**2026-11-27**：保存对话框（`dialog.saveFile`）复用同一 `Later` 路径（父 sheet + 300s），壳只返回用户选的路径、不写文件。**2026-12-28（OCR-03/11）**：原生面板与系统截图统一登记到通用系统交互会话（`apps/shell/src/primitives/interaction.rs`）：截图前隐藏启动台并抑制失焦隐藏/热键 toggle，Windows 等待剪贴板新图或覆盖层关闭，完成/取消/超时/异常由 RAII 恢复窗口；壳返回结构化 `reason`，内核映射为取消 `false` 与 `TIMEOUT` / `PERMISSION_DENIED` / `SCREENSHOT_BUSY` / `SCREENSHOT_FAILED`，不再统一吞成 false |
| D19 | §3.1「选中文本带入」（2026-09-17 新增） | 读取由**壳**完成（`selection.read`，macOS Accessibility API），时机是 `window.show` 内部、**真正上屏之前**；结果随 `window.show` 返回值 / `window/toggled` 通知回到内核，由内核决定"填不填"（搜索框非空就不覆盖，见 `Kernel.applySelection`） | 窗口一显示，前台 App 就是自己，`AXFocusedUIElement` 拿到的选区随之消失 —— 这件事只有壳在 show 的那一刻做得到。策略（何时用、怎么用）留在内核，壳只提供"此刻前台选中了什么"这个事实。**2026-09-18 补充**：Chromium 系 App 默认不构建 AX 树（对外表现＝焦点元素拿得到、`AXSelectedText` 永远读不到），壳读不到时会先为前台 App 开 `AXEnhancedUserInterface` / `AXManualAccessibility` 再短重试（约 90ms，每个 App 只付一次），另有后台线程按前台 App 预热 ⇒ 原生 App（企微等）与 Chromium 系（Chrome / Electron 编辑器）的差别被抹平 |
| D20 | §6.1「壳只提供系统原语，零业务逻辑」 | **应用（壳）自更新归壳**（2026-09-19）：检查 / 下载 / 解压由内核侧编排（复用 `internal-store` 的 `check-app` / `download-app`，同一套代理降级 + 白名单 + sha256），**候选包自检 / 台账 / 替换 / 重启在壳**（`apps/shell/src/update.rs` + 脱离壳进程树的 helper） | 壳就是应用本体，「换自己」只能是它的职责：它要在内核起不来时也能更新自己，而替换动作必须发生在壳**完全退出之后**（内核随后被停掉，整个应用一起重启）。这不是业务逻辑而是自身运维，与「零能力」不冲突；触发时机由内核守护掌握（`spawn_app_update_check` 只检查并提示：托盘常驻「检查更新…」点击打开更新页，「关于」页更新卡片；`config.autoUpdateCheck` 可关；**下载 / 替换 / 重启由用户确认后触发**），机制细节见 `docs/shell-hot-update.md` |
| D21 | §3.1「窗口几何记忆」（2026-09-17 新增「尺寸记忆」；2026-09-20 扩展为位置 + 尺寸；2026-12-02 收敛为只记插件页；**2026-12-03 移除**） | **自动记忆移除，改为显式保存。** 插件页初始尺寸默认来自清单 `windowSize`（plugin-spec §3.7，缺省 720×560），进入时 UI 调 `window.setBounds` 应用；拖动本身**不记忆**，用户点 footer「保存当前大小」才把当前尺寸写进 `config.windowSizes`（按插件 id，宽 480–2000 / 高 240–1400），下次打开（含独立窗口）沿用；「恢复默认大小」删除覆盖、回到声明值。宿主仍固定居中；从插件页返回时用会话内的 `window.bounds` 值还原位置。想要「一直开着、随意拖大小」的场景改走**独立窗口**：footer「独立窗口」→ 内核 `/api/window/detach` → 壳 `window.detach` 建原生窗口（label `plugin-<sid>`，原生标题栏 / 缩放），会话沿用；窗口销毁时壳通知 `window/detachedClosed` ⇒ 会话结束。旧配置里的 `windowBounds` 字段不再解析 | 记尺寸只解决了「下次还是这个大小」，却把误存的折叠高度 / 拖歪状态永久化（本仓库就踩过 720×74 的记忆）；用户要的是「这个页面持续保留、自由缩放」 ⇒ 独立窗口才是正确形态，尺寸交给系统管。移除后内核少一份状态、UI 少一套 flush/restore 时序 |
| D22 | §3.1「状态显示」（2026-09-17 新增） | 状态条显示的是**启动台自身**的占用：内核报自己（`sysinfo` 读本进程 RSS + 累计 CPU），壳用新原语 `app.usage` 报另一半（`task_info(MACH_TASK_BASIC_INFO)` 的 resident_size + user/system time），内核合并并差分出"占整机百分比"；UI 每 3s 拉 `/api/system/stats`；**不进插件 API**（底座自用，与 `app.info` 同级） | 用户要判断的是"这个启动台轻不轻"，所以要的是两个进程之和，不是整机负载 —— 整机数字（`sysinfo`）只留作 tooltip 里的对照。跨进程的"另一半"只有壳给得了（内核自己的 `os` 看不到壳的 RSS） |
| D23 | §3.1 未规定窗口材质 | **双端原生玻璃优先 + 中性表面降级**：macOS 26+ 挂载 `NSGlassEffectContainerView`/`NSGlassEffectView`（macOS 11–15 回落 `NSVisualEffectView`）；Windows 10/11 在 `apps/shell` 通过 DirectComposition（`topmost=false` 位于 `WRY_WEBVIEW` 子窗口下方）+ D3D11 合成交换链 + DXGI Desktop Duplication（按 `HMONITOR` 匹配适配器，并设置 `WCA_EXCLUDED_FROM_DDA` / `WDA_EXCLUDEFROMCAPTURE` 防止自折射，窗口隐藏即释放采集）+ HLSL 连续曲率折射着色器消费同一套 `window.setSurface` `regions` 协议，返回 `mode: "liquid-glass"`；GPU/采集不可用（如 RDP、旋转屏）或浏览器开发态返回 `supported: false`，UI 自动回落高不透明度中性表面（伪元素 + `clip-path` 双重裁剪） | 保持前端零改动、零平台分叉：多区域折叠态（搜索胶囊 + 多个独立圆钮）无法用单窗口 `DWMWA_SYSTEMBACKDROP_TYPE` 切出透明间隙，采用 DirectComposition 独立视觉层可同时覆盖折叠态多胶囊与展开态 24px 连续曲率圆角，且静态链接 CRT 不引入额外运行库；`.shell` 上禁止直接加 `backdrop-filter` / `box-shadow` 的退化约束见 [`motion.md`](motion.md) §4 |
| D24 | §3.1 / §6.2 窗口尺寸与多屏适配（2026-12-31 升级） | **由 Rust 壳层统一裁决 Display-Aware Window Geometry Policy**（`apps/shell/src/primitives/geometry.rs` + `window.rs`）：全部尺寸与定位基于当前鼠标所在屏的 DIP Work Area 与安全区外边距（`clamp(12, 0.03 × workArea, 32)`）。主窗口采用三态 Presentation Detents（`collapsed` / `expanded` / `plugin`）与双 Window Gravity：宿主 `collapsed`/`expanded` 共用 North Gravity（顶边取展开标称高度居中顶边，展开零顶边位移并做 Constraint Adjustment），宽度与展开高度按 Fluid Clamping 求解且经 `window.show` / `window/toggled` / `window.setHeight` 回传 UI 驱动网格列数（上限 9）与原生玻璃区域；插件页扩展 `windowSize` 为 Window Size Classes（`compact`/`standard`/`wide`/`large`）与 Size Hint（含 `minWidth`/`minHeight`/`maxWidth`/`maxHeight` 与兼容 `{ width, height }`），进入/切换插件页时经 `window.setBounds(gravity='center')` 在单次原子调用中（macOS `NSWindow setFrame:display:animate:` + 同步 `surface::sync_bounds_on_main`，Windows `SetWindowPos` + `surface::sync_bounds`）完成安全区缩容、正中定位与原生玻璃同步；独立窗口（`window.detach`）复用同一求解器并扣除标题栏余量；用户 `config.windowSizes` 覆盖切屏时受当前 Work Area 约束；多栏插件配合 CSS `@container` 在小屏缩窗时优雅降级 | 原实现将宿主写死 720×560、插件页先设固定尺寸而不重新居中，导致 1366×768@150% 等高缩放小屏出界/偏心闪烁，而在 2K/4K/5K 大屏上启动台又偏窄；将几何策略彻底收口到壳层纯数学模块 + 原子帧更新后，内核继续保持零屏幕/窗口状态，双端与多屏表现完全一致且可单测验证 |

---

## 9. 已知边界（安全）

| 面 | 现状 | 说明 |
|---|---|---|
| 脚本沙箱 | `no-view` / `script` 产物是**独立子进程**，拥有当前用户的完整权限（可读写文件、起子进程） | 这是"逻辑层命令"这一形态的固有代价（`plugin-spec` 已明说"不引入额外沙箱承诺"）。审计记录宿主侧调用，但无法阻止脚本自行起进程。缓解：安装时展示 `exec.spawn` 高风险能力、可拒绝（拒绝后脚本无法被 `ctx.exec.run` 拉起，但用户仍可通过命令直接触发）。**要真正沙箱化需要 WASM 或平台沙箱，属于独立议题。** |
| 插件页网络 | CSP `connect-src 'self' https:` + `default-src 'self'`，禁止访问 `127.0.0.1` | 防止插件探测本机服务 |
| 插件页与宿主 | iframe `sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-modals allow-downloads"` | 需要 `allow-same-origin` 才能用 `localStorage` / `ctx.storage` |
| 审计旁路 | 没有：所有插件→宿主调用都过 `BridgeDispatcher`（UI 侧）或 `ScriptRuntime.handleRpc`（脚本侧） | P6。唯一例外：底座基础能力（`essential` 出厂插件，不可禁用）的调用经 `AuditLog.setExempt` 豁免，不进环形缓冲与日志文件 |
| zip 安装 | 拒绝绝对路径 / `..` / 超大文件（`zip` crate 逐条校验后解压到 `.staging/`）；**符号链接**：解压不还原链接（条目按普通文件写出），因此不存在链接逃逸 | 与需求 §9 的"拒符号链接"目标等价 |

---

## 10. 测试与验收

```bash
cargo test --workspace   # Rust：内核单元 / SDK / 各插件逻辑层
pnpm typecheck           # 全部工作区包（含 packages/ui 与各插件，vue 工程走自己的 vue-tsc）
pnpm test                # TS 侧全部测试：契约 / 验收 + 各插件视图层 core 用例
pnpm build               # kernel + ui + 全部出厂插件
pnpm spec-check          # 出厂插件规范自检（清单 / N1 / N2 / N3 / 产物 / 远程资源）
pnpm design:check        # UI / 样式令牌与刻度校验（allowlist 0 条）
pnpm app:local           # 本地打包自用 .app（公证未做；自更新走 app-release.yml）
```

出厂插件在真底座上另有两条端到端冒烟：

```bash
node scripts/smoke-real.mjs          # 真内核 + 全部出厂插件（未构建的自动跳过）
node scripts/smoke-first-batch.mjs   # 四个 Vue 插件端到端（HTTP 驱动，不起壳）
```

| 层 | 位置 | 覆盖 |
|---|---|---|
| 单元 | `tests/unit/` | 清单校验矩阵、历史排序/淘汰/原子写、路径穿越、审计打码、拼音匹配、Context 装配期裁剪（含 disposer 逆序） |
| 契约 | `tests/contract/` | `echo-plugin` 覆盖 §8.6 全表（含 `exec.run` / token 校验 / 未授权 / 管理面 `FORBIDDEN`） |
| 验收 | `tests/smoke/` | §1.3 口径：零插件可启动可搜索、装插件后立刻可搜、执行写历史、固定项持久化、禁用后命令消失而历史置灰、卸载后目录消失 |
| 插件用例 | `plugins/*/test/`、`packages/*` | 各插件视图层的 core 纯函数；`packages/ui` 等公共库（`pnpm test` 一并收集）。逻辑层用例在各插件 crate 的 `cargo test` |

---

## 11. Windows 热更新：边界与不变量（精简）

> Windows 三层远程更新**均已落地**（2026-09-20）。本节只留「做 Windows 时不能破坏什么」与「还欠什么」——
> 调研过程、文件锁实验清单（E1–E8）属计划口径，不入库。

**谁来执行替换 —— 能力判断，不是平台判断**：

| 层 | macOS / Linux | Windows |
|---|---|---|
| 插件 | `install_prepared` 自己换（rename + 备份 + 失败回滚） | 同上（win-x64 产物已在 `plugins-latest`） |
| 内核 | 内核**自己**换（运行中的映像允许被替换） | 内核**只写台账**（`hot/bin/pending.json`），由壳在「内核已退出、尚未拉起」的窗口里换（`apps/shell/src/kernel_swap.rs`） |
| 应用（壳） | `swap.sh`：整个 `.app` rename | `swap.ps1`：同卷暂存、整目录换位，目录占用时逐项替换并逆序撤销 |

壳在 `app.info.kernelSwap` 声明能换核 ⇒ 内核写台账；老壳不报 ⇒ **退回内核自换并明确报错**（绝不写一份没人执行的台账）。
`hot/status` 用 `swapOwner` 把这个选择外化，UI 与测试只读状态、不做平台判断。

**三条 macOS 不变量（做 Windows 不许退步）**：① 内核换核仍由内核自己完成（defer 换核**不是**默认路径）；
② `.app` 内仍拒绝（`SIGNED_BUNDLE` 不放开）；③「连续 2 次启动未就绪 ⇒ 自动回滚」的语义与字段不变。

**平台差异只活在实现里**：`fsx::replace_file` / `proc::adopt` 式收口 + `#[cfg] mod imp`（沿用 `selection.rs` / `usage.rs` 的 house pattern），
**调用点不写 `#[cfg]`**；跨进程分工用台账（数据化）表达，便于在 macOS 上构造 Windows 台账做测试；
重试策略参数化（`util::fsx::RENAME_POLICY`）且只重试瞬时错误（Windows 共享 / 锁冲突，unix `EBUSY` / `ETXTBSY`）。

**还欠的（Windows 真机验收）**：`swap.ps1` 断电 / 强杀恢复与内核「重启间隙替换」实跑；
插件 `install_prepared` 实机（句柄释放滞后、杀软实时扫描、孙进程握锁 ⇒ **Job Object 进程树收口未做**）；
下载包剥离 MOTW（`Zone.Identifier`）；arm64 与企业管控（AppLocker / WDAC / 受控文件夹访问）列为「不保证」场景，
探测到安装位不可写则降级为「提示手动更新」；Authenticode（替换不涉签名身份，暂不接）与 NSIS 安装器（装 `Program Files` 才需要）。

**人工验收（自动化覆盖不到的部分）**：自动化已覆盖「会话能开、生产资源可达、桥与脚本正确、能力越权被拒、数据落点正确」；
下面这些在发版/大改后仍需人点一遍：粘贴→格式化→树视图（json-tools）、footer 按键与 `Esc` 分级退出、截图→粘贴导入（totp）、host-manager 的块开关与提权写入回读校验、拖拽重排后的固定顺序落库。
