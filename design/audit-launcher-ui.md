# 启动台本体（apps/launcher-ui）样式审计

对象：`apps/launcher-ui/src/` 8 个文件（42 处）。
入口：启动台整页。**浏览器里宿主未 show 时 body 文本为空，未生成截图（不伪造）**；改为静态与构建验证。

## 1. 命中盘点（改前）

| 文件 | 命中 |
|---|---|
| `SearchBox.vue` | 25 处折叠态裸色（胶囊 + 圆钮的亮/暗实心表面） |
| `ActionsMenu.vue` | 7 处（240/320/320px、10.5px、8px、13px、cx 颜色） |
| `FooterBar.vue` | 3 处（32px、11px、cx 颜色） |
| `PluginView.vue` | 3 处（12/13px、fg-muted） |
| `IconGlyph.vue` | 2 处 `--icon-fg` |
| `App.vue` / `DetailPanel.vue` | 各 1 处（13px / 320px） |

## 2. 收口规则

- SearchBox：折叠态全部收进 `--sb-sheet-*`、`--sb-pin-*`、`--sb-settings-ink`，亮色在同一元素上覆盖同名令牌；数值逐字保留。
- ActionsMenu：`min-w-60`、`max-w-80`、`max-h-80`、`.p-2`、`.pt-2`、`rounded-sm`、`text-micro`、`text-body`、`text-faint`。
- FooterBar：`h-8`、`text-micro`、`text-faint`。
- PluginView：`text-body` / `text-ui` / `text-muted`（原 `--fg-muted` 与 launcher-muted 仅差 1 个色阶）。
- IconGlyph：新增桥接 `--color-iconfg`，`text-iconfg` 与原 `--icon-fg` 同值。
- 间距：toast `py-2.5→3`。

## 3. 结果

- 42 → **0**；allowlist 42 → **0**（全仓零违规）。
- 截图：**无**（宿主未 show）；以 design:check / typecheck / build:ui 作为证据。
- 未覆盖：折叠态圆钮、右键菜单、加载失败态；数值等价替换，未新增视觉取值。
