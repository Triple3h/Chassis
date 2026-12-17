#!/usr/bin/env node
/**
 * 构建期图标子集同步脚本：从 `@phosphor-icons/core`（MIT）按需抽取精选图标，
 * 生成自包含的 `packages/ui/lib/icons.ts`（零运行时网络/包体积负担，100% 离线自包含）。
 *
 * 特点：
 *   - 统一 `256×256` viewBox、`fill="currentColor"`（彻底消除跨组件描边粗细分裂）
 *   - 同时收录 `regular`（默认线稿）、`duotone`（双色层次：磁贴/空态/重点强调）、`fill`（选中态/角标）
 *   - 保留既有 lucide kebab-case / PascalCase 命名兼容，零破坏所有插件清单
 *   - 输出文件不含任何裸色值（`#hex` / `rgba()`），满足 `pnpm design:check` 零违规要求
 *
 * 用法：pnpm icons:sync
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const phosphorAssets = path.join(repoRoot, 'node_modules', '@phosphor-icons', 'core', 'assets')
const outPath = path.join(repoRoot, 'packages', 'ui', 'lib', 'icons.ts')

if (!fs.existsSync(phosphorAssets)) {
  console.error('✗ 找不到 node_modules/@phosphor-icons/core/assets，请先运行 pnpm install')
  process.exit(1)
}

/**
 * 字典键名（兼容既有 lucide 命名） → Phosphor 官方图标名
 */
const ICON_MAP = {
  // ── 搜索与外壳 ───────────────────────────────────────────────
  search: 'magnifying-glass',
  'app-window': 'app-window',
  terminal: 'terminal-window',
  command: 'command',
  settings: 'gear-six',

  // ── 文件与内容 ───────────────────────────────────────────────
  file: 'file',
  'file-text': 'file-text',
  'file-code': 'file-code',
  folder: 'folder',
  'folder-open': 'folder-open',
  'file-search': 'file-magnifying-glass',
  clipboard: 'clipboard-text',
  save: 'floppy-disk',
  braces: 'brackets-curly',
  code: 'code-block',
  image: 'image',
  video: 'video-camera',
  record: 'record',
  languages: 'translate',
  calculator: 'calculator',
  'list-todo': 'check-square-offset',
  list: 'list-bullets',
  'qr-code': 'qr-code',
  note: 'note-pencil',
  archive: 'archive',
  inbox: 'tray',

  // ── 数据与开发 ───────────────────────────────────────────────
  server: 'hard-drives',
  'git-compare': 'git-diff',
  'sliders-horizontal': 'sliders-horizontal',
  'columns-2': 'columns',
  branch: 'git-branch',
  cpu: 'cpu',
  activity: 'pulse',
  package: 'package',
  database: 'database',
  cloud: 'cloud',
  layers: 'stack',
  grid: 'squares-four',
  bug: 'bug',
  wrench: 'wrench',
  keyboard: 'keyboard',
  palette: 'palette',

  // ── 状态与安全 ───────────────────────────────────────────────
  info: 'info',
  alert: 'warning',
  'alert-circle': 'warning-circle',
  'check-circle': 'check-circle',
  'x-circle': 'x-circle',
  'help-circle': 'question',
  'shield-check': 'shield-check',
  shield: 'shield',
  lock: 'lock-simple',
  unlock: 'lock-simple-open',
  key: 'key',
  vault: 'vault',
  eye: 'eye',
  'eye-off': 'eye-slash',

  // ── 操作与导航 ───────────────────────────────────────────────
  plus: 'plus',
  minus: 'minus',
  x: 'x',
  check: 'check',
  copy: 'copy',
  trash: 'trash',
  eraser: 'eraser',
  scissors: 'scissors',
  pin: 'push-pin',
  'pin-off': 'push-pin-slash',
  link: 'link',
  external: 'arrow-square-out',
  refresh: 'arrows-clockwise',
  maximize: 'corners-out',
  power: 'power',
  history: 'clock-counter-clockwise',
  globe: 'globe-hemisphere-west',
  'chevron-right': 'caret-right',
  'chevron-left': 'caret-left',
  'chevron-down': 'caret-down',
  'chevron-up': 'caret-up',
  'arrow-left': 'arrow-left',
  'arrow-right': 'arrow-right',
  'sort-asc': 'sort-ascending',
  download: 'download-simple',
  upload: 'upload-simple',
  pencil: 'pencil-simple',
  wand: 'magic-wand',
  sparkles: 'sparkle',
  wrap: 'arrow-u-down-left',
  camera: 'camera',
  zap: 'lightning',
  play: 'play',
  pause: 'pause',
  stop: 'stop',
  bell: 'bell',
  timer: 'timer',
  clock: 'clock',
  calendar: 'calendar-blank',
  puzzle: 'puzzle-piece',
  loader: 'circle-notch',
  moon: 'moon',
  sun: 'sun',
  bookmark: 'bookmark-simple',
  star: 'star',
  heart: 'heart',
  filter: 'funnel',
  wifi: 'wifi-high',
  mic: 'microphone',
  volume: 'speaker-high',
  compass: 'compass',
  hash: 'hash',
  tag: 'tag',
  send: 'paper-plane-tilt',
  share: 'share-network',
  'more-horizontal': 'dots-three',
  'more-vertical': 'dots-three-vertical',
  undo: 'arrow-counter-clockwise',
  redo: 'arrow-clockwise',
  home: 'house',
  mail: 'envelope',
  user: 'user',
  users: 'users',
  rocket: 'rocket-launch',
  flame: 'fire',
}

/** 仅需 bold 字重用于极小尺寸锐利补偿的高频微图标 */
const BOLD_KEYS = new Set(['check', 'x', 'plus', 'minus', 'chevron-right', 'chevron-left', 'chevron-down', 'chevron-up'])

/** 18 个出厂插件与常见语义类别的克制色相磁贴表（仅磁贴模式生效；行内 UI 图标始终保持单色） */
const ICON_TONES = {
  'app-window': 'blue',
  calculator: 'amber',
  clipboard: 'sky',
  'file-search': 'indigo',
  server: 'teal',
  settings: 'slate',
  package: 'blue',
  sparkles: 'blue',
  braces: 'violet',
  key: 'emerald',
  vault: 'emerald',
  'file-text': 'orange',
  note: 'orange',
  activity: 'rose',
  terminal: 'slate',
  video: 'rose',
  record: 'rose',
  code: 'purple',
  'git-compare': 'cyan',
  'list-todo': 'green',
  'shield-check': 'teal',
  languages: 'blue',
  globe: 'indigo',
  puzzle: 'violet',
  cpu: 'rose',
  folder: 'sky',
  image: 'amber',
  camera: 'amber',
  zap: 'amber',
  timer: 'orange',
  calendar: 'rose',
  database: 'teal',
  cloud: 'sky',
  rocket: 'blue',
}

function readInner(weight, phosphorName) {
  const suffix = weight === 'regular' ? '' : `-${weight}`
  const file = path.join(phosphorAssets, weight, `${phosphorName}${suffix}.svg`)
  if (!fs.existsSync(file)) {
    throw new Error(`Phosphor 图标不存在：${weight}/${phosphorName}${suffix}.svg`)
  }
  const raw = fs.readFileSync(file, 'utf8').trim()
  const match = raw.match(/^<svg[^>]*>([\s\S]*?)<\/svg>$/i)
  if (!match) {
    throw new Error(`无法解析 SVG 内容：${file}`)
  }
  return match[1].trim()
}

const regularEntries = {}
const duotoneEntries = {}
const fillEntries = {}
const boldEntries = {}

for (const [key, phosphorName] of Object.entries(ICON_MAP)) {
  regularEntries[key] = readInner('regular', phosphorName)
  duotoneEntries[key] = readInner('duotone', phosphorName)
  fillEntries[key] = readInner('fill', phosphorName)
  if (BOLD_KEYS.has(key)) {
    boldEntries[key] = readInner('bold', phosphorName)
  }
}

function formatMap(obj) {
  return Object.entries(obj)
    .map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},`)
    .join('\n')
}

const content = `/**
 * Chassis 统一 UI 图标字典（由 \`scripts/sync-icons.mjs\` 自 \`@phosphor-icons/core\` MIT 构建期抽取）。
 *
 * 规范（docs/plugin-spec.md §10.4）：
 *   - 统一 \`256×256\` viewBox、\`fill="currentColor"\`（消除跨组件描边粗细分裂）
 *   - 支持 \`regular\`（默认）、\`duotone\`（双色层次：插件磁贴 / 空态 / 重点强调）、\`fill\`（选中 / 角标）、\`bold\`（微尺寸补偿）
 *   - 名字沿用 lucide 命名习惯并归一化大小写（\`git-compare\` / \`GitCompare\` 等价），兼容全部既有清单
 *   - 唯一真源：宿主 \`IconGlyph.vue\`、设置页 \`iconSvg()\` 与插件页 \`UiIcon.vue\` 共用
 *
 * 新增图标请修改 \`scripts/sync-icons.mjs\` 后运行 \`pnpm icons:sync\`，勿手改下方生成表。
 */

export type IconVariant = 'regular' | 'duotone' | 'fill' | 'bold'

export type TileTone =
  | 'slate'
  | 'blue'
  | 'sky'
  | 'indigo'
  | 'violet'
  | 'purple'
  | 'teal'
  | 'cyan'
  | 'emerald'
  | 'green'
  | 'amber'
  | 'orange'
  | 'rose'

export const ICON_VIEWBOX = '0 0 256 256'

export const ICONS: Record<string, string> = {
${formatMap(regularEntries)}
}

export const ICONS_DUOTONE: Record<string, string> = {
${formatMap(duotoneEntries)}
}

export const ICONS_FILL: Record<string, string> = {
${formatMap(fillEntries)}
}

export const ICONS_BOLD: Record<string, string> = {
${formatMap(boldEntries)}
}

/** 语义色相磁贴表：仅磁贴模式（结果网格 48px / 插件列表）生效，行内图标始终保持单色 */
export const ICON_TONES: Record<string, TileTone> = {
${formatMap(ICON_TONES)}
}

/** 命名兼容：旧名 / 简写 / 常见别名指向同一图形 */
const ALIASES: Record<string, string> = {
  sliders: 'sliders-horizontal',
  columns: 'columns-2',
  close: 'x',
  qr: 'qr-code',
  maximize2: 'maximize',
  'external-link': 'external',
  'refresh-cw': 'refresh',
  'rotate-cw': 'refresh',
  'alert-triangle': 'alert',
  'trash-2': 'trash',
  edit: 'pencil',
  'edit-2': 'pencil',
  'edit-3': 'pencil',
  'wand-2': 'wand',
  sparkle: 'sparkles',
  'code-2': 'code',
  pulse: 'activity',
  'file-code-2': 'file-code',
  'sticky-note': 'note',
  'check-square': 'list-todo',
  'layout-grid': 'grid',
  'hard-drive': 'server',
  'mail-open': 'mail',
  'log-out': 'external',
}

/** PascalCase / camelCase 归一化成 kebab-case：\`GitCompare\` → \`git-compare\` */
function toKebab(name: string): string {
  return name
    .replace(/^(?:lucide|ph):/i, '')
    .replace(/_/g, '-')
    .replace(/([a-z0-9])([A-Z])/g, '$1-$2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1-$2')
    .toLowerCase()
}

function resolveKey(name: string | undefined): string | null {
  if (!name) return null
  const key = toKebab(name)
  if (ICONS[key]) return key
  const alias = ALIASES[key]
  return alias && ICONS[alias] ? alias : null
}

/** 查询语义磁贴色相（供 48px 结果网格与设置页插件卡片统一着色） */
export function iconTone(name: string | undefined): TileTone {
  const key = resolveKey(name)
  return (key && ICON_TONES[key]) || 'slate'
}

/** 查表并转成可直接 v-html / innerHTML 的 svg 子元素；未命中返回 null（调用方画首字母占位） */
export function iconMarkup(name: string | undefined, variant: IconVariant = 'regular'): string | null {
  const key = resolveKey(name)
  if (!key) return null
  if (variant === 'duotone') return ICONS_DUOTONE[key] ?? ICONS[key] ?? null
  if (variant === 'fill') return ICONS_FILL[key] ?? ICONS[key] ?? null
  if (variant === 'bold') return ICONS_BOLD[key] ?? ICONS[key] ?? null
  return ICONS[key] ?? null
}

function normalizeVariant(variantOrWeight: IconVariant | number): IconVariant {
  if (typeof variantOrWeight === 'number') {
    return variantOrWeight >= 2.1 ? 'bold' : 'regular'
  }
  return variantOrWeight
}

/**
 * 完整 \`<svg>\` 外壳（原生 DOM 页面用；Vue 侧用 \`iconMarkup\` 配 \`v-html\` 自行渲染）。
 * 兼容旧签名第三个参数传入描边数字（\`>= 2.1\` 映射为 \`bold\`，其余为 \`regular\`）。
 */
export function iconSvg(
  name: string | undefined,
  size: number,
  variantOrWeight: IconVariant | number = 'regular',
): string | null {
  const variant = normalizeVariant(variantOrWeight)
  const markup = iconMarkup(name, variant)
  if (!markup) return null
  return \`<svg width="\${size}" height="\${size}" viewBox="\${ICON_VIEWBOX}" fill="currentColor" aria-hidden="true">\${markup}</svg>\`
}

/**
 * Chassis 品牌标识矢量（「精密卡槽 / Modular Bay」：C 形底盘 + 蓝宝石可插拔核心）。
 * 颜色全部走 CSS 自定义属性（定义在 theme.css / app.css），满足设计规则零裸色值。
 */
export function brandMarkSvg(size = 28): string {
  return \`<svg width="\${size}" height="\${size}" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M16.9 6.3A7.6 7.6 0 0 0 11.4 4.1C6.8 4.1 3.6 7.4 3.6 12c0 4.6 3.2 7.9 7.8 7.9 2.1 0 4.1-.8 5.5-2.2" stroke="var(--brand-frame, currentColor)" stroke-width="3.2" stroke-linecap="round"/><rect x="12.6" y="9.1" width="8.0" height="5.8" rx="2.1" fill="var(--brand-core, currentColor)"/></svg>\`
}
`

fs.writeFileSync(outPath, content, 'utf8')
console.log(
  `✓ 已同步 ${Object.keys(ICON_MAP).length} 个 Phosphor 图标（regular + duotone + fill，${BOLD_KEYS.size} 个 bold）→ ${path.relative(repoRoot, outPath)}`,
)
