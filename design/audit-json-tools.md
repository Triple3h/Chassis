# JSON 工具箱（json-tools）样式审计

对象：`plugins/json-tools/src/`（App.vue + HistoryDialog.vue + app.css）。
入口：启动台搜索「JSON」→「JSON 格式化」。空数据根截图。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 1 |
| `text-[11.5px]` | 4 |
| `text-[12.5px]` | 4 |
| `text-[13px]` | 1 |
| R2 合计 | **10** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 间距：`gap-0.5→1`、`gap-1.5→2`、`gap-2.5→3`、`px-1.5→2`、`py-1.5→2`、`mt-0.5→1`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 10 → **0**；allowlist 111 → **101**（−10 / +0）。
- 截图：`design/shots/{light,dark}-json-tools-main-{before,after}.png`。
- 未覆盖：树视图错误态、历史对话框；只做编译与静态替换。
