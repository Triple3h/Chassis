# Chassis

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: macOS 11+ / Windows 10+](https://img.shields.io/badge/platform-macOS%2011%2B%20%7C%20Windows%2010%2B-lightgrey.svg)
![Rust: stable](https://img.shields.io/badge/rust-stable-dea584.svg)
![Plugin API: v2](https://img.shields.io/badge/plugin%20api-v2-7c3aed.svg)

**一个插件化的跨平台启动台**：全局热键唤出，输入即搜，结果以图标网格呈现，支持「已固定」与「最近使用」，原生支持 macOS 11+ 与 Windows 10+。

**[下载 Windows x64 安装包（EXE）](https://github.com/Triple3h/Chassis/releases/tag/app-latest)**。在发布页选择以 `-win-x64-setup.exe` 结尾的文件，首次安装或手动升级均适用。升级前先保存工作并退出 Chassis。免安装用户可选同版本的 ZIP，完整解压后运行，保留旁边的 `resources` 目录。

底座采用**零能力内核**设计：内核只提供插件运行时、搜索调度与协议，具体能力（扫描应用、搜文件、打开网址、算验证码等）全部归属插件。壳、内核与逻辑层插件均以 Rust 编译，**应用运行时零 Node 依赖**。

| 设计约束 | 含义 |
|---|---|
| **底座零能力** | 内核里不出现任何具体能力；所有能力均由插件实现 |
| **出厂自带 ≠ 内核内嵌** | 18 个出厂插件与第三方插件走同一套清单与能力机制，可禁用、可卸载（仅 `internal-*` 管理面与 `essential` 基础插件按规范例外） |
| **能力即权限** | 未声明的 capability 在装配期直接裁剪，插件侧表现为「方法不存在」，而非运行时被拒绝 |

## 核心特性

- **轻量唤出**：macOS 默认 `⌥Space`、Windows 默认 `Ctrl+Shift+Space`；每次以折叠态单行搜索框唤出并居中于鼠标所在屏，空闲揭示快捷圆钮；失焦或 `Esc` 分步退出；唤出时自动带入前台选中文本。
- **实时搜索**：支持拼音（全拼 / 首字母 / 多音字）、前缀与模糊匹配；空输入首页展示「已固定 / 已安装插件」，有输入展示「已固定 / 最佳匹配 / 最近使用」；支持算式直出与计算稿纸续算。
- **图标网格**：分区折叠、跨分区键盘导航、动作菜单、二级详情面板、固定项拖拽重排与虚拟滚动（> 200 条）；插件页支持独立原生窗口与显式保存尺寸。
- **18 个出厂插件**：应用启动、文件搜索、网址直达、聚合翻译、TOTP 验证码、Hosts 管家、进程管理、文本比对、JSON 工具箱、备忘快贴、计算稿纸、Markdown 笔记、ToDo 待办、录屏助手、剪贴板历史（Windows）、KeePass 密码库、更新与设置管理，详见 [`plugins/README.md`](plugins/README.md)。
- **离线可审计**：未声明权限装配期不挂载；全部跨进程调用过统一审计入口；数据全落本机（底座自身不联网）。

## 架构

```
┌ 壳（Rust / Tauri 2）   窗口 · 热键 · 托盘 · 单实例 · 通知 · 剪贴板 · 打开   ← 只有系统原语
├ 内核（Rust）           插件运行时 · 服务总线 · 注册表 · 搜索 · 历史 · 审计
├ 启动台 UI（Vue 3）     搜索框 · 图标网格 · 键盘导航 · 动作菜单 · 独立窗口
└ 插件                   view = iframe 页面（每插件独立端口 ⇒ 独立 origin）；no-view / script = 独立 Rust 子进程
```

通信拓扑、HTTP 端口与数据目录布局见 [`docs/architecture.md`](docs/architecture.md)。

## 安装、构建与开发

环境要求：**macOS 11+ / Windows 10+**（各自平台原生构建）、**Rust stable**、**Node.js ≥ 22**（仅开发与构建期）、**pnpm 10**。

```bash
pnpm install
pnpm dev          # 浏览器联调内核 + UI（数据落 .dev-data/，不起壳）
pnpm shell:dev    # 启动真实 macOS 壳本地调试
pnpm build        # Release 构建内核 + UI + 全部 18 个出厂插件
pnpm app:local    # macOS 打包并签名 → dist-app/Chassis.app
pnpm app:win      # Windows 生成 dist-app/Chassis-<version>-win-<arch>-setup.exe 及配套 ZIP
pnpm win:doctor   # Windows x64 编译环境诊断
pnpm win:dev      # 隔离的 Windows 调试版，可加 --local 快速调试本地启动
pnpm win:logs     # 调试版日志
pnpm win:build    # 本地打包，不发布
pnpm win:deploy   # 构建并更新本机安装版，可加 --migrate-local 合并调试版手工启动项
pnpm win:update-test # 隔离目录中的整包替换、重启和回滚
```

Windows 本地构建 EXE 安装包需要 NSIS（`makensis.exe`）。未安装 NSIS 时，本地只生成绿色版和 ZIP；发布构建必须生成安装包。应用内更新仍使用 ZIP。

Windows 可以直接双击 [winDev.cmd](scripts/winDev.cmd) 或 [winUpdateTest.cmd](scripts/winUpdateTest.cmd)。前者启动独立调试版，后者仅在新建的测试目录里验证替换和回滚。详见[开发与验收](docs/architecture.md#windows-本地开发与验收)。

> 代码签名、TCC 系统权限、`host-manager` 免授权写入与 Windows SmartScreen 见 [`docs/permissions.md`](docs/permissions.md)。

## 基本使用与更新

| 快捷键 | 行为 |
|---|---|
| `⌥Space`（Windows `Ctrl+Shift+Space`） | 唤出 / 隐藏启动台 |
| `↑` `↓` `←` `→` / `Tab` | 跨分区网格导航（`Shift+Tab` 反向） |
| `⌘↓` / `⌘↑` | 展开 / 收起结果面板 |
| `Enter` / `⌘Enter`（`⇧Enter`） | 执行默认动作 / 第二动作 |
| `⌘K` / `⌘I` / `⌘,` | 动作菜单 / 二级详情面板 / 打开设置 |
| `Esc` / `⌘W` | 插件页返回；搜索态下 `Esc` 分步退出（关详情 → 清输入 → 收起面板 → 隐藏） |

- **数据与排障**：数据目录位于 macOS `~/Library/Application Support/Chassis/`、Windows `%APPDATA%\Chassis/`（可用 `LAUNCHER_DATA_ROOT` 覆盖），排障日志位于同目录 `logs/shell.log` 与 `logs/kernel.log`（完整布局见 [`docs/architecture.md`](docs/architecture.md) §7）。
- **三通道自更新**：通过托盘「检查更新…」或「设置 → 关于」打开更新页，**插件**（`plugins-latest`）、**内核**（`kernel-latest`）与**应用**（`app-latest`）各自独立检查与更新，优先读取 npmmirror 签名索引并回落 GitHub 直链，sha256 校验、失败自动回滚。详述见 [`docs/shell-hot-update.md`](docs/shell-hot-update.md)、[`docs/kernel-hot-update.md`](docs/kernel-hot-update.md) 与 [`docs/release-channels.md`](docs/release-channels.md)。

## 仓库结构

```text
apps/        shell（Tauri 2 壳）· kernel（Rust 内核 launcher-kernel）· launcher-ui（Vue 3 启动台 UI）
packages/    plugin-manifest · plugin-api（@launcher/api）· plugin-sdk-rs · plugin-cli · ui（@launcher/ui）
plugins/     18 个出厂插件（esbuild 或 Vite + Vue 视图层 + Rust 逻辑层）
tests/       fixtures（echo-plugin 等）与 unit / contract / smoke 测试套件
scripts/     构建、测试、打包、发版与静态校验脚本
docs/        需求、架构、插件规范、开发手册、UI 规则、发布与权限文档
```

## 文档导航

| 主题 | 文档 |
|---|---|
| 需求与行为规格 | [`docs/launcher-requirements.md`](docs/launcher-requirements.md) |
| 内核实现与数据布局 | [`docs/architecture.md`](docs/architecture.md) |
| 插件契约与能力表 | [`docs/plugin-spec.md`](docs/plugin-spec.md) |
| 插件开发实战与踩坑 | [`docs/plugin-dev-guide.md`](docs/plugin-dev-guide.md) · [`plugins/README.md`](plugins/README.md) |
| UI 设计规则与动效 | [`docs/design.md`](docs/design.md) · [`docs/motion.md`](docs/motion.md) · [`docs/design/chassis-spotlight/DESIGN.md`](docs/design/chassis-spotlight/DESIGN.md) |
| 发布通道与热更新 | [`docs/release-channels.md`](docs/release-channels.md) · [`docs/kernel-hot-update.md`](docs/kernel-hot-update.md) · [`docs/shell-hot-update.md`](docs/shell-hot-update.md) |
| 签名与系统权限 | [`docs/permissions.md`](docs/permissions.md) |
| 合规与编码 Agent 指南 | [`docs/THIRD-PARTY.md`](docs/THIRD-PARTY.md) · [`AGENTS.md`](AGENTS.md) |
| 插件演进路线图 | [`ROADMAP.md`](ROADMAP.md) |

## 开发验证

```bash
cargo test --workspace && pnpm typecheck && pnpm test && pnpm build && pnpm spec-check
```

改动 UI / 样式时补充 `pnpm design:check`，改动壳层补充 `cargo test --manifest-path apps/shell/Cargo.toml`，并启动打包产物 `.app` 实测。

## 许可证

[MIT](LICENSE)。包含的第三方衍生组件与许可证原文见 [`docs/THIRD-PARTY.md`](docs/THIRD-PARTY.md)。
