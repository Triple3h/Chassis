import assert from 'node:assert/strict'
import { retryTargetForSource } from '../src/core/retry'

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

console.log('ocr 重试目标选择测试（OCR-10）')

test('截图来源识别失败后重试重新截图，不引用已删除的临时图路径', () => {
  const deletedTemp = 'C:/data/tmp/ocr-abcdef12-1798462497085-0.png'
  const target = retryTargetForSource('screenshot', deletedTemp)
  assert.deepEqual(target, { kind: 'screenshot' })
  assert.equal(JSON.stringify(target).includes('ocr-abcdef12'), false, '重试目标不得携带临时文件路径')
})

test('剪贴板来源识别失败后重试重新读取剪贴板，不引用临时图路径', () => {
  const target = retryTargetForSource('clipboard', 'C:/data/tmp/ocr-abcdef12-1798462497085-1.png')
  assert.deepEqual(target, { kind: 'clipboard' })
})

test('用户本地文件来源失败后重试继续识别同一原文件', () => {
  const original = 'C:/Users/demo/Documents/report.png'
  assert.deepEqual(retryTargetForSource('file', original), { kind: 'file', path: original })
})

console.log(`\n${passed} 通过，${failed} 失败`)
if (failed > 0) process.exit(1)
