# 文本比对（text-diff）样式审计

对象：`plugins/text-diff/src/App.vue`（6 处 R2）+ app.css。
入口：开发内核里点开「文本比对」后 iframe 立即被拆除（Page.createIsolatedWorld 找不到 frame），**未生成截图，不伪造**。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11.5px]` | 3 |
| `text-[12.5px]` | 1 |
| `text-[13px]` | 2 |
| R2 合计 | **6** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11.5→`text-caption`。
- 间距：`px-1.5→2`、`py-1.5→2`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 6 → **0**；allowlist 92 → **86**（−6 / +0）。
- 截图：**无**（开发内核 iframe 立即拆除）；以 design:check / build 作为证据。
- 未覆盖：所有比对视图；只做编译与静态替换。
