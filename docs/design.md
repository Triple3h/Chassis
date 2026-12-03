代码与本文件冲突时以代码为准并修正本文件。

# 设计规则（插件页 UI）

读者：改插件页 / 共享 UI 的人。令牌定义在 `packages/ui/styles/theme.css`，动效见 `docs/motion.md`，
材质与窗口规则以 `docs/motion.md` §4 为准。本文件只记「怎么用」，不重复令牌表。

首个按本文件收敛的页面：`plugins/internal-store`（底座更新页，2026-12-03）。

## 1. 目标页数字表（从修完的代码取）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、区块标题、插件名 |
| 字阶 | `text-ui` 12.5px | 状态说明、按钮 |
| 字阶 | `text-caption` 11.5px | 版本号、元信息、提示、chip、页脚 |
| 同屏档位 | **3 档**（13 / 12.5 / 11.5） | 不再出现 10.5 / 11 / 12 / 13.5 |
| 字重 | 500 / 600 | 只用两档 |
| 圆角 | `rounded-lg` 16px | 区块卡片、插件行 |
| 圆角 | `rounded-full` | 所有按钮、chip |
| 间距 | 4 / 8 / 12 / 16 | `gap-1` / `gap-2` / `gap-3`、`px-3` / `px-4`、`py-2` / `py-3` |
| 行间 | `space-y-2` 8px；组间 `mb-3` 12px | 组内紧、组间松 |
| 行内距 | `px-4 py-3` 16 / 12 | 区块与插件行一致 |
| 控件高 | `h-7` 28px | 页面内所有按钮 |
| 版本列 | 当前版本固定 `w-14`（56px）+ `tabular-nums` | 「当前 → 最新」的箭头跨行对齐 |
| 任意值 | **0 处** | `design:check` 守住 |

## 2. 原则与反例

### 2.1 令牌是唯一来源，任意值必须有令牌才准用

字号只用桥接后的 `text-hero/title/body/ui/caption/micro`；圆角只用 `rounded-xs/sm/md/lg/2xl/full`；
颜色只用 `text-fg/muted/faint/accentink/danger/...` 与 `bg-panel/accent/hover/...`。

反例：`text-[11px]`、`text-[12.5px]`、`rounded-[var(--launcher-radius-lg)]`、
`bg-[var(--launcher-accent)]` —— 令牌明明已有对应工具类，却绕开它写任意值。

### 2.2 同屏最多三档字号，版本号用等宽数字

标题、正文、元信息三档足够；按钮与说明文字共用 `text-ui`，不要再造 12 / 13.5 这种夹缝档。
版本、计数、时间一律 `tabular-nums`；「当前 → 最新」的当前版本放进固定宽度列（`w-14`），
否则 `v0.1.9` 与 `v0.1.10` 会让箭头左右跳。

反例：`v0.1.9 → v0.1.10` 与 `v0.1.13 → v0.2.1` 两行箭头不在同一 x；数字非等宽时滚动会抖。

### 2.3 间距落 4px 网格：组内紧、组间松

控件内 4–12、行间 8、组间 12、区块间 12。`py-2.5`(10)、`px-3.5`(14)、`gap-1.5`(6)、`mt-0.5`(2)
一律并到最近的 4px 档；同一个列表里不要混用 10 / 12 两种卡片内距。

反例：区块 `py-3` 与插件行 `py-2.5` 并排，滚动时行高差 4px，看起来像两套组件。

### 2.4 状态只用一个维度

「可更新 / 已最新 / 被覆盖」只用**一个**信号：`launcher-chip` 标记（「有新版本」）。
不要再叠 accent 描边、accent 文字、加粗三种；行与卡片边框始终 `border-line`。
动作按钮的有无是功能，不是状态装饰。

反例：卡片 `border-accent/70` + 版本 `text-accentink font-medium` + chip 三件套同开。

### 2.5 空态 / 错误态 / 忙态 / 焦点也是页面

空态与错误态都是「一行说明 + 一个主操作」；错误只展示可读文案，不打印原始 error 对象。
进行中按钮禁用且改文案（「更新中…」），刷新时保留上一轮列表，不整页替换。
所有可点控件必须有 `focus-visible` 焦点环（`theme.css` 默认把 `button:focus` 的 outline 关了）。
深浅两套必须同样完整，不靠「亮色有投影、暗色没有」来分层。

反例：空态只有一句「没有可展示的出厂插件」；按钮按下 Tab 后没有任何可见焦点；
安装完成重新检查时整页闪成一行「正在检查更新…」。

## 3. 反例清单（下一轮工单，按插件计）

目标页已清零；以下命中都进 `design/allowlist.json`（2026-12-03 的扫描结果）：

| 文件:行 | 反例 | 期望 |
|---|---|---|
| `plugins/keepass/src/App.vue:1296` | `text-[13px]` | `text-body` |
| `plugins/keepass/src/App.vue:1327` | `text-[11px]` | `text-caption` |
| `plugins/host-manager/src/App.vue:820` | `text-[13px]` | `text-body` |
| `plugins/host-manager/src/App.vue:871` | `text-[11.5px]` | `text-caption` |
| `plugins/totp/src/App.vue:734` | `text-[13px]` | `text-body` |
| `plugins/totp/src/App.vue:741` | `min-w-[120px]` | 用 `min-w-` 刻度或布局解决 |
| `plugins/process-manager/src/App.vue:247` | `text-[13px]` | `text-body` |
| `plugins/process-manager/src/App.vue:259` | `gap-1.5 text-[11.5px]` | `gap-2 text-caption` |
| `plugins/screen-recorder/src/App.vue:518` | `text-[11.5px]` | `text-caption` |
| `apps/launcher-ui/src/components/ActionsMenu.vue:103` | `min-w-[240px] max-w-[320px] max-h-[320px]` | 定宽令牌或 4px 刻度 |
| `apps/launcher-ui/src/components/ActionsMenu.vue:106` | `text-[10.5px]` | `text-micro` / `text-caption` |
| `apps/launcher-ui/src/components/ActionsMenu.vue:114` | `rounded-[8px] text-[13px]` | `rounded-sm text-body` |
| `packages/ui/ui/ChangelogNotes.vue:17` | `text-[11.5px] leading-[1.5]` | `text-caption` + 行高令牌 |
| `packages/ui/ui/ChangelogNotes.vue:28` | `rounded bg-hover px-1 py-px font-mono text-[11.5px]` | `rounded-xs` 等既有档 |
| `packages/ui/ui/AppShell.vue:37` | `text-[12.5px]` | `text-ui` |

## 4. 验收清单

1. `pnpm design:check`：目标页 **0** 违规；allowlist 不大于上一轮。
2. `pnpm design:shots`：浅色 / 深色各一组；不可达状态在报告里注明，不伪造截图。
3. 目标页 grep 不到 `text-[…]` / `w-[…]` / `h-[…]` / `rounded-[…]` / `duration-[…]`。
4. 同屏字号 ≤3 档，字重只用 400 / 500 / 600。
5. 版本号 `tabular-nums`，当前版本列等宽；箭头跨行对齐。
6. 每个按钮都有可见的 `focus-visible` 焦点环。
7. 空态与错误态各有且只有一个主操作；不展示原始 error 对象。
8. 共享层只允许新增桥接（`@theme` 里的 `--text-*` 映射），新增类对既有页面零视觉变化。
