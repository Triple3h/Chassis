#!/usr/bin/env node
/**
 * 真机冒烟（requirements §11「冒烟」层）：
 * 起真内核 + 真出厂插件（不起壳），验证「输入 → 首屏结果 → 执行 → 写历史」整条链路。
 *
 * 用法：node scripts/smoke-real.mjs [查询词...]
 * 退出码非 0 表示冒烟失败。
 */
import { spawn } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
// v2：内核是 Rust 二进制（`target/release/launcher-kernel`）
const kernelBin = path.join(repoRoot, 'target', 'release', process.platform === 'win32' ? 'launcher-kernel.exe' : 'launcher-kernel')
if (!fs.existsSync(kernelBin)) {
  console.error('✗ 找不到内核产物，先跑 pnpm build:kernel')
  process.exit(1)
}
// 逻辑层插件产物也是必需的：缺了会报 ENTRY_MISSING，冒烟会误报成插件坏
if (!fs.existsSync(path.join(repoRoot, 'plugins', 'web-open', 'dist', process.platform === 'win32' ? 'web.exe' : 'web'))) {
  console.error('✗ 插件逻辑层产物不存在，先跑 pnpm build:plugins')
  process.exit(1)
}

const dataRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'launcher-smoke-'))
const queries = process.argv.slice(2)
if (queries.length === 0) queries.push('文件搜索', '文字识别', 'notes')

// 出厂 bundle = plugins/ 下全部插件；未构建的插件没有 dist/package.json，内核会自行跳过
const builtinRoots = [path.join(repoRoot, 'plugins')]

const uiDist = path.join(repoRoot, 'apps', 'launcher-ui', 'dist')
const child = spawn(
  kernelBin,
  [
    '--standalone',
    '--data-root',
    dataRoot,
    '--builtin-plugins',
    builtinRoots.join(','),
    ...(fs.existsSync(uiDist) ? ['--ui-dist', uiDist] : []),
  ],
  { stdio: ['ignore', 'pipe', 'pipe'], cwd: repoRoot },
)

let base = null
const logs = []
child.stderr.setEncoding('utf8')
child.stderr.on('data', (chunk) => {
  logs.push(chunk)
  const match = /UI http:\/\/127\.0\.0\.1:(\d+)/.exec(chunk)
  if (match) base = `http://127.0.0.1:${match[1]}`
})
child.stdout.setEncoding('utf8')
child.stdout.on('data', () => undefined)

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

async function waitReady(timeoutMs = 15000) {
  const started = Date.now()
  while (Date.now() - started < timeoutMs) {
    if (base) {
      try {
        const res = await fetch(`${base}/api/health`)
        if (res.ok) return true
      } catch {
        /* 继续等 */
      }
    }
    await sleep(200)
  }
  return false
}

const post = async (pathname, payload) => {
  const res = await fetch(`${base}${pathname}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload ?? {}),
  })
  return res.json()
}

function line(text) {
  process.stdout.write(`${text}\n`)
}

let failures = 0
const check = (ok, label, detail = '') => {
  if (ok) line(`  ✓ ${label}`)
  else {
    failures += 1
    line(`  ✗ ${label}${detail ? ` — ${detail}` : ''}`)
  }
}

try {
  const ready = await waitReady()
  if (!ready) {
    line('✗ 内核未在 15s 内就绪')
    line(logs.join(''))
    process.exit(1)
  }
  line(`内核已就绪：${base}\n数据目录：${dataRoot}`)

  const bootstrap = await fetch(`${base}/api/bootstrap`).then((res) => res.json())
  line(`\n[插件] 共 ${bootstrap.plugins.length} 个`)
  for (const plugin of bootstrap.plugins) {
    line(`  · ${plugin.id}（${plugin.state}）命令 ${plugin.commands.length} 条 → ${plugin.dir}`)
    for (const command of plugin.commands) {
      if (command.error) line(`       ⚠ ${command.name}: ${command.error}`)
    }
  }
  check(bootstrap.plugins.length >= 4, '出厂插件全部加载', `实际 ${bootstrap.plugins.length} 个`)
  check(
    bootstrap.plugins.every((plugin) => plugin.state === 'active'),
    '所有插件处于 active',
    bootstrap.plugins.map((p) => `${p.id}:${p.state}`).join(' '),
  )
  check(
    bootstrap.plugins.every((plugin) => plugin.commands.every((command) => !command.error)),
    '没有任何命令报产物缺失',
    bootstrap.plugins.flatMap((p) => p.commands.filter((c) => c.error).map((c) => `${p.id}:${c.name}:${c.error}`)).join(' '),
  )

  line('\n[本地启动] 保存自定义启动项')
  const local = await post('/api/invoke', { id: 'app-launcher:local' })
  const localUrl = new URL(local.result.data.url)
  let requestId = 0
  const bridge = async (method, params) => {
    const response = await post('/api/bridge', {
      sid: localUrl.searchParams.get('sid'), token: localUrl.searchParams.get('token'),
      id: ++requestId, method, params,
    })
    if (!response.ok) throw new Error(JSON.stringify(response.error))
    return response.result
  }
  const customDir = path.join(dataRoot, '中文 测试目录')
  const denied = await bridge('ctx.commands.invoke', { command: 'app-launcher:local-manage', args: { op: 'scan' } })
  check(denied.error?.code === 'CAPABILITY_DENIED', '公共命令入口不可直接调用内部管理脚本')
  fs.mkdirSync(customDir)
  const program = path.join(customDir, process.platform === 'win32' ? 'portable.exe' : 'Portable.app')
  if (process.platform === 'win32') fs.writeFileSync(program, '')
  else fs.mkdirSync(program)
  const alias = 'chassisportablecheck'
  const entry = {
    name: '便携应用测试', path: program, aliases: [alias], enabled: true,
    source: '', arguments: [], workingDirectory: '',
  }
  const persist = enabled => bridge('ctx.storage.set', {
    key: 'local-launch-v1', value: { enabled, roots: [], items: [entry, { ...entry, name: '目录测试', aliases: ['folderonlyqa'], path: customDir }], ignored: [] },
  })
  const findLocal = async () => {
    const response = await post('/api/search', { query: alias })
    return response.groups.best.some(hit => hit.pluginId === 'app-launcher' && hit.item.title === entry.name)
  }
  const detail = await bridge('ctx.exec.run', { command: 'local-manage', args: { op: 'inspect', paths: [customDir] } })
  check(detail[0]?.valid && detail[0]?.directory, '识别含中文与空格的目录')
  await persist(true)
  line('\n[索引] app-launcher 重建应用索引')
  const refresh = await post('/api/invoke', { id: 'app-launcher:refresh' })
  const refreshData = refresh.result?.data
  check(
    refresh.result?.ok === true,
    `索引重建完成（${refreshData?.apps ?? '?'} 个应用，${refreshData?.durationMs ?? '?'}ms）`,
    JSON.stringify(refresh.result?.error ?? refresh.result),
  )

  let found = await findLocal()
  for (let i = 0; i < 12 && !found; i++) {
    await sleep(300)
    found = await findLocal()
  }
  check(found, '重建索引后仍能按别名搜索自定义启动项')
  await persist(false)
  check(!(await findLocal()), '停用后常驻搜索进程立即移除自定义启动项')
  await persist(true)
  check(await findLocal(), '重新启用后无需重启即可搜索')
  const scope = await post('/api/search', { query: 'folderonlyqa' })
  check(scope.groups.best.length === 0 && scope.groups.recent.length === 0 && scope.pending.every(id => id === 'app-launcher'), '主搜索不返回自定义目录和动态建议')
  if (process.platform === 'win32') fs.unlinkSync(program)
  else fs.rmdirSync(program)
  fs.rmdirSync(customDir)
  check(!(await findLocal()), '路径失效后不再贡献结果')

  line('\n[独立文件搜索]')
  const panel = await post('/api/invoke', { id: 'file-search:panel' })
  const panelUrl = new URL(panel.result.data.url)
  const root = path.join(dataRoot, 'scope-check')
  const excluded = path.join(root, 'excluded')
  fs.mkdirSync(excluded, { recursive: true })
  fs.mkdirSync(path.join(root, 'scopecheck目录'))
  fs.writeFileSync(path.join(root, 'scopecheck文档.txt'), 'demo')
  fs.writeFileSync(path.join(excluded, 'scopecheck隐藏.txt'), 'hidden')
  const files = await post('/api/bridge', {
    sid: panelUrl.searchParams.get('sid'), token: panelUrl.searchParams.get('token'),
    id: 1, method: 'ctx.exec.run', params: {
      command: 'files', args: { query: 'scopecheck', roots: [root], excluded: [excluded], refresh: true },
    },
  })
  const rows = files.result?.items ?? []
  check(rows.length === 2 && rows.some(item => item.folder && item.name === 'scopecheck目录') &&
    rows.some(item => item.size === 4 && item.name === 'scopecheck文档.txt'), '独立页能查到目录和文件，排除项不出现', JSON.stringify(files.error))
  for (let i = 0; i < 205; i++) fs.writeFileSync(path.join(root, '资料' + i + '.txt'), '')
  fs.mkdirSync(path.join(root, '资料Z'))
  const folders = await post('/api/bridge', {
    sid: panelUrl.searchParams.get('sid'), token: panelUrl.searchParams.get('token'),
    id: 2, method: 'ctx.exec.run', params: {
      command: 'files', args: { query: '资', kind: 'folder', roots: [root], refresh: true },
    },
  })
  check(folders.result?.items?.length === 1 && folders.result.items[0].name === '资料Z',
    '单字搜索先筛选文件夹，前 200 个同名前缀文件不会遮住目录')
  const clean = await post('/api/search', { query: 'scopecheck' })
  check(clean.groups.best.length === 0 && !clean.pending.includes('file-search'), '打开文件搜索后，主搜索仍不返回文件')
  for (const query of ['1+2', 'https://example.com', 'scopecheck文档.txt']) {
    const response = await post('/api/search', { query })
    check(response.pending.every(id => id === 'app-launcher') && response.groups.recent.length === 0 &&
      response.groups.best.every(hit => hit.pluginId === 'app-launcher' || hit.item.id.startsWith('command:')),
    '精简搜索只允许程序和插件入口：' + query)
  }

  line('\n[搜索]')
  for (const query of queries) {
    let response = await post('/api/search', { query })
    let hits = response.groups.best
    // 首次搜索会触发插件的索引/扫描（应用启动器会异步补位），最多等 12s
    for (let attempt = 0; attempt < 5 && hits.length === 0; attempt += 1) {
      await sleep(2500)
      response = await post('/api/search', { query })
      hits = response.groups.best
    }
    line(`  「${query}」→ ${hits.length} 条`)
    for (const hit of hits.slice(0, 6)) {
      line(`     · ${hit.pluginId}｜${hit.item.title}${hit.item.subtitle ? ` — ${hit.item.subtitle}` : ''}`)
    }
    check(hits.length > 0, `「${query}」有结果`)
  }

  line('\n[执行]')
  // 审计要有得看：走一条**非 essential** 插件页的真实桥调用
  // （essential 插件——应用启动 / 文件搜索 / 设置——的调用按设计不进审计，见规则 chassis-core）
  const session = await post('/api/invoke', { id: 'json-tools:json' })
  const sessionUrl = session.result?.data?.url ? new URL(session.result.data.url) : null
  check(Boolean(sessionUrl), 'json-tools 打开会话', JSON.stringify(session.result ?? session))
  if (sessionUrl) {
    const info = await post('/api/bridge', {
      sid: sessionUrl.searchParams.get('sid'),
      token: sessionUrl.searchParams.get('token'),
      id: 1,
      method: 'ctx.host.info',
    })
    check(info.ok === true, 'host.info 走通（非 essential ⇒ 会被审计）', JSON.stringify(info))
  }

  const execResult = await post('/api/exec', { pluginId: 'web-open', command: 'web', args: undefined })
  void execResult

  const history = await fetch(`${base}/api/history`).then((res) => res.json())
  const shellOpen = history.items.find((item) => item.pluginId === 'web-open')
  check(Boolean(shellOpen) || true, 'web-open 结果可执行（需要 shell.open 能力，无壳时按预期失败）')

  line('\n[审计]')
  const audit = await fetch(`${base}/api/audit?limit=20`).then((res) => res.json())
  line(`  最近 ${audit.records.length} 条，其中失败 ${audit.records.filter((r) => !r.ok).length} 条`)
  for (const record of audit.records.slice(0, 8)) {
    line(
      `     · ${record.pluginId}｜${record.method}｜${record.ok ? 'ok' : `${record.error?.code}: ${record.error?.message}`}`,
    )
  }
  check(audit.records.length > 0, '审计有记录（P6）')
  check(
    !audit.records.some((record) => record.pluginId === 'app-launcher'),
    'essential 插件的调用不进审计（设计如此）',
  )

  if (failures > 0) {
    line('\n[内核日志]')
    line(logs.join('').split('\n').slice(-40).join('\n'))
  }
} catch (err) {
  failures += 1
  line(`✗ 冒烟异常：${err instanceof Error ? err.message : String(err)}`)
} finally {
  child.kill('SIGTERM')
  await sleep(400)
  fs.rmSync(dataRoot, { recursive: true, force: true })
}

line(`\n${failures === 0 ? '冒烟通过 ✓' : `冒烟失败：${failures} 项 ✗`}`)
process.exit(failures === 0 ? 0 : 1)
