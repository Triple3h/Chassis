# 备忘快贴（snips）样式审计

对象：`plugins/snips/src/`（App.vue + SnipDialog.vue + app.css）。
入口：启动台搜索「备忘」→「备忘快贴」。空数据根截图，无本机快贴内容。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 5 |
| `text-[11.5px]` | 3 |
| `text-[12.5px]` | 3 |
| `text-[13px]` | 3 |
| 尺寸 `w-/h-/max-h-[…]` | 5 |
| R2 合计 | **19** |
| R1 / R3 | 0 / 0 |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：190/272/200/150/140 → `w-48` / `w-68` / `w-50` / `w-38` / `h-48` / `max-h-35`。
- 间距：`gap-1.5→2`、`gap-2.5→3`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 19 → **0**；allowlist 188 → **169**（−19 / +0）。
- 截图：`design/shots/{light,dark}-snips-main-{before,after}.png`；实测字号 11.5/11/12.5/12/13 → 11.5/11/12.5/13。
- 未覆盖：新建/编辑快贴对话框、图片粘贴态；只做编译与静态替换。
