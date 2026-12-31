代码与本文件冲突时以代码为准并修正本文件。

# 设计规则（插件页与启动台 UI）

> 读者：修改启动台 UI、共享组件或插件页的开发者。
>
> **视觉与设计文档分工**：
> - **全局令牌真源**：[`packages/ui/styles/theme.css`](../packages/ui/styles/theme.css)（插件侧 `--launcher-*`、Tailwind `@theme` 桥接、`--cx-*` 别名）与 [`apps/launcher-ui/src/styles/app.css`](../apps/launcher-ui/src/styles/app.css)（宿主侧）。
> - **动效与窗口中性表面材质**：[`docs/motion.md`](motion.md)。
> - **Spotlight `--cx-*` 令牌总表与静态页面参考稿**：[`docs/design/chassis-spotlight/DESIGN.md`](design/chassis-spotlight/DESIGN.md)。
> - **本文件**：全仓 UI 的刻度约定、核心原则、反例与 `pnpm design:check` 验收门槛。

全仓（`apps/launcher-ui`、`packages/ui` 与全部出厂插件）已完成令牌收敛，[`design/allowlist.json`](../design/allowlist.json) 已清零（0 条）。任何新增违规都会被 `pnpm design:check` 直接拦截。

---

## 1. 统一刻度与组件规范

### 1.1 字阶与字重

插件侧通过 `packages/ui/styles/theme.css` 里的 `@theme inline` 桥接成标准 Tailwind 工具类；字重仅使用 `400` / `500` / `600`。

| 工具类 | 令牌 | 字号 | 典型用途 |
|---|---|---|---|
| `text-hero` | `--launcher-text-hero` | `19px` | 展示级数字、大号口令/主结果（如密码库报告） |
| `text-title` | `--launcher-text-title` | `14px` | 弹窗标题（`UiDialog`）、独立页头部标题 |
| `text-body` | `--launcher-text-body` | `13px` | 页标题、区块标题、条目名、正文 |
| `text-ui` | `--launcher-text-ui` | `12.5px` | 按钮、工具条、表单、列表行、toast |
| `text-caption` | `--launcher-text-caption` | `11.5px` | 版本号、计数、元信息、页脚提示、chip、脚注 |
| `text-micro` | `--launcher-text-micro` | `11px` | 极小角标、菜单分组标题 |

- **同屏正文 ≤ 3 档**：日常页面只用 `text-body` / `text-ui` / `text-caption` 三档，不再新增 `12px` / `13.5px` 夹缝档。
- **等宽数字**：版本号、计数、时间与列表数字列一律加 `tabular-nums`；对比版本列（「当前 → 最新」）需为当前版本设固定宽度（如 `w-14`），防止箭头左右跳动。

### 1.2 颜色、文字三档与局部令牌

- 语义颜色仅用桥接类：`text-fg` / `text-muted` / `text-faint` / `text-accentink` / `text-danger`、背景与边框 `bg-panel` / `bg-accent` / `bg-hover` / `border-line`。
- 文字三档职责明确（浅色对比度）：`--launcher-fg`（正文/数字/标题，16:1）、`--launcher-muted`（需要阅读的次要信息，如页脚快捷键、元信息、说明段，4.5:1）、`--launcher-faint`（仅做装饰，如图标、占位符、分隔符，3.6:1）。
- 强调色分色块与文字：`--launcher-accent` 用于按钮底、选中底、焦点环；当文字使用时一律用 `--launcher-accent-ink`（`text-accentink`，`packages/ui/lib/theme.ts` 按当前底色压到 ≥ 4.5:1）。
- 插件专有色（如语法高亮、块色号、头像散列色、取色器预设）必须定义为 CSS 自定义属性（`--*:`），并用 `--launcher-if-light` / `--launcher-if-dark` 成对声明（`design:check` R1 豁免 `--*:` 声明行与 `theme.css`，拦截使用处的裸色值 `#hex` / `rgb()` / `hsl()`）。

### 1.3 圆角、间距与尺寸

- **圆角白名单**（R3）：`none`、`xs`、`sm`、`md`、`lg`、`xl`、`2xl`、`3xl`、`full`。卡片与区块行通常用 `rounded-lg`（`16px`），按钮与 chip 用 `rounded-full` 或 `rounded-md`。
- **4px 间距网格**：控件内 `4–12px`，行间 `space-y-2`（`8px`），组间 `mb-3`（`12px`），区块与列表行内距统一 `px-4 py-3`；避免 `py-2.5`、`px-3.5`、`gap-1.5`、`mt-0.5` 等半档值。
- **禁用 Tailwind 任意值**（R2）：禁止在模板与 CSS 中写 `w-[…]`、`h-[…]`、`min-w-[…]`、`max-w-[…]`、`min-h-[…]`、`max-h-[…]`、`text-[…]`、`rounded-[…]`、`duration-[…]`。标准 Tailwind 尺度能覆盖的直接用尺度，特殊布局上限放进组件层 CSS 类（如 `.launcher-dialog-panel` 承载 `max-height: 80vh`）。
- **时长白名单**（R3）：Tailwind `duration-*` 仅允许 `0`、`75`、`100`、`150`、`200`、`300`、`500`、`700`、`1000`；动效优先使用 `--motion-*` / `--launcher-motion-*` 令牌（见 `docs/motion.md`）。

### 1.4 焦点环与合法组件级例外

- **键盘焦点**：`theme.css` 默认关闭了 `button:focus` 原生轮廓，所有可点击控件必须在插件 `src/styles/app.css` 或组件上显式提供 `focus-visible` 2px `accent` 焦点环。
- **合法组件级例外**（非正文文本，写进组件类 CSS 中而不写 Tailwind 任意值）：
  - `.launcher-kbd` 指令键帽保持 `11px`。
  - 代码编辑器/diff 行号 gutter 保持 `10.5px`。
  - TOTP 倒计时环内秒数 `10px`、服务头像字母 `14px`、验证码本体 `22px`。

### 1.5 页面骨架与 CSS 分层

- 插件页采用云白风格，浅色用微蓝渐变与柔和阴影，深色用低对比度表面。优先用留白、背景层级和选中态分组，避免交叠描边。列表保持紧凑，鼠标悬停和键盘选中都能看到操作。窄窗保留主操作，详情按需打开。管理面沿用同一原则。
- 插件页的顶栏、页脚、空状态、分栏标签统一复用 `@launcher/ui` 组件：

| 件 | 落点 | 几何 |
|---|---|---|
| 顶栏 | `PageHeader.vue` | 无硬分隔，紧凑高度，图标与标题成组 |
| 页脚 | `PageFooter.vue` | 弱化分隔，操作与状态优先，避免与宿主重复 |
| 空状态 | `EmptyState.vue` | 主题图标、标题、可选 hint 与主按钮 |
| 分栏标签 | `.launcher-tabbar` + `.launcher-tab` + `.launcher-tab-n` | 行高 36、项高 26、选中一层浅表面 |
| 主从三栏 | 自建（先例 `plugins/keepass`） | 树 152 / 176 · 表 `flex-1` · 详情 264 / 336；每栏各自滚动，栏间发丝线 |

- **组件类必须放在 `@layer components`**：Tailwind v4 未分层 CSS 优先级高于 `@layer utilities`，`theme.css` 中的 `.launcher-*` 统一写在 `@layer components` 内，避免覆盖模板上的宽度或内距工具类。

---

## 2. 原则与反例

### 2.1 令牌是唯一来源，禁止绕开工具类写任意值

- **原则**：凡是 `@theme` 已有桥接的字号、圆角、颜色，一律写标准工具类。
- **反例**：`text-[11px]`、`text-[12.5px]`、`rounded-[var(--launcher-radius-lg)]`、`bg-[var(--launcher-accent)]`。

### 2.2 同屏最多三档字号，版本号用等宽数字

- **原则**：标题、正文/控件、元信息三档足够；按钮与说明文字共用 `text-ui`。数字列必须 `tabular-nums` 且定宽对齐。
- **反例**：`v0.1.9 → v0.1.10` 与 `v0.1.13 → v0.2.1` 两行箭头不在同一水平位置；数字非等宽导致滚动抖动。

### 2.3 间距落 4px 网格：组内紧、组间松

- **原则**：同一列表与相邻区块保持同一纵向内距，不混用 `10px` 与 `12px`。
- **反例**：区块头 `py-3` 与列表行 `py-2.5` 并排，滚动时行高与呼吸感割裂。

### 2.4 状态只用一个维度

- **原则**：「可更新 / 已最新 / 被覆盖」等状态只用**一个**信号表达（如 `.launcher-chip` 标记），行与卡片边框始终 `border-line`。动作按钮的有无表达功能，不用作额外状态装饰。
- **反例**：卡片 `border-accent/70` + 版本 `text-accentink font-medium` + chip 三件套同开。

### 2.5 空态 / 错误态 / 忙态 / 焦点也是页面

- **原则**：
  - 空态与错误态均提供「一行说明 + 一个主操作」；错误只展示可读文案，不打印原始 error 对象。
  - 进行中按钮禁用并切换文案（「更新中…」），刷新时保留上一轮列表，不整页闪成加载行。
  - 深浅两套主题必须同样完整，不靠「亮色有投影、暗色没有」来分层。
- **反例**：空态只有一句话没有操作出口；按钮按 `Tab` 后无可见焦点环；重新检查时整页闪烁替换列表。

---

## 3. 校验与验收清单

```bash
pnpm design:check    # R1 裸色值 / R2 Tailwind 任意值 / R3 圆角与时长白名单
pnpm design:shots    # 启动真实内核与 UI，输出浅/深双套截图至 design/shots/
```

提交 UI / 样式变更前逐条核对：

1. `pnpm design:check` 退出码为 `0`（0 目标页违规、0 未登记、0 过期、`allowlist` 保持 0 条）。
2. 使用 `pnpm design:shots` 生成浅色 / 深色双套截图核验；不可达状态在报告中注明，不伪造截图。
3. 目标页面不存在 `text-[…]` / `w-[…]` / `h-[…]` / `rounded-[…]` / `duration-[…]`。
4. 同屏正文使用 ≤ 3 档字号，字重仅 `400 / 500 / 600`。
5. 版本号、计数、时间列使用 `tabular-nums`，对比列跨行对齐。
6. 所有可交互按钮具备可见的 `focus-visible` 焦点环。
7. 空态与错误态各有且仅有一个主操作，且不暴露原始 error 对象。
8. 共享层仅新增必要的 `@theme` 桥接或组件类，对既有页面无意外视觉回退。
