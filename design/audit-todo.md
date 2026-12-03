# ToDo 待办（todo）样式审计

对象：`plugins/todo/src/`（App.vue + TaskDialog.vue + app.css）。
入口：启动台搜索「待办」→「ToDo 待办」。空数据根截图，无本机任务。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 6 |
| `text-[11.5px]` | 4 |
| `text-[12.5px]` | 1 |
| `text-[13px]` | 1 |
| 尺寸 `w-/h-[…]` | 7 |
| R2 合计 | **19** |
| R1 / R3 | 0 / 0 |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：92/132/228/52/120 → `w-23` / `w-33` / `w-57` / `w-13` / `w-30` / `h-23`。
- 间距：`gap-1.5→2`、`gap-2.5→3`、`gap-0.5→1`、`mr-0.5→1`。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R2 19 → **0**；allowlist 169 → **150**（−19 / +0）。
- 截图：`design/shots/{light,dark}-todo-main-{before,after}.png`；实测字号 11.5/11/12.5/12/13 → 11.5/11/12.5/13。
- 未覆盖：新建/编辑任务对话框、番茄钟运行态；只做编译与静态替换。
