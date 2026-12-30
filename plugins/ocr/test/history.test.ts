import assert from 'node:assert/strict'
import { makeHistoryEntry } from '../src/core/history'
import { HistoryManager, type HistoryErrorOp, type HistoryPort } from '../src/core/historyManager'
import { PreferencesController } from '../src/core/preferences'
import type { HistoryEntry, Prefs } from '../src/core/types'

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

interface Deferred<T> {
  promise: Promise<T>
  resolve: (value: T) => void
  reject: (reason?: unknown) => void
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

function setup(options: { saveEnabled?: () => boolean; port?: Partial<HistoryPort> } = {}) {
  const saves: HistoryEntry[][] = []
  const removes: number[] = []
  const errors: HistoryErrorOp[] = []
  const busyStates: boolean[] = []
  const entriesLog: number[] = []
  const defaultPort: HistoryPort = {
    save: async (list) => {
      saves.push(list)
    },
    remove: async () => {
      removes.push(1)
    },
  }
  const manager = new HistoryManager({
    port: { ...defaultPort, ...options.port },
    isSaveEnabled: options.saveEnabled ?? (() => true),
    onEntries: (list) => entriesLog.push(list.length),
    onBusy: (busy) => busyStates.push(busy),
    onError: (op) => errors.push(op),
  })
  return { manager, saves, removes, errors, busyStates, entriesLog }
}

console.log('ocr 历史记录与持久化测试')

await test('历史关闭时新增直接跳过且不写存储', async () => {
  const ctx = setup({ saveEnabled: () => false })
  const outcome = await ctx.manager.append({ text: 'secret', engine: 'vision', source: 'file', now: 1 })
  assert.equal(outcome, 'skipped')
  assert.equal(ctx.saves.length, 0)
  assert.deepEqual(ctx.manager.list, [])
  assert.equal(ctx.busyStates.length, 0)
})

await test('新增历史写入失败：回滚内存列表并上报 save 错误', async () => {
  const ctx = setup({
    port: {
      save: async () => {
        throw new Error('disk full')
      },
    },
  })
  const initial = makeHistoryEntry({ text: '旧记录', engine: 'vision', source: 'file', now: 1000 })
  ctx.manager.load([initial])
  const outcome = await ctx.manager.append({ text: '新记录', engine: 'winrt', source: 'clipboard', now: 2000 })
  assert.equal(outcome, 'failed')
  assert.deepEqual(ctx.manager.list.map((e) => e.text), ['旧记录'])
  assert.deepEqual(ctx.errors, ['save'])
  assert.equal(ctx.busyStates[0], true)
  assert.equal(ctx.busyStates.at(-1), false)
})

await test('删除单条失败保留原记录；成功才移除', async () => {
  const initial = makeHistoryEntry({ text: '保留我', engine: 'vision', source: 'file', now: 1000 })
  let fail = true
  const ctx = setup({
    port: {
      save: async () => {
        if (fail) throw new Error('io error')
      },
    },
  })
  ctx.manager.load([initial])
  const failedOutcome = await ctx.manager.remove(initial.id)
  assert.equal(failedOutcome, 'failed')
  assert.equal(ctx.manager.list.length, 1)
  assert.deepEqual(ctx.errors, ['delete'])

  fail = false
  const removed = await ctx.manager.remove(initial.id)
  assert.equal(removed, 'removed')
  assert.equal(ctx.manager.list.length, 0)
  assert.equal(await ctx.manager.remove(initial.id), 'missing')
})

await test('清空历史失败保留原列表并上报 clear 错误', async () => {
  const initial = makeHistoryEntry({ text: '保留我', engine: 'vision', source: 'file', now: 1000 })
  const ctx = setup({
    port: {
      remove: async () => {
        throw new Error('permission denied')
      },
    },
  })
  ctx.manager.load([initial])
  const outcome = await ctx.manager.clear()
  assert.equal(outcome, 'failed')
  assert.deepEqual(ctx.manager.list.map((e) => e.text), ['保留我'])
  assert.deepEqual(ctx.errors, ['clear'])
})

await test('清空历史成功清空列表并调用 storage.remove', async () => {
  const initial = makeHistoryEntry({ text: '清掉', engine: 'vision', source: 'file', now: 1000 })
  const ctx = setup()
  ctx.manager.load([initial])
  assert.equal(await ctx.manager.clear(), 'cleared')
  assert.equal(ctx.removes.length, 1)
  assert.equal(ctx.manager.list.length, 0)
  assert.equal(await ctx.manager.clear(), 'empty')
})

await test('历史写入串行执行，后一个操作不会覆盖前一个结果', async () => {
  const first = deferred<void>()
  let call = 0
  const order: string[] = []
  const savedSnapshots: string[][] = []
  const ctx = setup({
    port: {
      save: async (list) => {
        call += 1
        const index = call
        order.push(`start-${index}:${list.map((e) => e.text).join(',')}`)
        if (index === 1) await first.promise
        savedSnapshots.push(list.map((e) => e.text))
        order.push(`done-${index}`)
      },
    },
  })
  const p1 = ctx.manager.append({ text: 'A', engine: 'vision', source: 'file', now: 1000 })
  const p2 = ctx.manager.append({ text: 'B', engine: 'vision', source: 'file', now: 2000 })
  await tick()
  assert.deepEqual(order, ['start-1:A'], '第二个写入必须等第一个完成')
  first.resolve()
  assert.equal(await p1, 'saved')
  assert.equal(await p2, 'saved')
  assert.deepEqual(order, ['start-1:A', 'done-1', 'start-2:B,A', 'done-2'])
  assert.deepEqual(ctx.manager.list.map((e) => e.text), ['B', 'A'])
  assert.equal(savedSnapshots.at(-1)?.join(','), 'B,A')
})

await test('清空会作废排队中的旧保存，旧任务不会在清空后重新写入历史', async () => {
  const firstRemove = deferred<void>()
  let saveCalls = 0
  let removeCalls = 0
  const ctx = setup({
    port: {
      save: async () => {
        saveCalls += 1
        await firstRemove.promise
      },
      remove: async () => {
        removeCalls += 1
      },
    },
  })
  const initial = makeHistoryEntry({ text: '旧', engine: 'vision', source: 'file', now: 1000 })
  ctx.manager.load([initial])

  const removePromise = ctx.manager.remove(initial.id) // 占用队列，save 挂起
  const queuedAppend = ctx.manager.append({ text: '排队中', engine: 'winrt', source: 'file', now: 2000 })
  const clearPromise = ctx.manager.clear() // 立刻推进 epoch 作废旧 append
  firstRemove.resolve()

  assert.equal(await removePromise, 'removed')
  assert.equal(await queuedAppend, 'stale', '被清空作废的排队保存应直接跳过')
  assert.equal(await clearPromise, 'cleared')
  assert.equal(saveCalls, 1, '被作废的旧 append 不应调用 save')
  assert.equal(removeCalls, 1)
  assert.deepEqual(ctx.manager.list, [], '清空后旧任务不能把记录写回内存')
})

await test('已在途的保存完成后，清空仍会覆盖落盘并清空列表', async () => {
  const inFlight = deferred<void>()
  const order: string[] = []
  const ctx = setup({
    port: {
      save: async (list) => {
        order.push(`save:${list.map((e) => e.text).join(',')}`)
        await inFlight.promise
      },
      remove: async () => {
        order.push('remove')
      },
    },
  })
  const appendPromise = ctx.manager.append({ text: '在途', engine: 'vision', source: 'file', now: 3000 })
  await tick()
  const clearPromise = ctx.manager.clear()
  inFlight.resolve()
  assert.equal(await appendPromise, 'saved')
  assert.equal(await clearPromise, 'cleared')
  assert.deepEqual(order, ['save:在途', 'remove'])
  assert.deepEqual(ctx.manager.list, [])
})

await test('偏好保存失败回滚到上一次配置；保存期间拒绝并发提交', async () => {
  let shouldFail = false
  const gate = deferred<void>()
  let hold = false
  const saved: Prefs[] = []
  const controller = new PreferencesController({
    save: async (prefs) => {
      saved.push(prefs)
      if (hold) await gate.promise
      if (shouldFail) throw new Error('storage failed')
    },
  })

  const first = await controller.update({ language: 'zh-Hans-CN' })
  assert.equal(first.ok, true)
  assert.equal(controller.value.language, 'zh-Hans-CN')

  shouldFail = true
  const failedUpdate = await controller.update({ saveHistory: true })
  assert.equal(failedUpdate.ok, false)
  assert.deepEqual(controller.value, { language: 'zh-Hans-CN', saveHistory: false, autoClipboard: true }, '失败后回滚到上次成功配置')

  shouldFail = false
  hold = true
  const pending = controller.update({ language: 'en-US' })
  const beforeConcurrent = saved.length
  const concurrent = await controller.update({ saveHistory: true })
  assert.equal(concurrent.busy, true, '保存过程中再次提交应被拒绝')
  assert.equal(saved.length, beforeConcurrent, '被拒绝的并发提交不得调用存储')
  gate.resolve()
  const done = await pending
  assert.equal(done.ok, true)
  assert.deepEqual(controller.value, { language: 'en-US', saveHistory: false, autoClipboard: true })
  assert.equal(saved.length, 3)
})

console.log(`\n${passed} 通过，${failed} 失败`)
if (failed > 0) process.exit(1)
