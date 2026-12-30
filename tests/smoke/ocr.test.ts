/**
 * OCR 真内核冒烟（OCR-07）：
 * 通过真内核拉起已构建的 `ocr` 出厂插件脚本 `recognize`，对自行生成的固定测试图
 * （Chassis OCR Test / 文字识别测试 / 1234567890 / Hello World）做真实系统 OCR 识别。
 *
 * - 缺少系统 OCR 语言包/引擎的环境明确标记为「未验证（跳过）」，不统计为识别成功；
 * - 断言中英文、数字关键内容出现，不要求不同系统 OCR 引擎逐字符一致。
 */
import fsp from 'node:fs/promises'
import path from 'node:path'
import { assert, assertDeepEqual, assertEqual, run, test } from '../helpers/assert'
import { createHarness, repoRoot } from '../helpers/harness'
import { OCR_FIXTURE_PNG_BASE64 } from '../helpers/ocrFixture'

interface StatusDoc {
  clipboardRead?: boolean
  ok?: boolean
  available?: boolean
  engine?: string
  languages?: Array<{ tag: string; canonical: string; name?: string }>
  error?: { code?: string; message?: string }
}

interface OcrDoc {
  ok?: boolean
  engine?: string
  language?: string
  text?: string
  lines?: unknown[]
  metadata?: { elapsedMs?: number; truncated?: boolean; [key: string]: unknown }
  code?: string
  message?: string
}

const h = await createHarness({ builtinRoots: [path.join(repoRoot, 'plugins')], label: 'ocr-smoke' })
let unverified = 0

test('真内核调用 OCR 识别固定测试图（中 / 英 / 数字）', async () => {
  const { sid, token } = await h.openSession('ocr', 'ocr')
  const statusRes = await h.bridge(sid, token, 'ctx.exec.run', {
    command: 'recognize',
    args: { op: 'status' },
    timeoutMs: 15_000,
  })
  assertEqual(statusRes.ok, true, `OCR 状态查询失败：${JSON.stringify(statusRes.error ?? {})}`)
  const status = statusRes.result as StatusDoc
  assertEqual(status.clipboardRead, true, '默认授权应由宿主注入')
  const languages = status.languages ?? []
  const chinese = languages.find((lang) => (lang.canonical ?? '').toLowerCase().startsWith('zh'))
  if (!status.ok || !status.available || languages.length === 0 || !chinese) {
    unverified += 1
    console.log(
      `  ⚠ 未验证（跳过真实 OCR）：系统没有可用的中文 OCR 语言包或引擎。` +
        `status=${JSON.stringify({ available: status.available, engine: status.engine, languages: languages.map((l) => l.tag), error: status.error })}`,
    )
    return
  }

  const imagePath = path.join(h.dataRoot, 'ocr-fixture.png')
  await fsp.writeFile(imagePath, Buffer.from(OCR_FIXTURE_PNG_BASE64, 'base64'))
  const session = 'smokeocrsession01'
  const runRes = await h.bridge(sid, token, 'ctx.exec.run', {
    command: 'recognize',
    args: { source: 'file', path: imagePath, session, language: chinese.tag },
    timeoutMs: 60_000,
  })
  assertEqual(runRes.ok, true, `recognize 脚本调用失败：${JSON.stringify(runRes.error ?? {})}`)
  const ocr = runRes.result as OcrDoc
  assertEqual(ocr.ok, true, `识别应返回 ok:true：${JSON.stringify(ocr)}`)

  const expectedEngine = process.platform === 'win32' ? 'winrt' : process.platform === 'darwin' ? 'vision' : ''
  if (expectedEngine) assertEqual(ocr.engine, expectedEngine, '引擎标识应与平台一致')
  assert(typeof ocr.language === 'string' && ocr.language.length > 0, '应返回识别语言')
  assert(Array.isArray(ocr.lines) && ocr.lines.length > 0, '应返回行级结果')
  assert(ocr.metadata && typeof ocr.metadata.elapsedMs === 'number', '应返回耗时元数据')

  const text = String(ocr.text ?? '')
  const flat = text.replace(/\s+/g, ' ').trim()
  const lower = flat.toLowerCase()
  console.log(`  ℹ 真实识别（${ocr.engine}/${ocr.language}）：${JSON.stringify(flat)}`)
  for (const keyword of ['chassis', 'ocr', 'test', 'hello', 'world', '1234567890']) {
    assert(lower.includes(keyword), `识别结果缺少英文/数字关键字「${keyword}」：${flat}`)
  }
  assert(flat.includes('文字'), `识别结果缺少中文关键字「文字」：${flat}`)
  assert(flat.includes('识别'), `识别结果缺少中文关键字「识别」：${flat}`)
  assert(flat.includes('测试'), `识别结果缺少中文关键字「测试」：${flat}`)

  if (process.platform === 'win32' && languages.some(item => item.canonical === 'en')) {
    assertDeepEqual(ocr.metadata.recognitionLanguages, [chinese.tag], '手动选择只调用指定语言')
    const mixed = await h.bridge(sid, token, 'ctx.exec.run', {
      command: 'recognize', args: { source: 'file', path: imagePath, session }, timeoutMs: 60_000,
    })
    const result = mixed.result as OcrDoc
    assert(mixed.ok && result.ok && result.language?.includes('+en'), '自动模式应调用中英文引擎')
    assert(typeof result.metadata?.rawText === 'string', '应保留原文供对照')
    assert(result.text?.includes('文字识别测试') && result.text.includes('1234567890'), '自动模式保留中文和数字')
  }

  // 临时图会话接口在真实内核里可用：sweep 正常返回清理计数
  const sweep = await h.bridge(sid, token, 'ctx.exec.run', {
    command: 'grab-clip',
    args: { op: 'sweep', session },
    timeoutMs: 10_000,
  })
  assertEqual(sweep.ok, true, `sweep 调用失败：${JSON.stringify(sweep.error ?? {})}`)
  const sweepDoc = sweep.result as { ok?: boolean; removed?: number; failed?: number }
  assertEqual(sweepDoc.ok, true)
  assertEqual(typeof sweepDoc.removed, 'number')
  assertEqual(sweepDoc.failed, 0)
})

test('拒绝剪贴板后，读取、取图和计数均被拒绝，伪造参数无效，恢复后重新生效', async () => {
  const setDenied = (denied: boolean) => h.pluginAction('setCapability', { id: 'ocr', capability: 'clipboard.read', denied })
  await setDenied(true)
  try {
    const { sid, token } = await h.openSession('ocr', 'ocr')
    const call = async (command: string, args: Record<string, unknown>) => {
      const res = await h.bridge(sid, token, 'ctx.exec.run', { command, args })
      assert(res.ok)
      return res.result as { code?: string; clipboardRead?: boolean; ok?: boolean }
    }
    assertEqual((await call('recognize', { op: 'status' })).clipboardRead, false)
    const spoof = { session: 'deniedtest01', capabilities: ['clipboard.read'] }
    assertEqual((await call('recognize', { ...spoof, source: 'clipboard' })).code, 'CAPABILITY_DENIED')
    for (const op of ['token', 'grab']) {
      assertEqual((await call('grab-clip', { ...spoof, op })).code, 'CAPABILITY_DENIED')
    }
    assertEqual((await call('grab-clip', { ...spoof, op: 'cleanup' })).ok, true)
    assertEqual((await call('recognize', { ...spoof, source: 'file', path: path.join(h.dataRoot, 'missing.png') })).code, 'FILE_NOT_FOUND')
  } finally {
    await setDenied(false)
  }
  const { sid, token } = await h.openSession('ocr', 'ocr')
  const status = await h.bridge(sid, token, 'ctx.exec.run', { command: 'recognize', args: { op: 'status' } })
  assertEqual((status.result as StatusDoc).clipboardRead, true)
})

const failed = await run('OCR 真内核冒烟（OCR-07）')
await h.stop()
if (unverified > 0) console.log(`  ⚠ 未验证项：${unverified}（真实 OCR 因系统缺少语言包被跳过，未计入通过）`)
if (failed > 0) process.exit(1)
