# 动效语言

> 读者：改启动台 UI 或插件页的人。令牌定义在 `apps/launcher-ui/src/styles/app.css`（宿主 `--motion-*`）
> 与 `packages/ui/styles/theme.css`（插件侧同名加 `--launcher-` 前缀）；本文是取值与协作规则。

窗口是 `transparent(true)` + `decorations(false)`，视觉上只有 `.shell` 这层圆角面板会被画出来 ——
所以「弹出感」完全可以在 CSS 里做，不需要壳参与绘制。

## 1. 令牌是唯一来源

| 令牌 | 值 | 用途 |
|---|---|---|
| `--motion-press` | 80ms | 按下瞬时反馈（克制下压） |
| `--motion-hover-in` | 100ms | 悬停进入（跟手响应） |
| `--motion-hover-out` | 180ms | 悬停离开（柔和余韵，避免网格闪烁） |
| `--motion-instant` | 140ms | 常规状态切换、选中 |
| `--motion-fast` | 140ms | 离场 |
| `--motion-base` | 240ms | 窗口 / 面板进场 |
| `--motion-slow` | 320ms | 大块内容（骨架） |
| `--motion-ease-enter` | `cubic-bezier(0.22, 1, 0.36, 1)` | 进场：强减速，不过冲 |
| `--motion-ease-exit` | `cubic-bezier(0.4, 0, 1, 1)` | 离场：加速「果断走」 |
| `--motion-ease-move` | `cubic-bezier(0.22, 1, 0.36, 1)` | 位移 / 颜色 |
| `--motion-ease-spring` | `cubic-bezier(0.22, 1, 0.36, 1)` | 旧名，与进场曲线同源，不再过冲 |
| `--motion-ease-pop` | `cubic-bezier(0.22, 1, 0.36, 1)` | 与进场曲线同源；窗口显隐不再使用回弹 |
| `--motion-launch-scale` | `1.04` | 执行「打开应用 / 文件 / 链接」时的启动放大；减弱动态归 1 |

两条硬规矩：

- **离场一定比进场短。** 离场时用户已经在等结果，拖长只会让人觉得卡。
- **悬停进入快于离开，按压快于悬停。** 进入 100ms 跟手、离开 180ms 柔化余韵、按下 80ms 干脆落指。
- **`prefers-reduced-motion` 只重定义令牌**：缩放归 1、位移归 0、指针扫光关闭，微交互归 1ms，进出场时长只压短（120 / 150 / 180ms）、**不归零**。
  保留淡入淡出是刻意的：全压成 1ms 等于把动效整个丢掉，用户看到的是硬跳。组件里不再写第二遍媒体查询。

命名刻意避开 `--ease-*` / `--duration-*`：那是 Tailwind v4 的主题命名空间，同名会被覆盖。

## 2. 窗口显隐：广播 → 回执 → 落地

```
壳 show/hide ──► window/toggled{visible} ──► 内核 emit shell/visibility ──► UI 播动画
                                  ↑
内核自己发起：showWindowAnimated() / hideWindowAnimated()
```

- **裁决权在壳**：`window/toggled` 的方向不变，内核只广播、绝不 toggle。
- **隐藏等 UI 回执**：内核先 `emit('shell/visibility', {visible:false})` 让 UI 播 140ms 淡出 + 缩放，
  等 UI 回执「离场最后一帧画出来了」（`POST /api/window/hidden`）才去敲壳；`HIDE_FALLBACK_MS`(500ms) 只兜底回执不来。
  固定延时落地会把半透明的一帧留成「最后一帧」，下次唤出先亮它（观感：闪一下，像打开了两次）。
- **显示晚一点广播**：壳 `show()` 返回 ≠ 已上屏 + WebView 恢复绘制，CSS 时间线却不会等。
  内核推迟 `SHOW_ANIMATION_MS`(80ms) 再广播（带令牌：排队期间又被隐藏就作废）；隐藏仍立刻广播。
- **壳自己发起的隐藏只报告意图**（热键 toggle / 托盘 / `⌘W`）：走 `window::toggle()` → `notify_toggled(false)`
  + 800ms 兜底（防内核失联），真正的 `hide()` 由内核在回执后发起。离场途中再按一次 = 取消隐藏
  （用「计划落地时间戳」当令牌）。
- **迟到的回执不能把窗口偷走**：`cancelPendingHide()` 换令牌，回执 / 兜底到点发现令牌变了就退出。
  内核自己 `showWindowAnimated()` 与壳报 `window/toggled{visible:true}` 两处都要调用。
- **重复调用搭同一班车**：一次 `ctx.hostUi.hide` 会从内核与 UI 两条路走回来，只落地一次。
- 同一高度重复请求、`prefers-reduced-motion`、幅度 > 280px 时，`windowMotion.ts` 直接落位不缓动。
- **谁改了跨进程共享状态，谁就必须回报**：托盘「唤出启动台」、单实例二次启动、`CloseRequested`（`⌘W`）
  都必须通知内核 —— 漏报会让 UI 停在透明态或下次唤出没有入场动画。

## 3. UI 侧实现规则

- **启动交棒单独一档**：执行 `open` 类结果成功后，UI 标记本次隐藏是「交棒」——隐藏广播到达时挂
  `.shell.is-launching`（`opacity 0` + `scale(1.04)`，`--motion-base` 溶解），与普通收起（`0.96` + `-8px`，
  `--motion-fast`）方向相反。标记在隐藏广播到达时消费，1.5s 兜底撤销；`Esc` 取消时直接作废，不算交棒。
- **两个稳定态之间做 `transition`，不用 keyframes 重放**：隐藏态是静止态
  （`opacity: 0` + `scale(0.96) translateY(-8px)`，进场 220ms 强减速落位，离场 140ms 沿同一段收回）。
  不再使用带回弹的曲线：聚焦搜索的弹出是落到位，不是弹一下。keyframes 需要「移除类 → 强制重排 → 加回类」，
  且窗口被提前隐藏时 WebView 暂停渲染，动画可能永远卡在半透明。
- **显示要等页面真的在画**：统一走 `setWindowVisible()` —— 隐藏立即做；显示先等 `visibilitychange`
  （400ms 兜底）、再等 `waitForPaint()`（页面可见后两帧；120ms 上限 + setTimeout 保险），然后才摘掉隐藏态。
  白屏比没有动画严重得多。
- 所有 Vue `<Transition>` 显式传 `:duration`，收尾走定时器而不是 `transitionend`。
- 窗口高度逐帧 `setHeight` 由**临界阻尼弹簧（ζ = 1.0，零过冲、解析解帧率无关）**驱动，中途目标变更保留当前位置与速度自然转向，顺序发送、不并发 —— 并发会让到达顺序不确定，窗口来回抖。
- 指针实时反馈遵守克制上限：搜索胶囊支持中性边缘扫光；折叠态快捷圆钮组支持原位余弦波浪（最大 `1.08` 缩放 + `2px` 轻上浮，不做大幅横移以贴合 macOS 原生圆形玻璃）；结果网格仅图标本体微放大 `1.05` + `1.5px` 轻抬（文字静止）。减弱动态下上述缩放、位移与扫光全部归零。
- 嵌套圆角遵守同心关系 `r_内 = max(r_外 - 边距, 4)`；隐藏滚动条的结果网格在内容溢出侧加 16px 动态 `mask-image` 渐隐提示。
- 任何新的隐藏入口都必须走 `hideWindowAnimated()`（内核侧）或 `window::toggle()`（壳侧），否则回执链路会断。

## 4. 窗口材质：原生液态玻璃与跨平台降级

> 启动台采用 **双端原生液态玻璃（Liquid Glass）优先、全平台优雅降级** 策略：
> - **macOS 26+**：壳层通过 `window.setSurface` 在透明 `WKWebView` 下方挂载原生 `NSGlassEffectContainerView` 与 `NSGlassEffectView`（折叠态为搜索胶囊与每个快捷圆钮分别提供独立玻璃体，展开态合并为 24px 连续曲率圆角大面板），同步设置 `contentView.layer` 连续曲率裁剪与 `NSWindow` 圆角掩码并在窗口缩放时刷新系统投影（杜绝底部两角露出矩形投影边角），实时折射并柔和模糊桌面壁纸与背后窗口，并随 Chassis 主题同步 `NSAppearance`。
> - **macOS 11–15**：运行时未检测到 `NSGlassEffectView` 时，自动回落为原生 `NSVisualEffectView`（`BehindWindow` 原生毛玻璃）。
> - **Windows 10/11**：壳层通过 `window.setSurface` 在 `WRY_WEBVIEW` 子窗口下方绑定 DirectComposition 视觉层（`topmost=false`）与预乘 Alpha 的 D3D11 合成交换链，利用 DXGI Desktop Duplication 捕获背后桌面并通过 HLSL 连续曲率着色器实时渲染多区域（折叠态胶囊 + 圆钮 / 展开态 24px 圆角面板）边缘折射与柔焦毛玻璃，窗口隐藏时立即暂停采集；返回 `mode: "liquid-glass"`，前端零改动复用同一套原生玻璃样式。若环境不支持 Desktop Duplication（如远程桌面或受限显卡），自动返回 `supported: false` 无缝回落 CSS。
> - **不支持环境 / 浏览器开发态**：`window.setSurface` 返回 `supported: false`，UI 自动启用多层 CSS 玻璃高光与中性表面降级，确保跨平台可用且文字对比度 ≥ 4.5:1。
> - 插件页内容区仍保持中性实心面板 + 1px 发丝边，避免繁杂信息在玻璃上可读性下降。

### 4.1 三层结构

| 层 | 绘制内容 | 落点 |
|---|---|---|
| **底色** | 高不透明度的中性面 + 轻模糊 | `.shell` 背景 + `.shell::before`（宿主）/ `.launcher-glass`（插件页） |
| **边线** | 1px 发丝线，没有内高光与内阴影 | `.shell::after`（宿主）/ 面板类的 `border` |
| **内容** | 文本、网格、输入框、浮层 | 普通子树，永远在边线层之上 |

**硬约束（都是实测坑，别改回去）：**

- **不能把 `backdrop-filter` 直接加到 `.shell`**：模糊层先按矩形绘制、再事后裁剪，圆角外会漏出一圈模糊像素；
  而窗口系统阴影按内容 alpha 轮廓生成，角落一旦有像素，阴影就退化成矩形（底部两角出现直角灰边）。
- **不能给 `.shell` 加 `box-shadow`**：阴影全在窗口裁切区外，一个像素都看不见，却会让 WebKit 把元素推进
  「带外阴影的合成层」路径 —— 贴住窗口底边的两个圆角被画成直角。
- 玻璃层只能放在**伪元素 / 内部绝对定位层**里，并用 `border-radius` + `clip-path: inset(0 round var(--radius-shell))`
  双重裁剪；负 `z-index` 让它们位于内容之下、`.shell` 背景之上（`.shell` 需要 `isolation: isolate`）。
- 不做边缘折射（原 `feTurbulence` + `feDisplacementMap` 方案已移除）：它只在低透明度下有意义，
  中性表面里只会变成一圈噪点。
- 不引入彩色光斑 / 渐变球 / 彩色阴影：工具类界面保持中性色，强调色只出现在选中态与焦点环。

### 4.2 材质令牌

宿主在 `apps/launcher-ui/src/styles/app.css`、插件侧在 `theme.css`（前缀 `--launcher-`）各有一份，**取值成对**：

| 令牌 | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `--glass-tint` | `rgba(247,247,249,.95)` | `rgba(20,20,21,.95)` | 窗口底色 |
| `--glass-panel` | `rgba(255,255,255,.98)` | `rgba(25,25,27,.98)` | 抬升面（菜单、详情、卡片） |
| `--glass-panel-strong` | `#ffffff` | `#1c1c1e` | 浮层（对话框、右键菜单） |
| `--glass-sunken` | `rgba(15,23,42,.04)` | `rgba(255,255,255,.04)` | 下沉面（输入框、凹槽） |
| `--glass-hi` | `transparent` | `transparent` | 保留槽位：内高光已不使用 |
| `--glass-lo` | `rgba(15,23,42,.10)` | `rgba(0,0,0,.40)` | 下沉面的内阴影 |
| `--glass-rim` | `rgba(15,23,42,.08)` | `rgba(255,255,255,.08)` | 1px 边线 |
| `--glass-edge` | `rgba(15,23,42,.08)` | `rgba(255,255,255,.08)` | 外发丝线（语义色 `--border` 的来源） |
| `--glass-blur` | `20px` | 同值 | 背景模糊半径 |
| `--elev-1/2/3` | 中性软阴影 | 中性深阴影 | 层内浮起（**不含** `.shell` 自身） |

圆角、字阶、间距同样收敛成令牌（`--radius-shell` 18px、`--radius-md` 12px、`--radius-lg` 16px、
`--text-hero` 19px / `--text-body` 13px / `--text-caption` 11.5px、`--space-4` 8px 等），
组件里不再写裸数值；插件侧镜像加 `--launcher-` 前缀。间距一律落 4px 网格，字重只用 400 / 500 / 600。

### 4.3 明暗与对比度

- 明暗两版必须**成对**给出（插件侧沿用 `--launcher-if-light` / `--launcher-if-dark` 单行写法）。
- 正文与背景的对比度不得低于 4.5:1：表面接近实色，文本对比度按实色计算，不再依赖浮层提亮。
- 焦点环统一 `0 0 0 2px color-mix(in srgb, var(--accent) 20%, transparent)`，深浅主题都可见。

### 4.4 动效与材质的关系

材质不改变 §1 的时长档位。面板进出场沿用 `--motion-*` / `--motion-ease-*`，
全局只有一条减速曲线（`cubic-bezier(0.22, 1, 0.36, 1)`），窗口也不过冲。
`prefers-reduced-motion` 仍然只重定义令牌（缩放归 1、弹出曲线归 linear）。

窗口在原生表面模式（`data-native-surface="liquid-glass" | "vibrancy"`）下，由壳层原生视图承接桌面模糊与折射，
WebView 侧仅在 `.shell::after` 铺一层轻平衡色罩（保证文字可读性，同时保留通透玻璃感）。
在无原生表面的平台（Windows / 浏览器开发态），窗口填色退回高不透明度的 `--cx-window`（亮色 0.97 / 暗色 0.96）画在 `.shell::after`，
`blur(40px) saturate(180%)` 单独画在 `.shell::before`（两层分开，避免 Chromium 混合异常）。
macOS 的系统投影仍由壳负责；Windows 透明无边框窗口不开系统阴影（会描 1px 白边），面板靠发丝边与组件投影定形。

### 4.5 文字三档与强调色

浅色主题下「次要文字」曾经低到 2.5:1 —— 页脚快捷键、行内时间、说明文字全在这一档，读不动。
现在分工写死，**改色之前先认领角色**：

| 令牌 | 用途 | 浅色对比度 |
|---|---|---|
| `--launcher-fg` | 正文、数字、标题 | 16:1 |
| `--launcher-muted` | **要读的次要信息**：页脚提示、元信息、说明段 | 4.5:1 |
| `--launcher-faint` | **只做装饰**：图标、占位符、分隔符 | 3.6:1 |

- 判断标准是「不读会不会影响操作」。页脚那排「Enter 添加」属于要读的，用 `muted`。
- 强调色分两个令牌：色块（按钮底、选中底、焦点环）用 `--launcher-accent`，
  **当文字用一律 `--launcher-accent-ink`**（`text-accentink`）。主题色由用户随 URL 下发，
  浅色底上一支明黄当字只有 1.4:1；`packages/ui/lib/theme.ts` 会按当前底色把它压到 ≥ 4.5:1。

### 4.6 字阶与页面骨架

- 允许的字号只有六档：**11 / 11.5 / 12.5 / 13 / 14 / 19**（对应 `micro / caption / ui / body / title / hero`，同屏正文 ≤3 档，详见 [`design.md`](design.md)）。12 与 13.5 已并入 12.5 与 13，别再新增。
- 插件页的顶栏、页脚、空状态、分栏标签都用 `@launcher/ui` 的组件，不手抄：

| 件 | 落点 | 几何 |
|---|---|---|
| 顶栏 | `PageHeader.vue` | `min-h-10`、`px-3`、底部发丝线 |
| 页脚 | `PageFooter.vue` | `py-1.5`、`px-3`、11.5px `muted` |
| 空状态 | `EmptyState.vue` | 图标 24 / 标题 12.5 `muted` / 可选 hint 与主按钮 |
| 分栏标签 | `.launcher-tabbar` + `.launcher-tab` + `.launcher-tab-n` | 行高 36、项高 26、选中一层浅表面 |
| 主从三栏 | 自建（先例 `plugins/keepass`） | 树 152 / 176 · 表 `flex-1` · 详情 264 / 336；每栏各自滚动，栏间发丝线 |

顶栏高度此前在 40 / 44 / 48 / 54 之间各写各的，换页时标题栏会上下跳 —— 现在只有 40 一种。

### 4.7 组件类必须放在 `components` 层

Tailwind v4 的 utilities 在 `utilities` 层，而**未分层的 CSS 优先级高于任何 `@layer`**。
`theme.css` 里的 `.launcher-*` 若不分层，`.launcher-input { width: 100%; padding: 8px 11px }`
会盖掉模板上的 `w-[132px]`、`pl-7`：搜索框的放大镜压在占位文字上，需要定宽的行内输入被拉成整行
（todo 的新增行因此把「添加」按钮挤出视口）。所以这些类统一写在 `@layer components { … }` 里；
插件自己 `app.css` 中不分层的覆盖仍然赢过 utilities。

## 5. 明确不采用

- **壳侧加 `set_opacity` / NSWindow 动画**：壳保持零业务，CSS 已能画，多一条跨进程通道只增加同步负担。
- **UI hold 住 hide（先演再让内核隐藏）**：裁决权会分裂到两个进程。**回执不是裁决** —— UI 只说「演完了」，落地仍由内核决定。
- **隐藏保持瞬时**（Raycast 的做法）：与「弹入」不对称，观感是「唤出很顺、关闭很生硬」。
- **结果格子逐条错峰进场**：搜索 80ms 防抖 + 每次按键都换内容，错峰会和下一次按键的动画叠在一起。
- **`@starting-style` / `allow-discrete`**：解决的是 `display` 过渡，管不了组件真正被卸载的场景。
