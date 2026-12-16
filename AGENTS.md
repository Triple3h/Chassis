# Chassis

跨平台插件化启动台：Tauri 2 Rust 壳（`apps/shell`）+ Rust 内核（`apps/kernel`，bin `launcher-kernel`）+ Vue 3 启动台 UI（`apps/launcher-ui`）+ 出厂插件（`plugins/`），支持 macOS 11+ 与 Windows 10+，运行时零 Node 依赖。

## 核心红线

- **底座零能力**：内核（`apps/kernel`）diff 中严禁出现任何具体能力词（扫描应用、读写文件、打开网址、连网等全部归属插件）。
- **出厂自带 ≠ 内核内嵌**：出厂插件走同一套清单与能力机制，可禁用、可卸载（仅 `internal-*` 管理面与 `essential` 基础插件按规范例外）。
- **能力即权限**：未在清单声明的 `capability` 在装配期直接裁剪（插件侧表现为方法不存在，而非运行时报错）。
- **运行时零 Node**：内核与所有 `no-view` / `script` 逻辑层命令均编译为独立 Rust 可执行文件。
- **规范先行（Docs-first）**：实现未规定的行为前，先补对应真源文档再写代码；字段、槽位或 schema 变更时同步刷新文档。

## 文档路由

| 改动面 | 必读真源 |
|---|---|
| 行为规格 / 交互边界 / 里程碑 | [`docs/launcher-requirements.md`](docs/launcher-requirements.md) |
| 壳 / 内核拓扑 / 协议 / 数据目录 / Windows 更新 | [`docs/architecture.md`](docs/architecture.md)（偏离需求先记 §8） |
| 插件清单 / 能力表 / 命令形态 / 远程更新契约 | [`docs/plugin-spec.md`](docs/plugin-spec.md) |
| 写或改插件工程 / 踩坑清单 / 18 个出厂插件 | [`docs/plugin-dev-guide.md`](docs/plugin-dev-guide.md)、[`plugins/README.md`](plugins/README.md) |
| UI 刻度 / 组件规范 / 动效 / 中性表面 | [`docs/design.md`](docs/design.md)、[`docs/motion.md`](docs/motion.md)（`--cx-*` 令牌见 [`docs/design/chassis-spotlight/DESIGN.md`](docs/design/chassis-spotlight/DESIGN.md)） |
| 发版 / CI / 版本号 / 自更新 / 签名与 TCC | [`docs/release-channels.md`](docs/release-channels.md)、[`docs/shell-hot-update.md`](docs/shell-hot-update.md)、[`docs/kernel-hot-update.md`](docs/kernel-hot-update.md)、[`docs/permissions.md`](docs/permissions.md) |

## 构建与验证

交付前必跑：

```bash
cargo test --workspace && pnpm typecheck && pnpm test && pnpm build && pnpm spec-check
```

按改动面追加：
- **改 `apps/shell/`**：单独运行 `cargo test --manifest-path apps/shell/Cargo.toml`（`apps/shell` 被根 `Cargo.toml` exclude，`cargo test --workspace` 不会覆盖壳）。
- **改 UI / 样式**：先读 `docs/design.md` 与 `docs/motion.md`，改动后跑 `pnpm design:check`（[`design/allowlist.json`](design/allowlist.json) 必须保持 0 条）；需要双主题真实截图走查时用 `pnpm design:shots`。
- **改版本号**：运行 `pnpm version:check`。
- **局部快速测试**：`pnpm test:unit` / `pnpm test:contract` / `pnpm smoke` / `pnpm smoke:real` / `pnpm smoke:first-batch`（TS harness 会自动构建并拉起真实 `launcher-kernel`）。
- **联调与真机核验**：`pnpm dev`（数据落 `.dev-data/`）、`pnpm shell:dev`、`pnpm app:local`（大改或发版前须起打包产物 `.app` 实测，生产资源路径不同于 dev server）。

## 关键约束

- **版本唯一真源**：App 与内核版本只能通过 `pnpm version:set <app|kernel> <version>` 修改根目录 `version.json`，**严禁手改** `tauri.conf.json`、`Cargo.toml`、`Cargo.lock` 中的衍生版本号（漂移会让客户端静默错过更新）。
- **产物与沙箱**：`no-view` / `script` 命令名必须与 `dist/<name>`（Windows 为 `<name>.exe`）逐字相同；插件只可写宿主注入的 `dataPath`，安装目录只读；严禁明文落盘密钥或口令。
- **协议通道**：内核 `stdout` 独占 stdio JSON-RPC 2.0，所有运行日志一律输出到 `stderr`。
- **Windows 编译约束**：`.cargo/config.toml` 的 `+crt-static` 不可移除（`scripts/pack-win.mjs` 会扫描 `.exe` 并拦阻动态链接）。在 macOS 上交叉检查需排除依赖 `ring` 的两个 crate：
  `cargo check --workspace --exclude launcher-plugin-translate --exclude launcher-plugin-internal-store --target x86_64-pc-windows-msvc`
  检查壳层时需将环境变量 `RC` 指向一个探针输出以 `OVERVIEW: LLVM Resource Converter` 开头且退出码为 0 的 stub。
- **发布边界**：CI 忽略 `main` 推送，发版永远是显式动作（日常用 `pnpm ship <kernel|app|plugin <id>>`，详见 [`docs/release-channels.md`](docs/release-channels.md)）。

## 编码与提交

- **代码风格**：TypeScript 使用 2 空格缩进、单引号、无分号、`strict` + `verbatimModuleSyntax`（纯类型必须写 `import type`），无独立 linter，保持周边风格并用 `pnpm typecheck` 把关；Rust 遵循 `rustfmt`（4 空格）。
- **命名约定**：插件 id 使用 `kebab-case`，Vue 组件使用 `PascalCase`，TS/JS 模块使用 `camelCase`。
- **测试组织**：Rust 测试放在模块同文件与 `apps/kernel/tests/`；TS 使用无框架 harness（[`tests/helpers/assert.ts`](tests/helpers/assert.ts)、[`tests/helpers/harness.ts`](tests/helpers/harness.ts)），测试文件命名 `*.test.ts`，使用**中文测试标题**描述行为，按层放入 `tests/{unit,contract,smoke}` 与各插件 `test/` 下。
- **提交与 PR**：采用 Conventional Commits + 中文主题与说明正文（如 `feat: ...`、`fix(shell): ...`、`chore: 版本升到 app 0.1.24`）；PR 写明行为变更与原因、列出跑过的验证命令，UI 改动附前后截图。
