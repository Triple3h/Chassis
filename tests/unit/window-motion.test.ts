/**
 * 临界阻尼弹簧（windowMotion 底层纯步进）：
 * 验证零过冲、帧率无关性、中途变目标连续转向与静止判定。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { isSpringAtRest, stepCriticallyDampedSpring } from '../../apps/launcher-ui/src/lib/spring'
import { api } from '../../apps/launcher-ui/src/lib/api'
import { finishHostResize, setWindowHeight } from '../../apps/launcher-ui/src/lib/windowMotion'

function simulate(
  startX: number,
  startV: number,
  target: number,
  steps: number,
  dtSec: number,
  responseSec: number,
) {
  let x = startX
  let v = startV
  for (let i = 0; i < steps; i += 1) {
    const next = stepCriticallyDampedSpring(x, v, target, dtSec, responseSec)
    x = next.x
    v = next.v
  }
  return { x, v }
}

test('从静止放大与缩小均严格单调且零过冲', () => {
  const responseSec = 0.253
  let up = { x: 100, v: 0 }
  for (let i = 0; i < 60; i += 1) {
    const prevX = up.x
    up = stepCriticallyDampedSpring(up.x, up.v, 320, 1 / 60, responseSec)
    assert(up.x >= prevX, `放大途中不应回退：prev=${prevX}, next=${up.x}`)
    assert(up.x <= 320 + 1e-9, `放大不应过冲目标：x=${up.x}`)
  }
  assert(isSpringAtRest(up.x, up.v, 320), '1 秒后放大应已落位')

  let down = { x: 320, v: 0 }
  for (let i = 0; i < 60; i += 1) {
    const prevX = down.x
    down = stepCriticallyDampedSpring(down.x, down.v, 100, 1 / 60, responseSec)
    assert(down.x <= prevX, `缩小途中不应反涨：prev=${prevX}, next=${down.x}`)
    assert(down.x >= 100 - 1e-9, `缩小不应过冲目标：x=${down.x}`)
  }
  assert(isSpringAtRest(down.x, down.v, 100), '1 秒后缩小应已落位')
})

test('帧率无关：60Hz、120Hz 与单步推进到同一时刻落点一致', () => {
  const responseSec = 0.253
  const totalSec = 0.12
  const single = stepCriticallyDampedSpring(64, 0, 260, totalSec, responseSec)
  const hz60 = simulate(64, 0, 260, 12, totalSec / 12, responseSec)
  const hz120 = simulate(64, 0, 260, 24, totalSec / 24, responseSec)

  assert(Math.abs(single.x - hz60.x) < 1e-9, `60Hz 位置漂移：${single.x} vs ${hz60.x}`)
  assert(Math.abs(single.v - hz60.v) < 1e-9, `60Hz 速度漂移：${single.v} vs ${hz60.v}`)
  assert(Math.abs(single.x - hz120.x) < 1e-9, `120Hz 位置漂移：${single.x} vs ${hz120.x}`)
  assert(Math.abs(single.v - hz120.v) < 1e-9, `120Hz 速度漂移：${single.v} vs ${hz120.v}`)
})

test('中途改目标保留当前位置与速度并收敛到新目标', () => {
  const responseSec = 0.253
  const mid = simulate(100, 0, 300, 4, 1 / 60, responseSec)
  assert(mid.x > 100 && mid.x < 300, '中途位置应在起点与旧目标之间')
  assert(mid.v > 0, '中途应带正向速度')

  const afterFlip = stepCriticallyDampedSpring(mid.x, mid.v, 140, 1 / 120, responseSec)
  assert(Number.isFinite(afterFlip.x) && Number.isFinite(afterFlip.v), '转向后状态必须有限')
  assert(afterFlip.v < mid.v, '新目标在下方时加速度应把速度往下拉')

  const settled = simulate(afterFlip.x, afterFlip.v, 140, 80, 1 / 60, responseSec)
  assert(isSpringAtRest(settled.x, settled.v, 140), '转向后最终应收敛到新目标')
})

test('dtSec <= 0 原样返回，极小 responseSec 不产生 NaN', () => {
  const zero = stepCriticallyDampedSpring(120, 45, 240, 0, 0.25)
  assertEqual(zero.x, 120)
  assertEqual(zero.v, 45)

  const neg = stepCriticallyDampedSpring(120, 45, 240, -0.016, 0.25)
  assertEqual(neg.x, 120)
  assertEqual(neg.v, 45)

  const tiny = stepCriticallyDampedSpring(120, 0, 240, 0.016, 0)
  assert(Number.isFinite(tiny.x) && Number.isFinite(tiny.v), 'responseSec 为 0 时应有下限保护')
})

test('isSpringAtRest 同时约束位置与速度阈值', () => {
  assert(isSpringAtRest(200, 0, 200))
  assert(isSpringAtRest(200.4, 7.5, 200))
  assert(!isSpringAtRest(200.6, 0, 200), '位置超出 posEps 不算静止')
  assert(!isSpringAtRest(200, 8.5, 200), '速度超出 velEps 不算静止')
  assert(isSpringAtRest(201, 10, 200, 1.5, 12), '自定义阈值生效')
})

test('进入插件时等待已发送的搜索高度，并取消尚未发出的动画帧', async () => {
  const original = api.setWindowHeight
  const frames: FrameRequestCallback[] = []
  const events: string[] = []
  let complete!: () => void
  const pending = new Promise<void>(resolve => { complete = resolve })
  const mock = {
    innerHeight: 252,
    matchMedia: () => ({ matches: false }),
    requestAnimationFrame: (frame: FrameRequestCallback) => frames.push(frame),
  }
  const previous = Object.getOwnPropertyDescriptor(globalThis, 'window')
  const raf = Object.getOwnPropertyDescriptor(globalThis, 'requestAnimationFrame')
  Object.defineProperty(globalThis, 'window', { value: mock, configurable: true })
  globalThis.requestAnimationFrame = mock.requestAnimationFrame
  api.setWindowHeight = async height => {
    events.push('send ' + height)
    await pending
    events.push('done')
    return { ok: true }
  }
  try {
    setWindowHeight(252, { immediate: true })
    setWindowHeight(220, { animateLarge: true })
    assertEqual(frames.length, 1)
    const opening = finishHostResize().then(() => events.push('plugin'))
    const frame = frames.shift()
    assert(frame, '应当排入一个搜索栏动画帧')
    frame(performance.now() + 30)
    await new Promise(resolve => setTimeout(resolve, 0))
    assertEqual(events.join(','), 'send 252')
    complete()
    await opening
    assertEqual(events.join(','), 'send 252,done,plugin')
  } finally {
    complete()
    api.setWindowHeight = original
    if (raf) Object.defineProperty(globalThis, 'requestAnimationFrame', raf)
    else Reflect.deleteProperty(globalThis, 'requestAnimationFrame')
    if (previous) Object.defineProperty(globalThis, 'window', previous)
    else Reflect.deleteProperty(globalThis, 'window')
  }
})

const failed = await run('窗口临界阻尼弹簧')
if (failed > 0) process.exit(1)
