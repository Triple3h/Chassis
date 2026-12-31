# Chassis

跨平台插件化启动台：Tauri 2 Rust 壳（`apps/shell`）、Rust 内核（`apps/kernel`，bin `launcher-kernel`）、Vue 3 启动台 UI（`apps/launcher-ui`）与出厂插件（`plugins/`），支持 macOS 11+ 与 Windows 10+。

## 红线

- **底座零能力**：`apps/kernel` 严禁出现具体能力实现或能力词（应用扫描、文件读写、联网等全部归插件）。
- **能力即权限**：未声明的 `capability` 在装配期裁剪；出厂插件走同一套清单机制（仅 `internal-*` 与 `essential` 例外）。
- **运行时零 Node**：内核与 `no-view` / `script` 命令编译为独立 Rust 可执行文件；内核 `stdout` 独占 JSON-RPC 2.0，日志一律走 `stderr`。
- **规范先行**：实现未规定行为或改 schema 前，先更新对应真源文档。
- **版本与发布**：只能用 `pnpm version:set <app|kernel> <version>` 改 `version.json`，严禁手改衍生版本号；发版是显式动作（`pnpm ship`），CI 忽略 `main` 推送。

## 验证与盲区

交付前运行：

```bash
cargo test --workspace && pnpm typecheck && pnpm test && pnpm build && pnpm spec-check && pnpm changelog:check
```

- 改 `apps/shell/` 时额外跑 `cargo test --manifest-path apps/shell/Cargo.toml`（壳被根 `Cargo.toml` exclude）。
- 改 UI / 样式时额外跑 `pnpm design:check`；大改或发版前用 `pnpm app:local` 起打包 `.app` 实测。

## 提交与变更记录

- 面向用户的新增、交互变更或修复，同步更新对应通道 `CHANGELOG` 顶部的 `## [Unreleased]`（写法见 `chassis-release` 技能或 `docs/release-channels.md` §3）。
- 提交采用 Conventional Commits + 中文说明；测试使用中文标题，TS 遵循周边风格（2 空格、单引号、无分号），Rust 遵循 `rustfmt`。

## 文档与技能路由

| 改动面 | 先读真源 / 技能 |
|---|---|
| 行为规格与交互边界 | [`docs/launcher-requirements.md`](docs/launcher-requirements.md) |
| 壳 / 内核架构、协议与差异 | [`docs/architecture.md`](docs/architecture.md) |
| 插件开发、清单与能力 | 技能 `chassis-plugin-dev`、[`docs/plugin-spec.md`](docs/plugin-spec.md)、[`docs/plugin-dev-guide.md`](docs/plugin-dev-guide.md) |
| UI 刻度、令牌与动效 | 技能 `chassis-ui`、[`docs/design.md`](docs/design.md)、[`docs/motion.md`](docs/motion.md) |
| 发版、版本号、Windows 交叉检查与本地打包 | 技能 `chassis-release`、[`docs/release-channels.md`](docs/release-channels.md)、[`docs/shell-hot-update.md`](docs/shell-hot-update.md)、[`docs/kernel-hot-update.md`](docs/kernel-hot-update.md)、[`docs/permissions.md`](docs/permissions.md) |
