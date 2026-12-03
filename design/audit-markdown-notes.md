# Markdown 笔记（markdown-notes）样式审计

对象：`plugins/markdown-notes/src/`（App.vue 12 处 R2；notes.ts 导出预览 3 处 R1；测试夹具 1 处 R1）。
入口：启动台搜索「笔记」→「Markdown 笔记」。空数据根截图，无本机笔记。

## 1. 命中盘点（改前）

| 类型 | 次数 |
|---|---|
| `text-[11px]` | 3 |
| `text-[11.5px]` | 3 |
| `text-[12.5px]` | 5 |
| `text-[13px]` | 1 |
| 尺寸 `w-[190/236/168px]` | 4 |
| R1（预览样式 / 测试夹具） | 4 |
| R2 合计 | **12** |

## 2. 收口规则

- 字号：13→`text-body`，12.5→`text-ui`，11/11.5→`text-caption`。
- 尺寸：190 / 236 / 168 → `w-48` / `w-59` / `w-42`。
- 间距：`gap-1.5→2`、`gap-0.5→1`、`px-1.5→2`、`py-1.5→2`。
- 导出预览：inline code 底色、表头底色、链接色收进 `:root` 的 `--inline-code-bg/--table-head-bg/--link`；测试夹具的 `#fff` 改为 `white`（高亮断言不变）。
- `app.css` 补 `button:focus-visible`；`.launcher-btn`=12.5、`.launcher-chip`=11.5。

## 3. 结果

- R1 4 → **0**，R2 12 → **0**；allowlist 150 → **134**（−16 / +0）。
- 截图：`design/shots/{light,dark}-markdown-notes-main-{before,after}.png`。
- 未覆盖：编辑器分栏、导出 HTML 预览、语法高亮结果页；只做编译与静态替换。
