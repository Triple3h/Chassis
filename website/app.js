const REPO = 'Triple3h/Chassis'
const FALLBACK_VERSION = 'v0.1.25'
const RELEASES_PAGE = `https://github.com/${REPO}/releases`
const RELEASES_LIST_API = `https://api.github.com/repos/${REPO}/releases?per_page=15`
let cachedReleaseInfo = null

function svg(body) {
  return `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`
}

const ICONS = {
  'app-launcher': svg('<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>'),
  'file-search': svg('<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><circle cx="11.5" cy="14.5" r="2.5"/><path d="m13.5 16.5 2 2"/>'),
  'web-open': svg('<circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8"/><path d="M12 3a13.5 13.5 0 0 1 0 18M12 3a13.5 13.5 0 0 0 0 18"/>'),
  translate: svg('<path d="m5 8 6 6M4 14l6-6 2-3M2 5h12M7 2h1"/><path d="m22 22-5-10-5 10M14 18h6"/>'),
  'calc-pad': svg('<rect x="4" y="2" width="16" height="20" rx="2.5"/><line x1="8" y1="6" x2="16" y2="6"/><line x1="8" y1="11" x2="10" y2="11"/><line x1="14" y1="11" x2="16" y2="11"/><line x1="8" y1="15" x2="10" y2="15"/><line x1="14" y1="15" x2="16" y2="15"/><line x1="8" y1="19" x2="16" y2="19"/>'),
  totp: svg('<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4l2.5 1.5"/>'),
  keepass: svg('<circle cx="7.5" cy="15.5" r="4.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>'),
  'host-manager': svg('<rect x="2" y="3" width="20" height="7" rx="2"/><rect x="2" y="14" width="20" height="7" rx="2"/><circle cx="6" cy="6.5" r=".7" fill="currentColor"/><circle cx="6" cy="17.5" r=".7" fill="currentColor"/>'),
  'process-manager': svg('<polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/>'),
  'json-tools': svg('<path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1"/><path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1"/>'),
  'text-diff': svg('<rect x="3" y="4" width="7" height="16" rx="1.5"/><rect x="14" y="4" width="7" height="16" rx="1.5"/><path d="M5.5 9h2M5.5 13h2M16.5 9h2M16.5 13h2"/>'),
  'base64-tools': svg('<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/><line x1="13" y1="4" x2="11" y2="20"/>'),
  'markdown-notes': svg('<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="13" y2="17"/>'),
  snips: svg('<rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>'),
  todo: svg('<path d="M9 11l3 3L22 4"/><path d="M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11"/>'),
  'screen-recorder': svg('<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.5" fill="currentColor"/>'),
  'clipboard-history': svg('<path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M8 12h8M8 16h5"/>'),
  'internal-settings': svg('<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.77 1 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>'),
  'internal-store': svg('<path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/>'),
}

const I18N = {
  zh: {
    'nav.features': '特性',
    'nav.plugins': '插件生态',
    'nav.architecture': '架构与安全',
    'nav.download': '下载',
    'hero.badge': 'macOS 11+ · Windows 10+ · 运行时零 Node · MIT 开源',
    'hero.title': '极简底座，插件即一切',
    'hero.subtitle':
      '全局热键秒级唤出，输入即搜。壳、内核与逻辑层插件全部由 Rust 原生编译，出厂即带 19 个可禁用可卸载的独立插件；内核零具体能力，权限装配期裁剪，数据全落本机。',
    'hero.downloadCta': '下载最新版',
    'hero.githubCta': '浏览源码仓库',
    'hero.hotkeyLabel': '默认唤出热键',
    'showcase.tabInteractive': '交互式启动台',
    'showcase.tabCollapsed': '折叠单行唤出态',
    'showcase.tabScreenshots': '实机插件界面',
    'demo.placeholder': '输入应用名、拼音首字母、算式（如 24 * 60）或插件关键词…',
    'demo.tryLabel': '体验输入：',
    'demo.hintNav': '导航',
    'demo.hintRun': '打开',
    'demo.hintMenu': '动作',
    'demo.hintEsc': '收起',
    'collapsed.prompt': '搜索应用、文件、网址或输入算式…',
    'collapsed.r1': '翻译',
    'collapsed.r2': '计算',
    'collapsed.r3': '验证码',
    'collapsed.r4': 'JSON',
    'collapsed.r5': '录屏',
    'collapsed.caption':
      '每次唤出默认保持极简折叠态居中于鼠标所在屏，不遮挡桌面视线；空闲 320ms 轻柔揭示常用快捷圆钮，输入即无缝展开。',
    'metrics.m1': '运行时零 Node 依赖，全 Rust 原生链路',
    'metrics.u2': '款',
    'metrics.m2': '出厂预装独立插件，全部可禁用 / 卸载',
    'metrics.u3': '层',
    'metrics.m3': '壳 · 内核 · UI · 沙箱彻底解耦隔离',
    'metrics.u4': '通道',
    'metrics.m4': '应用 / 内核 / 插件独立校验热更新',
    'features.kicker': '核心理念与工程质感',
    'features.title': '快在响应，克制在边界',
    'features.desc':
      '不只是把桌面搜索框做漂亮——Chassis 从进程拓扑到权限模型都在为「轻量、可审计、可扩展」服务。',
    'features.p1Title': '底座零能力，权限在装配期直接裁剪',
    'features.p1Desc':
      'Rust 内核只负责插件运行时、总线调度与跨进程审计。插件未在清单声明的 capability 在装配期直接被裁剪——在沙箱里表现为「方法不存在」，而非运行时才报错拦截。',
    'sim.mounted': '已挂载 · 仅限 dataPath',
    'sim.audited': '已挂载 · 过审计入口',
    'sim.stripped': '未声明 · 装配期已裁剪',
    'features.p3Title': '纯正 Rust 原生编译',
    'features.p3Desc':
      'Tauri 2 壳、Rust 内核与所有逻辑层子进程均编译为独立原生可执行文件，Windows 静态链接 CRT，彻底告别常驻 Node 进程。',
    'features.h1Title': '全拼模糊与自动选区带入',
    'features.h1Desc':
      '支持全拼、首字母与多音字直搜，并支持算式直出与 Calc Pad 续算；唤出时自动捕获前台选中文本，翻译与编解码一步直达。',
    'features.h3Title': '全键盘网格与独立原生窗口',
    'features.h3Desc':
      '7 列图标网格跨分区方向导航，⌘K 动作菜单、⌘I 二级详情与 Esc 分步退出；任意插件页可拆出为独立原生窗口并记住尺寸。',
    'features.h4Title': '应用 · 内核 · 插件三通道独立热更新',
    'features.h4Desc':
      '改一行插件不必重装整包。应用、内核与 19 个插件各自独立版本演进，优先读取 npmmirror ed25519 签名索引并自动回落 GitHub 直链，sha256 校验、失败自动回滚。',
    'plugins.kicker': '出厂预装 · 全部可禁用 / 卸载',
    'plugins.title': '19 个开箱即用的出厂插件',
    'plugins.desc':
      '出厂自带不等于硬编码进内核。除管理面插件外，每一个都与第三方插件走同一套清单与沙箱规范，按需留用。',
    'arch.kicker': '四层隔离拓扑',
    'arch.title': '把系统原语、内核调度与插件彻底拆开',
    'arch.sdkTitle': '想自己写一个插件？',
    'arch.sdkDesc':
      '仓库自带 pnpm create:plugin 脚手架、@launcher/api 前端 SDK、@launcher/ui 组件库与 Rust launcher-plugin-sdk，还有 pnpm spec-check 静态规范守卫。',
    'arch.devGuide': '插件开发手册',
    'arch.specDoc': '插件规范契约',
    'dl.kicker': '原生构建 · 开箱即用',
    'dl.title': '下载 Chassis',
    'dl.metaLoading': '正在从 GitHub Releases 获取最新版本信息…',
    'dl.macReq': 'macOS 11+ · Apple Silicon (arm64)',
    'dl.macDesc': '原生 Tauri 2 + Rust 构建。解压后将 Chassis.app 拖入「应用程序」即可使用；后续支持内置三通道自更新。',
    'dl.macBtn': '下载 macOS 版',
    'dl.winReq': 'Windows 10 / 11 · x64 安装版 / 绿色版',
    'dl.winDesc': '安装版运行即可，已装旧版本会自动覆盖更新、数据保留；绿色版解压即用（覆盖旧版请先退出并整体替换 resources）。静态链接 CRT，零运行时依赖（Windows 10 若缺 WebView2 启动时会自动引导安装）。',
    'dl.winBtn': '下载安装版（.exe）',
    'dl.winZipBtn': '下载绿色版（.zip）',
    'dl.guideTitle': '首次运行与系统权限提示',
    'dl.allReleases': '查看全部历史版本 →',
    'dl.macGuideTitle': 'macOS 未公证隔离提示',
    'dl.macGuideDesc':
      '当前 Release 产物未做 Apple 公证，首次打开请右键点击 Chassis.app → 打开，或在终端执行以下命令移除隔离属性：',
    'dl.macPermNote':
      '辅助功能（读取选中文本）与屏幕录制（TOTP 扫码 / 录屏）仅在用到对应功能时按需授权；host-manager 支持在顶栏一键开启免授权写入。',
    'dl.winGuideTitle': 'Windows SmartScreen 与源码构建',
    'dl.winGuideDesc':
      '绿色版未附带商业代码签名证书，首次运行若出现 Windows SmartScreen 拦截，点击「更多信息 → 仍要运行」即可放行。',
    'dl.winPermNote': '也欢迎从源码本地打包（需 Rust stable、Node.js ≥ 22、pnpm 10），详见仓库 README 与 permissions 文档。',
    'common.copy': '复制',
    'footer.note': '跨平台插件化启动台 · 数据全落本机 · Hosted on GitHub Pages',
    'footer.permissions': '权限说明',
  },
  en: {
    'nav.features': 'Features',
    'nav.plugins': 'Plugins',
    'nav.architecture': 'Architecture',
    'nav.download': 'Download',
    'hero.badge': 'macOS 11+ · Windows 10+ · Zero-Node Runtime · MIT',
    'hero.title': 'Minimal Chassis. Everything is a Plugin.',
    'hero.subtitle':
      'Summon with a global hotkey and search instantly. Shell, kernel, and logic plugins compile to native Rust binaries. Ships with 19 modular plugins, capability-based permission trimming, and local-only storage.',
    'hero.downloadCta': 'Download Latest',
    'hero.githubCta': 'View on GitHub',
    'hero.hotkeyLabel': 'Default Hotkey',
    'showcase.tabInteractive': 'Interactive Launcher',
    'showcase.tabCollapsed': 'Collapsed Pill State',
    'showcase.tabScreenshots': 'Real Plugin UI',
    'demo.placeholder': 'Search apps, pinyin initials, math (e.g. 24 * 60) or plugins…',
    'demo.tryLabel': 'Try:',
    'demo.hintNav': 'Navigate',
    'demo.hintRun': 'Open',
    'demo.hintMenu': 'Actions',
    'demo.hintEsc': 'Dismiss',
    'collapsed.prompt': 'Search apps, files, URLs, or type math…',
    'collapsed.r1': 'Translate',
    'collapsed.r2': 'Calc',
    'collapsed.r3': 'TOTP',
    'collapsed.r4': 'JSON',
    'collapsed.r5': 'Record',
    'collapsed.caption':
      'Summons as a minimal single-line pill centered on your active display; reveals quick orbs after 320ms idle and expands smoothly as you type.',
    'metrics.m1': 'Zero Node runtime dependency — pure native Rust pipeline',
    'metrics.u2': 'Plugins',
    'metrics.m2': 'Pre-installed modular plugins, disable or uninstall anytime',
    'metrics.u3': 'Layers',
    'metrics.m3': 'Shell, kernel, UI & plugin sandboxes cleanly isolated',
    'metrics.u4': 'Channels',
    'metrics.m4': 'Independent verified hot-updates for app, kernel & plugins',
    'features.kicker': 'Philosophy & Engineering',
    'features.title': 'Fast Response, Strict Boundaries',
    'features.desc':
      'More than a Spotlight clone—Chassis isolates system primitives, kernel orchestration, and plugin sandboxes for auditability and speed.',
    'features.p1Title': 'Zero-Capability Kernel & Assembly-Time Trimming',
    'features.p1Desc':
      'The Rust kernel handles plugin lifecycle, service bus, and cross-process audit only. Undeclared capabilities are stripped at assembly time—they simply do not exist inside the sandbox.',
    'sim.mounted': 'Mounted · dataPath only',
    'sim.audited': 'Mounted · Audited',
    'sim.stripped': 'Undeclared · Stripped',
    'features.p3Title': 'Pure Native Rust Compilation',
    'features.p3Desc':
      'Tauri 2 shell, Rust kernel, and logic subprocesses compile to standalone native binaries (statically linked CRT on Windows)—zero background Node process.',
    'features.h1Title': 'Pinyin Fuzzy Search & Selection Capture',
    'features.h1Desc':
      'Instant matching across full pinyin, initials, and inline math; automatically captures foreground selected text on summon for one-step translation or encoding.',
    'features.h3Title': 'Keyboard-First Grid & Detached Windows',
    'features.h3Desc':
      '7-column icon grid navigation, ⌘K action menus, ⌘I detail drawers, multi-step Esc dismissal, and detachable native plugin windows with persisted sizes.',
    'features.h4Title': '3-Channel Verified Hot Updates',
    'features.h4Desc':
      'App, kernel, and individual plugins evolve independently with ed25519 signed index checks, sha256 verification, and automatic rollback.',
    'plugins.kicker': 'Pre-installed · Disable or Uninstall Anytime',
    'plugins.title': '19 Built-in Plugins Ready Out of the Box',
    'plugins.desc':
      'Pre-installed does not mean hardcoded. Except internal admin surfaces, every plugin follows the exact same manifest and sandbox spec.',
    'arch.kicker': '4-Layer Isolation Topology',
    'arch.title': 'Clean Separation Across Shell, Kernel, UI & Plugins',
    'arch.sdkTitle': 'Build Your Own Plugin',
    'arch.sdkDesc':
      'Includes pnpm create:plugin scaffold, @launcher/api, @launcher/ui components, Rust launcher-plugin-sdk, and pnpm spec-check validation.',
    'arch.devGuide': 'Plugin Dev Guide',
    'arch.specDoc': 'Plugin Spec',
    'dl.kicker': 'Native Builds · Ready to Run',
    'dl.title': 'Download Chassis',
    'dl.metaLoading': 'Fetching latest release metadata from GitHub Releases…',
    'dl.macReq': 'macOS 11+ · Apple Silicon (arm64)',
    'dl.macDesc': 'Native Tauri 2 + Rust build. Unzip and drag Chassis.app into Applications; supports 3-channel self-updates.',
    'dl.macBtn': 'Download for macOS',
    'dl.winReq': 'Windows 10 / 11 · x64 Installer / Portable',
    'dl.winDesc': 'Run the installer to upgrade an existing install in place (user data kept), or unzip the portable build (quit the app and replace the whole folder incl. resources to upgrade). Statically linked CRT, zero runtime dependencies.',
    'dl.winBtn': 'Download installer (.exe)',
    'dl.winZipBtn': 'Download portable (.zip)',
    'dl.guideTitle': 'First Run & System Permissions',
    'dl.allReleases': 'View all releases →',
    'dl.macGuideTitle': 'macOS Gatekeeper Quarantine',
    'dl.macGuideDesc':
      'Release builds are not Apple-notarized yet. On first launch, Right-Click Chassis.app → Open, or clear quarantine in Terminal:',
    'dl.macPermNote':
      'Accessibility (selected text) and Screen Recording (TOTP QR / recorder) are requested only when used; host-manager offers one-click ACL write.',
    'dl.winGuideTitle': 'Windows SmartScreen & Build from Source',
    'dl.winGuideDesc':
      'Portable builds are unsigned. If SmartScreen appears on first launch, choose "More info → Run anyway".',
    'dl.winPermNote': 'You can also build locally from source with Rust stable, Node.js ≥ 22, and pnpm 10.',
    'common.copy': 'Copy',
    'footer.note': 'Cross-platform plugin launcher · Local-first data · Hosted on GitHub Pages',
    'footer.permissions': 'Permissions',
  },
}

const ARCH_LAYERS = [
  {
    id: 'shell',
    tag: 'apps/shell',
    titleZh: '壳（Rust / Tauri 2）',
    titleEn: 'Shell (Rust / Tauri 2)',
    subZh: '系统原语层 · 全局热键 · 多屏居中 · 托盘',
    subEn: 'System primitives · Hotkeys · Multi-display window',
    summaryZh: '只负责与操作系统交互的最小原语集，不理解业务逻辑，也不直接接触插件清单。',
    summaryEn: 'Minimal OS primitive layer with zero business logic and zero direct plugin awareness.',
    bulletsZh: [
      '全局热键监听（macOS ⌥Space / Windows Ctrl+Shift+Space）并居中于鼠标所在屏',
      '单实例保护、系统托盘菜单与自更新目录替换（macOS .app / Windows swap.ps1）',
      '原生剪贴板读写、选区捕获（AX / UIA）、区域截图与 LaunchServices 打开',
    ],
    bulletsEn: [
      'Global hotkey registration & active-display centered positioning',
      'Single-instance lock, system tray, and atomic shell self-update replacement',
      'Native clipboard, foreground selection (AX / UIA), screen capture & OS open',
    ],
    chips: ['Tauri 2', 'Rust', 'macOS TCC', 'Windows UIA'],
  },
  {
    id: 'kernel',
    tag: 'apps/kernel',
    titleZh: '内核（Rust · launcher-kernel）',
    titleEn: 'Kernel (Rust · launcher-kernel)',
    subZh: '零能力调度 · 服务总线 · 审计入口',
    subEn: 'Zero-capability orchestration · Bus · Audit',
    summaryZh: '独立可执行文件，通过 stdio JSON-RPC 2.0 与壳通信，代码内严禁出现具体应用或文件能力词。',
    summaryEn: 'Standalone Rust binary speaking JSON-RPC 2.0 over stdio; contains zero concrete capabilities.',
    bulletsZh: [
      '装配期按清单 capabilities 裁剪能力，未声明能力在插件侧表现为方法不存在',
      '聚合贡献型插件搜索结果，维护拼音索引、已固定重排与最近使用历史',
      'stdout 独占 JSON-RPC 2.0 协议，全部跨进程调用经过统一审计入口，日志走 stderr',
    ],
    bulletsEn: [
      'Strips undeclared plugin capabilities at assembly time before exposure',
      'Aggregates contributor search results, pins, and recent usage history',
      'Exclusive JSON-RPC 2.0 on stdout with unified cross-process audit logging',
    ],
    chips: ['JSON-RPC 2.0', 'Capability Trim', 'Audit Log', 'Hot-Swap'],
  },
  {
    id: 'ui',
    tag: 'apps/launcher-ui',
    titleZh: '启动台 UI（Vue 3 + --cx-* 令牌）',
    titleEn: 'Launcher UI (Vue 3 + --cx-* Tokens)',
    subZh: '7 列图标网格 · 全键盘导航 · 独立插件窗口',
    subEn: '7-col icon grid · Keyboard nav · Detached windows',
    summaryZh: '严格遵循单层窗口玻璃与实心内容表面规范，通过静态 design:check 零违规校验。',
    summaryEn: 'Follows single-layer window glass and solid panel tokens enforced by design:check.',
    bulletsZh: [
      '折叠单行唤出、空闲 320ms 揭示快捷圆钮、失焦或 Esc 分步退出',
      '超过 200 条结果自动启用虚拟滚动，支持 ⌘K 动作菜单与 ⌘I 二级详情面板',
      '支持将插件页拆出为独立原生窗口并记住用户显式调整的窗口尺寸',
    ],
    bulletsEn: [
      'Collapsed pill summon, 320ms idle orb reveal, and multi-step Esc dismiss',
      'Virtual scrolling (>200 items), ⌘K action menus, and ⌘I detail drawers',
      'Detach any plugin view into a persistent native window with saved bounds',
    ],
    chips: ['Vue 3', '--cx-* Tokens', 'design:check 0', 'Virtual List'],
  },
  {
    id: 'plugins',
    tag: 'plugins/*',
    titleZh: '插件沙箱（iframe + Rust 子进程）',
    titleEn: 'Plugin Sandbox (iframe + Rust Subprocess)',
    subZh: '独立 origin · 独立可执行逻辑层 · dataPath 隔离',
    subEn: 'Isolated origin · Rust binaries · dataPath sandbox',
    summaryZh: '每个插件视图跑在本地独立端口（独立 origin），逻辑层脚本全部编译为独立 Rust 二进制。',
    summaryEn: 'Each plugin view gets an isolated local port origin; script logic runs as standalone Rust binaries.',
    bulletsZh: [
      'apiVersion 2：no-view / script 命令名与 dist/<name> 可执行文件逐字一致',
      '只允许写入宿主注入的 dataPath（<dataRoot>/plugins/<id>/），安装目录严格只读',
      '19 个出厂插件与第三方插件共享同一套规范契约与 pnpm spec-check 自检',
    ],
    bulletsEn: [
      'apiVersion 2: script commands map 1:1 to standalone Rust binaries in dist/',
      'Writable storage strictly scoped to injected dataPath; install dir is read-only',
      'All 19 built-in plugins obey the exact same spec-check contract as third-party ones',
    ],
    chips: ['Isolated Origin', 'apiVersion 2', 'dataPath Only', 'spec-check'],
  },
]

const PLUGINS = [
  {
    id: 'app-launcher',
    nameZh: '应用启动',
    nameEn: 'App Launcher',
    cat: 'launch',
    descZh: '扫描本地应用，支持中文全拼、首字母与多音字即时匹配启动。',
    descEn: 'Index installed apps with full pinyin, initialism, and fuzzy matching.',
    tags: ['Rust', 'esbuild', 'contrib'],
  },
  {
    id: 'file-search',
    nameZh: '文件搜索',
    nameEn: 'File Search',
    cat: 'launch',
    descZh: '快速检索本机文件（macOS Spotlight / Windows Everything IPC 与索引）。',
    descEn: 'Fast local file lookup via Spotlight on macOS and Everything / index on Windows.',
    tags: ['Rust', 'esbuild', 'contrib'],
  },
  {
    id: 'web-open',
    nameZh: '网址直达',
    nameEn: 'Web Open',
    cat: 'launch',
    descZh: '输入网址或自定义快捷搜索模板，直接用系统浏览器打开。',
    descEn: 'Open URLs and custom search templates directly in your default browser.',
    tags: ['Rust', 'esbuild', 'contrib'],
  },
  {
    id: 'translate',
    nameZh: '聚合翻译',
    nameEn: 'Translate',
    cat: 'notes',
    descZh: '带选区自动带入的即时翻译（搜索直出 + 独立面板）。',
    descEn: 'Multi-engine instant translation inline in search or in a full panel.',
    tags: ['Rust', 'Vue 3', 'contrib'],
  },
  {
    id: 'calc-pad',
    nameZh: '计算稿纸',
    nameEn: 'Calc Pad',
    cat: 'notes',
    descZh: '搜索框算式直出结果，并可一键带入多行变量续算稿纸。',
    descEn: 'Inline expression evaluation in search plus a multi-line variable scratchpad.',
    tags: ['Rust', 'Vue 3', 'contrib'],
  },
  {
    id: 'totp',
    nameZh: 'TOTP 验证码',
    nameEn: 'TOTP Authenticator',
    cat: 'security',
    descZh: '本地管理两步验证码，支持区域截图或读图识别二维码导入。',
    descEn: 'Local 2FA authenticator with screen-capture and image QR code import.',
    tags: ['Rust', 'Vue 3'],
  },
  {
    id: 'keepass',
    nameZh: 'KeePass 密码库',
    nameEn: 'KeePass Vault',
    cat: 'security',
    descZh: '离线打开与管理标准 .kdbx 密码库，不将主密钥落明文。',
    descEn: 'Offline .kdbx password vault reader and manager with zero plaintext secrets.',
    tags: ['Rust', 'Vue 3'],
  },
  {
    id: 'host-manager',
    nameZh: 'Hosts 管家',
    nameEn: 'Host Manager',
    cat: 'dev',
    descZh: '分组切换本机 Hosts 方案，支持单键开启免授权写入与一键撤销。',
    descEn: 'Group-based system hosts switcher with optional one-click passwordless ACL.',
    tags: ['Rust', 'Vue 3'],
  },
  {
    id: 'process-manager',
    nameZh: '进程与端口管理',
    nameEn: 'Process & Port Manager',
    cat: 'dev',
    descZh: '按端口占用或进程名筛选详情，快速定位并结束阻塞进程。',
    descEn: 'Inspect active processes and listening ports across macOS and Windows.',
    tags: ['Rust', 'Vue 3'],
  },
  {
    id: 'json-tools',
    nameZh: 'JSON 工具箱',
    nameEn: 'JSON Tools',
    cat: 'dev',
    descZh: '格式化、压缩、转义与树形预览，Worker 后台计算不卡主线程。',
    descEn: 'Format, minify, escape, and inspect JSON off-main-thread via Web Workers.',
    tags: ['Vue 3', 'Worker'],
  },
  {
    id: 'text-diff',
    nameZh: '文本比对',
    nameEn: 'Text Diff',
    cat: 'dev',
    descZh: '纯本地逐行 / 行内文本差异对比，适合配置和日志排查。',
    descEn: 'Offline line and inline diff viewer for configs, snippets, and logs.',
    tags: ['Vue 3', 'Worker'],
  },
  {
    id: 'base64-tools',
    nameZh: 'Base64 工具',
    nameEn: 'Base64 Tools',
    cat: 'dev',
    descZh: '文本与本地文件 Base64 编解码，支持在搜索框直接求值转换。',
    descEn: 'Encode and decode text or local files to Base64 with inline search evaluation.',
    tags: ['Rust', 'Vue 3', 'contrib'],
  },
  {
    id: 'markdown-notes',
    nameZh: 'Markdown 笔记',
    nameEn: 'Markdown Notes',
    cat: 'notes',
    descZh: '轻量本机 Markdown 笔记，虚拟列表与实时预览随唤随记。',
    descEn: 'Local-first Markdown notebook with instant preview and virtualized lists.',
    tags: ['Vue 3'],
  },
  {
    id: 'snips',
    nameZh: '备忘快贴',
    nameEn: 'Snips',
    cat: 'notes',
    descZh: '高频代码片段与常用文本模版，回车一键复制到剪贴板。',
    descEn: 'Store reusable text snippets and templates for instant copy-paste.',
    tags: ['Vue 3'],
  },
  {
    id: 'todo',
    nameZh: 'ToDo 待办',
    nameEn: 'ToDo',
    cat: 'notes',
    descZh: '极简本机待办清单，聚焦手头任务而不引入云端同步负担。',
    descEn: 'Focused local task checklist without cloud clutter.',
    tags: ['Vue 3'],
  },
  {
    id: 'screen-recorder',
    nameZh: '录屏助手',
    nameEn: 'Screen Recorder',
    cat: 'notes',
    descZh: '支持屏幕 / 窗口录制与裁剪导出（macOS 伴随原生 Swift 引擎）。',
    descEn: 'Screen & window recording with timeline trim export (native Swift engine on macOS).',
    tags: ['Rust', 'Swift', 'Vue 3'],
  },
  {
    id: 'clipboard-history',
    nameZh: '剪贴板历史',
    nameEn: 'Clipboard History',
    cat: 'security',
    descZh: '记录、检索并快速回填剪贴板历史记录（Windows 专属）。',
    descEn: 'Searchable clipboard history and quick paste (Windows exclusive).',
    tags: ['Windows', 'Rust', 'Vue 3'],
  },
  {
    id: 'internal-settings',
    nameZh: '设置与插件管理',
    nameEn: 'Settings & Plugins',
    cat: 'security',
    descZh: '管理热键、外观主题、已安装插件的启用、禁用与卸载。',
    descEn: 'Configure hotkeys, themes, and enable or uninstall installed plugins.',
    tags: ['internal', 'esbuild'],
  },
  {
    id: 'internal-store',
    nameZh: '三通道更新中心',
    nameEn: 'Updater',
    cat: 'security',
    descZh: '独立检查并热更新应用、内核与各个插件，校验签名与回滚。',
    descEn: '3-channel updater for app, kernel, and plugins with verification & rollback.',
    tags: ['internal', 'Rust', 'Vue 3'],
  },
]

const CATEGORIES = [
  { id: 'all', zh: '全部 (19)', en: 'All (19)' },
  { id: 'launch', zh: '效率启动', en: 'Search & Launch' },
  { id: 'dev', zh: '开发调试', en: 'Developer Tools' },
  { id: 'security', zh: '安全与系统', en: 'Security & System' },
  { id: 'notes', zh: '笔记与媒体', en: 'Notes & Media' },
]

const SHOTS = [
  {
    id: 'calc-pad',
    fileBase: 'calc-pad-main-after.png',
    nameZh: '计算稿纸',
    nameEn: 'Calc Pad',
    descZh: '多行变量续算与实时求值，与搜索框算式直出无缝衔接。',
    descEn: 'Multi-line scratchpad with variables linked directly to inline search math.',
  },
  {
    id: 'json-tools',
    fileBase: 'json-tools-main-after.png',
    nameZh: 'JSON 工具箱',
    nameEn: 'JSON Tools',
    descZh: '纯前端 Worker 格式化、压缩与节点浏览，大文件不卡顿。',
    descEn: 'Worker-backed JSON formatter, minifier, and tree inspector.',
  },
  {
    id: 'keepass',
    fileBase: 'keepass-vault-after.png',
    nameZh: 'KeePass 密码库',
    nameEn: 'KeePass Vault',
    descZh: '纯本地打开 .kdbx 密码库，由 Rust 逻辑层完成安全读写。',
    descEn: 'Local .kdbx vault management powered by the Rust backend.',
  },
  {
    id: 'totp',
    fileBase: 'totp-main-after.png',
    nameZh: 'TOTP 验证码',
    nameEn: 'TOTP Authenticator',
    descZh: '支持屏幕截图扫码导入，本地隔离存储动态令牌。',
    descEn: 'Screen-capture QR import and isolated local token storage.',
  },
  {
    id: 'translate',
    fileBase: 'translate-main-after.png',
    nameZh: '聚合翻译',
    nameEn: 'Translate',
    descZh: '结合唤出自动选区带入，快捷键一步完成翻译比对。',
    descEn: 'Auto-captures foreground selection on summon for instant translation.',
  },
  {
    id: 'host-manager',
    fileBase: 'host-manager-main-after.png',
    nameZh: 'Hosts 管家',
    nameEn: 'Host Manager',
    descZh: '托管分组开关与一键免授权写入，告别反复输密码。',
    descEn: 'Group-based hosts profiles with optional one-click passwordless writes.',
  },
  {
    id: 'screen-recorder',
    fileBase: 'screen-recorder-main-after.png',
    nameZh: '录屏助手',
    nameEn: 'Screen Recorder',
    descZh: 'macOS 原生 Swift 引擎录制与时间轴裁剪导出。',
    descEn: 'Screen recording with timeline trim export via native Swift engine.',
  },
]

const DEMO_ITEMS = [
  { id: 'app-launcher', titleZh: '应用启动', titleEn: 'Apps', keywords: 'app launch yingyong yy' },
  { id: 'file-search', titleZh: '文件搜索', titleEn: 'Files', keywords: 'file search wenjian wj' },
  { id: 'translate', titleZh: '聚合翻译', titleEn: 'Translate', keywords: 'translate fanyi fy' },
  { id: 'calc-pad', titleZh: '计算稿纸', titleEn: 'Calc Pad', keywords: 'calc math jisuan js' },
  { id: 'json-tools', titleZh: 'JSON 工具', titleEn: 'JSON Tools', keywords: 'json format' },
  { id: 'totp', titleZh: 'TOTP 令牌', titleEn: 'TOTP', keywords: 'totp 2fa otp' },
  { id: 'keepass', titleZh: 'KeePass', titleEn: 'KeePass', keywords: 'keepass password kdbx' },
  { id: 'host-manager', titleZh: 'Hosts 管家', titleEn: 'Hosts', keywords: 'hosts dns' },
  { id: 'base64-tools', titleZh: 'Base64', titleEn: 'Base64', keywords: 'base64 b64 encode' },
  { id: 'text-diff', titleZh: '文本比对', titleEn: 'Text Diff', keywords: 'diff compare' },
  { id: 'process-manager', titleZh: '进程管理', titleEn: 'Processes', keywords: 'process port kill' },
  { id: 'markdown-notes', titleZh: 'MD 笔记', titleEn: 'Notes', keywords: 'markdown notes biji' },
  { id: 'screen-recorder', titleZh: '录屏助手', titleEn: 'Recorder', keywords: 'record screen luping' },
  { id: 'internal-store', titleZh: '更新中心', titleEn: 'Updates', keywords: 'update store' },
]

let state = {
  lang: 'zh',
  theme: document.documentElement.getAttribute('data-theme') || 'dark',
  pluginCat: 'all',
  shotId: 'calc-pad',
  archId: 'shell',
  selectedDemoIndex: 0,
}

function t(key) {
  return (I18N[state.lang] && I18N[state.lang][key]) || I18N.zh[key] || key
}

function applyI18n() {
  document.documentElement.lang = state.lang === 'en' ? 'en' : 'zh-CN'
  for (const el of document.querySelectorAll('[data-i18n]')) {
    const key = el.getAttribute('data-i18n')
    if (key) el.textContent = t(key)
  }
  for (const el of document.querySelectorAll('[data-i18n-placeholder]')) {
    const key = el.getAttribute('data-i18n-placeholder')
    if (key) el.setAttribute('placeholder', t(key))
  }
  const langBtn = document.getElementById('lang-toggle')
  if (langBtn) langBtn.textContent = state.lang === 'zh' ? 'EN' : '中'
  renderPluginFilters()
  renderPlugins()
  renderShotsSidebar()
  renderShotPreview()
  renderDemoResults()
  renderArchitecture()
}

function setTheme(nextTheme) {
  state.theme = nextTheme === 'light' ? 'light' : 'dark'
  document.documentElement.setAttribute('data-theme', state.theme)
  try {
    localStorage.setItem('chassis-site-theme', state.theme)
  } catch (_) {}
  renderShotPreview()
}

function showToast(msg) {
  const el = document.getElementById('site-toast')
  if (!el) return
  el.textContent = msg
  el.hidden = false
  clearTimeout(showToast._timer)
  showToast._timer = setTimeout(() => {
    el.hidden = true
  }, 2200)
}

/* Safe basic arithmetic evaluator (numbers + + - * / % ^ ( ) only, no eval) */
function evalMath(raw) {
  const input = raw.trim().replace(/\s+/g, '')
  if (!input || !/^[0-9+\-*/%^().]+$/.test(input) || !/[+\-*/%^]/.test(input)) return null
  try {
    let pos = 0
    const peek = () => input[pos]
    const consume = () => input[pos++]

    function parseNumber() {
      const start = pos
      if (peek() === '+' || peek() === '-') consume()
      let hasDigit = false
      while (pos < input.length && /[0-9.]/.test(peek())) {
        if (peek() >= '0' && peek() <= '9') hasDigit = true
        consume()
      }
      if (!hasDigit) return NaN
      return Number(input.slice(start, pos))
    }

    function parsePrimary() {
      if (peek() === '(') {
        consume()
        const v = parseExpr()
        if (peek() !== ')') return NaN
        consume()
        return v
      }
      return parseNumber()
    }

    function parsePower() {
      let left = parsePrimary()
      while (peek() === '^') {
        consume()
        const right = parsePower()
        left = Math.pow(left, right)
      }
      return left
    }

    function parseTerm() {
      let left = parsePower()
      while (peek() === '*' || peek() === '/' || peek() === '%') {
        const op = consume()
        const right = parsePower()
        if (op === '*') left *= right
        else if (op === '/') left = right === 0 ? NaN : left / right
        else left = right === 0 ? NaN : left % right
      }
      return left
    }

    function parseExpr() {
      let left = parseTerm()
      while (peek() === '+' || peek() === '-') {
        const op = consume()
        const right = parseTerm()
        left = op === '+' ? left + right : left - right
      }
      return left
    }

    const val = parseExpr()
    if (pos !== input.length || !Number.isFinite(val)) return null
    return Number.isInteger(val) ? String(val) : String(Number(val.toFixed(6)))
  } catch {
    return null
  }
}

function getDemoMatches(raw) {
  const q = raw.trim().toLowerCase()
  if (!q) return DEMO_ITEMS
  return DEMO_ITEMS.filter(
    (item) =>
      item.titleZh.toLowerCase().includes(q) ||
      item.titleEn.toLowerCase().includes(q) ||
      item.keywords.includes(q),
  )
}

function renderDemoResults() {
  const inputEl = document.getElementById('demo-search-input')
  const bodyEl = document.getElementById('demo-results')
  const statusEl = document.getElementById('demo-footer-status')
  const modePill = document.getElementById('demo-mode-pill')
  const clearBtn = document.getElementById('demo-clear-btn')
  if (!inputEl || !bodyEl || !statusEl) return

  const raw = inputEl.value
  const q = raw.trim().toLowerCase()
  if (clearBtn) clearBtn.hidden = q.length === 0

  const mathVal = evalMath(raw)
  const matches = getDemoMatches(raw)

  if (modePill) {
    if (mathVal !== null) modePill.textContent = 'calc-eval'
    else if (q) modePill.textContent = 'Search'
    else modePill.textContent = 'Ready'
  }

  let html = ''
  if (mathVal !== null) {
    const label = state.lang === 'en' ? 'Instant Calculation · calc-eval' : '算式直出 · calc-eval'
    const actionLabel =
      state.lang === 'en' ? 'Enter to copy · ⇧Enter for Calc Pad' : 'Enter 复制结果 · ⇧Enter 打开稿纸'
    html += `
      <div class="demo-calc-card">
        <div>
          <div class="demo-calc-expr">${label} · ${raw.trim()}</div>
          <div class="demo-calc-result">= ${mathVal}</div>
        </div>
        <div class="demo-calc-action">${actionLabel}</div>
      </div>
    `
  }

  if (matches.length > 0) {
    const sectionLabel = q
      ? state.lang === 'en'
        ? 'Best Matches'
        : '最佳匹配'
      : state.lang === 'en'
        ? 'Pinned & Installed Plugins'
        : '已固定 / 已安装插件'
    html += `<div class="demo-section-title"><span>${sectionLabel}</span><span>${matches.length}</span></div>`
    html += '<div class="demo-grid">'
    const clampedIdx = Math.min(state.selectedDemoIndex, matches.length - 1)
    matches.forEach((item, idx) => {
      const title = state.lang === 'en' ? item.titleEn : item.titleZh
      const selected = idx === clampedIdx && mathVal === null ? ' is-selected' : ''
      const iconHtml = ICONS[item.id] || ''
      html += `
        <button type="button" class="demo-tile${selected}" data-demo-idx="${idx}">
          <span class="demo-tile-icon">${iconHtml}</span>
          <span class="demo-tile-label">${title}</span>
        </button>
      `
    })
    html += '</div>'
  } else if (mathVal === null) {
    const emptyText =
      state.lang === 'en'
        ? `No matching plugins for "${raw.trim()}" — try "fy", "json", "totp" or "24 * 60"`
        : `未匹配到「${raw.trim()}」—— 可试试输入 fy、json、totp 或 24 * 60`
    html += `<div class="demo-empty">${emptyText}</div>`
  }

  bodyEl.innerHTML = html

  for (const btn of bodyEl.querySelectorAll('.demo-tile')) {
    btn.addEventListener('click', () => {
      state.selectedDemoIndex = Number(btn.getAttribute('data-demo-idx')) || 0
      const label = btn.querySelector('.demo-tile-label')?.textContent || ''
      showToast(
        state.lang === 'en' ? `Launched preview: "${label}"` : `演示：已唤醒「${label}」`,
      )
      renderDemoResults()
    })
  }

  if (mathVal !== null) {
    statusEl.textContent =
      state.lang === 'en' ? `calc-eval · = ${mathVal}` : `calc-eval 贡献结果 · = ${mathVal}`
  } else if (q) {
    statusEl.textContent =
      state.lang === 'en'
        ? `${matches.length} result(s) for "${raw.trim()}"`
        : `匹配 ${matches.length} 项`
  } else {
    statusEl.textContent =
      state.lang === 'en'
        ? 'Pinned · 19 built-in plugins ready'
        : '已固定 · 19 个出厂插件就绪'
  }
}

function hydrateCollapsedIcons() {
  for (const el of document.querySelectorAll('.reveal-icon[data-icon]')) {
    const key = el.getAttribute('data-icon')
    if (key && ICONS[key]) el.innerHTML = ICONS[key]
  }
}

function renderPluginFilters() {
  const container = document.getElementById('plugin-filters')
  if (!container) return
  container.innerHTML = ''
  for (const cat of CATEGORIES) {
    const btn = document.createElement('button')
    btn.type = 'button'
    btn.className = `filter-pill${state.pluginCat === cat.id ? ' is-active' : ''}`
    btn.textContent = state.lang === 'en' ? cat.en : cat.zh
    btn.addEventListener('click', () => {
      state.pluginCat = cat.id
      renderPluginFilters()
      renderPlugins()
    })
    container.appendChild(btn)
  }
}

function renderPlugins() {
  const grid = document.getElementById('plugins-grid')
  if (!grid) return
  const list =
    state.pluginCat === 'all' ? PLUGINS : PLUGINS.filter((p) => p.cat === state.pluginCat)
  grid.innerHTML = list
    .map((p) => {
      const name = state.lang === 'en' ? p.nameEn : p.nameZh
      const desc = state.lang === 'en' ? p.descEn : p.descZh
      const tags = p.tags.map((tag) => `<span class="meta-tag">${tag}</span>`).join('')
      const iconHtml = ICONS[p.id] || ''
      return `
        <article class="plugin-card spotlight-card">
          <div>
            <div class="plugin-head">
              <div class="plugin-icon-box">${iconHtml}</div>
              <div class="plugin-title-wrap">
                <span class="plugin-name">${name}</span>
                <span class="plugin-id">${p.id}</span>
              </div>
            </div>
            <p class="plugin-desc">${desc}</p>
          </div>
          <div class="plugin-meta">${tags}</div>
        </article>
      `
    })
    .join('')
  bindSpotlightHover(grid.querySelectorAll('.spotlight-card'))
}

function renderArchitecture() {
  const listEl = document.getElementById('arch-layers')
  const inspectorEl = document.getElementById('arch-inspector')
  if (!listEl || !inspectorEl) return

  listEl.innerHTML = ''
  for (const layer of ARCH_LAYERS) {
    const btn = document.createElement('button')
    btn.type = 'button'
    btn.className = `arch-layer${state.archId === layer.id ? ' is-active' : ''}`
    btn.setAttribute('role', 'tab')
    btn.setAttribute('aria-selected', String(state.archId === layer.id))
    btn.innerHTML = `
      <div class="arch-main">
        <div class="arch-tag">${layer.tag}</div>
        <strong>${state.lang === 'en' ? layer.titleEn : layer.titleZh}</strong>
        <span>${state.lang === 'en' ? layer.subEn : layer.subZh}</span>
      </div>
      <span class="arch-chevron" aria-hidden="true">→</span>
    `
    btn.addEventListener('click', () => {
      state.archId = layer.id
      renderArchitecture()
    })
    listEl.appendChild(btn)
  }

  const active = ARCH_LAYERS.find((l) => l.id === state.archId) || ARCH_LAYERS[0]
  const bullets = (state.lang === 'en' ? active.bulletsEn : active.bulletsZh)
    .map((b) => `<li>${b}</li>`)
    .join('')
  const chips = active.chips.map((c) => `<span class="meta-tag">${c}</span>`).join('')
  inspectorEl.innerHTML = `
    <div>
      <div class="inspector-kicker">${active.tag}</div>
      <h3 class="inspector-title">${state.lang === 'en' ? active.titleEn : active.titleZh}</h3>
      <p class="inspector-summary">${state.lang === 'en' ? active.summaryEn : active.summaryZh}</p>
      <ul class="inspector-list">${bullets}</ul>
    </div>
    <div class="inspector-footer">${chips}</div>
  `
}

function renderShotsSidebar() {
  const sidebar = document.getElementById('shots-tabs')
  if (!sidebar) return
  sidebar.innerHTML = ''
  for (const shot of SHOTS) {
    const btn = document.createElement('button')
    btn.type = 'button'
    btn.className = `shot-tab-btn${state.shotId === shot.id ? ' is-active' : ''}`
    btn.innerHTML = `
      <span class="shot-tab-name">${state.lang === 'en' ? shot.nameEn : shot.nameZh}</span>
      <span class="shot-tab-id">${shot.id}</span>
    `
    btn.addEventListener('click', () => {
      state.shotId = shot.id
      renderShotsSidebar()
      renderShotPreview()
    })
    sidebar.appendChild(btn)
  }
}

function renderShotPreview() {
  const shot = SHOTS.find((s) => s.id === state.shotId) || SHOTS[0]
  const img = document.getElementById('shot-preview-img')
  const title = document.getElementById('shot-caption-title')
  const desc = document.getElementById('shot-caption-desc')
  const chromeTitle = document.getElementById('shot-chrome-title')
  const chromeTheme = document.getElementById('shot-chrome-theme')
  if (!shot || !img || !title || !desc) return
  const prefix = state.theme === 'light' ? 'light' : 'dark'
  img.src = `./assets/shots/${prefix}-${shot.fileBase}`
  img.alt = `${state.lang === 'en' ? shot.nameEn : shot.nameZh} (${prefix})`
  title.textContent = `${state.lang === 'en' ? shot.nameEn : shot.nameZh} (${shot.id})`
  desc.textContent = state.lang === 'en' ? shot.descEn : shot.descZh
  if (chromeTitle) chromeTitle.textContent = `${shot.id} · Chassis`
  if (chromeTheme) {
    chromeTheme.textContent =
      state.theme === 'light'
        ? state.lang === 'en'
          ? 'Light Surface'
          : '亮色表面'
        : state.lang === 'en'
          ? 'Dark Surface'
          : '暗色表面'
  }
}

function detectPlatform() {
  const ua = navigator.userAgent || ''
  const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || ''
  const s = `${platform} ${ua}`.toLowerCase()
  if (s.includes('win')) return 'windows'
  if (s.includes('mac')) return 'macos'
  return 'other'
}

function formatSize(bytes) {
  if (!bytes || typeof bytes !== 'number') return ''
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function extractReleaseInfo(releases) {
  const appReleases = (Array.isArray(releases) ? releases : []).filter((rel) => {
    const assets = Array.isArray(rel.assets) ? rel.assets : []
    return assets.some((a) => /^Chassis-.*\.(?:zip|dmg|exe)$/i.test(a.name))
  })
  if (appReleases.length === 0) return null

  const enriched = appReleases.map((rel) => {
    const assets = Array.isArray(rel.assets) ? rel.assets : []
    const macAsset = assets.find((a) => /macos.*\.zip$/i.test(a.name)) || null
    const winAsset = assets.find((a) => /win.*-setup\.exe$/i.test(a.name)) || null
    const winZipAsset = assets.find((a) => /win(?!.*-setup).*\.zip$/i.test(a.name)) || null
    const timestamps = [macAsset?.updated_at, winAsset?.updated_at, winZipAsset?.updated_at, rel.published_at]
      .filter(Boolean)
      .map((iso) => Date.parse(iso))
      .filter((ms) => Number.isFinite(ms))
    const latestMs = timestamps.length > 0 ? Math.max(...timestamps) : 0
    const updatedDate = latestMs > 0 ? new Date(latestMs).toISOString().slice(0, 10) : ''

    const tagMatch = String(rel.tag_name || '').match(/^v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/)
    const assetName = macAsset?.name || winAsset?.name || winZipAsset?.name || ''
    const assetMatch = assetName.match(/^Chassis-(\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)[0-9A-Za-z.]*)?)-(?:macos|win|linux)/i)
    const verRaw = tagMatch?.[1] || assetMatch?.[1] || ''
    const version = verRaw ? `v${verRaw}` : rel.tag_name || FALLBACK_VERSION

    return { version, updatedDate, latestMs, macAsset, winAsset, winZipAsset }
  })

  enriched.sort((a, b) => b.latestMs - a.latestMs)
  return enriched[0]
}

function applyReleaseUI(info, detected) {
  const navVersion = document.getElementById('nav-version')
  const metaText = document.getElementById('release-meta-text')
  const macLink = document.getElementById('dl-mac-link')
  const winLink = document.getElementById('dl-win-link')
  const winZipLink = document.getElementById('dl-win-zip-link')
  const macSize = document.getElementById('dl-mac-size')
  const winSize = document.getElementById('dl-win-size')
  const macBadge = document.getElementById('mac-badge')
  const winBadge = document.getElementById('win-badge')
  const heroPrimary = document.getElementById('hero-primary-download')

  if (!info) {
    if (navVersion) navVersion.textContent = FALLBACK_VERSION
    if (metaText) {
      metaText.textContent =
        state.lang === 'en'
          ? `GitHub Releases (${FALLBACK_VERSION}+) — click below to open the latest release page.`
          : `已链接至 GitHub Releases（${FALLBACK_VERSION}+），点击下方按钮前往下载。`
    }
    if (macLink) macLink.href = `${RELEASES_PAGE}/tag/app-latest`
    if (winLink) winLink.href = `${RELEASES_PAGE}/tag/app-latest`
    if (winZipLink) winZipLink.href = `${RELEASES_PAGE}/tag/app-latest`
    return
  }

  const { version, updatedDate, macAsset, winAsset, winZipAsset } = info
  if (navVersion) navVersion.textContent = version
  if (metaText) {
    metaText.textContent =
      state.lang === 'en'
        ? `Latest release ${version}${updatedDate ? ` · Updated ${updatedDate}` : ''} via GitHub Releases.`
        : `当前最新版本 ${version}${updatedDate ? ` · 更新于 ${updatedDate}` : ''}（直链来自 GitHub Releases）。`
  }

  if (macAsset && macLink) {
    macLink.href = macAsset.browser_download_url
    if (macBadge) macBadge.textContent = macAsset.name
    if (macSize) macSize.textContent = formatSize(macAsset.size)
  }
  if (winAsset && winLink) {
    winLink.href = winAsset.browser_download_url
    if (winBadge) winBadge.textContent = winAsset.name
    if (winSize) winSize.textContent = formatSize(winAsset.size)
  }
  if (winZipAsset && winZipLink) winZipLink.href = winZipAsset.browser_download_url

  if (heroPrimary) {
    if (detected === 'macos' && macAsset) {
      heroPrimary.href = macAsset.browser_download_url
    } else if (detected === 'windows' && winAsset) {
      heroPrimary.href = winAsset.browser_download_url
    }
  }
}

async function hydrateLatestRelease() {
  const heroOs = document.getElementById('hero-os-label')
  const detected = detectPlatform()
  if (detected === 'macos') {
    document.getElementById('card-macos')?.classList.add('is-detected')
    if (heroOs) heroOs.textContent = 'macOS arm64'
  } else if (detected === 'windows') {
    document.getElementById('card-windows')?.classList.add('is-detected')
    if (heroOs) heroOs.textContent = 'Windows x64'
  }

  if (cachedReleaseInfo) {
    applyReleaseUI(cachedReleaseInfo, detected)
    return
  }

  try {
    const res = await fetch(RELEASES_LIST_API, {
      headers: { Accept: 'application/vnd.github+json' },
    })
    if (!res.ok) throw new Error(`HTTP ${res.status}`)
    const releases = await res.json()
    cachedReleaseInfo = extractReleaseInfo(releases)
    applyReleaseUI(cachedReleaseInfo, detected)
  } catch {
    applyReleaseUI(null, detected)
  }
}

function initShowcaseTabs() {
  const buttons = document.querySelectorAll('[data-showcase-tab]')
  const panels = {
    interactive: document.getElementById('panel-interactive'),
    collapsed: document.getElementById('panel-collapsed'),
    screenshots: document.getElementById('panel-screenshots'),
  }
  for (const btn of buttons) {
    btn.addEventListener('click', () => {
      const target = btn.getAttribute('data-showcase-tab')
      for (const b of buttons) {
        const active = b === btn
        b.classList.toggle('is-active', active)
        b.setAttribute('aria-selected', String(active))
      }
      for (const [key, panel] of Object.entries(panels)) {
        if (panel) panel.hidden = key !== target
      }
    })
  }
}

function initDemoControls() {
  const input = document.getElementById('demo-search-input')
  const clearBtn = document.getElementById('demo-clear-btn')
  const chips = document.querySelectorAll('.demo-quick-chips .chip')

  if (input) {
    input.addEventListener('input', () => {
      state.selectedDemoIndex = 0
      for (const c of chips) c.classList.toggle('is-active', c.getAttribute('data-query') === input.value)
      renderDemoResults()
    })

    input.addEventListener('keydown', (e) => {
      const matches = getDemoMatches(input.value)
      if (e.key === 'ArrowRight' && matches.length > 0) {
        e.preventDefault()
        state.selectedDemoIndex = (state.selectedDemoIndex + 1) % matches.length
        renderDemoResults()
      } else if (e.key === 'ArrowLeft' && matches.length > 0) {
        e.preventDefault()
        state.selectedDemoIndex = (state.selectedDemoIndex - 1 + matches.length) % matches.length
        renderDemoResults()
      } else if (e.key === 'Escape') {
        input.value = ''
        state.selectedDemoIndex = 0
        for (const c of chips) c.classList.toggle('is-active', c.getAttribute('data-query') === '')
        renderDemoResults()
      } else if (e.key === 'Enter' && matches.length > 0) {
        const item = matches[Math.min(state.selectedDemoIndex, matches.length - 1)]
        const name = state.lang === 'en' ? item.titleEn : item.titleZh
        showToast(state.lang === 'en' ? `Launched preview: "${name}"` : `演示：已唤醒「${name}」`)
      }
    })
  }
  if (clearBtn && input) {
    clearBtn.addEventListener('click', () => {
      input.value = ''
      state.selectedDemoIndex = 0
      for (const c of chips) c.classList.toggle('is-active', c.getAttribute('data-query') === '')
      renderDemoResults()
      input.focus()
    })
  }
  for (const chip of chips) {
    chip.addEventListener('click', () => {
      const q = chip.getAttribute('data-query') || ''
      if (input) input.value = q
      state.selectedDemoIndex = 0
      for (const c of chips) c.classList.toggle('is-active', c === chip)
      renderDemoResults()
    })
  }
}

function initCopyButtons() {
  for (const btn of document.querySelectorAll('.copy-btn')) {
    btn.addEventListener('click', async () => {
      const targetId = btn.getAttribute('data-copy-target')
      const codeEl = targetId ? document.getElementById(targetId) : null
      if (!codeEl) return
      try {
        await navigator.clipboard.writeText(codeEl.textContent || '')
        showToast(state.lang === 'en' ? 'Copied to clipboard' : '已复制到剪贴板')
      } catch {
        showToast(state.lang === 'en' ? 'Copy failed — please select manually' : '复制失败，请手动选中复制')
      }
    })
  }
}

function bindSpotlightHover(elements) {
  for (const el of elements) {
    if (el.dataset.spotlightBound) continue
    el.dataset.spotlightBound = '1'
    el.addEventListener('pointermove', (e) => {
      const rect = el.getBoundingClientRect()
      el.style.setProperty('--mx', `${e.clientX - rect.left}px`)
      el.style.setProperty('--my', `${e.clientY - rect.top}px`)
    })
  }
}

function initScrollReveal() {
  const targets = document.querySelectorAll('[data-reveal]')
  if (!('IntersectionObserver' in window)) {
    for (const el of targets) el.classList.add('is-visible')
    return
  }
  const io = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) {
          entry.target.classList.add('is-visible')
          io.unobserve(entry.target)
        }
      }
    },
    { threshold: 0.08, rootMargin: '0px 0px -32px 0px' },
  )
  for (const el of targets) io.observe(el)
}

function init() {
  document.getElementById('theme-toggle')?.addEventListener('click', () => {
    setTheme(state.theme === 'dark' ? 'light' : 'dark')
  })
  document.getElementById('lang-toggle')?.addEventListener('click', () => {
    state.lang = state.lang === 'zh' ? 'en' : 'zh'
    applyI18n()
    hydrateLatestRelease()
  })

  hydrateCollapsedIcons()
  initShowcaseTabs()
  initDemoControls()
  initCopyButtons()
  bindSpotlightHover(document.querySelectorAll('.spotlight-card'))
  initScrollReveal()
  applyI18n()
  hydrateLatestRelease()
}

init()
