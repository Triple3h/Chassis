---
name: chassis-release
description: Chassis 发版、版本号变更、CHANGELOG 维护、Windows 交叉编译检查与 macOS 本地打包替换流程。在改版本号、更新 CHANGELOG、运行 pnpm ship、在 macOS 上检查 Windows 编译或打包安装本地 Chassis.app 时使用。
---

# Chassis 发版、版本与本地打包

按需查阅规范真源：`docs/release-channels.md`、`docs/shell-hot-update.md`、`docs/kernel-hot-update.md`、`docs/permissions.md`。

## 版本号唯一真源

- App 与内核版本只能通过 `pnpm version:set <app|kernel> <version>` 修改根目录 `version.json`，严禁手改 `apps/shell/tauri.conf.json`、`Cargo.toml`、`Cargo.lock`。
- 改完后运行 `pnpm version:check` 校验无漂移。

## CHANGELOG 维护

- App 壳 / UI 记入 `CHANGELOG.md`，内核记入 `CHANGELOG-kernel.md`，插件记入 `plugins/<id>/CHANGELOG.md`。
- 仅记录面向用户的新增、交互变更或修复；无用户感知的 `docs/test/chore/refactor` 不写；同一主题多轮迭代直接合并改写，不写内部代号或测试流水账。
- 语法使用 `### Added` / `### Changed` / `### Fixed` 与平级 `- 条目`（可搭配 `**加粗**` / `` `代码` ``），禁止嵌套子列表（客户端更新页只渲染平级列表）。
- 运行 `pnpm changelog:check` 验证格式；`pnpm ship` 发版时自动将顶部非空 `## [Unreleased]` 转正并清空（空则回落到 commit 收集）。

## 发版边界

- CI 忽略 `main` 推送，发版通过 `pnpm ship <kernel|app|plugin <id>>` 显式触发。

## Windows 交叉检查（macOS 上）

- `.cargo/config.toml` 的 `+crt-static` 不可移除（`scripts/pack-win.mjs` 会拦阻动态链接）。
- 检查 workspace 需排除依赖 `ring` 的两个 crate：

```bash
cargo check --workspace --exclude launcher-plugin-translate --exclude launcher-plugin-internal-store --target x86_64-pc-windows-msvc
```

- 检查 `apps/shell` 时，将环境变量 `RC` 指向一个输出以 `OVERVIEW: LLVM Resource Converter` 开头且退出码为 0 的 stub。

## macOS 本地打包替换运行中进程

1. 先构建并打包：`pnpm app:local`（如刚跑过 `pnpm build`，可加 `-- --skip-build` 跳过前置构建）。
2. 退出运行中的 `/Applications/Chassis.app` 并替换新包。
3. 若版本号未升，须删除 `~/Library/Application Support/Chassis/kernel`（触发新壳重新投放新内核与 UI）以及 `~/Library/Application Support/Chassis/extensions/` 中同名旧出厂插件覆盖（保留 `plugins/` 用户数据与 `config.json`）。
4. 重新启动 `/Applications/Chassis.app` 并核对 `~/Library/Application Support/Chassis/logs/kernel.log`。
