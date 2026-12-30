import assert from 'node:assert/strict'
import { errorView } from '../src/core/errors'
import {
  excerpt,
  formatBytes,
  formatConfidence,
  formatElapsed,
  hasChineseLanguage,
  isChineseLanguage,
  languageLabel,
  sourceLabel,
} from '../src/core/format'
import {
  DEFAULT_PREFS,
  HISTORY_MAX_ENTRY_CHARS,
  HISTORY_MAX_TOTAL_CHARS,
  makeHistoryEntry,
  parseHistory,
  parsePrefs,
  trimHistory,
} from '../src/core/history'
import { computeStats } from '../src/core/textStats'

let passed = 0
let failed = 0

function test(name: string, fn: () => void) {
  try {
    fn()
    passed++
    console.log(`  ✓ ${name}`)
  } catch (err) {
    failed++
    console.error(`  ✗ ${name}`)
    console.error('   ', err instanceof Error ? err.message : err)
  }
}

console.log('ocr 核心逻辑测试')

test('格式化工具处理字节、耗时、置信度与语言标签', () => {
  assert.equal(formatBytes(0), '0 B')
  assert.equal(formatBytes(1536), '1.5 KB')
  assert.equal(formatBytes(2 * 1024 * 1024), '2.0 MB')
  assert.equal(formatBytes(null), '—')
  assert.equal(formatElapsed(312), '312 ms')
  assert.equal(formatElapsed(1234), '1.23 s')
  assert.equal(formatElapsed(undefined), '—')
  assert.equal(formatConfidence(0.956), '96%')
  assert.equal(formatConfidence(2), '100%')
  assert.equal(formatConfidence(null), '—')
  assert.equal(languageLabel('zh-Hans'), '简体中文')
  assert.equal(languageLabel('zh-Hans+en'), '简体中文 / English')
  assert.equal(languageLabel('fr-FR'), 'fr-FR')
  assert.equal(sourceLabel('screenshot'), '截图')
  assert.equal(sourceLabel('clipboard'), '剪贴板')
  assert.equal(isChineseLanguage('zh-Hans+en'), true)
  assert.equal(isChineseLanguage('en'), false)
  assert.equal(hasChineseLanguage([{ tag: 'en-GB', name: 'English', canonical: 'en' }]), false)
  assert.equal(
    hasChineseLanguage([
      { tag: 'en-GB', name: 'English', canonical: 'en' },
      { tag: 'zh-Hans-CN', name: '简体中文', canonical: 'zh-Hans' },
    ]),
    true,
  )
})

test('摘要压缩空白并按码点截断', () => {
  assert.equal(excerpt('  第一行\n第二行  '), '第一行 第二行')
  assert.equal(excerpt('你好世界', 2), '你好…')
  assert.equal(excerpt('🚀🚀🚀', 2), '🚀🚀…')
  assert.equal(excerpt(''), '')
})

test('错误码映射为可读标题、说明与主操作', () => {
  const engineMissing = errorView({ ok: false, code: 'ENGINE_MISSING', message: '', hint: '' })
  assert.equal(engineMissing.title, 'OCR 引擎不可用')
  assert.equal(engineMissing.action, 'redetect')
  assert.equal(engineMissing.actionLabel, '重新检测')

  const clipboard = errorView({
    ok: false,
    code: 'CLIPBOARD_UNCHANGED',
    message: '剪贴板没有新的变化，可能已取消截图',
    hint: '可以重新截图',
  })
  assert.equal(clipboard.title, '没有检测到新截图')
  assert.equal(clipboard.message, '剪贴板没有新的变化，可能已取消截图')
  assert.equal(clipboard.hint, '可以重新截图')
  assert.equal(clipboard.action, 'retry')

  const unknown = errorView({ ok: false, code: 'SOMETHING_NEW', message: '自定义失败', hint: '自定义提示' })
  assert.equal(unknown.title, '操作失败')
  assert.equal(unknown.message, '自定义失败')
  assert.equal(unknown.hint, '自定义提示')
  assert.equal(unknown.action, 'retry')
})

test('偏好设置解析容错且历史默认关闭', () => {
  assert.deepEqual(parsePrefs(null), DEFAULT_PREFS)
  assert.equal(DEFAULT_PREFS.saveHistory, false)
  assert.equal(parsePrefs({}).autoClipboard, true)
  assert.equal(parsePrefs({ autoClipboard: false }).autoClipboard, false)
  assert.deepEqual(parsePrefs({ language: 'zh-Hans-CN', saveHistory: true }), {
    language: 'zh-Hans-CN',
    saveHistory: true,
    autoClipboard: true,
  })
  assert.deepEqual(parsePrefs({ language: 7, saveHistory: 'yes' }), DEFAULT_PREFS)
})

test('历史记录裁剪：单条 2 万字、总量 30 万字、最多 100 条', () => {
  const huge = '字'.repeat(HISTORY_MAX_ENTRY_CHARS + 50)
  const one = makeHistoryEntry({
    text: huge,
    engine: 'winrt',
    source: 'clipboard',
    language: 'zh-Hans',
    elapsedMs: 123,
    now: 1000,
  })
  assert.equal(Array.from(one.text).length, HISTORY_MAX_ENTRY_CHARS)
  assert.equal(one.engine, 'winrt')
  assert.equal(one.source, 'clipboard')
  assert.equal(one.elapsedMs, 123)

  const many = Array.from({ length: 130 }, (_, index) =>
    makeHistoryEntry({ text: `记录 ${index}`, engine: 'vision', source: 'file', now: 1000 + index }),
  )
  assert.equal(trimHistory(many).length, 100)

  const bulky = Array.from({ length: 30 }, (_, index) =>
    makeHistoryEntry({ text: `${index}`.padEnd(15_000, 'x'), engine: 'vision', source: 'file', now: 1000 + index }),
  )
  const trimmed = trimHistory(bulky)
  const total = trimmed.reduce((sum, entry) => sum + entry.text.length, 0)
  assert.equal(total <= HISTORY_MAX_TOTAL_CHARS, true)
  assert.equal(trimmed.length < bulky.length, true)
})

test('历史记录解析丢弃坏数据并保留合法项', () => {
  const valid = makeHistoryEntry({ text: '合法记录', engine: 'winrt', source: 'screenshot', now: 2000 })
  const parsed = parseHistory([
    valid,
    { id: 'bad-engine', createdAt: 1, text: 'x', engine: 'unknown', source: 'file' },
    { id: 'bad-source', createdAt: 1, text: 'x', engine: 'vision', source: 'url' },
    { id: 'empty-text', createdAt: 1, text: '   ', engine: 'vision', source: 'file' },
    null,
  ])
  assert.equal(parsed.length, 1)
  assert.equal(parsed[0]!.id, valid.id)
  assert.equal(parsed[0]!.text, '合法记录')
  assert.deepEqual(parseHistory({ not: 'array' }), [])
  // 兼容历史来源标记：history 归一为 file
  const legacy = parseHistory([{ id: 'h', createdAt: 5, text: '历史', engine: 'vision', source: 'history' }])
  assert.equal(legacy[0]!.source, 'file')
})

test('文本统计按 Unicode 码点与换行计算', () => {
  assert.deepEqual(computeStats(''), { chars: 0, lines: 0, nonEmptyLines: 0 })
  assert.deepEqual(computeStats('你好\n世界'), { chars: 4, lines: 2, nonEmptyLines: 2 })
  assert.deepEqual(computeStats('a\r\n\r\n🚀'), { chars: 2, lines: 3, nonEmptyLines: 2 })
  assert.deepEqual(computeStats('   \n  '), { chars: 5, lines: 2, nonEmptyLines: 0 })
})

console.log(`\n${passed} 通过，${failed} 失败`)
if (failed > 0) process.exit(1)
