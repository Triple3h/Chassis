代码与本文件冲突时以代码为准并修正本文件。

# 设计规则（插件页 UI）

读者：改插件页 / 共享 UI 的人。令牌定义在 `packages/ui/styles/theme.css`，动效见 `docs/motion.md`，
材质与窗口规则以 `docs/motion.md` §4 为准。本文件只记「怎么用」，不重复令牌表。

已收敛：`plugins/internal-store`（底座更新页，2026-12-03）、`plugins/keepass`（密码库，2026-12-03）、
`plugins/host-manager`（Hosts 管家，2026-12-03）、`plugins/totp`（双重验证器，2026-12-03）、
`plugins/process-manager`（进程与端口，2026-12-03）、`plugins/screen-recorder`（录屏助手，2026-12-03）、
`plugins/snips`（备忘快贴，2026-12-03）、`plugins/todo`（ToDo 待办，2026-12-03）、
`plugins/markdown-notes`（Markdown 笔记，2026-12-03）、`plugins/calc-pad`（计算稿纸，2026-12-03）、
`plugins/translate`（聚合翻译，2026-12-03）、`plugins/json-tools`（JSON 工具箱，2026-12-03）、
`plugins/clipboard-history`（剪贴板历史，2026-12-03）、`plugins/text-diff`（文本比对，2026-12-03）、
`plugins/internal-settings`（设置与插件管理，2026-12-03）。**18 个插件的目标页已全部清零**；
`packages/ui`（共享组件与令牌，2026-12-03）、`apps/launcher-ui`（启动台本体，2026-12-03）。
**allowlist 已清零（0 条）**，新命中会直接被 `design:check` 拦截。

## 1. 已收敛页面数字表（从修完的代码取）

### 1.1 internal-store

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

### 1.2 keepass（15 个文件，152 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、条目名、详情标题 |
| 字阶 | `text-ui` 12.5px | 按钮、表头、工具条、作用域标题 |
| 字阶 | `text-caption` 11.5px | 标签、计数、元信息、脚注、chip |
| 展示档 | `text-title` 14px / `text-hero` 19px | 解锁页标题 / 报告数字、详情口令 |
| 同屏正文档 | **3 档**（13 / 12.5 / 11.5） | 共享 `.launcher-btn`=12.5、`.launcher-chip`=11.5 |
| 圆角 | 沿用 `rounded-md/lg/xl/full` | 对话框、卡片、胶囊 |
| 间距 | 4 / 8 / 12 / 16 | 树行 `h-7`；内距与 gap 全落 4px 网格 |
| 尺寸 | `w-13/16/28/33/38/44/45/48/55/56/66/84`、`max-w-35/45/80/105`、`h-1/7`、`min-h-8/16`、`max-h-60` | 原 px 等价或就近 2px |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` 统一补 |
| 任意值 | **0 处** | `design:check` 守住 |

例外：`.launcher-kbd`（快捷键帽）保持 11px —— 它是指令帽不是正文，与控制台/宿主的键帽一致。

### 1.3 host-manager（11 个文件，69 处 R2 + 31 处 R1 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、块名 |
| 字阶 | `text-ui` 12.5px | 工具条、行内操作、按钮 |
| 字阶 | `text-caption` 11.5px | 计数、路径、注释、chip |
| 组件例外 | 10.5px 行号 gutter、11px 快捷键帽 | 代码行号 / kbd，不是正文 |
| 间距 | 4 / 8 / 12 / 16 | 左栏卡片、行内操作、右栏代码行 |
| 尺寸 | `w-22/24/75`、`max-w-43`、`max-h-62/80` | 原 px 就近 4px |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 局部令牌 | `--hm-fill/edge/knob` | 六组块色 + 开关滑块，R1 视为令牌定义不报 |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.4 totp（4 个 Vue 文件 + app.css，48 处 R2 + 4 处 R1 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、账户名、解锁标题 |
| 字阶 | `text-ui` 12.5px | 导入/设置工具条、按钮、分组标题 |
| 字阶 | `text-caption` 11.5px | 计数、表单标签、提示、chip |
| 组件例外 | 10px 环内秒数、11px 快捷键帽、14px 头像、22px 验证码 | 计时刻度 / kbd / 头像 / 码本身 |
| 间距 | 4 / 8 / 12 / 16 | 列表 `px-3`、行内 `gap-2/3`、`py-2` |
| 尺寸 | `min-w-30`、`w-82` | 120 / 328px（原 330 就近 −2） |
| 动态色 | `--avatar-hue` + `--avatar-bg` | 色相仍由服务名散列，明度/饱和度固定 |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.5 process-manager（3 个 Vue 文件 + app.css，28 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 表格行、对话框正文 |
| 字阶 | `text-caption` 11.5px | 表头、筛选、徽标、提示 |
| 间距 | 4 / 8 / 12 | 行内 `gap-1/2`、`py-2`、`p-3`、`mt-1` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.6 screen-recorder（App.vue + app.css，25 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 表单、文件行、状态主文案 |
| 字阶 | `text-caption` 11.5px | 提示、说明、元信息 |
| 间距 | 4 / 8 / 12 | `gap-1/2`、`mt-1/2`、`mb-2`、`py-2` |
| 尺寸 | `w-26`、`w-31`、`w-48` | 104 / 124 / 192px（原 190 就近 +2） |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.7 snips（App.vue + SnipDialog.vue + app.css，19 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、列表名、详情标题与正文 |
| 字阶 | `text-ui` 12.5px | 列表行、对话框说明 |
| 字阶 | `text-caption` 11.5px | 计数、时间、标签、提示 |
| 尺寸 | `w-48`、`w-68`、`w-50`、`w-38`、`h-48`、`max-h-35` | 190 / 272 / 200 / 152 / 192 / 140px |
| 间距 | 4 / 8 / 12 | `gap-2/3` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.8 todo（App.vue + TaskDialog.vue + app.css，19 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 任务行、对话框字段 |
| 字阶 | `text-caption` 11.5px | 元信息、番茄钟标签、提示 |
| 尺寸 | `w-23`、`w-33`、`w-57`、`w-13`、`w-30`、`h-23` | 92 / 132 / 228 / 52 / 120 / 92px |
| 间距 | 4 / 8 / 12 | `gap-1/2/3`、`mr-1` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.9 markdown-notes（App.vue + notes.ts + app.css，16 处 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 笔记列表、标题输入、工具按钮 |
| 字阶 | `text-caption` 11.5px | 时间、计数、状态栏 |
| 尺寸 | `w-48`、`w-59`、`w-42` | 190 / 236 / 168px |
| 间距 | 4 / 8 / 12 | `gap-1/2`、`px-2`、`py-2` |
| 导出预览 | `--inline-code-bg`、`--table-head-bg`、`--link` | 内联 code / 表头 / 链接色收进令牌 |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.10 calc-pad（App.vue + app.css，12 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 稿纸列表、标题输入 |
| 字阶 | `text-caption` 11.5px | 行数、注释、错误、提示 |
| 尺寸 | `w-42`、`w-30`、`max-w-9/20` | 168 / 120px；错误列 45% 用分数刻度 |
| 间距 | 4 / 8 | `gap-1/2` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.11 translate（App.vue + app.css，11 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 提示块、历史、命名风格 |
| 字阶 | `text-caption` 11.5px | 字数、元信息、计数 |
| 尺寸 | `w-28`、`w-35` | 112 / 140px |
| 间距 | 4 / 8 / 12 / 16 | `gap-2`、`px-3/4`、`py-2/3` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.12 json-tools（App.vue + HistoryDialog.vue + app.css，10 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 树视图、历史条目 |
| 字阶 | `text-caption` 11.5px | 错误片段、计数、提示 |
| 间距 | 4 / 8 / 12 | `gap-1/2/3`、`px-2`、`py-2`、`mt-1` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.13 clipboard-history（App.vue + app.css，9 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题 |
| 字阶 | `text-ui` 12.5px | 条目标题、图片说明 |
| 字阶 | `text-caption` 11.5px | 元信息、空态、提示 |
| 尺寸 | `max-h-94` | 原 52vh（720 视口约 374px）就近 376px |
| 间距 | 4 / 8 / 12 | `gap-2/3`、`ml-2` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.14 text-diff（App.vue + app.css，6 处 R2 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-body` 13px | 页标题、空态正文 |
| 字阶 | `text-ui` 12.5px | 字号控件 |
| 字阶 | `text-caption` 11.5px | 种子提示、工具条、说明 |
| 间距 | 8 / 12 | `px-2`、`py-2` |
| 焦点 | `button:focus-visible` 2px accent 环 | `src/styles/app.css` |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.15 internal-settings（index.html 内嵌样式 + main.ts，16 处 R1 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 令牌 | 已有 `:root` 一整套（`--bg/--panel/--fg/--accent/…`） | 页面底色、文字、控件 |
| 局部令牌 | `--shadow-seg/pop/card`、`--knob`、`--btn-sheen`、`--primary-ink`、`--swatch-border` | 阴影 / 滑块 / 主按钮高光 |
| 色板 | `--preset-blue/graphite/green/pink/orange` | 取色器预设，main.ts 用 `getComputedStyle` 读取 |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.16 packages/ui（共享组件 + theme.ts / theme.css，28 处 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 字阶 | `text-title` 14px | UiDialog 标题（原 15px，并回展示档） |
| 字阶 | `text-body` 13px | EmptyState 标题 |
| 字阶 | `text-ui` 12.5px | AppShell toast |
| 字阶 | `text-caption` 11.5px | UiDialog 副标题、PageFooter、ChangelogNotes |
| 颜色 | `text-fg/muted/faint` | 原 `text-[var(--cx-text-*)]` 一一对应；EmptyState 图标按 faint 的「装饰专用」语义归位 |
| 尺寸 | `max-w-90/120/160`、`max-w-80`、`rounded-lg` | 原 360/480/640/320px、16px |
| 视口 | `.launcher-dialog-panel` | 80vh 上限从模板移进组件层 |
| 视觉工具 | `theme.ts` 底色读 `--launcher-bg`，`rgb()` 改名 `parseRgb()` | 不再各存一份色值 |
| 任意值 | **0 处** | `design:check` 守住 |

### 1.17 apps/launcher-ui（8 个文件，42 处 → 0）

| 维度 | 取值 | 用途 |
|---|---|---|
| 折叠态 | `--sb-sheet-*` / `--sb-pin-*` / `--sb-settings-ink` | 搜索胶囊与圆钮的亮/暗实心表面，数值原样移入令牌 |
| 字阶 | `text-body` 13px、`text-ui` 12.5px、`text-micro` 11px | 菜单项 / 插件加载态 / 页脚与菜单分组 |
| 颜色 | `text-faint`、`text-muted`、`text-iconfg` | cx 变量与 `--icon-fg` 的桥接 |
| 尺寸 | `min-w-60`、`max-w-80`、`max-h-80`、`w-80`、`h-8`、`rounded-sm` | 菜单、详情栏、页脚、菜单项 |
| 任意值 | **0 处** | `design:check` 守住 |


## 2. 原则与反例

### 2.1 令牌是唯一来源，任意值必须有令牌才准用

字号只用桥接后的 `text-hero/title/body/ui/caption/micro`；圆角只用 `rounded-xs/sm/md/lg/2xl/full`；
颜色只用 `text-fg/muted/faint/accentink/danger/...` 与 `bg-panel/accent/hover/...`。
R1 只报**使用处**：`--*:` 自定义属性声明是令牌定义，不报；`packages/ui/styles/theme.css` 整体不扫（全仓唯一的全局令牌表）。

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

已收敛页（internal-store / keepass / host-manager / totp）清零；以下命中都进 `design/allowlist.json`（2026-12-03 的扫描结果）：

| 文件:行 | 反例 | 期望 |
|---|---|---|
| `plugins/json-tools/src/App.vue:670` | `text-[13px]` | `text-body` |
| `plugins/json-tools/src/App.vue:762` | `text-[11.5px]` | `text-caption` |
| `plugins/json-tools/src/App.vue:787` | `text-[11.5px]` | `text-caption` |

## 4. 验收清单

1. `pnpm design:check`：目标页 **0** 违规；allowlist 不大于上一轮。
2. `pnpm design:shots`：浅色 / 深色各一组；不可达状态在报告里注明，不伪造截图。
3. 目标页 grep 不到 `text-[…]` / `w-[…]` / `h-[…]` / `rounded-[…]` / `duration-[…]`。
4. 同屏字号 ≤3 档，字重只用 400 / 500 / 600。
5. 版本号 `tabular-nums`，当前版本列等宽；箭头跨行对齐。
6. 每个按钮都有可见的 `focus-visible` 焦点环。
7. 空态与错误态各有且只有一个主操作；不展示原始 error 对象。
8. 共享层只允许新增桥接（`@theme` 里的 `--text-*` 映射），新增类对既有页面零视觉变化。
