/**
 * 插件页窗口（requirements §3.1）：
 *  - 初始尺寸来自清单 `windowSize`（缺省 720×560），可缩放但**不记忆**；
 *  - `/api/window/detach` 把一个已打开的会话交给独立窗口（壳建原生窗口）；
 *  - 独立窗口关闭（壳通知 `window/detachedClosed`）⇒ 会话结束并广播 `session/closed`。
 *
 * 尺寸记忆（config.windowBounds）已移除：这里守住「不落盘」与新的独立窗口生命周期。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness } from '../helpers/harness'

/** 与 `apps/kernel/src/config.rs` 的窗口常量对齐（合同值，改动会被本用例拦下） */
const MIN_WINDOW_HEIGHT = 64
const MAX_WINDOW_WIDTH = 2000

const h = await createHarness({ label: 'window-detach', fixtures: ['echo-plugin'], fakeShell: true })
const shell = h.shell
if (!shell) throw new Error('fakeShell 未启用')

test('view 结果带初始尺寸：未声明 windowSize 时 720×560', async () => {
  const view = await h.invoke('echo-plugin:echo')
  const data = view.data as { width?: number; height?: number } | undefined
  assertEqual(data?.width, 720, '缺省宽度 720')
  assertEqual(data?.height, 560, '缺省高度 560')
})

test('窗口几何不再进 config：windowBounds 字段不存在', async () => {
  const config = await h.config()
  assertEqual(config.windowBounds, undefined, '配置里不该再有 windowBounds（尺寸不跨会话记忆）')
})

test('保存尺寸：windowSizes 落盘，越界 / 折叠高度一律丢弃', async () => {
  await h.patchConfig({
    windowSizes: {
      keepass: { width: 1080, height: 720 },
      tiny: { width: 720, height: 74 },
      'too-wide': { width: 99999, height: 800 },
      half: { width: 900 },
    },
  })
  const config = await h.config()
  assertEqual(config.windowSizes.keepass?.width, 1080, '合法尺寸要落盘')
  assertEqual(config.windowSizes.keepass?.height, 720)
  assertEqual(config.windowSizes.tiny, undefined, '折叠高度不能当用户尺寸保存')
  assertEqual(config.windowSizes['too-wide']?.width, 2000, '超上限夹住')
  assertEqual(config.windowSizes.half, undefined, '半个尺寸丢弃')
})

test('独立窗口尺寸：用户保存值优先于清单默认值', async () => {
  await h.patchConfig({ windowSizes: { 'echo-plugin': { width: 900, height: 650 } } })
  const view = await h.invoke('echo-plugin:echo')
  const sid = (view.data as { sid?: string } | undefined)?.sid
  assert(sid !== undefined)
  shell.calls.length = 0
  const res = await h.api<{ ok: boolean }>('/api/window/detach', {
    method: 'POST',
    body: JSON.stringify({ sid }),
  })
  assertEqual(res.ok, true)
  const call = shell.calls.find((item) => item.method === 'window.detach')
  assert(call !== undefined, '壳必须收到 window.detach')
  assertEqual(call?.params.width, 900, '保存的宽度优先于清单 / 默认值')
  assertEqual(call?.params.height, 650, '保存的高度优先于清单 / 默认值')
  await h.patchConfig({ windowSizes: {} })
})

test('/api/window/setBounds：先钳制、再转发壳，返回壳应用后的几何', async () => {
  shell.bounds = { x: 0, y: 0, width: 720, height: 480 }
  shell.calls.length = 0
  const res = await h.api<{ ok: boolean; bounds?: { x: number; y: number; width: number; height: number } }>(
    '/api/window/setBounds',
    { method: 'POST', body: JSON.stringify({ x: -50, y: 30, width: 99999, height: 10 }) },
  )
  const call = shell.calls.find((item) => item.method === 'window.setBounds')
  assert(call !== undefined, '内核必须把几何转发给壳')
  assertEqual(call?.params.x, -50, '位置原样转发')
  assertEqual(call?.params.width, MAX_WINDOW_WIDTH, '发给壳的必须是钳制后的宽')
  assertEqual(call?.params.height, MIN_WINDOW_HEIGHT, '高度不能小于最小值')
  assertEqual(res.bounds?.width, MAX_WINDOW_WIDTH, '返回壳应用后的几何')
})

test('/api/window/setBounds：半个坐标 / 空请求直接拒绝，绝不转发脏值', async () => {
  shell.calls.length = 0
  const half = await h.api<{ ok: boolean; error?: { code: string } }>('/api/window/setBounds', {
    method: 'POST',
    body: JSON.stringify({ x: 10, width: 800, height: 600 }),
  })
  assertEqual(half.ok, false, '半个位置必须拒绝')
  assertEqual(half.error?.code, 'BAD_ARGS', '按参数错误返回（400）')
  const empty = await h.api<{ ok: boolean; error?: { code: string } }>('/api/window/setBounds', {
    method: 'POST',
    body: JSON.stringify({}),
  })
  assertEqual(empty.ok, false, '什么都没给也要拒绝')
  assertEqual(
    shell.calls.filter((item) => item.method === 'window.setBounds').length,
    0,
    '不该把脏值发给壳',
  )
})

test('/api/window/resizable：折叠态关掉原生缩放要转发给壳', async () => {
  shell.calls.length = 0
  const res = await h.api<{ ok: boolean; enabled?: boolean }>('/api/window/resizable', {
    method: 'POST',
    body: JSON.stringify({ enabled: false }),
  })
  assertEqual(res.ok, true)
  const call = shell.calls.find((item) => item.method === 'window.setResizable')
  assert(call !== undefined, '内核必须把缩放开关转发给壳')
  assertEqual(call?.params.enabled, false, '折叠态要关掉原生缩放')
  const bad = await h.api<{ ok: boolean; error?: { code: string } }>('/api/window/resizable', {
    method: 'POST',
    body: JSON.stringify({ enabled: 'no' }),
  })
  assertEqual(bad.ok, false, 'enabled 必须是布尔')
})

test('/api/window/detach：把会话的插件页 URL 交给壳开独立窗口', async () => {
  const view = await h.invoke('echo-plugin:echo')
  const sid = (view.data as { sid?: string } | undefined)?.sid
  assert(sid !== undefined, '必须先拿到会话 sid')
  shell.calls.length = 0
  const res = await h.api<{ ok: boolean; sid?: string }>('/api/window/detach', {
    method: 'POST',
    body: JSON.stringify({ sid }),
  })
  assertEqual(res.ok, true)
  assertEqual(res.sid, sid, '响应里带回 sid')
  const call = shell.calls.find((item) => item.method === 'window.detach')
  assert(call !== undefined, '壳必须收到 window.detach')
  assertEqual(call?.params.sid, sid, 'sid 原样交给壳（窗口 label 用它）')
  const url = String(call?.params.url ?? '')
  assert(url.includes('detached=1'), 'URL 必须带 detached=1（同一 UI 包的简化布局）')
  assert(url.includes(`sid=${sid}`), 'URL 必须带 sid')
  assert(url.includes('view='), 'URL 必须带插件页的 iframe 地址')
  assertEqual(call?.params.width, 720, '未声明时独立窗口用 720 宽')
  assertEqual(call?.params.height, 560, '未声明时独立窗口用 560 高')
})

test('/api/window/detach：未知会话按 NOT_FOUND 拒绝', async () => {
  const res = await h.api<{ ok: boolean; error?: { code: string } }>('/api/window/detach', {
    method: 'POST',
    body: JSON.stringify({ sid: 'no-such-session' }),
  })
  assertEqual(res.ok, false)
  assertEqual(res.error?.code, 'NOT_FOUND')
})

test('/api/window/closeDetached：把关闭请求转给壳（幂等）', async () => {
  shell.calls.length = 0
  const res = await h.api<{ ok: boolean }>('/api/window/closeDetached', {
    method: 'POST',
    body: JSON.stringify({ sid: 'whatever' }),
  })
  assertEqual(res.ok, true)
  const call = shell.calls.find((item) => item.method === 'window.closeDetached')
  assert(call !== undefined, '壳必须收到 window.closeDetached')
  assertEqual(call?.params.sid, 'whatever')
})

test('独立窗口关闭：壳通知 detachedClosed ⇒ 会话结束并广播 session/closed', async () => {
  const view = await h.invoke('echo-plugin:echo')
  const sid = (view.data as { sid?: string } | undefined)?.sid
  assert(sid !== undefined)
  const closed: Array<Record<string, unknown>> = []
  const sub = h.subscribe((event) => {
    if (event.event === 'session/closed') closed.push(event.data as Record<string, unknown>)
  })
  await sub.ready
  shell.notify('window/detachedClosed', { sid })
  await h.waitFor(() => closed.some((item) => item.sid === sid), 5000, 'session/closed 广播')
  sub.stop()
})

test('/api/window/setBounds：支持 gravity=center + sizeHint + overrideSize 原子居中转发', async () => {
  shell.calls.length = 0
  const res = await h.api<{
    ok: boolean
    defaultSize?: { width: number; height: number }
    effectiveSize?: { width: number; height: number }
  }>('/api/window/setBounds', {
    method: 'POST',
    body: JSON.stringify({
      gravity: 'center',
      sizeHint: { preset: 'wide', minWidth: 740, minHeight: 480 },
      overrideSize: { width: 1120, height: 740 },
    }),
  })
  assertEqual(res.ok, true)
  const call = shell.calls.find((item) => item.method === 'window.setBounds')
  assert(call !== undefined, '壳必须收到 window.setBounds')
  assertEqual(call?.params.gravity, 'center', '重力方向透传为 center')
  assertEqual((call?.params.sizeHint as { preset?: string })?.preset, 'wide', 'sizeHint 透传给壳求解')
  assertEqual((call?.params.overrideSize as { width?: number })?.width, 1120, 'overrideSize 透传给壳受当前 Work Area 约束')
  assertEqual(res.effectiveSize?.width, 1120, '回传壳求解后的生效尺寸')
})

test('/api/window/setHeight：透传 detent 与 reposition 并回传当前屏宿主几何', async () => {
  shell.calls.length = 0
  const res = await h.api<{
    ok: boolean
    height?: number
    width?: number
    host?: { width: number; expandedHeight: number }
  }>('/api/window/setHeight', {
    method: 'POST',
    body: JSON.stringify({ height: 680, detent: 'expanded', reposition: true }),
  })
  assertEqual(res.ok, true)
  const call = shell.calls.find((item) => item.method === 'window.setHeight')
  assert(call !== undefined, '壳必须收到 window.setHeight')
  assertEqual(call?.params.height, 680, '不再写死 640 上限，交由壳按当前屏 Work Area 裁决')
  assertEqual(call?.params.detent, 'expanded', 'detent 透传')
  assertEqual(call?.params.reposition, true, 'reposition 透传')
  assertEqual(res.host?.width, 726, '回传当前屏求解的宿主宽度')
})

test('window/toggled 携带 host 几何时广播进 shell/visibility', async () => {
  const events: Array<Record<string, unknown>> = []
  const sub = h.subscribe((event) => {
    if (event.event === 'shell/visibility') events.push(event.data as Record<string, unknown>)
  })
  await sub.ready
  shell.notify('window/toggled', {
    visible: true,
    host: { width: 860, collapsedHeight: 96, expandedHeight: 680, minExpandedHeight: 220 },
  })
  await h.waitFor(() => events.some((item) => (item.host as { width?: number } | undefined)?.width === 860), 3000)
  sub.stop()
})

const failed = await run('插件页窗口与独立窗口')
await h.stop()
if (failed > 0) process.exit(1)
