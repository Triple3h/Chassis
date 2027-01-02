#!/usr/bin/env node
/**
 * Windows 自用打包（绿色版目录 + zip，对齐 macOS 的 `app:local` 思路）：
 *   1. cargo build --release（壳；内核与插件由 build-all.mjs 编好）
 *   2. 组装 dist-app/Chassis-win/（Chassis.exe + resources/{kernel,ui,builtin-plugins}）
 *   3. 压成 dist-app/Chassis-<version>-win-<arch>.zip（壳自更新通道用）
 *   4. makensis 打 dist-app/Chassis-<version>-win-<arch>-setup.exe（对外分发主形态，
 *      每用户安装、覆盖更新旧版本，见 scripts/installer.nsi；需要 NSIS）
 *
 * 资源布局与**壳的查找顺序**一一对应（`apps/shell/src/sidecar.rs::kernel_entry`）：
 *   <exe 目录>/resources/kernel/launcher-kernel.exe
 * 未安装（绿色版）时 Tauri 的 `resource_dir()` 就是 exe 所在目录。
 *
 * 用法（Windows 主机）：node scripts/pack-win.mjs [--skip-build]
 *   --skip-build  跳过构建，只重新组装 / 重新压缩
 */
import { execFileSync, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import fs from 'node:fs'
import path from 'node:path'
import { findMakensis } from './lib/windowsEnv.mjs'
import { assembleResources } from './lib/resources.mjs'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const shellDir = path.join(repoRoot, 'apps', 'shell')
const APP_NAME = 'Chassis'
const outDir = path.join(repoRoot, 'dist-app', `${APP_NAME}-win`)
const skipBuild = process.argv.includes('--skip-build')

function line(text) {
  process.stdout.write(`${text}\n`)
}

function run(cmd, args, cwd) {
  execFileSync(cmd, args, { stdio: 'inherit', cwd })
}

function fail(message) {
  line(`✗ ${message}`)
  process.exit(1)
}

if (process.platform !== 'win32') {
  fail('这个脚本要在 Windows 上跑（需要 .exe 产物与 Compress-Archive）；macOS 用 pnpm app:local')
}

// 1) 构建：内核 / UI / 插件（build-all）→ 资源就位；壳单独编（含 .exe 名称）
if (!skipBuild) {
  line('▶ 构建 kernel / ui / plugins')
  run(process.execPath, [path.join(repoRoot, 'scripts', 'build-all.mjs')])
}
const { pluginCount } = assembleResources(repoRoot)
line(`✓ 资源就位（内置插件 ${pluginCount} 个）`)

if (!skipBuild) {
  line('▶ cargo build --release（壳；首次约 5–15 分钟）')
  run('cargo', ['build', '--release', '--manifest-path', path.join(shellDir, 'Cargo.toml')])
}

const shellExe = path.join(shellDir, 'target', 'release', 'launcher-shell.exe')
if (!fs.existsSync(shellExe)) {
  fail(`找不到壳产物：${shellExe}（先跑 pnpm build 或去掉 --skip-build）`)
}

// 2) 组装绿色版目录
fs.rmSync(outDir, { recursive: true, force: true })
fs.mkdirSync(outDir, { recursive: true })
fs.copyFileSync(shellExe, path.join(outDir, `${APP_NAME}.exe`))

const iconSrc = path.join(shellDir, 'icons', 'icon.ico')
if (fs.existsSync(iconSrc)) fs.copyFileSync(iconSrc, path.join(outDir, 'icon.ico'))

for (const name of ['kernel', 'ui', 'builtin-plugins']) {
  const from = path.join(shellDir, 'resources', name)
  if (fs.existsSync(from)) fs.cpSync(from, path.join(outDir, 'resources', name), { recursive: true })
}
line(`✓ 组装完成：${path.relative(repoRoot, outDir)}`)

// 视图构建会先清空 dist，不能在脚本尚未复制时把半成品装进 ZIP。
const sourcePlugins = path.join(repoRoot, 'plugins')
for (const id of fs.readdirSync(sourcePlugins)) {
  const source = path.join(sourcePlugins, id, 'package.json')
  if (!fs.existsSync(source)) continue
  const manifest = JSON.parse(fs.readFileSync(source, 'utf8'))
  const packaged = path.join(outDir, 'resources', 'builtin-plugins', id)
  const files = ['package.json', ...manifest.commands.map(cmd => cmd.mode === 'view' ? 'index.html' : cmd.name + '.exe')]
  for (const file of new Set(files)) {
    const entry = path.join(packaged, file)
    if (!fs.statSync(entry, { throwIfNoEntry: false })?.isFile()) fail(`插件 ${id} 缺少 ${file}，请完成构建后再打包`)
  }
}

// 静态 CRT 校验：`.cargo/config.toml` 给 windows 目标开了 `+crt-static`。动态链接的产物
// 导入表里留着 vcruntime140*.dll / msvcp140.dll，干净 Windows 上双击就报「找不到
// VCRUNTIME140_1.dll」（2026-09-21 同事机器复现）。CI 机器自带 VC++ 运行库、测不出来，
// 所以打包时扫一遍产物兜底 —— 配置被 RUSTFLAGS 之类覆盖时，这一步就会红。
function assertStaticCrt(file) {
  const text = fs.readFileSync(file).toString('latin1').toLowerCase()
  const hit = ['vcruntime140', 'msvcp140'].find((name) => text.includes(name))
  if (hit) {
    fail(`${path.relative(repoRoot, file)} 仍依赖 ${hit}*.dll —— 静态 CRT 未生效（见 .cargo/config.toml）`)
  }
}

function collectExe(dir) {
  if (!fs.existsSync(dir)) return []
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) return collectExe(full)
    return entry.name.toLowerCase().endsWith('.exe') ? [full] : []
  })
}

const crtExes = [path.join(outDir, `${APP_NAME}.exe`), ...collectExe(path.join(outDir, 'resources'))]
for (const exe of crtExes) assertStaticCrt(exe)
line(`✓ 静态 CRT 校验通过（${crtExes.length} 个 .exe 均不依赖 VC++ 运行库）`)

// 3) 压缩（PowerShell 自带 Compress-Archive，不引第三方依赖）
const arch = process.arch === 'arm64' ? 'arm64' : 'x64'
const version = appVersion()
const zipPath = path.join(repoRoot, 'dist-app', `${APP_NAME}-${version}-win-${arch}.zip`)
const pendingZip = zipPath.replace(/\.zip$/, `.${process.pid}.partial.zip`)
const compress = spawnSync(
  'powershell',
  [
    '-NoProfile',
    '-NonInteractive',
    '-Command',
    "$ErrorActionPreference = 'Stop'; Compress-Archive -Path (Join-Path $env:CHASSIS_PACK_SOURCE '*') -DestinationPath $env:CHASSIS_PACK_ZIP -Force",
  ],
  { stdio: 'inherit', env: { ...process.env, CHASSIS_PACK_SOURCE: outDir, CHASSIS_PACK_ZIP: pendingZip } },
)
if (compress.status !== 0) fail('Compress-Archive 失败')
fs.renameSync(pendingZip, zipPath)

// 4) 安装器（NSIS）：对外分发的主形态，覆盖安装旧版本；zip 保留给壳自更新通道
const setupPath = path.join(repoRoot, 'dist-app', `${APP_NAME}-${version}-win-${arch}-setup.exe`)
const hasInstaller = buildInstaller(setupPath)

line('')
if (hasInstaller) line(`✓ 推荐安装包：${path.relative(repoRoot, setupPath)}`)
line(`  绿色版：${path.relative(repoRoot, outDir)}`)
line(`  自更新包：${path.relative(repoRoot, zipPath)}`)
line(`  绿色版需完整解压，保留 resources 目录后双击 ${APP_NAME}.exe（需要 WebView2）`)
line(`  数据目录：%APPDATA%\\${APP_NAME}`)
line('  权限：截取选中文本用 UI Automation（无需授权）；hosts 写入走 UAC 授权框')

function buildInstaller(outFile) {
  const makensis = findMakensis()
  if (!makensis) {
    // CI 必须产出安装器；本地缺 NSIS 只提示（choco install nsis）
    if (process.env.CI) fail('找不到 makensis（NSIS）：CI 上先 choco install nsis -y')
    line('! 未找到 NSIS（makensis），跳过安装器；安装后重跑：choco install nsis -y')
    return false
  }
  const [core] = version.split('-')
  const quad = `${core}.0`.split('.').slice(0, 4).join('.')
  const pendingExe = outFile.replace(/\.exe$/, `.${process.pid}.partial.exe`)
  const iconFile = path.join(outDir, 'icon.ico')
  run(
    makensis,
    [
      '/V2',
      '/INPUTCHARSET', 'UTF8',
      `/DVERSION=${version}`,
      `/DVERSION_QUAD=${quad}`,
      `/DARCH=${arch}`,
      `/DSRC_DIR=${outDir}`,
      `/DOUT_FILE=${pendingExe}`,
      `/DICON_FILE=${iconFile}`,
      path.join(repoRoot, 'scripts', 'installer.nsi'),
    ],
    repoRoot,
  )
  if (!fs.statSync(pendingExe, { throwIfNoEntry: false })?.size) fail('makensis 未产出安装器')
  fs.renameSync(pendingExe, outFile)
  return true
}

/**
 * 壳版本：**唯一维护点是根 `version.json`**（根 `package.json` 的 version 是内部包版本、不发布、会漂移 ——
 * 曾经读它，导致 Windows 包名停在 0.1.0，与更新索引里的版本对不上）。
 */
function appVersion() {
  const manifest = JSON.parse(fs.readFileSync(path.join(repoRoot, 'version.json'), 'utf8'))
  if (!manifest.app) fail('version.json 里没有 app 版本')
  return manifest.app
}
