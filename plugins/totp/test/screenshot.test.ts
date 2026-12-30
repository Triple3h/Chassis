import assert from 'node:assert/strict'
import { describeScreenshotStartError } from '../src/core/screenshot'

console.log('totp 截图错误提示回归测试')

const cases: Array<[string, string]> = [
  ['TIMEOUT', '超时'],
  ['PERMISSION_DENIED', '屏幕录制权限'],
  ['SCREENSHOT_BUSY', '正在进行'],
  ['SCREENSHOT_FAILED', '系统截图工具不可用'],
  ['CAPABILITY_DENIED', '截图能力'],
]
for (const [code, expected] of cases) {
  const text = describeScreenshotStartError(Object.assign(new Error('detail'), { code }))
  assert(text.includes(expected), `${code} 提示应包含「${expected}」：${text}`)
}
assert(!describeScreenshotStartError(Object.assign(new Error('busy'), { code: 'SCREENSHOT_BUSY' })).includes('已取消'))
assert(describeScreenshotStartError(new Error('boom')).includes('boom'))

console.log('  ✓ 各类截图失败提示互相区分，不统一显示为取消')
