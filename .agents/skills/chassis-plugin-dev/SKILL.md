---
name: chassis-plugin-dev
description: Chassis 出厂插件开发、清单变更、Rust 逻辑层命令与插件测试指南。在新建或修改 plugins/ 下插件、调整 package.json 清单或 capabilities 时使用。
---

# Chassis 插件开发与规范

按需查阅真源：`docs/plugin-spec.md`、`docs/plugin-dev-guide.md`、`plugins/README.md`。

## 硬约束

- 插件 id 使用 `kebab-case`；出厂插件走同一套清单与能力机制（仅 `internal-*` 管理面与 `essential` 基础插件按规范例外）。
- `no-view` / `script` 命令名必须与 `dist/<name>`（Windows 为 `<name>.exe`）逐字相同，且全部编译为独立 Rust 可执行文件（运行时零 Node）。
- 插件只能写入宿主注入的 `dataPath`，安装目录只读；严禁明文落盘密钥或口令。
- 新增或变更插件清单字段、槽位、能力时，先更新 `docs/plugin-spec.md` 再改代码。

## 测试与验证

- TS 测试使用无框架 harness（`tests/helpers/assert.ts`、`tests/helpers/harness.ts`），文件命名 `*.test.ts`，使用中文测试标题，放入 `plugins/<id>/test/` 或 `tests/{unit,contract,smoke}`。
- 交付前运行：`pnpm build:plugins && pnpm typecheck && pnpm spec-check && pnpm test`。
