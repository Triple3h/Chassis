# 聚合翻译（translate）样式审计

对象：`plugins/translate/src/App.vue`（11 处 R2）+ app.css。
入口：启动台搜索「翻译」→「翻译工作台」。空数据根截图。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 1 |
| `text-[11.5px]` | 4 |
| `text-[12.5px]` | 4 |
| `text-[13px]` | 1 |
| 尺寸 `w-[112/140px]` | 2 |
| R2 合计 | **11** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：112 / 140 → `w-28` / `w-35`。
- 间距：`px-2.5→3`、`px-3.5→4`、`py-1.5→2`、`py-2.5→3`、`gap-1.5→2`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 11 → **0**；allowlist 122 → **111**（−11 / +0）。
- 截图：`design/shots/{light,dark}-translate-main-{before,after}.png`。
- 未覆盖：翻译结果、错误提示、命名风格复制态（需要 API 凭据）；只做编译与静态替换。
