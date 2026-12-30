/**
 * 截图系统交互会话契约（OCR-03）：
 * 截图原语由壳执行并负责隐藏 / 恢复窗口；内核只做能力校验、审计与转发，
 * 不得因此修改用户的 `hideOnBlur` 配置、广播窗口隐藏事件或关闭当前插件会话。
 */
import fsp from 'node:fs/promises'
import path from 'node:path'
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness } from '../helpers/harness'
import type { SseEvent } from '../helpers/harness'

const h = await createHarness({ fakeShell: true, label: 'screenshot-session' })

async function writePlugin(name: string, capabilities: string[]): Promise<string> {
  const dir = path.join(h.dataRoot, 'sources', name)
  await fsp.mkdir(path.join(dir, 'dist'), { recursive: true })
  await fsp.writeFile(
    path.join(dir, 'dist', 'package.json'),
    JSON.stringify(
      {
        name,
        title: `截图会话测试 ${name}`,
        version: '1.0.0',
        type: 'module',
        apiVersion: '1',
        capabilities,
        commands: [{ name: 'panel', title: '面板', mode: 'view' }],
      },
      null,
      2,
    ),
  )
  await fsp.writeFile(path.join(dir, 'dist', 'index.html'), '<!doctype html><title>panel</title>')
  return dir
}

const source = await writePlugin('shot-session', ['screenshot', 'storage'])
const installed = await h.pluginAction('installDir', { path: source, overwrite: true })
assert(installed.ok, `安装测试插件应成功：${JSON.stringify(installed.error ?? {})}`)

test('截图前配置 hideOnBlur=true：截图调用后不修改配置、不广播隐藏、不关闭会话', async () => {
  const before = await h.config()
  assertEqual(before.hideOnBlur, true, '前置：默认开启失焦隐藏')

  const { sid, token } = await h.openSession('shot-session', 'panel')
  // 预置一条存储，稍后确认会话与页面仍可正常调用
  const saved = await h.bridge(sid, token, 'ctx.storage.set', { key: 'draft', value: 'keep-me' })
  assertEqual(saved.ok, true)

  const events: SseEvent[] = []
  const sub = h.subscribe((event) => events.push(event))
  await sub.ready

  const callsBefore = h.shell!.calls.length
  const result = await h.bridge(sid, token, 'ctx.screenshot.start')
  assertEqual(result.ok, true, `截图调用应成功：${JSON.stringify(result.error ?? {})}`)
  assertEqual(result.result, true, '壳返回 {ok:true} 时原语返回 true')

  await h.shell!.waitFor('screenshot.start')
  const newCalls = h.shell!.calls.slice(callsBefore).filter((call) => call.method !== 'window.isVisible' && call.method !== 'window.bounds')
  assertEqual(
    newCalls.filter((call) => call.method === 'screenshot.start').length,
    1,
    '截图只向壳请求一次，内核不得重复发起',
  )
  assert(
    newCalls.every((call) => call.method !== 'window.hide'),
    `截图原语不应由内核再发 window.hide：${JSON.stringify(newCalls)}`,
  )

  await new Promise((resolve) => setTimeout(resolve, 120))
  assert(
    !events.some((event) => event.event === 'shell/visibility' && (event.data as { visible?: boolean })?.visible === false),
    `截图期间不得广播窗口隐藏：${JSON.stringify(events)}`,
  )
  assert(
    !events.some((event) => event.event === 'session/closed'),
    `截图期间不得关闭当前插件会话：${JSON.stringify(events)}`,
  )

  const after = await h.config()
  assertEqual(after.hideOnBlur, true, '截图不得永久修改用户的 hideOnBlur 配置')

  // 会话仍存活：可以继续读写本会话上下文
  const read = await h.bridge(sid, token, 'ctx.storage.get', { key: 'draft' })
  assertEqual(read.ok, true, `截图后会话应继续可用：${JSON.stringify(read.error ?? {})}`)
  assertEqual(read.result, 'keep-me')
  sub.stop()
})

test('重复截图请求依次转发由壳侧独占保护裁决，内核不缓存 OCR 专属状态', async () => {
  const before = await h.config()
  const { sid, token } = await h.openSession('shot-session', 'panel')
  const first = await h.bridge(sid, token, 'ctx.screenshot.start')
  const second = await h.bridge(sid, token, 'ctx.screenshot.start')
  assertEqual(first.ok, true)
  assertEqual(second.ok, true)
  const shotCalls = h.shell!.calls.filter((call) => call.method === 'screenshot.start')
  assert(shotCalls.length >= 2, '两次请求都应到达壳，由壳的通用交互会话守卫决定是否并发')
  const after = await h.config()
  assertEqual(after.hideOnBlur, before.hideOnBlur, '配置保持不变')
})

const failed = await run('截图系统交互会话契约（OCR-03）')
await h.stop()
if (failed > 0) process.exit(1)
