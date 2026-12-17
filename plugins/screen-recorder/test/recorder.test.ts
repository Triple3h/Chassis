import assert from 'node:assert/strict'
import {
  FALLBACK_FEATURES,
  SHOT_MODES,
  backendLabel,
  canTrimOrGif,
  formatBytes,
  formatClock,
  formatTrimSec,
  formatWhen,
  issueFromStart,
  issueFromStatusEnd,
  modeLabel,
  nextPollDelay,
  phaseLabel,
  recordModes,
  shotArgs,
  startArgs,
} from '../src/core/recorder'
import type { Features } from '../src/core/recorder'

let passed = 0
function test(name: string, fn: () => void) {
  try {
    fn()
    passed++
    console.log(`  ✓ ${name}`)
  } catch (err) {
    console.error(`  ✗ ${name}`)
    console.error(err instanceof Error ? err.stack : err)
    process.exitCode = 1
  }
}

console.log('时长 / 体积展示')

test('录制时长按需带小时', () => {
  assert.equal(formatClock(0), '00:00')
  assert.equal(formatClock(12_400), '00:12')
  assert.equal(formatClock(59_999), '00:59')
  assert.equal(formatClock(3_661_000), '1:01:01')
  assert.equal(formatClock(-5), '00:00')
})

test('裁剪时间精确到 0.1 秒', () => {
  assert.equal(formatTrimSec(0), '00:00.0')
  assert.equal(formatTrimSec(4.25), '00:04.2')
  assert.equal(formatTrimSec(65.8), '01:05.8')
  assert.equal(formatTrimSec(-3), '00:00.0')
})

test('体积换算保留一位小数', () => {
  assert.equal(formatBytes(0), '0 B')
  assert.equal(formatBytes(512), '512 B')
  assert.equal(formatBytes(1536), '1.5 KB')
  assert.equal(formatBytes(5 * 1024 * 1024), '5.0 MB')
  assert.equal(formatBytes(2.5 * 1024 ** 3), '2.5 GB')
  assert.equal(formatBytes(null), '—')
})

test('时间戳展示成相对时间', () => {
  const now = new Date('2026-09-17T15:04:00').getTime()
  assert.equal(formatWhen(now - 30_000, now), '刚刚')
  assert.equal(formatWhen(now - 5 * 60_000, now), '5 分钟前')
  assert.equal(formatWhen(new Date('2026-09-17T09:00:00').getTime(), now), '今天 09:00')
  assert.equal(formatWhen(new Date('2026-09-01T09:00:00').getTime(), now), '09-01 09:00')
})

test('模式标签、阶段文案与后端标签', () => {
  assert.equal(modeLabel('full'), '全屏录制')
  assert.equal(modeLabel('region'), '区域录制')
  assert.equal(modeLabel(undefined), '录制')
  assert.equal(phaseLabel('picking', false), '选区中…')
  assert.equal(phaseLabel('countdown', false), '倒计时…')
  assert.equal(phaseLabel('finalizing', false), '正在收尾导出…')
  assert.equal(phaseLabel('recording', true), '已暂停')
  assert.equal(phaseLabel('recording', false), '正在录制')
  assert.equal(backendLabel('screencapturekit'), 'ScreenCaptureKit')
  assert.equal(backendLabel('screencapture'), '系统 screencapture')
  assert.equal(backendLabel('ffmpeg'), 'ffmpeg (gdigrab)')
  assert.equal(backendLabel('none'), '无后端')
  assert.equal(backendLabel(undefined), '')
})

test('可裁剪/转 GIF 文件名判定排除 GIF 本身', () => {
  assert.equal(canTrimOrGif('录屏 2026.mp4'), true)
  assert.equal(canTrimOrGif('录屏 2026.MOV'), true)
  assert.equal(canTrimOrGif('demo.mkv'), true)
  assert.equal(canTrimOrGif('demo.gif'), false)
  assert.equal(canTrimOrGif('shot.png'), false)
})

console.log('能力矩阵')

test('窗口录制按后端能力出现 / 消失，原生 HUD 模式更新说明文案', () => {
  const mac = recordModes({ ...FALLBACK_FEATURES, windowRecording: true, floatingHud: true })
  assert.deepEqual(mac.map((item) => item.value), ['full', 'region', 'window'])
  assert.match(mac[1].hint, /空格切窗口吸附/)
  const win = recordModes({ ...FALLBACK_FEATURES, windowRecording: false })
  assert.deepEqual(win.map((item) => item.value), ['full', 'region'], 'Windows 端不出现「窗口录制」')
})

test('四种截图模式两端都有', () => {
  assert.deepEqual(SHOT_MODES.map((item) => item.value), ['full', 'region', 'window', 'clipboard'])
})

test('面板图标只用真实存在的图标名', () => {
  const allowed = new Set(['video', 'file', 'columns', 'camera', 'clipboard'])
  for (const item of [...recordModes(FALLBACK_FEATURES), ...SHOT_MODES]) {
    assert.ok(allowed.has(item.icon), `图标名 ${item.icon} 不在允许集合里`)
  }
})

console.log('轮询')

test('轮询前 15 秒密集、之后放稀', () => {
  assert.equal(nextPollDelay(0), 1_000)
  assert.equal(nextPollDelay(14_999), 1_000)
  assert.equal(nextPollDelay(15_000), 5_000)
  assert.equal(nextPollDelay(3_600_000), 5_000, '一小时录制不该 spawn 3600 次脚本')
})

console.log('参数组装')

test('startArgs 正确透传系统声音、帧率、格式与悬浮条选项', () => {
  const args = startArgs({
    mode: 'full',
    delaySec: 3,
    maxMinutes: 0,
    audio: true,
    systemAudio: true,
    clicks: false,
    cursor: true,
    fps: 120,
    format: 'mp4',
    hud: true,
    dir: '   ',
  })
  assert.equal(args.mode, 'full')
  assert.equal(args.delaySec, 3)
  assert.equal(args.seconds, undefined)
  assert.equal(args.audio, true)
  assert.equal(args.systemAudio, true)
  assert.equal(args.fps, 120)
  assert.equal(args.format, 'mp4')
  assert.equal(args.hud, true)
  assert.equal(args.cursor, true)
  assert.equal(args.dir, undefined)

  const limited = startArgs({
    mode: 'region',
    delaySec: 0,
    maxMinutes: 5,
    audio: false,
    clicks: true,
    cursor: false,
    format: 'gif',
    hud: false,
    dir: ' /tmp/out ',
  })
  assert.equal(limited.seconds, 300)
  assert.equal(limited.format, 'gif')
  assert.equal(limited.hud, false)
  assert.equal(limited.dir, '/tmp/out')
  assert.equal(limited.clicks, true)
})

test('shotArgs 携带 copyToClipboard 选项', () => {
  const args = shotArgs({ mode: 'region', delaySec: 3, cursor: true, copyToClipboard: true })
  assert.deepEqual(args, { mode: 'region', delaySec: 3, cursor: true, copyToClipboard: true, dir: undefined })
})

console.log('失败 → 可行动')

test('权限不足给「打开系统设置」', () => {
  const issue = issueFromStart({ ok: false, code: 'PERMISSION', error: '系统还没给屏幕录制权限', detail: 'could not create image from display' })
  assert.equal(issue?.tone, 'error')
  assert.deepEqual(issue?.actions?.map((a) => a.id), ['settings'])
  assert.equal(issue?.detail, 'could not create image from display')
})

test('麦克风问题给「改用无声录制」（macOS 才给麦克风授权入口）', () => {
  const mac = issueFromStart({ ok: false, code: 'AUDIO_UNAVAILABLE', retryWithoutAudio: true }, true)
  assert.deepEqual(mac?.actions?.map((a) => a.id), ['retry-silent', 'mic-settings'])
  const win = issueFromStart({ ok: false, code: 'AUDIO_UNAVAILABLE', retryWithoutAudio: true }, false)
  assert.deepEqual(win?.actions?.map((a) => a.id), ['retry-silent'])
})

test('缺依赖 / 已在录 / 孤儿录制各有出路', () => {
  assert.deepEqual(issueFromStart({ ok: false, code: 'DEPENDENCY_MISSING' })?.actions?.map((a) => a.id), ['open-dep'])
  assert.deepEqual(issueFromStart({ ok: false, code: 'BUSY' })?.actions?.map((a) => a.id), ['stop'])
  assert.deepEqual(issueFromStart({ ok: false, code: 'ORPHAN' })?.actions?.map((a) => a.id), ['stop'])
  assert.equal(issueFromStart({ ok: false, code: 'CANCELLED' })?.tone, 'info', '取消不是错误')
})

test('成功与空结果不产生横幅', () => {
  assert.equal(issueFromStart({ ok: true }), null)
  assert.equal(issueFromStart(null), null)
})

test('录制结束时没有产物要如实说', () => {
  assert.equal(issueFromStatusEnd({ recording: false, last: { path: '/a.mp4', size: 10, mtimeMs: 1 } }), null)
  const missing = issueFromStatusEnd({ recording: false, last: null })
  assert.equal(missing?.tone, 'error')
  assert.match(missing?.message ?? '', /没有拿到文件/)
  const cancelled = issueFromStatusEnd({ recording: false, last: null, interactive: true })
  assert.match(cancelled?.message ?? '', /框选被取消/)
})

test('能力矩阵缺省值保守', () => {
  assert.equal(FALLBACK_FEATURES.audio, true)
  assert.equal(FALLBACK_FEATURES.clicks, true)
  assert.equal(FALLBACK_FEATURES.systemAudio, false)
  assert.equal(FALLBACK_FEATURES.delayInInteractive, false)
  const features: Features = FALLBACK_FEATURES
  assert.deepEqual(features.notes, [])
})

console.log(`\n通过 ${passed} 项`)
