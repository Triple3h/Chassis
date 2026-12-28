import assert from 'node:assert/strict'
import { ScreenshotController, type ScreenshotDeps } from '../src/core/screenshotController'
import type { GrabResult, ScriptFailure } from '../src/core/types'

let passed = 0
let failed = 0

async function test(name: string, fn: () => void | Promise<void>) {
  try {
    await fn()
    passed++
    console.log(`  ✓ ${name}`)
  } catch (err) {
    failed++
    console.error(`  ✗ ${name}`)
    console.error('   ', err instanceof Error ? err.message : err)
  }
}

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

interface Deferred<T> {
  promise: Promise<T>
  resolve: (value: T) => void
}
function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((res) => {
    resolve = res
  })
  return { promise, resolve }
}

function grab(path = 'C:/data/tmp/ocr-aaaaaa1111-1-0.png'): GrabResult {
  return { ok: true, token: 9, path, width: 10, height: 10, bytes: 100 }
}

const unchanged: ScriptFailure = { ok: false, code: 'CLIPBOARD_UNCHANGED', message: '' }

function setup(overrides: Partial<ScreenshotDeps> = {}) {
  const events: string[] = []
  const busy: boolean[] = []
  const waiting: boolean[] = []
  const failures: ScriptFailure[] = []
  const recognized: string[] = []
  const grabCalls: Array<{ token: number; waitMs: number }> = []
  const deps: ScreenshotDeps = {
    grabToken: async () => 7,
    startScreenshot: async () => true,
    grabClipboard: async (token, waitMs) => {
      grabCalls.push({ token, waitMs })
      return grab()
    },
    recognize: async (path) => {
      events.push(`recognize:${path}`)
      recognized.push(path)
    },
    onBusy: (value) => {
      busy.push(value)
      events.push(`busy:${value}`)
    },
    onWaiting: (value) => {
      waiting.push(value)
    },
    onFailure: (error) => {
      failures.push(error)
      events.push(`failure:${error.code}`)
    },
    blocking: () => true,
    now: () => 0,
    totalWaitMs: 1000,
    pollMs: 500,
    ...overrides,
  }
  const controller = new ScreenshotController(deps)
  return { controller, deps, events, busy, waiting, failures, recognized, grabCalls }
}

console.log('ocr 截图状态机测试')

await test('截图成功：等待新图后交给识别，并正确收尾忙碌/等待状态', async () => {
  const ctx = setup()
  await ctx.controller.run()
  assert.deepEqual(ctx.recognized, ['C:/data/tmp/ocr-aaaaaa1111-1-0.png'])
  assert.deepEqual(ctx.grabCalls, [{ token: 7, waitMs: 0 }])
  assert.deepEqual(ctx.failures, [])
  assert.deepEqual(ctx.busy, [true, false])
  assert.deepEqual(ctx.waiting, [true, false])
  assert.equal(ctx.controller.isActive, false)
})

await test('重复调用不会并发执行两次截图', async () => {
  const tokenGate = deferred<number>()
  let tokenCalls = 0
  const ctx = setup({
    grabToken: () => {
      tokenCalls += 1
      return tokenGate.promise
    },
  })
  const first = ctx.controller.run()
  const second = ctx.controller.run()
  await tick()
  assert.equal(tokenCalls, 1, '第二次调用应被直接忽略')
  tokenGate.resolve(11)
  await Promise.all([first, second])
  assert.equal(ctx.recognized.length, 1)
  assert.deepEqual(ctx.grabCalls, [{ token: 11, waitMs: 0 }])
  assert.deepEqual(ctx.failures, [])
})

await test('取消等待后即使截图随后返回，也不会继续抓图或识别', async () => {
  const startGate = deferred<boolean>()
  let grabbCalls = 0
  const ctx = setup({
    startScreenshot: () => startGate.promise,
    grabClipboard: async () => {
      grabbCalls += 1
      return grab()
    },
  })
  const run = ctx.controller.run()
  await tick()
  assert.equal(ctx.controller.isWaiting, true)
  assert.equal(ctx.controller.cancel(), true)
  startGate.resolve(true)
  await run
  assert.equal(grabbCalls, 0, '取消后不得读取剪贴板（避免读到旧图）')
  assert.deepEqual(ctx.recognized, [])
  assert.deepEqual(ctx.failures, [])
  assert.equal(ctx.busy.at(-1), false, '取消后必须释放忙碌状态')
  assert.equal(ctx.waiting.at(-1), false)
})

await test('抓图等待中被取消：不识别、不报错、不残留忙碌状态', async () => {
  const grabGate = deferred<GrabResult>()
  let grabStarted = 0
  const ctx = setup({
    grabClipboard: () => {
      grabStarted += 1
      return grabGate.promise
    },
  })
  const run = ctx.controller.run()
  await tick()
  assert.equal(grabStarted, 1)
  assert.equal(ctx.controller.cancel(), true)
  grabGate.resolve(grab())
  await run
  assert.deepEqual(ctx.recognized, [])
  assert.deepEqual(ctx.failures, [])
  assert.equal(ctx.busy.at(-1), false)
})

await test('截图取消或剪贴板没有新图：上报失败且绝不读取上一张剪贴板图片', async () => {
  const ctx = setup({
    startScreenshot: async () => false,
  })
  await ctx.controller.run()
  assert.deepEqual(ctx.failures.map((f) => f.code), ['CANCELLED'])
  assert.deepEqual(ctx.grabCalls, [], '截图失败时不应再抓剪贴板')
  assert.deepEqual(ctx.recognized, [])

  const ctx2 = setup({
    blocking: () => true,
    grabClipboard: async (token, waitMs) => {
      ctx2.grabCalls.push({ token, waitMs })
      return unchanged
    },
  })
  await ctx2.controller.run()
  assert.deepEqual(ctx2.failures.map((f) => f.code), ['CLIPBOARD_UNCHANGED'])
  assert.deepEqual(ctx2.recognized, [], '旧剪贴板/未变化时不得识别旧图')
})

await test('Windows 轮询：剪贴板未变化时继续等待，新图出现后识别', async () => {
  let calls = 0
  const ctx = setup({
    blocking: () => false,
    grabClipboard: async (token, waitMs) => {
      calls += 1
      ctx.grabCalls.push({ token, waitMs })
      return calls === 1 ? unchanged : grab('C:/tmp/new.png')
    },
  })
  await ctx.controller.run()
  assert.deepEqual(ctx.grabCalls, [
    { token: 7, waitMs: 500 },
    { token: 7, waitMs: 500 },
  ])
  assert.deepEqual(ctx.recognized, ['C:/tmp/new.png'])
  assert.deepEqual(ctx.failures, [])
})

await test('Windows 轮询超时：上报 TIMEOUT 并释放忙碌状态', async () => {
  let now = 0
  let calls = 0
  const ctx = setup({
    blocking: () => false,
    now: () => now,
    grabClipboard: async (token, waitMs) => {
      calls += 1
      ctx.grabCalls.push({ token, waitMs })
      now += 600
      return unchanged
    },
  })
  await ctx.controller.run()
  assert.equal(calls, 2)
  assert.deepEqual(ctx.failures.map((f) => f.code), ['TIMEOUT'])
  assert.equal(ctx.busy.at(-1), false)
  assert.deepEqual(ctx.recognized, [])
})

await test('基线计数失败时直接上报，不触发系统截图', async () => {
  let started = 0
  const ctx = setup({
    grabToken: async () => ({ ok: false, code: 'OCR_FAILED', message: 'token fail' }),
    startScreenshot: async () => {
      started += 1
      return true
    },
  })
  await ctx.controller.run()
  assert.equal(started, 0)
  assert.deepEqual(ctx.failures.map((f) => f.code), ['OCR_FAILED'])
  assert.equal(ctx.busy.at(-1), false)
})

await test('卸载释放后迟到的异步结果不得回调界面或识别', async () => {
  const grabGate = deferred<GrabResult>()
  const ctx = setup({ grabClipboard: () => grabGate.promise })
  const run = ctx.controller.run()
  await tick()
  ctx.controller.dispose()
  grabGate.resolve(grab())
  await run
  assert.deepEqual(ctx.recognized, [])
  assert.deepEqual(ctx.failures, [])
  assert.equal(ctx.controller.isActive, false)
  assert.deepEqual(ctx.waiting, [true], '释放后不再回调界面状态')
})

await test('宿主结构化失败：区分超时、权限拒绝、任务冲突与系统调用失败，不统一成取消', async () => {
  const cases: Array<[string, string]> = [
    ['TIMEOUT', 'TIMEOUT'],
    ['PERMISSION_DENIED', 'PERMISSION_DENIED'],
    ['SCREENSHOT_BUSY', 'SCREENSHOT_BUSY'],
    ['SCREENSHOT_FAILED', 'SCREENSHOT_FAILED'],
    ['CAPABILITY_DENIED', 'CAPABILITY_DENIED'],
    ['UNKNOWN_HOST_ERROR', 'SCREENSHOT_FAILED'],
  ]
  for (const [hostCode, expected] of cases) {
    let started = 0
    const ctx = setup({
      startScreenshot: async () => {
        started += 1
        throw Object.assign(new Error(`宿主失败 ${hostCode}`), { code: hostCode })
      },
    })
    await ctx.controller.run()
    assert.equal(started, 1)
    assert.deepEqual(ctx.failures.map((item) => item.code), [expected], `宿主错误码 ${hostCode}`)
    assert.deepEqual(ctx.recognized, [], '截图失败时不得继续抓图/识别')
    assert.equal(ctx.busy.at(-1), false, '失败后必须释放忙碌状态')
    assert.equal(ctx.waiting.at(-1), false)
  }

  // 用户取消（壳返回 false）与上面各类失败码严格区分
  const cancelled = setup({ startScreenshot: async () => false })
  await cancelled.controller.run()
  assert.deepEqual(cancelled.failures.map((item) => item.code), ['CANCELLED'])
  assert.equal(cancelled.busy.at(-1), false)
})

console.log(`\n${passed} 通过，${failed} 失败`)
if (failed > 0) process.exit(1)
