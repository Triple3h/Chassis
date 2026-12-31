---
name: chassis-ui
description: Chassis 启动台 UI 与插件页视觉、样式和动效开发规范。在修改 apps/launcher-ui、packages/ui、插件 Vue/CSS 界面或窗口动效时使用。
---

# Chassis UI 与动效规范

改动前按需读取：`docs/design.md`、`docs/motion.md`、`docs/design/chassis-spotlight/DESIGN.md`（`--cx-*` 令牌）。

## 规范要点

- Vue 组件命名使用 `PascalCase`，TS/JS 模块使用 `camelCase`。
- 样式严格走中性表面与 `--cx-*` 设计令牌，不写裸色值或绕开工具类的任意值。
- 多栏插件视图在窄窗下须通过 `@container` 降级，避免缩窗溢出。

## 校验

- 改动后必须运行 `pnpm design:check`，确保 `design/allowlist.json` 保持 0 条。
- 同步运行 `pnpm typecheck && pnpm build:ui`；需要双主题真实截图走查时运行 `pnpm design:shots`。
