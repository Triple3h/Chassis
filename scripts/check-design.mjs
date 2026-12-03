#!/usr/bin/env node
/**
 * 设计规则检查（零依赖，Node 22）：
 *   R1 裸色值（十六进制 / rgb()/hsl() 字面量）：扫描全部源码与 CSS；
 *      令牌定义（`--*:` 自定义属性）与整个 `packages/ui/styles/theme.css` 不报
 *   R2 Tailwind 任意值（w-/h-/text-[…]/rounded-[…]/duration-[…]）
 *   R3 圆角与时长白名单外的取值
 *
 * 本轮**所有规则只对 plugins/host-manager 报错**；其余目录的命中写进
 * `design/allowlist.json`，作为下一轮工单。目标页命中永远报错，不受 allowlist 豁免。
 *
 *   pnpm design:check               # 校验（目标页零违规、其余命中都已登记、无过期条目）
 *   pnpm design:check -- --write    # 按当前扫描结果重写 allowlist（目标页也写入，便于看差额）
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const target = 'plugins/host-manager/'
const allowlistPath = path.join(repoRoot, 'design/allowlist.json')
const write = process.argv.includes('--write')

const ROOTS = ['apps/launcher-ui/src', 'packages/ui/ui', 'packages/ui/lib', 'packages/ui/styles', 'plugins']
const EXTENSIONS = new Set(['.vue', '.ts', '.html', '.css'])
const SKIP_DIRS = new Set(['node_modules', 'dist', 'target', '.git', '.dev-data', '.codegraph'])

const RADIUS_WHITELIST = new Set(['none', 'xs', 'sm', 'md', 'lg', 'xl', '2xl', '3xl', 'full'])
const DURATION_WHITELIST = new Set(['0', '75', '100', '150', '200', '300', '500', '700', '1000'])

const R2 = /\b(?:min-w|max-w|w|min-h|max-h|h|text|rounded(?:-[trblse]{1,2})?|duration)-\[[^\]]+\]/g
const R3_RADIUS = /\brounded(?:-[trblse]{1,2})?-([a-z0-9]+)\b/g
const R3_DURATION = /\bduration-([a-z0-9]+)\b/g
const R1_HEX = /#[0-9a-fA-F]{3,8}\b/g
const R1_FN = /\b(?:rgba?|hsla?)\(/g

function walk(dir, out = []) {
  if (!fs.existsSync(dir)) return out
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) continue
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) walk(full, out)
    else if (EXTENSIONS.has(path.extname(entry.name))) out.push(full)
  }
  return out
}

function scan() {
  const files = ROOTS.flatMap((root) => walk(path.join(repoRoot, root))).sort()
  const hits = []
  for (const file of files) {
    const rel = path.relative(repoRoot, file).replaceAll('\\', '/')
    const lines = fs.readFileSync(file, 'utf8').split(/\r?\n/)
    const seen = new Map()
    const add = (line, rule, text) => {
      const key = `${rel}|${rule}|${text}`
      const occurrence = (seen.get(key) ?? 0) + 1
      seen.set(key, occurrence)
      hits.push({ file: rel, line, rule, text, key: `${key}|${occurrence}` })
    }
    for (const [index, raw] of lines.entries()) {
      const lineNo = index + 1
      for (const match of raw.matchAll(R2)) add(lineNo, 'R2', match[0])
      for (const match of raw.matchAll(R3_RADIUS)) {
        if (!RADIUS_WHITELIST.has(match[1])) add(lineNo, 'R3', match[0])
      }
      for (const match of raw.matchAll(R3_DURATION)) {
        if (!DURATION_WHITELIST.has(match[1])) add(lineNo, 'R3', match[0])
      }
      const tokenDeclaration = /^\s*--[\w-]+\s*:/.test(raw)
      if (rel !== 'packages/ui/styles/theme.css' && !tokenDeclaration) {
        for (const match of raw.matchAll(R1_HEX)) add(lineNo, 'R1', match[0])
        for (const match of raw.matchAll(R1_FN)) add(lineNo, 'R1', match[0])
      }
    }
  }
  return hits
}

function readAllowlist() {
  try {
    const body = JSON.parse(fs.readFileSync(allowlistPath, 'utf8'))
    return new Set(Array.isArray(body) ? body : body.entries)
  } catch {
    return new Set()
  }
}

const hits = scan()
const targetHits = hits.filter((hit) => hit.file.startsWith(target))
const otherHits = hits.filter((hit) => !hit.file.startsWith(target))

if (write) {
  const entries = hits.map((hit) => hit.key).sort()
  fs.mkdirSync(path.dirname(allowlistPath), { recursive: true })
  fs.writeFileSync(
    allowlistPath,
    `${JSON.stringify({ note: 'design:check 的已知违规（目标页修完前含 internal-store）；只增不改，修一条删一条。', entries }, null, 2)}\n`,
  )
  console.log(`· 已写 design/allowlist.json：${entries.length} 条（目标页 ${targetHits.length} / 其他 ${otherHits.length}）`)
  process.exit(0)
}

const allowlist = readAllowlist()
const currentKeys = new Set(hits.map((hit) => hit.key))
const missing = otherHits.filter((hit) => !allowlist.has(hit.key))
const stale = [...allowlist].filter((key) => !currentKeys.has(key))

for (const hit of targetHits) {
  console.error(`${hit.file}:${hit.line}  ${hit.rule}  ${hit.text}`)
}
for (const hit of missing) {
  console.error(`${hit.file}:${hit.line}  ${hit.rule}  ${hit.text}（未登记）`)
}
for (const key of stale.slice(0, 20)) console.error(`${key}（allowlist 过期）`)
if (stale.length > 20) console.error(`… 另有 ${stale.length - 20} 条过期`)

console.log(
  `· ${targetHits.length} 目标页违规 · ${missing.length} 未登记 · ${stale.length} 过期 · allowlist ${allowlist.size} 条`,
)
const failed = targetHits.length > 0 || missing.length > 0 || stale.length > 0
process.exit(failed ? 1 : 0)
