# Chassis Design System

> 版本 1.0 · 适用 macOS 11+ / Windows 11 / Windows 10 · 本文件是 Chassis 所有页面稿的唯一令牌来源

## 0. 使用约定

- 所有页面、插件页、浮层与系统组件只允许通过 `var(--cx-*)` 引用视觉值，不得在组件内写死颜色、字号、圆角、时长。
- 所有令牌统一使用 `--cx-` 前缀，避免与宿主、插件或第三方样式冲突。
- 主题由 `data-theme="dark" | "light"` 控制，取值见第 14 节。壁纸是独立图层，不随主题切换。
- 启动台窗口固定 720px 宽；插件页宽度可在 720–1100px 之间变化。所有布局以 4px 为基准单位。
- 本文中的数值均为实现值，不是建议区间；页面稿应逐项落地。

---

## 1. 设计原则

1. 界面消失，内容先行：窗口只做容器，不争夺注意力。
2. 单一强调色：蓝色只标记键盘焦点、选中高亮、主按钮与链接。
3. 玻璃只用一层：窗口是唯一玻璃层，内容一律实心以保证可读。
4. 图标即结果：搜索结果以 48px 图标和不超过两行的标签表达。
5. 动效克制：只表达状态变化，不弹跳、不过冲、不炫技。

---

## 2. 色彩令牌

### 2.1 令牌总表

| 令牌 | CSS 变量 | 暗色 | 亮色 | 用途 | 约束 |
|---|---|---|---|---|---|
| window | `--cx-window` | `rgba(22, 22, 24, 0.72)` | `rgba(246, 246, 248, 0.80)` | 窗口玻璃底色 | 只用于窗口伪元素，不用于内容面板 |
| window-tint | `--cx-window-tint` | `rgba(255, 255, 255, 0.05)` | `rgba(255, 255, 255, 0.50)` | 顶栏、底栏、窗口内次级条带 | 叠在窗口玻璃之上，不再叠加模糊 |
| panel | `--cx-panel` | `#1c1c1e` | `#ffffff` | 详情面板、内容区、表格、对话框 | 实心，承载正文 |
| panel-raised | `--cx-panel-raised` | `#2c2c2e` | `#f5f5f7` | 面板内浮起卡片、分段控件选中底 | 实心，不用于窗口 |
| menu | `--cx-menu` | `rgba(40, 40, 44, 0.82)` | `rgba(250, 250, 252, 0.84)` | 动作菜单、状态浮层、Toast | 玻璃层，短时出现 |
| control | `--cx-control` | `rgba(255, 255, 255, 0.08)` | `rgba(0, 0, 0, 0.05)` | 控件静息底、输入框、胶囊 | 不用于大面积背景 |
| control-hover | `--cx-control-hover` | `rgba(255, 255, 255, 0.12)` | `rgba(0, 0, 0, 0.08)` | 控件悬停 | 悬停只提亮，不降低文字对比 |
| control-active | `--cx-control-active` | `rgba(255, 255, 255, 0.16)` | `rgba(0, 0, 0, 0.12)` | 控件按下、分段选中 | 不用于选中结果整块填充 |
| border | `--cx-border` | `rgba(255, 255, 255, 0.10)` | `rgba(0, 0, 0, 0.10)` | 1px 发丝描边 | 窗口、胶囊、面板外框 |
| border-strong | `--cx-border-strong` | `rgba(255, 255, 255, 0.20)` | `rgba(0, 0, 0, 0.20)` | 强描边、表头分隔 | 局部强调，不整体加粗 |
| border-soft | `--cx-border-soft` | `rgba(255, 255, 255, 0.06)` | `rgba(0, 0, 0, 0.06)` | 行分隔、底栏顶线 | 表格与列表行 |
| text-primary | `--cx-text-primary` | `rgba(255, 255, 255, 0.96)` | `#1d1d1f` | 主文本、结果标签 | 正文首选 |
| text-secondary | `--cx-text-secondary` | `rgba(235, 235, 245, 0.66)` | `#5c5c61` | 次文本、说明 | 正文可用 |
| text-tertiary | `--cx-text-tertiary` | `rgba(235, 235, 245, 0.52)` | `#6e6e73` | 元信息、分区计数、位置提示 | 小字仍满足 4.5:1 |
| text-quaternary | `--cx-text-quaternary` | `rgba(235, 235, 245, 0.32)` | `#aeaeb2` | 禁用、装饰、空态图标 | 不承载关键信息 |
| hover | `--cx-hover` | `rgba(255, 255, 255, 0.04)` | `rgba(0, 0, 0, 0.04)` | 结果格、列表行悬停 | 仅 4% 覆盖 |
| selection | `--cx-selection` | `rgba(255, 255, 255, 0.08)` | `rgba(0, 0, 0, 0.08)` | 选中填充（固定 8%） | 不叠加第二层填充 |
| selection-strong | `--cx-selection-strong` | `rgba(10, 132, 255, 0.60)` | `rgba(0, 122, 255, 0.55)` | 选中态 1px 内描边 | 只做描边，不做整块填充 |
| accent | `--cx-accent` | `#0a84ff` | `#007aff` | 键盘焦点、选中高亮、主按钮 | 单一强调色 |
| accent-hover | `--cx-accent-hover` | `#2e9bff` | `#1a86ff` | 主按钮悬停 | 只用于填充 |
| accent-active | `--cx-accent-active` | `#0070d8` | `#0062d6` | 主按钮按下 | 只用于填充 |
| accent-ink | `--cx-accent-ink` | `#4aa5ff` | `#0062d6` | 13px 链接与 accent 小字 | 同色相的可读文本变体 |
| accent-fg | `--cx-accent-fg` | `#ffffff` | `#ffffff` | accent 填充上的文字/图标 | 不用于普通表面 |
| success | `--cx-success` | `#4cb782` | `#2b7a52` | 成功图标、状态点、文字 | 低饱和，不单独承载信息 |
| warn | `--cx-warn` | `#e0a23c` | `#8a6410` | 警告图标、状态点、文字 | 低饱和，不单独承载信息 |
| danger | `--cx-danger` | `#e5645a` | `#b83a32` | 危险操作、错误图标、文字 | 低饱和，不单独承载信息 |
| danger-bg | `--cx-danger-bg` | `rgba(229, 100, 90, 0.15)` | `rgba(184, 58, 50, 0.10)` | 危险项悬停底、错误提示底 | 面积不超过控件区域 |
| scrim | `--cx-scrim` | `rgba(0, 0, 0, 0.36)` | `rgba(0, 0, 0, 0.20)` | 对话框遮罩 | 不加发光 |
| glass-blur | `--cx-glass-blur` | `20px` | `20px` | 窗口/菜单模糊半径 | 单层模糊 |

### 2.2 暗色令牌块

```css
:root[data-theme="dark"] {
  --cx-window: rgba(22, 22, 24, 0.72);
  --cx-window-tint: rgba(255, 255, 255, 0.05);
  --cx-panel: #1c1c1e;
  --cx-panel-raised: #2c2c2e;
  --cx-menu: rgba(40, 40, 44, 0.82);
  --cx-control: rgba(255, 255, 255, 0.08);
  --cx-control-hover: rgba(255, 255, 255, 0.12);
  --cx-control-active: rgba(255, 255, 255, 0.16);
  --cx-border: rgba(255, 255, 255, 0.10);
  --cx-border-strong: rgba(255, 255, 255, 0.20);
  --cx-border-soft: rgba(255, 255, 255, 0.06);
  --cx-hover: rgba(255, 255, 255, 0.04);
  --cx-selection: rgba(255, 255, 255, 0.08);
  --cx-selection-strong: rgba(10, 132, 255, 0.60);
  --cx-text-primary: rgba(255, 255, 255, 0.96);
  --cx-text-secondary: rgba(235, 235, 245, 0.66);
  --cx-text-tertiary: rgba(235, 235, 245, 0.52);
  --cx-text-quaternary: rgba(235, 235, 245, 0.32);
  --cx-accent: #0a84ff;
  --cx-accent-hover: #2e9bff;
  --cx-accent-active: #0070d8;
  --cx-accent-ink: #4aa5ff;
  --cx-accent-fg: #ffffff;
  --cx-success: #4cb782;
  --cx-warn: #e0a23c;
  --cx-danger: #e5645a;
  --cx-danger-bg: rgba(229, 100, 90, 0.15);
  --cx-scrim: rgba(0, 0, 0, 0.36);
  --cx-glass-blur: 20px;
  --cx-shadow-overlay: 0 16px 40px rgba(0, 0, 0, 0.50), 0 2px 8px rgba(0, 0, 0, 0.30);
  --cx-shadow-menu: 0 10px 30px rgba(0, 0, 0, 0.45);
  --cx-shadow-window-fallback: 0 24px 64px rgba(0, 0, 0, 0.50);
  color-scheme: dark;
}
```

### 2.3 亮色令牌块

```css
:root,
:root[data-theme="light"] {
  --cx-window: rgba(246, 246, 248, 0.80);
  --cx-window-tint: rgba(255, 255, 255, 0.50);
  --cx-panel: #ffffff;
  --cx-panel-raised: #f5f5f7;
  --cx-menu: rgba(250, 250, 252, 0.84);
  --cx-control: rgba(0, 0, 0, 0.05);
  --cx-control-hover: rgba(0, 0, 0, 0.08);
  --cx-control-active: rgba(0, 0, 0, 0.12);
  --cx-border: rgba(0, 0, 0, 0.10);
  --cx-border-strong: rgba(0, 0, 0, 0.20);
  --cx-border-soft: rgba(0, 0, 0, 0.06);
  --cx-hover: rgba(0, 0, 0, 0.04);
  --cx-selection: rgba(0, 0, 0, 0.08);
  --cx-selection-strong: rgba(0, 122, 255, 0.55);
  --cx-text-primary: #1d1d1f;
  --cx-text-secondary: #5c5c61;
  --cx-text-tertiary: #6e6e73;
  --cx-text-quaternary: #aeaeb2;
  --cx-accent: #007aff;
  --cx-accent-hover: #1a86ff;
  --cx-accent-active: #0062d6;
  --cx-accent-ink: #0062d6;
  --cx-accent-fg: #ffffff;
  --cx-success: #2b7a52;
  --cx-warn: #8a6410;
  --cx-danger: #b83a32;
  --cx-danger-bg: rgba(184, 58, 50, 0.10);
  --cx-scrim: rgba(0, 0, 0, 0.20);
  --cx-glass-blur: 20px;
  --cx-shadow-overlay: 0 16px 40px rgba(0, 0, 0, 0.16), 0 2px 8px rgba(0, 0, 0, 0.08);
  --cx-shadow-menu: 0 10px 30px rgba(0, 0, 0, 0.14);
  --cx-shadow-window-fallback: 0 24px 64px rgba(0, 0, 0, 0.22);
  color-scheme: light;
}
```

### 2.4 用法规则

- 一个视图内 `--cx-accent` 的可见使用不超过 2 处：焦点环 + 主按钮，或焦点环 + 选中内描边。其余强调交给字号、字重和留白。
- 选中结果只允许「8% 覆盖 + 1px 内描边」，禁止整块蓝色填充。
- 语义色只用于图标、状态点和短标签；同时必须带文字或形状，不得只靠颜色表达状态。
- `--cx-accent-ink` 是 accent 同色相的文本可读变体，只用于 13px 及以下链接文字；填充与焦点仍用 `--cx-accent`。
- 禁止新增与 accent 竞争的第二强调色；禁止彩色渐变作为背景。

### 2.5 共享令牌块

```css
:root {
  /* 字体 */
  --cx-font-ui:
    -apple-system, "SF Pro Text", "SF Pro Display", "PingFang SC",
    "Helvetica Neue", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;
  --cx-font-display:
    "SF Pro Display", -apple-system, "SF Pro Text", "PingFang SC",
    "Helvetica Neue", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  --cx-font-mono:
    "SF Mono", ui-monospace, "SFMono-Regular", "Cascadia Mono",
    Menlo, Consolas, monospace;

  /* 字号 */
  --cx-text-display: 22px;
  --cx-text-title: 17px;
  --cx-text-subhead: 15px;
  --cx-text-body: 13px;
  --cx-text-label: 12px;
  --cx-text-caption: 11.5px;
  --cx-text-section: 11px;
  --cx-text-micro: 10.5px;
  --cx-text-mono: 12px;

  /* 间距 */
  --cx-space-1: 4px;
  --cx-space-2: 8px;
  --cx-space-3: 12px;
  --cx-space-4: 16px;
  --cx-space-5: 20px;
  --cx-space-6: 24px;
  --cx-space-8: 32px;
  --cx-space-10: 40px;
  --cx-space-12: 48px;
  --cx-space-16: 64px;

  /* 圆角 */
  --cx-radius-window: 24px;
  --cx-radius-panel: 16px;
  --cx-radius-menu: 14px;
  --cx-radius-control: 10px;
  --cx-radius-capsule: 999px;
  --cx-icon-tile-ratio: 0.225;

  /* 尺寸 */
  --cx-window-width: 720px;
  --cx-window-padding: 20px;
  --cx-search-height: 56px;
  --cx-grid-columns: 7;
  --cx-grid-gap: 8px;
  --cx-cell-height: 76px;
  --cx-icon-result: 48px;
  --cx-icon-compact: 44px;
  --cx-topbar-height: 44px;
  --cx-toolbar-height: 36px;
  --cx-footer-height: 32px;
  --cx-detail-width: 320px;
  --cx-plugin-min-width: 720px;
  --cx-plugin-min-height: 560px;
  --cx-plugin-rec-width: 960px;
  --cx-plugin-rec-height: 680px;
  --cx-plugin-max-width: 1100px;

  /* 焦点与命中 */
  --cx-focus-width: 2px;
  --cx-focus-offset: 2px;
  --cx-hit-min: 28px;

  /* 动效 */
  --cx-dur-fast: 140ms;
  --cx-dur-base: 180ms;
  --cx-dur-slow: 220ms;
  --cx-ease-emphasized: cubic-bezier(0.2, 0, 0, 1);
  --cx-ease-exit: cubic-bezier(0.4, 0, 1, 1);
  --cx-ease-standard: cubic-bezier(0.4, 0, 0.2, 1);
}
```

---

## 3. 材质与层级

### 3.1 材质分配

| 层级 | 材质 | 背景令牌 | 模糊 | 阴影 | 圆角 |
|---|---|---|---|---|---|
| 窗口 | 玻璃 | `--cx-window` | `blur(20px) saturate(180%)` | 系统投影 | 24px |
| 顶栏 / 底栏 | 玻璃条带 | `--cx-window-tint` 叠在窗口上 | 继承窗口，不新增 | 无 | 0 |
| 详情面板 / 表格 / 内容区 | 实心 | `--cx-panel` | 无 | 无（浮起时用浮层阴影） | 16px |
| 浮起卡片 / 分段选中底 | 实心 | `--cx-panel-raised` | 无 | 无 | 16px |
| 菜单 / 状态浮层 / Toast | 玻璃 | `--cx-menu` | `blur(20px) saturate(180%)` | `--cx-shadow-menu` | 14px（Toast 10px） |
| 对话框 | 实心 | `--cx-panel` | 遮罩层 `blur(12px)` | `--cx-shadow-overlay` | 16px |
| 遮罩 | 半透明 | `--cx-scrim` | `blur(12px)` | 无 | 0 |

规则：

- 窗口本体是唯一玻璃层。面板、表格、表单、详情内容一律实心，保证正文对比度。
- 窗口本体不使用 `box-shadow`，投影交给 macOS / Windows 的系统窗口阴影；仅在系统阴影不可用时启用 `--cx-shadow-window-fallback`。
- 阴影只给真正浮起的层：菜单、状态浮层、详情面板、对话框、Toast。平面章节用表面差与描边分层。
- 玻璃模糊只做一层。禁止在菜单上再叠第二层 backdrop-filter 的容器。
- 折叠态无壳例外：窗口层透明，不绘制玻璃、描边或窗口投影；搜索胶囊与圆钮各自使用组件级玻璃和投影。展开态才绘制窗口玻璃（见第 16.9 节）。

### 3.2 窗口玻璃实现

```css
.chassis-window {
  position: relative;
  isolation: isolate;
  overflow: hidden;
  border-radius: var(--cx-radius-window);
  border: 1px solid var(--cx-border);
  background: transparent;
  box-shadow: none; /* 系统投影 */
}

.chassis-window::before {
  content: "";
  position: absolute;
  inset: 0;
  z-index: -1;
  border-radius: inherit;
  background: var(--cx-window);
  -webkit-backdrop-filter: blur(var(--cx-glass-blur)) saturate(180%);
  backdrop-filter: blur(var(--cx-glass-blur)) saturate(180%);
}
```

注意事项：

- `backdrop-filter` 必须放在伪元素上，避免模糊窗口内的文字与图标。
- 窗口设置 `isolation: isolate`，让伪元素的 `z-index: -1` 留在窗口内部。
- `backdrop-filter` 会为后代创建包含块，影响 `position: fixed`。菜单、对话框、Toast 必须通过 portal 渲染到窗口根节点之外，或渲染在 `.chassis-root` 内并重新应用主题属性。
- `overflow: hidden` 会裁切溢出内容；任何需要越出窗口边界的浮层都走 portal，不依赖窗口裁切。
- 玻璃颜色随主题与壁纸亮度调整，见第 14 节。

---

## 4. 字体

### 4.1 字体栈

```css
--cx-font-ui:
  -apple-system, "SF Pro Text", "SF Pro Display", "PingFang SC",
  "Helvetica Neue", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;

--cx-font-display:
  "SF Pro Display", -apple-system, "SF Pro Text", "PingFang SC",
  "Helvetica Neue", "Segoe UI", "Microsoft YaHei UI", sans-serif;

--cx-font-mono:
  "SF Mono", ui-monospace, "SFMono-Regular", "Cascadia Mono",
  Menlo, Consolas, monospace;
```

- `--cx-font-ui` 用于正文、结果标签、控件、菜单。
- `--cx-font-display` 用于页面标题、对话框标题、分区主标题。
- `--cx-font-mono` 用于数字、快捷键、代码、版本号。

### 4.2 字号表

| 角色 | 令牌 | 字号 | 字重 | 行高 | 字距 | 用途 |
|---|---|---|---|---|---|---|
| Display | `--cx-text-display` | 22px | 600 | 1.2 | -0.02em | 插件页大标题、空态主标题 |
| Title | `--cx-text-title` | 17px | 600 | 1.3 | -0.01em | 对话框标题、详情面板标题 |
| Subhead | `--cx-text-subhead` | 15px | 500 | 1.35 | -0.008em | 搜索输入、重点行 |
| Body | `--cx-text-body` | 13px | 400 | 1.5 | -0.004em | 正文、按钮、菜单项 |
| Label | `--cx-text-label` | 12px | 400 | 1.25 | 0 | 结果格单/双行标签 |
| Caption | `--cx-text-caption` | 11.5px | 400 | 1.4 | 0 | 次要说明、字段帮助 |
| Section | `--cx-text-section` | 11px | 600 | 1.2 | 0 | 分区标题 |
| Micro | `--cx-text-micro` | 10.5px | 500 | 1.3 | 0.01em | 状态胶囊、快捷键、元信息 |
| Mono | `--cx-text-mono` | 12px | 400 | 1.3 | 0 | 数字、代码、版本号 |

### 4.3 排版规则

- 字重只用 400 / 500 / 600 / 700，禁止 300 与 800 以上。
- 正文最小 13px，次要最小 11.5px，元信息最小 10.5px；不得更小。
- 负字距只作用于拉丁字形；中文（CJK）字距为 0，避免中文被压缩。
- 所有数字、百分比、内存/CPU 数值使用 `font-variant-numeric: tabular-nums` 与 `--cx-font-mono`。
- 中英混排不插入额外空格，保持系统默认基线；英文与数字使用同一字体栈。
- 结果标签最多两行，超出用 `-webkit-line-clamp: 2` 截断；不得出现单字孤行。
- 不使用全大写或 uppercase 小标题；英文标签保持句首大写或全小写。
- 允许系统字体缩放；正文区域不使用固定高度锁死多行文本。

---

## 5. 间距与网格

### 5.1 间距令牌

```css
--cx-space-1: 4px;
--cx-space-2: 8px;
--cx-space-3: 12px;
--cx-space-4: 16px;
--cx-space-5: 20px;
--cx-space-6: 24px;
--cx-space-8: 32px;
--cx-space-10: 40px;
--cx-space-12: 48px;
--cx-space-16: 64px;
```

所有内边距、外边距、间隙取上表值；组件内部确需 2px / 6px / 10px 时，只允许出现在图标光学对齐或 1px 描边补偿中。

### 5.2 启动台窗口

| 项目 | 值 |
|---|---|
| 窗口宽度 | 720px（固定，不横向拉伸） |
| 窗口内边距 | 20px |
| 搜索胶囊 | 56px 高，宽度占满内容区 |
| 搜索到结果区 | 16px |
| 区块间距 | 12px |
| 分区标题高度 | 28px |
| 结果网格 | 7 列，列间距 8px |
| 结果格 | 约 90px 宽 × 76px 高（`1fr` 自适应） |
| 结果图标 | 48px（紧凑模式 44px） |
| 底栏 | 32px |
| 推荐内容高度 | 480–560px；超过 640px 滚动 |

结果网格实现：

```css
.result-grid {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: var(--cx-space-2);
}
```

### 5.3 插件页尺寸

| 项目 | 值 |
|---|---|
| 最小尺寸 | 720 × 560px |
| 推荐尺寸 | 960 × 680px |
| 最大内容宽度 | 1100px |
| 顶栏高度 | 44px |
| 工具条高度 | 36px |
| 宿主底栏高度 | 32px |
| 内容区内边距 | 列表 16px，详情 20px |

---

## 6. 圆角

| 用途 | 令牌 | 值 |
|---|---|---|
| 窗口 | `--cx-radius-window` | 24px |
| 面板 / 对话框 / 卡片 | `--cx-radius-panel` | 16px |
| 菜单 / 状态浮层 | `--cx-radius-menu` | 14px |
| 控件 / 结果格 / 输入框 / Toast | `--cx-radius-control` | 10px |
| 胶囊 / 主按钮 / 状态胶囊 | `--cx-radius-capsule` | 999px |
| 图标磁贴 | `calc(var(--cx-icon-size) * 0.225)` | 图标尺寸的 22.5% |

图标磁贴换算：

| 图标尺寸 | 磁贴圆角 |
|---|---|
| 40px | 9px |
| 44px | 9.9px |
| 48px | 10.8px |

实现：

```css
.icon-tile {
  --cx-icon-size: 48px;
  width: var(--cx-icon-size);
  height: var(--cx-icon-size);
  border-radius: calc(var(--cx-icon-size) * var(--cx-icon-tile-ratio));
}
```

---

## 7. 组件规范

### 7.0 通用按钮

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 28px，左右内边距 14px，圆角 999px，文字 12px / 600 |
| 主按钮 | 背景 `--cx-accent`，文字 `--cx-accent-fg`；hover `--cx-accent-hover`；active `--cx-accent-active` |
| 次按钮 | 背景 `--cx-control`，文字 `--cx-text-primary`，1px `--cx-border`；hover `--cx-control-hover` |
| 危险按钮 | 背景 `--cx-danger`，文字 `#ffffff`；只用于确认对话框 |
| 状态 | rest / hover / active / focus-visible / disabled；disabled 整体 40% 不透明度，不响应 hover |
| 动效 | hover 140ms，active 按压缩放 0.98，140ms；hover 不缩放 |
| 键盘 | Enter / Space 触发；焦点环见第 13 节；Tab 顺序与视觉顺序一致 |

### 7.1 搜索胶囊

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 56px，宽 100%，圆角 999px，内边距 0 12px 0 18px，内部间距 10px |
| 背景 | 展开态：`--cx-control`，1px `--cx-border`，平面底；折叠态无壳：`rgba(255,255,255,0.07)` + `blur(24px) saturate(180%)` + 1px `rgba(255,255,255,0.14)` + 胶囊投影（见第 16.9 节） |
| 放大镜 | 18px，1.5px 线性，`--cx-text-tertiary`，与输入框间距 10px |
| 输入 | `--cx-text-subhead`（15px / 500），文字 `--cx-text-primary`，占位文字 `聚焦搜索`，颜色 `--cx-text-tertiary`；背景透明、无边框、无 outline |
| 清空 | 20×20px 圆形，图标 13px，`--cx-text-tertiary`；有文字时出现，hover 背景 `--cx-control-hover` |
| 忙碌 | 16×16px 环形指示，1.5px 描边，`--cx-text-secondary`；忙碌时替换清空按钮 |
| 右侧 | 固定插件圆钮 0–6 个（40px，间距 8px）+ 设置圆钮（同为 40px）；搜索胶囊内右端放 28px 展开/收起 disclosure。固定插件组与设置钮在空闲 800ms 后才揭示，初始只露胶囊内的 disclosure（第 16.8 节）。系统状态胶囊移到宿主底栏右侧 |
| 状态 | rest；hover / 聚焦边框 `--cx-border-strong`；键盘 `Tab` 导航时边框 `--cx-accent` + 2px 焦点环（唤醒的程序化聚焦与鼠标点击不画外环，只保留光标）；busy 显示环形指示并设置 `aria-busy="true"` |
| 键盘 | `⌘K` 聚焦；`Esc` 先清空再关闭窗口；`Enter` 打开第一个结果；`↑` / `↓` 进入结果导航；`Tab` 到胶囊内 disclosure、固定插件圆钮与设置圆钮 |

约束：搜索胶囊内只允许忙碌指示与清空按钮，不得嵌套第二个输入胶囊或同等权重的胶囊按钮；固定插件圆钮在胶囊外侧。

### 7.2 圆形图标按钮

| 项目 | 规范 |
|---|---|
| 尺寸 | 32×32px，圆角 50%，图标 16px，1.5px 线性 |
| 颜色 | 静息背景透明，图标 `--cx-text-secondary`；hover 背景 `--cx-control-hover`，图标 `--cx-text-primary`；active 背景 `--cx-control-active`；disabled 图标 `--cx-text-quaternary`，无 hover |
| 状态 | rest / hover / active / focus-visible / disabled；不缩放 hover |
| 键盘 | Enter / Space 触发；`focus-visible` 显示 2px 焦点环 |
| 命中区 | 按钮本身 32px，满足最小 28px |

### 7.3 系统状态胶囊

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 24px，圆角 999px，左右内边距 9px，内部间距 6px |
| 文字 | `--cx-text-section`（11px / 500），`--cx-text-tertiary`，数字使用 `--cx-font-mono` 与 `tabular-nums` |
| 内容 | 单行 `CPU 12% · MEM 38%`；CPU 与内存之间使用中点分隔，不使用图标 |
| 阈值 | 低于 70% 用 `--cx-text-tertiary`；70–89% 用 `--cx-warn` 并加 4px 状态点；90% 及以上用 `--cx-danger` 并加 4px 状态点；状态点旁保留文字数值 |
| 状态 | rest 背景透明；hover / focus 背景 `--cx-control-hover`；展开时背景 `--cx-control-active` |
| 展开 | hover 160ms 后或点击/Enter 展开自绘面板：宽 240px，圆角 14px，背景 `--cx-menu`，模糊 20px，`--cx-shadow-menu`，内边距 12px，锚定胶囊右下角 |
| 键盘 | 可聚焦；Enter / Space 切换展开；`Esc` 收起；展开后 `Tab` 可在面板内移动 |
| 关闭 | 鼠标移出 200ms 收起；焦点移出收起；不阻塞搜索输入 |

### 7.4 结果格

| 项目 | 规范 |
|---|---|
| 尺寸 | 网格单元约 90×76px，内边距 8px 4px，圆角 10px，纵向排列，内容居中，间距 6px |
| 图标 | 48px（紧凑 44px）；单色图标放在中性磁贴内：磁贴 48×48、背景 `--cx-control`、圆角 10.8px、图标 24px、颜色 `--cx-text-secondary`；彩色插件图标直接显示 48px，不加色底、不加描边 |
| 标签 | `--cx-text-label`（12px / 400），`--cx-text-primary`，最多两行，行高 1.25，居中；第二行可选，10.5px，`--cx-text-tertiary` |
| 命中 | 标题中的命中片段用 `--cx-text-primary` + 600 字重，不使用 accent；accent 只留给选中内描边与焦点环 |
| 默认 | 背景透明，标签主色 |
| hover | 背景 `--cx-hover`，文字不变色、不变浅 |
| 选中 | 背景 `--cx-selection`（8%），叠加 `box-shadow: inset 0 0 0 1px var(--cx-selection-strong)`；不使用整块蓝色 |
| 键盘焦点 | 2px `--cx-accent` 外描边，offset 2px；可与选中态同时存在 |
| 固定角标 | 14×14px 圆形，右上角偏移 4px，背景 `--cx-panel-raised`，1px `--cx-border`，内部 8px 图钉图标，颜色 `--cx-text-tertiary`；不使用蓝色 |
| 失效 | 图标与标签整体 40% 不透明度，标签 `--cx-text-quaternary`；不响应 hover、不可启动 |
| 键盘 | 方向键在网格内移动；Home / End 到行首行尾；Enter 启动；`⌘Enter` 打开所在位置；`⌘K` 打开动作菜单 |

### 7.5 分区头

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 28px，左右内边距 4px，内部间距 8px |
| 标题 | `--cx-text-section`（11px / 600），`--cx-text-secondary`，字距 0，不使用 uppercase |
| 计数 | `--cx-text-micro`（10.5px / 500），`--cx-text-tertiary`，数字 `--cx-font-mono` |
| 图标 | 仅一个 12px 展开/收起箭头，`--cx-text-tertiary`；不得在标题旁添加额外分类图标 |
| 状态 | 展开 / 收起；整行可点击，hover 背景 `--cx-hover`；收起时箭头旋转 -90° |
| 动效 | 展开 / 收起 140ms，`--cx-ease-standard`；高度使用 `grid-template-rows: 0fr → 1fr` |
| 键盘 | 整行作为按钮，Enter / Space 切换；焦点环 2px |

### 7.6 底部按键提示

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 32px，左右内边距 12px，顶部 1px `--cx-border-soft` |
| 背景 | 透明或 `--cx-window-tint`；不加深色条 |
| 文字 | `--cx-text-section`（11px / 500），`--cx-text-tertiary` |
| 分组 | 每组 `kbd + 说明`，组间距 12px，组内间距 6px |
| kbd | 高 18px，左右内边距 5px，圆角 5px，1px `--cx-border`，背景 `--cx-control`，文字 `--cx-text-secondary`，`--cx-font-mono` 11px / 500 |
| 对齐 | 左侧返回/关闭提示，右侧快捷键提示；不得居中堆叠 |
| 键盘 | 仅展示，不参与 Tab 顺序 |

### 7.7 动作菜单 ⌘K

| 项目 | 规范 |
|---|---|
| 尺寸 | 宽 240px（220–320px），圆角 14px，内边距 6px，最大高度 320px，超出滚动 |
| 材质 | 背景 `--cx-menu`，1px `--cx-border`，`blur(20px) saturate(180%)`，`--cx-shadow-menu` |
| 菜单项 | 高 28px，左右内边距 8px，圆角 8px，间距 8px；图标 16px `--cx-text-secondary`；主文字 13px `--cx-text-primary`；快捷键 10.5px `--cx-text-tertiary`，右对齐 |
| 分组 | 组标题 10.5px / 600，`--cx-text-tertiary`，内边距 6px 8px 4px；分组之间 1px `--cx-border-soft`，上下外边距 4px |
| 危险项 | 文字与图标 `--cx-danger`，hover 背景 `--cx-danger-bg`；不放在第一项，不与常规项混排 |
| 状态 | hover / focus 背景 `--cx-control-hover`；选中项不整块蓝色 |
| 入场 | 从锚点缩放 0.98 → 1，淡入，140ms，`--cx-ease-emphasized`；`transform-origin` 指向锚点 |
| 键盘 | `↑` / `↓` 移动，Enter 执行，`Esc` 关闭，输入字母进行 type-ahead；打开后焦点进入菜单 |

### 7.8 详情面板 ⌘I

| 项目 | 规范 |
|---|---|
| 尺寸 | 宽 320px，右侧定位，距窗口边缘 8px，上下各 8px，圆角 16px，内边距 16px |
| 材质 | 背景 `--cx-panel` 实心，1px `--cx-border`，`--cx-shadow-overlay`；不使用玻璃 |
| 行为 | 覆盖在结果网格之上，不挤压网格；覆盖区域内结果不可点击 |
| 头部 | 高 44px，标题 15px / 600，右侧 32px 关闭按钮 |
| 内容 | 纵向滚动；分区标题 11px / 600；正文 13px / 1.5；字段名 11.5px `--cx-text-tertiary` |
| 入场 | 从右侧位移 12px + 淡入，220ms，`--cx-ease-emphasized`；退场 140ms，`--cx-ease-exit` |
| 键盘 | `⌘I` 开关；`Esc` 关闭；打开后焦点进入面板，关闭后焦点返回触发的网格项 |

### 7.9 Toast

| 项目 | 规范 |
|---|---|
| 尺寸 | 底部居中，距底 20px，最小高 36px，最大宽 480px，内边距 10px 16px，圆角 10px |
| 材质 | 背景 `--cx-menu`，1px `--cx-border`，`blur(20px)`，`--cx-shadow-menu` |
| 内容 | 文字 13px / 500，`--cx-text-primary`；可选 16px 语义图标（success / warn / danger）；危险提示可带 `--cx-danger-bg` 左侧 3px 内条 |
| 时长 | 默认 2s；hover 暂停计时；最多同时 3 条，间距 8px |
| 入场 | 向上位移 8px + 淡入，180ms，`--cx-ease-emphasized`；退场 140ms，`--cx-ease-exit` |
| 键盘 | 不抢焦点；`aria-live="polite"`；若含操作链接，Tab 可进入，`Esc` 关闭 |

### 7.10 空态

| 项目 | 规范 |
|---|---|
| 尺寸 | 内容区居中，最大宽 320px，纵向间距 8px，上下内边距 32px |
| 图标 | 40px，1.5px 线性，`--cx-text-quaternary` |
| 标题 | 13px / 500，`--cx-text-secondary` |
| 说明 | 11.5px / 400，`--cx-text-tertiary`，最多一行 |
| 动作 | 可选一个主按钮（28px 高）或一个 13px 链接；不得并排两个实心按钮 |
| 状态 | 仅静态展示；加载中不使用空态 |
| 键盘 | 若有动作，Tab 可达；焦点环 2px |

### 7.11 对话框

| 项目 | 规范 |
|---|---|
| 宽度档 | sm 360px / md 480px / wide 640px；最大高度 80vh |
| 材质 | 背景 `--cx-panel` 实心，圆角 16px，1px `--cx-border`，`--cx-shadow-overlay`；遮罩 `--cx-scrim` + `blur(12px)` |
| 内边距 | 20px；标题 15px / 600；正文 13px / 1.5，`--cx-text-secondary` |
| 底部 | 按钮右对齐，间距 8px，顶部 12px；主按钮在右，次按钮在左；危险操作使用危险按钮 |
| 入场 | 缩放 0.98 → 1 + 淡入，180ms，`--cx-ease-emphasized`；退场 140ms |
| 键盘 | 打开时焦点进入，焦点陷阱；`Esc` 关闭；Enter 触发默认按钮；关闭后焦点返回触发元素 |
| 约束 | 不使用玻璃作为对话框主体；不在遮罩上加发光或彩色渐变 |

### 7.12 表格

| 项目 | 规范 |
|---|---|
| 表头 | 高 32px，文字 11px / 600，`--cx-text-tertiary`，底部 1px `--cx-border-strong`，吸顶 |
| 行 | 高 36px，左右内边距 12px，文字 13px `--cx-text-primary`，底部 1px `--cx-border-soft` |
| 数字 | `--cx-font-mono`，`tabular-nums`，右对齐；文本列左对齐 |
| 状态 | hover 背景 `--cx-hover`；选中背景 `--cx-selection` + 1px 内描边 `--cx-selection-strong`；不使用斑马纹 |
| 排序 | 表头可点击，排序箭头 10px；未排序 `--cx-text-quaternary`，激活 `--cx-text-primary` |
| 操作列 | 宽 32px，放 32px 圆形图标按钮；行内不堆叠多个实心按钮 |
| 键盘 | `↑` / `↓` 移动行，Space 选中，Enter 打开；表头用 Tab 聚焦，Enter 排序 |

### 7.13 左栏列表 / 主从两栏 / 三栏

| 布局 | 结构 | 尺寸 | 适用 |
|---|---|---|---|
| 左栏列表 | 单列列表 + 右侧主区 | 左栏 200–220px，1px `--cx-border` 分隔，主区自适应 | 插件设置、分类浏览 |
| 主从两栏 | 列表 + 详情 | 列表 280–320px，详情自适应 | 剪贴板历史、文件结果 |
| 三栏 | 导航 + 列表 + 详情 | 导航 200px + 列表 280px + 详情自适应；总宽 ≥ 960px | 密码库 |

- 列表项高 32px，左右内边距 10px，圆角 10px；hover 背景 `--cx-hover`；选中背景 `--cx-selection` + 1px 内描边 `--cx-selection-strong`。
- 列表分组标题使用 11px / 600，`--cx-text-tertiary`，不使用 uppercase。
- 分栏使用 1px `--cx-border` 分隔线，不使用卡片阴影或大圆角容器嵌套。
- 720px 宽时三栏折叠为主从两栏；详情以覆盖面板出现，不压缩列表。

### 7.14 工具条

| 项目 | 规范 |
|---|---|
| 尺寸 | 高 36px，左右内边距 8px，底部 1px `--cx-border-soft` |
| 按钮 | 28×28px 圆形图标按钮，图标 16px；hover `--cx-control-hover`，active `--cx-control-active` |
| 分隔线 | 1px × 16px，`--cx-border`，左右外边距 4px |
| 分组 | 组间距 8px；组内按钮间距 4px |
| 溢出 | 空间不足时收进 28px 的「⋯」按钮，打开 7.7 动作菜单；不横向滚动 |
| 键盘 | Tab 进入工具条，方向键在组内移动，Enter / Space 触发 |

### 7.15 标签页与分段控件

| 组件 | 规范 |
|---|---|
| 标签页 | 高 32px，左右内边距 12px，文字 13px / 500；未选中 `--cx-text-secondary`，选中 `--cx-text-primary` + 2px `--cx-accent-ink` 下划线；标签间距 4px；不使用胶囊底 |
| 分段控件 | 高 28px，容器圆角 999px，背景 `--cx-control`，内边距 2px；选中段圆角 999px，背景 `--cx-panel-raised`，文字 `--cx-text-primary`；未选中文字 `--cx-text-secondary` |
| 动效 | 选中滑块 180ms，`--cx-ease-emphasized`；不使用弹跳 |
| 键盘 | 标签页 Tab 聚焦，左右方向键切换；分段控件左右方向键切换，Space / Enter 选中；焦点环 2px |
| 约束 | 不使用 uppercase 标签；不在标签内再放图标按钮 |

### 7.16 表单控件

| 控件 | 规范 |
|---|---|
| 开关 | 轨道 36×22px，圆角 999px；关 `--cx-control-active`，开 `--cx-accent`；滑块 18px 白色圆形，`0 1px 2px rgba(0,0,0,0.20)`；切换 180ms；focus 2px 环；disabled 40% |
| 下拉触发器 | 高 28px，圆角 10px，背景 `--cx-control`，1px `--cx-border`，左右内边距 10px，文字 13px；右侧 12px 箭头；展开菜单使用 7.7 规范 |
| 文本输入 | 高 30px，圆角 10px，背景 `--cx-control`，1px `--cx-border`，左右内边距 10px，文字 13px；占位 `--cx-text-tertiary`；focus 边框 `--cx-accent` + 2px 环；错误边框 `--cx-danger` + 10.5px 错误文字；disabled 40% |
| 色板 | 色块 22×22px，圆角 6px，1px 内描边 `rgba(0,0,0,0.15)`；选中外环 2px `--cx-accent`，offset 2px；网格间距 8px；色名 10.5px `--cx-text-tertiary` |
| 键盘 | 开关 Space 切换；下拉 `↓` 打开、`↑` / `↓` 移动、Enter 选中、`Esc` 关闭；色板方向键移动、Enter 选中 |

### 7.17 加载遮罩

| 项目 | 规范 |
|---|---|
| 出现时机 | 加载开始后延迟 150ms 才出现；加载在 150ms 内结束则不显示 |
| 最短时长 | 出现后至少显示 300ms，避免闪烁 |
| 覆盖范围 | 仅覆盖内容区，不覆盖顶栏、工具条与宿主底栏 |
| 背景 | `--cx-window` 60% 不透明度 + `blur(8px)`；不覆盖整窗 |
| 指示器 | 18px 环形，2px 描边，`--cx-text-secondary`，800ms 线性旋转；可选 11.5px `--cx-text-tertiary` 文案 |
| 动效 | 淡入 140ms；结束时淡出 140ms |
| 无障碍 | 容器 `aria-busy="true"`；减少动态模式下显示静态「加载中」文字，不旋转 |
| 约束 | 不使用彩色发光、骨架屏渐变或多层遮罩 |

---

## 8. 图标规则

| 项目 | 规范 |
|---|---|
| 网格 | 24×24px 视图框，1.5px 线性描边，圆角线帽与线连接 |
| 使用档 | 13px（行内/次要）、16px（工具条/菜单/按钮）、20px（搜索/强调） |
| 应用图标 | 单色插件图标 24px 放在 48px 中性磁贴内；彩色插件图标直接显示 40–48px |
| 磁贴 | 仅单色图标使用；背景 `--cx-control`，圆角为图标尺寸的 22.5%，不套色底 |
| 一致性 | 同一层级只用一种风格；禁止实心与描边混用；状态点可实心，属于例外 |
| 禁用 | 禁止 emoji 作为图标；禁止手绘人物或场景作为装饰；禁止给彩色图标再加彩色底 |
| 光学对齐 | 图标在磁贴内保留 1px 视觉边距；线性图标按视觉重心居中，不按包围盒居中 |
| 无障碍 | 纯装饰图标 `aria-hidden="true"`；承载语义的图标按钮必须提供 `aria-label` |

---

## 9. 动效

### 9.1 令牌

```css
--cx-dur-fast: 140ms;
--cx-dur-base: 180ms;
--cx-dur-slow: 220ms;
--cx-ease-emphasized: cubic-bezier(0.2, 0, 0, 1);
--cx-ease-exit: cubic-bezier(0.4, 0, 1, 1);
--cx-ease-standard: cubic-bezier(0.4, 0, 0.2, 1);
```

| 场景 | 时长 | 曲线 |
|---|---|---|
| hover / 按压 / 菜单入场 | 140ms | `--cx-ease-standard` / `--cx-ease-emphasized` |
| 选中过渡 / Toast / 开关 | 180ms | `--cx-ease-emphasized` |
| 窗口 / 面板 / 对话框入场 | 220ms | `--cx-ease-emphasized` |
| 所有退场 | 140ms | `--cx-ease-exit` |

### 9.2 具体运动

- 窗口入场：透明度 0 → 1，缩放 0.96 → 1，向上位移 8px → 0，220ms；退场缩放 1 → 0.98、淡出，140ms。禁止弹跳与过冲。
- 菜单：从锚点缩放 0.98 → 1 + 淡入，140ms；`transform-origin` 指向锚点。
- 详情面板：从右侧位移 12px + 淡入，220ms；退场 140ms。
- Toast：向上位移 8px + 淡入，180ms；退场 140ms。
- 选中态：背景 140ms，内描边 140ms；不使用缩放。
- 列表项入场可 30ms 错峰，最多 6 项；超过 6 项不继续延迟。
- `prefers-reduced-motion: reduce` 下：所有动效降为 120ms 透明度变化，取消位移、缩放与错峰；加载指示改为静态文字。

---

## 10. 平台映射

### 10.1 字体与窗口

| 项目 | macOS 11+ | Windows 11 | Windows 10 |
|---|---|---|---|
| UI 字体 | SF Pro Text | Segoe UI Variable Text | Segoe UI |
| 标题字体 | SF Pro Display | Segoe UI Variable Display | Segoe UI Semibold |
| 中文字体 | PingFang SC | Microsoft YaHei UI | Microsoft YaHei UI |
| 等宽字体 | SF Mono | Cascadia Mono | Consolas |
| 窗口圆角 | 24px（CSS + NSWindow） | 24px（DWM + CSS） | 24px CSS；系统外框可能直角，建议自绘标题栏 |
| 窗口阴影 | 系统投影 | DWM 投影 | DWM 投影；透明窗口失效时用 `--cx-shadow-window-fallback` |
| 发丝描边 | 1px `--cx-border` | 1px `--cx-border` | 1px `--cx-border` |
| 滚动条 | 系统 overlay | 细滚动条 | 细滚动条 |

### 10.2 快捷键

| 项目 | macOS | Windows |
|---|---|---|
| 修饰键 | ⌃ Control / ⌥ Option / ⇧ Shift / ⌘ Command | Ctrl / Alt / Shift / Win |
| 打开搜索 | `⌘K` | `Ctrl+K` |
| 动作菜单 | `⌘K` | `Ctrl+K` |
| 详情面板 | `⌘I` | `Ctrl+I` |
| 关闭窗口 | `⌘W` | `Ctrl+W` |
| 设置 | `⌘,` | `Ctrl+,` |

文案格式：

- macOS 使用连续字形，不加 `+`：`⌘K`、`⇧⌘I`、`⌥⌘W`；修饰键顺序为 `⌃ ⌥ ⇧ ⌘`。
- Windows 使用 `+` 连接：`Ctrl+K`、`Shift+Ctrl+I`、`Alt+Ctrl+W`；修饰键顺序为 `Ctrl Alt Shift Win`。
- 按键名使用 `Esc`、`Enter`、`Tab`、`Space`、`←` `→` `↑` `↓`；不翻译按键名。
- 底栏与菜单中的快捷键始终使用当前平台格式，通过 `--cx-font-mono` 与 `kbd` 样式呈现。
- 不混用两套格式；不在 macOS 出现 `Ctrl`，不在 Windows 出现 `⌘`。

---

## 11. Do / Don't

### Do

1. 用单层玻璃承载窗口，内容区用 `--cx-panel` 实心保证可读。
2. 只用 `--cx-accent` 做焦点环、选中内描边、主按钮与链接。
3. 用 4px 基准与 8px 结果间距建立稳定节奏。
4. 搜索结果以 48px 图标为主，标签不超过两行。
5. 选中态固定为 8% 覆盖 + 1px 内描边。
6. 只有浮层使用阴影，窗口本体交给系统投影。
7. 数字统一使用 `tabular-nums` 与等宽字体。
8. 动效只表达状态变化，使用 140 / 180 / 220ms 与 emphasized 曲线。

### Don't

1. 不要彩色渐变背景，不要大面积蓝色填充。
2. 不要外发光、glow、彩色阴影或霓虹描边。
3. 不要在搜索结果中使用整块蓝色选中。
4. 不要在胶囊里再嵌套同等权重的胶囊按钮；搜索胶囊内只允许状态胶囊与圆形按钮。
5. 不要使用 uppercase 小标题或全大写英文标签。
6. 不要用 emoji 当图标。
7. 不要给单色图标套彩色底，也不要给彩色插件图标再加色底。
8. 不要使用弹跳、过冲曲线，不要给窗口本体加 `box-shadow`。

---

## 12. 插件页统一骨架

所有插件页必须使用同一骨架，不得自绘窗口外框、顶栏高度或底栏高度。

### 12.1 骨架

```text
┌──────────────────────────────────────────────┐
│ 顶栏 44px                                     │
│ [16 图标] 标题 13/600  [状态胶囊]      [动作] │
├──────────────────────────────────────────────┤
│ 工具条 36px（可选）                            │
│ [28] [28] │ [28] [28]                         │
├──────────────────────────────────────────────┤
│                                              │
│  内容区（唯一滚动区域）                        │
│                                              │
├──────────────────────────────────────────────┤
│ 宿主底栏 32px                                 │
│ 返回  Esc/⌘W       插件动作       键盘提示     │
└──────────────────────────────────────────────┘
```

### 12.2 区域规范

| 区域 | 高度 | 规范 |
|---|---|---|
| 顶栏 | 44px | 左右内边距 12px；左侧 16px 插件图标 + 13px / 600 标题 + 可选状态胶囊；右侧最多 3 个 32px 圆形动作按钮，超出收进「⋯」菜单；底部 1px `--cx-border-soft` |
| 工具条 | 36px（可选） | 见 7.14；无工具时不保留空白 |
| 内容区 | 自适应 | 唯一滚动区域；列表内边距 16px，详情内边距 20px；顶部与底部留 8px 呼吸空间 |
| 宿主底栏 | 32px | 左侧「返回」+ `Esc` / `⌘W`；中部插件动作（最多一个主按钮）；右侧键盘提示；顶部 1px `--cx-border-soft` |

### 12.3 布局栅格

| 布局 | 推荐宽度 | 结构 | 适用 |
|---|---|---|---|
| 单栏 | 720–960px | 内容最大 640px 居中 | 设置、表单、关于页 |
| 两栏 | 720–1100px | 200–220px 左栏 + 1px 分隔 + 自适应主区 | 分类设置、插件列表 |
| 主从 | 960px | 280–320px 列表 + 自适应详情 | 文件结果、剪贴板历史 |
| 三栏 | 960–1100px | 200px 导航 + 280px 列表 + 自适应详情 | 密码库 |

规则：

- 720px 宽时三栏折叠为主从两栏；详情以覆盖面板出现。
- 内容区使用 flex 纵向布局，`min-height: 0` 保证内部滚动生效。
- 顶栏、工具条、底栏不随内容滚动。
- 插件不得自定义窗口圆角、窗口阴影或窗口玻璃透明度。

---

## 13. 可访问性

| 项目 | 规范 |
|---|---|
| 焦点环 | 2px `--cx-accent` 实线，offset 2px；键盘导航时必须可见，不得移除；程序化聚焦 / 鼠标点击的文本输入只保留光标与中性边。暗色与亮色都需满足 3:1 非文本对比 |
| 正文对比 | 正文与背景 ≥ 4.5:1；大号文本（≥ 18px 或 ≥ 14px 粗体）≥ 3:1 |
| 非文本对比 | 图标、焦点环、控件边界、状态点 ≥ 3:1 |
| 命中区 | 所有可点击元素 ≥ 28×28px；视觉可小于 28px，但命中区必须补足 |
| 键盘可达 | 所有交互可通过 Tab / 方向键 / Enter / Space 完成；顺序与视觉顺序一致 |
| 关闭语义 | `Esc` 关闭最上层浮层；对话框焦点陷阱；关闭后焦点返回触发元素 |
| 颜色独立 | 状态不得只靠颜色表达；必须同时有文字、图标或形状 |
| 字号缩放 | 支持系统字体缩放与 200% 页面缩放；多行文本不使用固定高度锁死 |
| 动态偏好 | 遵循 `prefers-reduced-motion`；减少动态时只保留 120ms 淡入 |
| 屏幕阅读器 | 图标按钮必须有 `aria-label`；Toast 用 `aria-live="polite"`；加载容器 `aria-busy`；选中项 `aria-selected` |
| 占位文字 | 占位文字仅作提示，不作为唯一标签；输入框必须有可见或可读标签 |
| 链接 | 正文链接使用 `--cx-accent-ink`，13px 时满足 4.5:1；不使用下划线以外的纯颜色区分 |

---

## 14. 暗色与亮色切换

### 14.1 主题声明

- 主题属性放在最外层宿主节点：`<div class="chassis-root" data-theme="dark">` 或 `<html data-theme="light">`。
- 取值只允许 `dark` 与 `light`。未设置时默认亮色；Shell 启动时读取系统偏好并写入属性，系统偏好变化时同步更新。
- 所有 portal（菜单、对话框、Toast）必须渲染在 `.chassis-root` 内部，或携带相同的 `data-theme`，否则令牌无法继承。
- 主题块同时声明 `color-scheme`，让原生滚动条、表单控件与系统菜单跟随主题。

```css
.chassis-root {
  color-scheme: light;
}

.chassis-root[data-theme="dark"] {
  color-scheme: dark;
}
```

### 14.2 壁纸与玻璃

- 壁纸是独立图层 `[data-wallpaper]`，不随 `data-theme` 切换；只响应用户的壁纸选择。
- 窗口玻璃透明度随主题与壁纸平均亮度调整；顶栏与底栏使用同一透明度，不单独加深。
- 壁纸切换时只更新窗口与菜单的玻璃 alpha，不改变任何文本、强调色或语义色。

| 壁纸平均亮度 | 暗色窗口 alpha | 亮色窗口 alpha | 说明 |
|---|---|---|---|
| 0–30% | 0.78 | 0.82 | 暗壁纸贴近暗玻璃，暗色加厚 |
| 30–70% | 0.72 | 0.80 | 基准值 |
| 70–100% | 0.74 | 0.86 | 亮壁纸贴近亮玻璃，亮色加厚 |

- 菜单玻璃固定使用 `--cx-menu` 的 alpha，不随壁纸变化。
- 主题切换只改变令牌值，不改变组件结构、圆角、间距或动效时长。
- 暗色与亮色分别校验对比度；不得用亮色结果推断暗色结果。

### 14.3 切换行为

- 主题切换立即生效，不做整窗淡入；允许 140ms 的背景与文字颜色过渡。
- 切换过程中焦点环、选中态、菜单与对话框保持原位，不重建组件。
- 壁纸亮度变化只调整玻璃 alpha，不触发窗口重新布局。
- 插件页继承宿主主题；插件不得自行声明第二套主题令牌。

---

## 15. 固定插件快捷入口（搜索行圆钮）

### 15.1 定位与数量

- 搜索行右侧是**用户固定（pinned）的插件快捷入口**，不是固定分类，也不是系统功能硬编码。
- 数量由用户决定：`0–6` 个。用户固定 3 个就只出现 3 个圆钮；0 个时搜索胶囊占满整行，不存在空槽占位。
- 默认推荐 3 个：应用启动器、文件搜索、备忘快贴；设置页可增删、排序、恢复推荐。
- 顺序即显示顺序；配置持久化为 `config.pinnedShortcuts: string[]`（插件 id 列表）。

### 15.2 尺寸与布局

| 项目 | 规范 |
|---|---|
| 位置 | 搜索胶囊右侧，间距 12px；圆钮之间间距 8px |
| 直径 | 40px；命中区 40×40px，满足最小 28px |
| 图标 | 20px；插件自带彩色图标直接用色，单色插件图标用 `--cx-text-secondary`；不套彩色底板 |
| 背景 | 展开态：`--cx-control`，1px `--cx-border`；折叠态无壳：`rgba(255,255,255,0.11)` + `blur(16px) saturate(160%)` + 1px `rgba(255,255,255,0.16)` + 圆钮投影（见第 16.9 节） |
| 设置圆钮 | 最后一个插件圆钮之后 8px，放 40px 圆形设置按钮，与插件圆钮同尺寸、同底色；不插竖线 |
| 展开 disclosure | 放在搜索胶囊内部右端：28px 圆形、14px chevron；折叠态向下，展开态向上；随胶囊移动，不占外部圆钮位 |
| 揭示 | 固定插件圆钮 + 设置圆钮构成「空闲揭示组」；唤醒时隐藏，空闲 800ms 后浮现；见第 16.8 节 |
| 搜索胶囊 | 弹性占满剩余宽度，最小 320px；6 个圆钮时 720px 窗口仍可容纳 |
| 底栏 | 系统状态胶囊移到宿主底栏右侧，11px，不再占用搜索行 |

### 15.3 状态与交互

| 状态 | 规范 |
|---|---|
| rest | 背景 `--cx-control`，描边 `--cx-border`，图标 `--cx-text-secondary` |
| hover | 背景 `--cx-control-hover`，描边 `--cx-border-strong`，图标 `--cx-text-primary`；140ms |
| active | 背景 `--cx-control-active`；按压缩放 0.96，140ms |
| focus-visible | 2px `--cx-accent` 焦点环，offset 2px |
| 不可用 | 插件已禁用 / 平台不匹配 / 加载失败：圆钮整体 40% 不透明度，图标加 45° 斜杠角标；hover 显示原因；点击不打开页面，改为提示 |
| 点击 | 打开该插件的第一个可搜索 view 命令；与在结果网格里点插件入口同一条路径 |
| 右键 / 长按 | 菜单：打开、取消固定、管理快捷入口…（跳转设置 → 外观 → 快捷入口） |
| 键盘 | 在搜索行内 Tab 可达；Enter / Space 打开；不参与结果网格的方向键导航 |
| 拖拽 | 搜索行内不开放拖拽重排，避免误触；排序只在设置页进行 |

### 15.4 设置页「快捷入口」

- 位置：设置 → 外观 → 快捷入口；分组标题 11px semibold，说明 11.5px `--cx-text-tertiary`。
- 说明文案：`选 0–6 个已启用插件，按顺序显示在搜索框右侧；0 个时搜索框占满整行。`
- 槽位列表：行高 44px，左侧拖拽把手（6 点）、24px 插件图标、插件名 12.5px、右侧「移除」图标按钮；行间 1px `--cx-border-soft`。
- 添加：槽位列表下方「添加插件」次要按钮，展开已启用插件下拉（自绘菜单，24px 图标 + 名称 + 搜索框）；已在槽位中的插件置灰并标注「已固定」。
- 排序：拖拽把手改变顺序；键盘聚焦把手后 `↑` / `↓` 移动。
- 恢复推荐：分组标题右侧文字按钮，恢复为应用启动器 / 文件搜索 / 备忘快贴。
- 上限：第 6 个之后「添加插件」禁用，提示 `最多 6 个快捷入口`。
- 插件被禁用时保留槽位与顺序，搜索行隐藏该圆钮；重新启用后原位置恢复，不丢失配置。

### 15.5 Do / Don't

- Do：数量随用户配置变化，0 个时搜索框变宽，界面不出现空圈。
- Do：固定插件圆钮与结果网格里的插件入口打开同一个页面。
- Don't：不要把「应用 / 文件 / 剪贴板」写死成分类；它们只是默认推荐。
- Don't：不要在圆钮上叠加彩色渐变、发光或第二个角标（不可用斜杠除外）。
- Don't：不要把系统状态胶囊再塞回搜索行；状态信息属于底栏。

---

## 16. 折叠态与展开态（单行启动台）

### 16.1 两种形态

| 形态 | 内容 | 默认时机 |
|---|---|---|
| 折叠态 · 初始 | 只有一行：搜索胶囊（内含展开 disclosure）；固定插件圆钮与设置圆钮尚未出现 | 每次唤醒启动台时 |
| 折叠态 · 揭示 | 同一行 + 固定插件圆钮 + 设置圆钮（全部 40px 等大） | 空闲 800ms 且无输入 / 点击后 |
| 展开态 | 同一行 + 下方原面板（常用 / 最近使用 / 插件入口 / 搜索结果 / 底栏） | 点击胶囊内 disclosure、输入文字、`⌘↓` |

- 折叠态不是第二个窗口，也不是独立页面；它是同一个窗口的高度收缩。
- 展开态的面板内容与现有一致：空输入显示三个分区，有输入显示搜索结果。
- 插件页（iframe）不参与折叠；进入插件页时窗口直接使用插件页尺寸。

### 16.2 几何

| 项目 | 折叠态 | 展开态 |
|---|---|---|
| 窗口宽度 | 720px | 720px |
| 窗口高度 | 搜索行 72px（顶部 12 + 胶囊 56 + 底部 4）+ 底部 2px 焦点环余量（窗口 74px，透明不可见） | 220–560px，按内容自适应，最大 560px |
| 窗口圆角 | 24px | 24px |
| 外壳 | 无壳：窗口层完全透明，无玻璃 / 描边 / 窗口投影 | 玻璃窗口 + 1px 描边 + 系统投影 |
| 顶边位置 | 与展开态完全相同 | 固定；展开只向下长高，顶边不移动 |
| 搜索胶囊 | 56px | 56px |
| 行内边距 | 顶部 12px（焦点环离卡片顶边 8px）/ 底部 4px，左右 12px | 与折叠态相同 |
| 底栏 | 无 | 32px，仅展开态出现 |

- 折叠态窗口的顶边必须与展开态对齐；不允许为了「垂直居中」而在展开时上移。
- 展开高度由内容计算：三行网格约 560px；搜索结果按行数增长；空态最小 220px。

### 16.3 展开 / 收起按钮

| 项目 | 规范 |
|---|---|
| 位置 | 搜索胶囊内部右端；不放在胶囊外 |
| 尺寸 | 28×28px 圆形；图标 14px，1.5px 线性 chevron |
| 折叠态 | chevron-down，`aria-expanded="false"`，tooltip「展开面板 ⌘↓」 |
| 展开态 | chevron-up，`aria-expanded="true"`，tooltip「收起面板 ⌘↑」 |
| 颜色 | 图标 `--cx-text-secondary`；hover 背景 `--cx-control-hover`、图标 `--cx-text-primary`；focus-visible 2px 焦点环 |
| 动效 | 图标旋转 180°，180ms `--cx-ease-emphasized`；按钮本身不缩放 |
| 命中区 | 28×28px；视觉可 24px + 2px 透明内边距；键盘 Enter / Space 触发 |

- disclosure 跟随搜索胶囊右端；揭示组出现或输入时胶囊缩短 / 伸长，它随右端移动，不占用外部圆钮位。
- 折叠态下它是胶囊内唯一的方向控件；用 `--cx-text-secondary`，不要用 accent。

### 16.4 行为

| 行为 | 规则 |
|---|---|
| 唤醒 | 每次唤出都从「折叠态 · 初始」开始；先只显示搜索胶囊（内含展开 disclosure） |
| 空闲揭示 | 查询为空且 800ms 内无按键 / 点击时，固定插件圆钮 + 设置圆钮一起浮现；搜索胶囊平滑缩短让位 |
| 输入文字 | 立即隐藏揭示组（120ms），展开面板并显示结果 |
| 点击 disclosure（折叠态） | 展开面板；焦点留在按钮上；揭示组仍按空闲计时出现 |
| 点击 disclosure（展开态） | 收起面板；保留当前输入与选中项，下次展开恢复 |
| 输入文字 | 折叠态下开始输入即自动展开；不打断输入、不抢焦点 |
| 清空输入 | 保持展开，不自动收起（避免输入法上屏时窗口抖动） |
| 点击固定插件圆钮 | 直接进入插件页，不展开面板 |
| 点击设置钮 | 直接进入设置页，不展开面板 |
| 展开态 Esc | 按第 16.6 节分级处理 |
| 插件页返回 | 回到展开态（保留收起前的查询与选中项） |
| 结果变化 | 展开态高度随内容增长，最大 560px；超过后内部滚动，窗口不再长高 |

### 16.5 动效

- 高度：`220ms`，`--cx-ease-emphasized`；只改 `height`，不改 `top`。
- 面板内容：展开时 `opacity 0 → 1` + `translateY(-8px → 0)`，`180ms`，延迟 `40ms`；收起时反向 `140ms`，不延迟。
- 底栏与内容同相位淡入；搜索行始终不动。
- 空闲揭示：延迟 800ms；揭示 240ms；组内圆钮整组同时 `opacity 0 → 1`、`scale 0.86 → 1`、`translateX(-8px → 0)`；搜索胶囊宽度同步 240ms 过渡。
- 揭示组隐藏：120ms，`opacity → 0`、`scale 0.96`，不位移；输入时立即触发。
- `prefers-reduced-motion`：高度即时切换，内容只保留 `120ms` 淡入，不位移。
- 不允许弹跳过冲、不允许背景模糊半径随高度变化。

### 16.6 键盘与 Esc 分级

| 按键 | 折叠态 | 展开态 |
|---|---|---|
| `⌘↓` | 展开 | 展开（无变化） |
| `⌘↑` | 收起（无变化） | 收起 |
| 输入字符 | 自动展开并保留字符 | 正常搜索 |
| `Esc` | 隐藏窗口 | ① 详情面板开 → 关闭详情；② 有输入 → 清空输入；③ 无输入 → 收起面板 |
| `Tab` | 初始：搜索输入 → 胶囊内 disclosure；揭示后：搜索输入 → 胶囊内 disclosure → 固定插件圆钮 → 设置圆钮 | 同折叠态，之后进入结果网格 |

- Esc 从展开态只收起到折叠态，不直接隐藏窗口；再按一次 Esc 才隐藏。
- `⌘↑` / `⌘↓` 在插件页不生效。

### 16.7 Do / Don't

- Do：唤醒瞬间只给一行搜索，空闲 800ms 后再让固定插件圆钮一起浮现；圆钮与设置全部 40px 等大。
- Do：折叠态去掉外层窗口壳，只让搜索胶囊与圆钮浮在壁纸上。
- Do：折叠态与展开态共用同一条顶边，展开像抽屉向下拉出。
- Do：输入即展开，用户不需要先点按钮再打字。
- Do：收起后保留查询与选中项，重新展开时原样恢复。
- Don't：不要为折叠态单独做一个居中的小窗口；它必须与展开态同宽、同顶边。
- Don't：不要在展开 / 收起时移动搜索行左边缘或改变揭示组顺序；胶囊宽度随揭示 / 输入变化是允许的。
- Don't：不要在唤醒瞬间直接显示全部圆钮；圆钮是「空闲揭示」的结果。
- Don't：不要在折叠态再套一层窗口玻璃、描边或窗口投影；那会形成双重黑边。
- Don't：不要在折叠态隐藏胶囊内的展开 disclosure；它是唯一的展开入口。

### 16.8 空闲揭示（Idle Reveal）

**目的**：唤醒时先给一条干净的搜索行；用户没有立刻操作时，再把固定插件圆钮以「浮现」而不是「加载完成」的方式交给用户。节奏对齐系统聚焦搜索的空闲揭示。

#### 时序

| 时刻 | 状态 | 说明 |
|---|---|---|
| t=0（唤醒） | 初始折叠 | 只有搜索胶囊（内含展开 disclosure）；揭示组不可见、不可聚焦 |
| 0–800ms | 等待 | 任意按键 / 点击都会取消本次揭示并重新计时 |
| t=800ms | 开始揭示 | 固定插件圆钮 + 设置圆钮一起出现；搜索胶囊同步缩短 |
| 800–1040ms | 揭示中 | 240ms；圆钮整组同时 `opacity 0→1`、`scale 0.86→1`、`translateX(-8px→0)` |
| 1040ms 之后 | 揭示完成 | 圆钮保持可见，直到用户输入或点击 |
| 输入文字 | 立即隐藏 | 120ms 淡出 + `scale 0.96`；面板展开并显示结果 |
| 清空输入后 800ms | 再次揭示 | 条件与唤醒一致 |

#### 揭示组构成

- 揭示组 = 固定插件圆钮（0–6 个）+ 设置圆钮；全部 40px 等大，不插竖线、不混用 32px 工具钮。
- 默认固定 3 个插件时，揭示后正好是 4 个圆（3 个插件 + 设置），与系统聚焦搜索的四个圆一致。
- 0 个固定插件时，揭示组只出现设置钮；不要出现空圈占位。
- disclosure 不属于揭示组，始终在胶囊内可见；胶囊缩短时它随右端移动，负责展开下方面板。

#### 触发条件

- 查询为空；
- 不在插件页；
- 没有打开的菜单、详情面板或对话框；
- 最近 800ms 内没有 `keydown` 或 `pointerdown`。

鼠标移动、悬停、窗口获得焦点都不重置计时；只有按键与点击算「动作」。

#### 动效

| 项目 | 规范 |
|---|---|
| 揭示时长 | 240ms，`--cx-ease-emphasized` |
| 单钮 | `opacity 0→1`，`scale 0.86→1`，`translateX(-8px)→0` |
| 错峰 | 默认整组同时浮现；需要更活泼时可每钮 20ms 错峰，但不得超过 240ms |
| 搜索胶囊 | 宽度随揭示组宽度同步过渡 240ms；左边缘不动 |
| 揭示组宽度 | 0 → 实际宽度（圆钮 + 设置）；溢出裁切，不换行 |
| 隐藏 | 120ms，`opacity→0`、`scale→0.96`，不位移 |
| 禁止 | 不做逐钮弹跳、不加发光、不加模糊、不改变背景玻璃 |

#### 可访问性

- 隐藏时整组 `visibility: hidden` 且 `pointer-events: none`，不进入 Tab 顺序。
- 揭示后按钮可聚焦，焦点环仍为 2px `--cx-accent`。
- `prefers-reduced-motion`：跳过 240ms 过渡，800ms 后直接显示圆钮；隐藏仍为 120ms 淡出。
- 揭示计时不阻塞输入；用户在 800ms 内开始打字时，绝不先闪一下圆钮再消失。

#### Do / Don't

- Do：先搜索、后圆钮；圆钮是「空闲奖励」，不是启动负担。
- Do：输入时圆钮先退场，再让结果面板展开，避免两套内容抢注意力。
- Don't：不要在唤醒第一帧同时显示搜索与 4 个圆钮。
- Don't：不要因为鼠标划过就取消揭示；只有按键与点击才算动作。
- Don't：不要在揭示过程中把 disclosure 移出胶囊或改成实心按钮。

### 16.9 折叠态无壳（No-Shell）

**目的**：去掉搜索胶囊外面那圈黑色窗口壳，让折叠态像系统聚焦搜索一样直接浮在壁纸上；展开态才出现承载结果的面板。

| 层 | 折叠态 | 展开态 |
|---|---|---|
| 窗口层 | 完全透明：无背景、无描边、无窗口投影、无 backdrop-filter | 玻璃窗口 + 1px 描边 + 系统投影 |
| 搜索胶囊 | 组件级玻璃：`rgba(255,255,255,0.07)` + `blur(24px) saturate(180%)` + 1px `rgba(255,255,255,0.14)` + 胶囊投影 | 平面 `--cx-control` + 1px `--cx-border`，不再带组件投影 |
| 圆钮 / 设置 | 组件级玻璃：`rgba(255,255,255,0.11)` + `blur(16px) saturate(160%)` + 1px `rgba(255,255,255,0.16)` + 圆钮投影 | 平面 `--cx-control` + 1px `--cx-border`，不再带组件投影 |

- 胶囊投影：`0 12px 32px rgba(0,0,0,0.32), 0 2px 6px rgba(0,0,0,0.20)`。
- 圆钮投影：`0 8px 20px rgba(0,0,0,0.24)`。
- 亮色覆盖（白 / 亮壁纸）：胶囊 `rgba(255,255,255,0.66)` + 1px `rgba(0,0,0,0.10)` + `0 10px 26px rgba(0,0,0,0.12), 0 1px 4px rgba(0,0,0,0.06)`；圆钮近乎实白 `rgba(255,255,255,0.90)` + 1px `rgba(0,0,0,0.09)` + `0 1px 2px rgba(0,0,0,0.05)`。亮色圆钮不得沿用宽投影：半透明底会把自身投影透进圆内，8px 间隙里还会连成灰带，白底上尤其脏；定形交给发丝描边。
- 窗口层必须 `overflow: visible`，否则胶囊与圆钮的投影会被窗口矩形裁掉。
- 同一屏内只允许一种表面层级：折叠态是「胶囊 + 圆钮」，展开态是「窗口面板 + 平面控件」；不要叠加。
- 揭示动画的宽度裁切容器要给投影预留内边距（≥12px），避免圆钮阴影在开合过程中被硬切。

#### Do / Don't

- Do：折叠态让壁纸透进来，胶囊与圆钮各自承影。
- Do：展开时窗口面板淡入，胶囊从玻璃底切成平面底，避免双层阴影。
- Don't：不要在折叠态保留窗口玻璃、描边或窗口投影；那会形成用户看到的「双重黑边」。
- Don't：不要在折叠态给胶囊再加一层外框或第二个圆角容器。
- Don't：不要在展开态继续使用组件级投影；窗口投影已经承担浮起。




