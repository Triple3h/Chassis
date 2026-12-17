#!/usr/bin/env node
/**
 * 生成 Chassis 品牌应用图标与跨平台托盘图标（矢量源 → 多尺寸 PNG → .icns / .ico）。
 *
 * 为什么要脚本而不是塞一张位图：图标要出现在 16px（Finder 列表）到 1024px（预览）之间，
 * 手工放一张位图在高分屏 / 小尺寸下都会糊。这里用 SVG 作为唯一源，任何尺寸都是重绘。
 *
 * 统一品牌基因 · 「精密卡槽 / Modular Bay」：
 *   应用图标 = 深黑曜石阳极氧化超椭圆底盘 + 精密铣削钛银「C」形机架 + 蓝宝石可热插拔核心模块
 *   macOS 托盘 = 同源「C 框 + 核心模块」极简纯色剪影（18×18pt Template，不与 Spotlight 放大镜撞车）
 *   Windows 托盘 = 同源深色微超椭圆徽章（亮/暗任务栏双高对比，白色 C 框 + 钴蓝核心模块）
 *
 * 依赖：rsvg-convert（brew install librsvg）、iconutil（macOS 自带）
 * 用法：pnpm icon
 * 产物：apps/shell/icons/{icon.svg, icon.png, icon.icns, icon.ico, tray.svg, tray.png, tray-win.svg, tray-win.png}
 *
 * `.ico`：手写封装（PNG-in-ICO，Vista+ 原生支持），不引第三方库。
 * **产物必须入库**：CI 上跑不了本脚本（macOS runner 没有 rsvg-convert / iconutil）。
 */
import { execFileSync, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import fs from 'node:fs'
import path from 'node:path'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const iconsDir = path.join(repoRoot, 'apps', 'shell', 'icons')

// ── 设计常量（改这里即可换配色 / 换比例）─────────────────────────
const CANVAS = 1024
const PLATE = 824 // macOS 图稿标准：1024 画布内 824 的连续超椭圆
const PLATE_OFFSET = (CANVAS - PLATE) / 2
const SQUIRCLE_N = 5 // 超椭圆指数：4.5–5 最接近 Apple 的连续圆角

const PALETTE = {
  plateFrom: '#222834', // 左上：阳极氧化钛灰
  plateMid: '#131720', // 中段：深黑曜石
  plateTo: '#090B10', // 右下：极暗石板
  ambient: '#0A84FF', // 右中：来自核心模块的克制钴蓝环境反射
  shade: '#04060A', // 底部压暗
  bayFill: '#0B0E14', // 内凹精密机舱
  metalTop: '#FFFFFF', // C 形底盘：冷白高光
  metalMid: '#D7DFEB', // C 形底盘：拉丝钛银
  metalBot: '#8A96A8', // C 形底盘：冷灰阴影
  coreTop: '#70CAFF', // 蓝宝石光学模块：顶部折光
  coreMid: '#0A84FF', // 蓝宝石光学模块：--cx-accent 主色
  coreBot: '#0055CC', // 蓝宝石光学模块：深钴底色
  winBadgeTop: '#212734',
  winBadgeBot: '#0E1118',
  winBadgeRim: '#94A3B8',
  winCoreTop: '#64C2FF',
  winCoreBot: '#0A84FF',
}

// ── 超椭圆路径：比 SVG 的 rx 圆弧更接近 macOS 图标的连续圆角 ──────
function squirclePath(size, n, samples = 72) {
  const a = size / 2
  const pt = (t) => {
    const c = Math.cos(t)
    const s = Math.sin(t)
    return [a * Math.sign(c) * Math.abs(c) ** (2 / n), a * Math.sign(s) * Math.abs(s) ** (2 / n)]
  }
  const points = []
  const total = samples * 4
  for (let i = 0; i < total; i += 1) {
    const t = (i / total) * Math.PI * 2
    const [x, y] = pt(t)
    points.push([a + x, a + y])
  }
  return `M${points.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join('L')}Z`
}

function defs(platePath) {
  return `  <defs>
    <linearGradient id="plateBg" x1="0.14" y1="0" x2="0.86" y2="1">
      <stop offset="0" stop-color="${PALETTE.plateFrom}" />
      <stop offset="0.52" stop-color="${PALETTE.plateMid}" />
      <stop offset="1" stop-color="${PALETTE.plateTo}" />
    </linearGradient>
    <radialGradient id="ambientGlow" cx="0.72" cy="0.5" r="0.58">
      <stop offset="0" stop-color="${PALETTE.ambient}" stop-opacity="0.34" />
      <stop offset="0.55" stop-color="${PALETTE.ambient}" stop-opacity="0.08" />
      <stop offset="1" stop-color="${PALETTE.ambient}" stop-opacity="0" />
    </radialGradient>
    <radialGradient id="topSheen" cx="0.18" cy="0.04" r="0.65">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.16" />
      <stop offset="1" stop-color="#FFFFFF" stop-opacity="0" />
    </radialGradient>
    <linearGradient id="bottomShade" x1="0.5" y1="1" x2="0.5" y2="0.52">
      <stop offset="0" stop-color="${PALETTE.shade}" stop-opacity="0.5" />
      <stop offset="1" stop-color="${PALETTE.shade}" stop-opacity="0" />
    </linearGradient>
    <linearGradient id="plateRim" x1="0" y1="0" x2="0.85" y2="1">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.44" />
      <stop offset="0.36" stop-color="#FFFFFF" stop-opacity="0.08" />
      <stop offset="0.78" stop-color="#FFFFFF" stop-opacity="0.03" />
      <stop offset="1" stop-color="#7EB8FF" stop-opacity="0.24" />
    </linearGradient>
    <linearGradient id="chassisMetal" x1="0.1" y1="0" x2="0.9" y2="1">
      <stop offset="0" stop-color="${PALETTE.metalTop}" />
      <stop offset="0.46" stop-color="${PALETTE.metalMid}" />
      <stop offset="1" stop-color="${PALETTE.metalBot}" />
    </linearGradient>
    <linearGradient id="coreSapphire" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${PALETTE.coreTop}" />
      <stop offset="0.46" stop-color="${PALETTE.coreMid}" />
      <stop offset="1" stop-color="${PALETTE.coreBot}" />
    </linearGradient>
    <linearGradient id="coreSheen" x1="0.5" y1="0" x2="0.5" y2="1">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.42" />
      <stop offset="0.46" stop-color="#FFFFFF" stop-opacity="0.06" />
      <stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0" />
    </linearGradient>
    <linearGradient id="coreRim" x1="0" y1="0" x2="0.8" y2="1">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.72" />
      <stop offset="0.45" stop-color="#FFFFFF" stop-opacity="0.22" />
      <stop offset="1" stop-color="#9CD7FF" stop-opacity="0.45" />
    </linearGradient>
    <filter id="chassisShadow" x="-25%" y="-25%" width="150%" height="160%">
      <feDropShadow dx="0" dy="20" stdDeviation="18" flood-color="#000000" flood-opacity="0.62" />
    </filter>
    <filter id="coreShadow" x="-40%" y="-40%" width="180%" height="180%">
      <feDropShadow dx="0" dy="14" stdDeviation="20" flood-color="${PALETTE.ambient}" flood-opacity="0.52" />
    </filter>
    <clipPath id="plateClip">
      <path d="${platePath}" transform="translate(${PLATE_OFFSET} ${PLATE_OFFSET})" />
    </clipPath>
    <clipPath id="coreClip">
      <rect x="524" y="428" width="228" height="168" rx="50" />
    </clipPath>
  </defs>`
}

function iconSvg() {
  const d = squirclePath(PLATE, SQUIRCLE_N)
  const bayD = squirclePath(680, SQUIRCLE_N, 56)
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${CANVAS}" height="${CANVAS}" viewBox="0 0 ${CANVAS} ${CANVAS}">
${defs(d)}
  <g clip-path="url(#plateClip)">
    <rect x="${PLATE_OFFSET}" y="${PLATE_OFFSET}" width="${PLATE}" height="${PLATE}" fill="url(#plateBg)" />
    <rect x="${PLATE_OFFSET}" y="${PLATE_OFFSET}" width="${PLATE}" height="${PLATE}" fill="url(#ambientGlow)" />
    <rect x="${PLATE_OFFSET}" y="${PLATE_OFFSET}" width="${PLATE}" height="${PLATE}" fill="url(#topSheen)" />
    <rect x="${PLATE_OFFSET}" y="${PLATE_OFFSET}" width="${PLATE}" height="${PLATE}" fill="url(#bottomShade)" />
    <path d="${bayD}" transform="translate(172 172)" fill="${PALETTE.bayFill}" fill-opacity="0.54" stroke="#FFFFFF" stroke-opacity="0.065" stroke-width="4" />
    <g filter="url(#chassisShadow)">
      <path d="M 656 364 C 614 304 548 278 480 278 C 350 278 270 372 270 512 C 270 652 350 746 480 746 C 548 746 614 720 656 660" fill="none" stroke="url(#chassisMetal)" stroke-width="94" stroke-linecap="round" />
    </g>
    <g filter="url(#coreShadow)">
      <g clip-path="url(#coreClip)">
        <rect x="524" y="428" width="228" height="168" rx="50" fill="url(#coreSapphire)" />
        <rect x="524" y="428" width="228" height="168" rx="50" fill="url(#coreSheen)" />
      </g>
      <rect x="524" y="428" width="228" height="168" rx="50" fill="none" stroke="url(#coreRim)" stroke-width="6" />
    </g>
    <path d="${d}" transform="translate(${PLATE_OFFSET} ${PLATE_OFFSET})" fill="none" stroke="url(#plateRim)" stroke-width="9" />
  </g>
</svg>
`
}

/**
 * macOS 菜单栏图标：模板图（只取 alpha 通道，系统按明暗自动反色）。
 * 同源「C 形底盘 + 可插拔核心」双笔几何：18×18pt 下极锐利，且完全区别于 Spotlight 放大镜。
 */
function traySvg() {
  const side = 36 // @2x 下的 18pt
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${side}" height="${side}" viewBox="0 0 24 24" fill="none">
  <path d="M16.9 6.3A7.6 7.6 0 0 0 11.4 4.1C6.8 4.1 3.6 7.4 3.6 12c0 4.6 3.2 7.9 7.8 7.9 2.1 0 4.1-.8 5.5-2.2" stroke="#000000" stroke-width="3.2" stroke-linecap="round" />
  <rect x="12.6" y="9.1" width="8.0" height="5.8" rx="2.1" fill="#000000" />
</svg>
`
  return { svg, width: side, height: side }
}

/**
 * Windows 系统托盘图标：同源「精密卡槽」微超椭圆徽章（64×64）。
 * Windows 托盘不做自动反色，深色钛金底板 + 发丝冷灰描边 + 纯白 C 框 + 钴蓝核心模块，
 * 在 Windows 10/11 的纯白浅色任务栏与纯黑深色任务栏上都保持极高对比度与辨识度。
 */
function winTraySvg() {
  const side = 64
  const badgeD = squirclePath(56, SQUIRCLE_N, 32)
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${side}" height="${side}" viewBox="0 0 64 64" fill="none">
  <defs>
    <linearGradient id="winBadgeBg" x1="0.1" y1="0" x2="0.9" y2="1">
      <stop offset="0" stop-color="${PALETTE.winBadgeTop}" />
      <stop offset="1" stop-color="${PALETTE.winBadgeBot}" />
    </linearGradient>
    <linearGradient id="winCore" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${PALETTE.winCoreTop}" />
      <stop offset="1" stop-color="${PALETTE.winCoreBot}" />
    </linearGradient>
  </defs>
  <path d="${badgeD}" transform="translate(4 4)" fill="url(#winBadgeBg)" stroke="${PALETTE.winBadgeRim}" stroke-opacity="0.52" stroke-width="2" />
  <g transform="translate(11 11) scale(1.75)">
    <path d="M16.9 6.3A7.6 7.6 0 0 0 11.4 4.1C6.8 4.1 3.6 7.4 3.6 12c0 4.6 3.2 7.9 7.8 7.9 2.1 0 4.1-.8 5.5-2.2" stroke="#F8FAFC" stroke-width="3.2" stroke-linecap="round" />
    <rect x="12.6" y="9.1" width="8.0" height="5.8" rx="2.1" fill="url(#winCore)" />
  </g>
</svg>
`
  return { svg, width: side, height: side }
}

// ── 光栅化 ───────────────────────────────────────────────────────
function raster(svgPath, outPath, width, height = width) {
  const result = spawnSync(
    'rsvg-convert',
    ['-w', String(width), '-h', String(height), '-o', outPath, svgPath],
    { encoding: 'utf8' },
  )
  if (result.error?.code === 'ENOENT') {
    fail('找不到 rsvg-convert，请先安装：brew install librsvg')
  }
  if (result.status !== 0) fail(`rsvg-convert 失败：${result.stderr || result.status}`)
}

function fail(message) {
  process.stdout.write(`✗ ${message}\n`)
  process.exit(1)
}

function line(text) {
  process.stdout.write(`${text}\n`)
}

// ── 主流程 ───────────────────────────────────────────────────────
fs.mkdirSync(iconsDir, { recursive: true })

const iconSvgPath = path.join(iconsDir, 'icon.svg')
const traySvgPath = path.join(iconsDir, 'tray.svg')
const winTraySvgPath = path.join(iconsDir, 'tray-win.svg')
const tray = traySvg()
const winTray = winTraySvg()
fs.writeFileSync(iconSvgPath, iconSvg())
fs.writeFileSync(traySvgPath, tray.svg)
fs.writeFileSync(winTraySvgPath, winTray.svg)
line(`✓ 矢量源：${path.relative(repoRoot, iconSvgPath)} / tray.svg / tray-win.svg`)

// 1) iconset（iconutil 要求的固定命名）
const iconset = path.join(iconsDir, 'icon.iconset')
fs.rmSync(iconset, { recursive: true, force: true })
fs.mkdirSync(iconset, { recursive: true })
const entries = [
  ['icon_16x16.png', 16],
  ['icon_16x16@2x.png', 32],
  ['icon_32x32.png', 32],
  ['icon_32x32@2x.png', 64],
  ['icon_128x128.png', 128],
  ['icon_128x128@2x.png', 256],
  ['icon_256x256.png', 256],
  ['icon_256x256@2x.png', 512],
  ['icon_512x512.png', 512],
  ['icon_512x512@2x.png', 1024],
]
for (const [name, size] of entries) raster(iconSvgPath, path.join(iconset, name), size)
line(`✓ 光栅化 ${entries.length} 个尺寸`)

// 2) .icns
execFileSync('iconutil', ['-c', 'icns', iconset, '-o', path.join(iconsDir, 'icon.icns')])
fs.rmSync(iconset, { recursive: true, force: true })
line('✓ icon.icns')

// 3) 壳运行时用的 PNG（tauri.conf 的 icon 列表 + 托盘：macOS 模板图 / Windows 徽章）
raster(iconSvgPath, path.join(iconsDir, 'icon.png'), 512)
raster(traySvgPath, path.join(iconsDir, 'tray.png'), tray.width, tray.height)
raster(winTraySvgPath, path.join(iconsDir, 'tray-win.png'), winTray.width, winTray.height)
line(`✓ icon.png (512) / tray.png (${tray.width}×${tray.height}) / tray-win.png (${winTray.width}×${winTray.height})`)

// 4) .ico（Windows：窗口图标 / 资源管理器 / NSIS 安装器）
const icoPath = path.join(iconsDir, 'icon.ico')
const icoSizes = [16, 32, 48, 64, 128, 256]
const icoBuffer = packIco(
  icoSizes.map((size) => {
    const file = path.join(iconsDir, `.ico-${size}.png`)
    raster(iconSvgPath, file, size)
    const bytes = fs.readFileSync(file)
    fs.rmSync(file, { force: true })
    return { size, bytes }
  }),
)
fs.writeFileSync(icoPath, icoBuffer)
line(`✓ icon.ico (${icoSizes.join('/')}，PNG-in-ICO)`)
line('\n完成。重新打包：pnpm app:local')

/**
 * PNG-in-ICO 封装（ICONDIR + ICONDIRENTRY + 各尺寸 PNG 数据）。
 * 宽/高字段 0 表示 256（1 字节装不下）。
 */
function packIco(images) {
  const header = Buffer.alloc(6)
  header.writeUInt16LE(0, 0) // reserved
  header.writeUInt16LE(1, 2) // type = icon
  header.writeUInt16LE(images.length, 4)

  const entries = []
  let offset = 6 + images.length * 16
  for (const { size, bytes } of images) {
    const entry = Buffer.alloc(16)
    entry[0] = size >= 256 ? 0 : size
    entry[1] = size >= 256 ? 0 : size
    entry[2] = 0 // 调色板数（真彩为 0）
    entry[3] = 0 // reserved
    entry.writeUInt16LE(1, 4) // planes
    entry.writeUInt16LE(32, 6) // bit count
    entry.writeUInt32LE(bytes.length, 8)
    entry.writeUInt32LE(offset, 12)
    entries.push(entry)
    offset += bytes.length
  }
  return Buffer.concat([header, ...entries, ...images.map((image) => image.bytes)])
}
