# 计算稿纸（calc-pad）样式审计

对象：`plugins/calc-pad/src/App.vue`（12 处 R2）+ app.css。
入口：启动台搜索「计算」→「计算稿纸」。空数据根截图。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 4 |
| `text-[11.5px]` | 2 |
| `text-[12.5px]` | 3 |
| `text-[13px]` | 1 |
| 尺寸 `w-[168/120px]`、`max-w-[45%]` | 3 |
| R2 合计 | **12** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：168/120 → `w-42` / `w-30`；错误列 45% 用分数刻度 `max-w-9/20`，构建产物仍为 `max-width:45%`。
- 间距：`gap-1.5→2`、`gap-0.5→1`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 12 → **0**；allowlist 134 → **122**（−12 / +0）。
- 截图：`design/shots/{light,dark}-calc-pad-main-{before,after}.png`。
- 未覆盖：行内错误态、空稿纸新增流程；只做编译与静态替换。
