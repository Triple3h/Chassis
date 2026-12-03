# 设置与插件管理（internal-settings）样式审计

对象：`plugins/internal-settings/index.html`（内嵌样式，11 处 R1）+ `src/view/main.ts`（5 处调色板 R1）。
入口：托盘「设置…」（`tray/menu {id:"settings"}`）。空数据根截图，无本机设置值。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| 阴影 / 滑块 / 主按钮高光的裸 rgba / hex | 11 |
| 取色器预设 hex（main.ts） | 5 |
| R2 / R3 | 0 / 0 |

## 2. 收口规则

- 已有 `:root` 令牌不动；新增局部令牌：`--shadow-seg`、`--shadow-pop`、`--shadow-card`、`--swatch-border`、`--knob`、`--knob-shadow`、`--btn-sheen`、`--btn-sheen-strong`、`--primary-ink`。
- 调色板五个预设收进 `:root` 的 `--preset-*`；`main.ts` 通过 `getComputedStyle` 读取，不再硬编码 hex。
- 注释里的旧 hex 改为描述（「对比只有 4.46:1」）。

## 3. 结果

- R1 16 → **0**；allowlist 86 → **70**（−16 / +0）。
- 截图：`design/shots/{light,dark}-internal-settings-main-{before,after}.png`（托盘入口，前后视觉一致）。
- 未覆盖：外观 / 插件 / 数据 / 关于分页与取色器交互；只做编译与静态替换。
