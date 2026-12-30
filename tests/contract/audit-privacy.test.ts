/**
 * 审计隐私契约（OCR-01）：插件交给宿主的剪贴板文本、存储值等敏感内容
 * 不得进入内存审计、磁盘审计文件、导出日志或内核日志。
 *
 * 采用合成测试串，覆盖成功 / 失败路径与删除后的导出；只验证通用数据最小化，
 * 不依赖任何 OCR 专属判断。
 */
import fsp from 'node:fs/promises'
import path from 'node:path'
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness, repoRoot } from '../helpers/harness'

const SECRET = 'OCR_AUDIT_SECRET_20261228'
const SECRET_FAILURE = 'OCR_AUDIT_SECRET_FAIL_20261228'
const HISTORY_KEY = 'ocr:history'

const h = await createHarness({
  label: 'audit-privacy',
  fixtures: ['echo-plugin'],
  builtinRoots: [path.join(repoRoot, 'plugins')],
  fakeShell: true,
})

function jsonOf(value: unknown): string {
  return JSON.stringify(value)
}

async function auditDiskText(): Promise<string> {
  const dir = path.join(h.dataRoot, 'logs')
  const names = (await fsp.readdir(dir).catch(() => [])).filter((name) => /^audit-\d{4}-\d{2}-\d{2}\.jsonl$/.test(name))
  const chunks = await Promise.all(names.map((name) => fsp.readFile(path.join(dir, name), 'utf-8')))
  return chunks.join('\n')
}

test('复制识别结果：审计只记长度，不记原文', async () => {
  const { sid, token } = await h.openSession('ocr', 'ocr')
  const result = await h.bridge(sid, token, 'ctx.clipboard.writeText', { text: SECRET })
  assertEqual(result.ok, true, `剪贴板写入应成功：${JSON.stringify(result.error ?? {})}`)

  const rows = (await h.audit(500)).filter((row) => row.pluginId === 'ocr' && row.method === 'ctx.clipboard.writeText')
  assert(rows.length >= 1, '应记录剪贴板写入审计')
  const latest = rows[0]!
  assertEqual(latest.ok, true)
  const args = String(latest.truncatedArgs ?? '')
  assert(args.includes('textLength'), `应记录文字长度摘要：${args}`)
  assert(!jsonOf(latest).includes(SECRET), `审计记录不得包含原文：${jsonOf(latest)}`)
  assertEqual((latest as Record<string, unknown>).capability, 'clipboard.write')
})

test('保存历史与读取/删除：审计只记键名和数据大小，不记存储值', async () => {
  const { sid, token } = await h.openSession('ocr', 'ocr')
  const stored = await h.bridge(sid, token, 'ctx.storage.set', {
    key: HISTORY_KEY,
    value: [{ id: 'h1', text: SECRET, createdAt: 1 }],
  })
  assertEqual(stored.ok, true, `保存历史应成功：${JSON.stringify(stored.error ?? {})}`)

  const read = await h.bridge(sid, token, 'ctx.storage.get', { key: HISTORY_KEY })
  assertEqual(read.ok, true)
  assertEqual((read.result as { text?: string }[] | undefined)?.[0]?.text, SECRET, '存储读取本身正常返回数据')

  const removed = await h.bridge(sid, token, 'ctx.storage.remove', { key: HISTORY_KEY })
  assertEqual(removed.ok, true)

  const rows = (await h.audit(500)).filter((row) => row.pluginId === 'ocr' && row.method.startsWith('ctx.storage.'))
  const setRow = rows.find((row) => row.method === 'ctx.storage.set')
  assert(setRow, '应记录 storage.set 审计')
  const setArgs = String(setRow!.truncatedArgs ?? '')
  assert(setArgs.includes(HISTORY_KEY), `非敏感存储键应保留：${setArgs}`)
  assert(setArgs.includes('bytes'), `应记录值大小：${setArgs}`)
  for (const row of rows) {
    assert(!jsonOf(row).includes(SECRET), `${row.method} 审计不得包含存储值：${jsonOf(row)}`)
  }

  const getRow = rows.find((row) => row.method === 'ctx.storage.get')
  assert(getRow && String(getRow.truncatedArgs ?? '').includes(HISTORY_KEY), 'storage.get 应只记录键名')
})

test('操作失败时同样不记录敏感原文', async () => {
  const { sid, token } = await h.openSession('ocr', 'ocr')
  const badSet = await h.bridge(sid, token, 'ctx.storage.set', { key: '', value: SECRET_FAILURE })
  assertEqual(badSet.ok, false, '空 key 应当失败')
  assertEqual(badSet.error?.code, 'BAD_ARGS')

  // 失败路径带有额外的敏感参数：exec.run 的审计参数必须白名单化，不能原样落盘
  const badExec = await h.bridge(sid, token, 'ctx.exec.run', {
    command: 'not-exists',
    args: { secret: SECRET_FAILURE, text: SECRET_FAILURE },
  })
  assertEqual(badExec.ok, false)

  const rows = (await h.audit(500)).filter((row) => row.pluginId === 'ocr')
  const failed = rows.filter((row) => !row.ok)
  assert(failed.some((row) => row.method === 'ctx.storage.set'), '失败调用也应留审计')
  assert(failed.some((row) => row.method === 'ctx.exec.run'), '失败脚本调用也应留审计')
  for (const row of rows) {
    assert(!jsonOf(row).includes(SECRET_FAILURE), `失败审计不得包含敏感参数：${jsonOf(row)}`)
  }
  assert(!h.logs().includes(SECRET_FAILURE), '内核日志不得包含失败参数原文')
})

test('磁盘审计、导出日志与内核日志均不包含合成敏感串', async () => {
  // 删除历史后，已有审计记录仍应保持脱敏；导出全部日志也不得重新拼出原文
  const { sid, token } = await h.openSession('ocr', 'ocr')
  await h.bridge(sid, token, 'ctx.storage.remove', { key: HISTORY_KEY }).catch(() => undefined)

  const memory = await h.audit(500)
  assert(!jsonOf(memory).includes(SECRET), '内存审计列表不得包含原文')
  assert(!jsonOf(memory).includes(SECRET_FAILURE), '内存审计列表不得包含失败参数')

  const disk = await auditDiskText()
  assert(disk.length > 0, '审计文件应已落盘')
  assert(!disk.includes(SECRET), '磁盘审计文件不得包含原文')
  assert(!disk.includes(SECRET_FAILURE), '磁盘审计文件不得包含失败参数')

  const settings = await h.openSession('internal-settings', 'settings')
  const exported = await h.bridge(settings.sid, settings.token, 'ctx.settings.exportLogs', { scope: 'all' })
  assertEqual(exported.ok, true, `导出日志失败：${JSON.stringify(exported.error ?? {})}`)
  const payload = exported.result as { path?: string }
  assert(payload.path, '导出日志应返回文件路径')
  const text = await fsp.readFile(payload.path!, 'utf-8')
  assert(!text.includes(SECRET), '导出日志不得包含剪贴板/历史原文')
  assert(!text.includes(SECRET_FAILURE), '导出日志不得包含失败参数')

  assert(!h.logs().includes(SECRET), '内核日志不得包含剪贴板/历史原文')
  assert(!h.logs().includes(SECRET_FAILURE), '内核日志不得包含失败参数')
})

test('其他插件审计功能正常：方法、结果、能力与安全摘要仍保留', async () => {
  const { sid, token } = await h.openSession('echo-plugin', 'echo')
  const before = (await h.audit(500)).length
  const read = await h.bridge(sid, token, 'ctx.clipboard.readText')
  assertEqual(read.ok, true, `读取剪贴板应成功：${JSON.stringify(read.error ?? {})}`)
  const write = await h.bridge(sid, token, 'ctx.clipboard.writeText', { text: 'other-plugin-note' })
  assertEqual(write.ok, true)
  const rows = (await h.audit(500)).slice(0, Math.max(1, (await h.audit(500)).length - before))
  const readRow = rows.find((row) => row.pluginId === 'echo-plugin' && row.method === 'ctx.clipboard.readText')
  const writeRow = rows.find((row) => row.pluginId === 'echo-plugin' && row.method === 'ctx.clipboard.writeText')
  assert(readRow, '其他插件剪贴板读取仍需审计')
  assert(writeRow, '其他插件剪贴板写入仍需审计')
  assertEqual(readRow!.ok, true)
  assertEqual(readRow!.capability, 'clipboard.read')
  assert(!jsonOf(readRow).includes('other-plugin-note'))
  assert(!jsonOf(writeRow).includes('other-plugin-note'), '写入摘要不应包含正文')
  assert(String(writeRow!.truncatedArgs ?? '').includes('textLength'), '写入摘要应保留长度')
})

const failed = await run('审计隐私（OCR-01）')
await h.stop()
if (failed > 0) process.exit(1)
