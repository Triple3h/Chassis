# 共享 UI（packages/ui）样式审计

对象：`packages/ui/` 7 个文件（28 处）。入口：任意插件页都走这层；用 snips 空态页复拍。
**影响面**：所有插件页的对话框、空态、页脚、变更说明。

## 1. 命中盘点（改前）

| 文件 | 命中 |
|---|---|
| `lib/theme.ts` | 2 处底色 hex + 4 处 `rgb(`（本地函数名，被规则误判） |
| `ui/UiDialog.vue` | 9 处（宽度档、80vh、16px 圆角、标题 15px、cx 颜色） |
| `ui/EmptyState.vue` | 6 处（图标/标题/正文颜色与字号、320px） |
| `ui/ChangelogNotes.vue` | 3 处 11.5px |
| `ui/AppShell.vue` | 1 处 12.5px（另有 py-1.5） |
| `ui/PageHeader.vue` / `PageFooter.vue` | 各 1 处（文档注释 / 11.5px） |
| `styles/theme.css` | 1 处（注释里的旧任意值） |

## 2. 收口规则

- 颜色：`--cx-text-primary/secondary/tertiary` → `text-fg/muted/faint`（数值相等）；`--cx-text-quaternary` 在插件主题里**未定义**，按令牌注释「faint = 装饰图标」归到 `text-faint`（本轮唯一可见变化：空态图标压暗）。
- 字号：15→`text-title`（展示档 14，可见变化 1px）；13→`text-body`；12.5→`text-ui`；11.5→`text-caption`。
- 尺寸：360/480/640 → `max-w-90/120/160`；320 → `max-w-80`；16px → `rounded-lg`；80vh → `.launcher-dialog-panel`。
- `theme.ts`：底色从 `--launcher-bg` 读（不再维护第二份）；本地 `rgb()` 改名 `parseRgb()`，消除规则误判。
- 间距：`mt-1.5/space-y-1.5/space-y-0.5/gap-1.5/py-1.5/mt-0.5` 落 4/8。

## 3. 结果

- 28 → **0**；allowlist 70 → **42**（−28 / +0）。
- 截图：`design/shots/{light,dark}-snips-main-{before,ui-after}.png`（空态 + 页脚）。
- 未覆盖：对话框打开态（需进入插件内点击）；UiDialog 的 15→14 只做了编译验证，报告注明。
