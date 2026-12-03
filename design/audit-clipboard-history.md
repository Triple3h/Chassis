# 剪贴板历史（clipboard-history）样式审计

对象：`plugins/clipboard-history/src/App.vue`（9 处 R2）+ app.css。
入口：开发内核的搜索索引里没有该插件（搜索「剪贴板」「历史」都只剩翻译/Google），**未生成截图，不伪造**。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 3 |
| `text-[11.5px]` | 2 |
| `text-[12.5px]` | 2 |
| `text-[13px]` | 1 |
| `max-h-[52vh]` | 1 |
| R2 合计 | **9** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：52vh（720 视口约 374px）→ `max-h-94`（376px）。
- 间距：`gap-1.5→2`、`gap-2.5→3`、`ml-1.5→2`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 9 → **0**；allowlist 101 → **92**（−9 / +0）。
- 截图：**无**（入口在开发内核不可达）；以 design:check / typecheck / build 作为证据。
- 未覆盖：列表、预览、空态；只做编译与静态替换。
