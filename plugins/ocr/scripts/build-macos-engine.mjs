#!/usr/bin/env node
/**
 * 编译 macOS 原生 OCR 辅助程序（plugins/ocr/swift/*.swift → dist/ocr-engine）。
 *
 * - 仅在 macOS 上编译：Windows / Linux 直接退出 0（不阻塞跨平台构建与 CI）；
 * - 零第三方依赖：仅调用系统自带 swiftc 与 Apple 系统框架（Vision / AppKit / CoreGraphics / ImageIO）；
 * - 不随包携带 OCR 模型或语言数据；
 * - 产物落入 `dist/ocr-engine`（0755），与 `dist/recognize` / `dist/grab-clip` 同目录，
 *   打包 `.app` 时随 `codesign --deep` 统一签名。
 */
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

if (process.platform !== 'darwin') {
  console.log('· 非 macOS 平台，跳过编译 ocr-engine（Swift）')
  process.exit(0)
}

const pluginDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const swiftDir = path.join(pluginDir, 'swift')
const distDir = path.join(pluginDir, 'dist')
const outBin = path.join(distDir, 'ocr-engine')

const sources = fs
  .readdirSync(swiftDir)
  .filter((name) => name.endsWith('.swift'))
  .sort()
  .map((name) => path.join(swiftDir, name))

if (!sources.length) {
  console.error(`✗ 找不到 Swift 源码：${swiftDir}`)
  process.exit(1)
}

fs.mkdirSync(distDir, { recursive: true })

const arch = process.arch === 'arm64' ? 'arm64' : 'x86_64'
// 最低支持 macOS 11（Vision 文本识别 Revision 2 在 macOS 11+ 可用）
const target = `${arch}-apple-macosx11.0`
const moduleCache = path.join(os.tmpdir(), 'chassis-swift-module-cache')
fs.mkdirSync(moduleCache, { recursive: true })

const args = [
  '-O',
  '-swift-version',
  '5',
  '-parse-as-library',
  '-target',
  target,
  '-module-cache-path',
  moduleCache,
  '-framework',
  'AppKit',
  '-framework',
  'CoreGraphics',
  '-framework',
  'Foundation',
  '-framework',
  'ImageIO',
  '-framework',
  'Vision',
  '-o',
  outBin,
  ...sources,
]

const result = spawnSync('swiftc', args, { stdio: 'inherit', cwd: pluginDir })
if (result.error) {
  console.error(`✗ 无法启动 swiftc：${result.error.message}（请安装 Xcode Command Line Tools）`)
  process.exit(1)
}
if (result.status !== 0) {
  console.error('✗ 编译 macOS OCR 辅助程序 ocr-engine 失败')
  process.exit(result.status ?? 1)
}

fs.chmodSync(outBin, 0o755)
const sizeKb = (fs.statSync(outBin).size / 1024).toFixed(0)
console.log(`✓ ocr-engine → dist/ocr-engine（${target}, ${sizeKb} KB）`)
