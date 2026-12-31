/**
 * 壳 ↔ 内核 通知契约（requirements §4.1 / §6.2）。
 *
 * 这里守的是一条**边界不变量**：窗口显隐的裁决者只有壳一处，内核只广播状态、绝不自行切换。
 *
 * 为什么值得单独一条测试：这个 bug 在两边各自的源码里都看不出问题 ——
 * 壳 `toggle` 写了显示/隐藏，内核 `hotkey/pressed` 也写了一版 `isVisible → hide/show`。
 * 合在一起就是"一次热键被 toggle 两遍"：壳刚显示 → 内核立刻隐藏，
 * 表现是**按热键窗口闪一下就消失，而托盘左键完全正常**（托盘不经过内核）。
 * 只有站在壳那一侧观察内核越界发了什么，才抓得住。
 *
 * 后半段（内核侧收口）守的是另一件事：**隐藏要多绕一圈，而且这一圈以回执收尾**。
 * 内核先把 `shell/visibility(false)` 广播出去让 UI 播离场动画，**等 UI 回执
 * 「最后一帧画出来了」（`/api/window/hidden`）才真去敲壳**。多出来的这一圈带出两个风险：
 *   ① 回执一直不来（UI 没了 / SSE 断了）—— 必须有兜底（`HIDE_FALLBACK_MS`）把窗口收掉；
 *   ② 动画还没演完用户又按了热键 —— 排队中的那次隐藏必须自己作废（连迟到的回执也不能把窗口偷走）。
 *
 * 装置形态：假壳 = **真壳那条 stdio JSON-RPC**（子进程 stdin/stdout）；可见性广播经 SSE 观察（UI 那条）。
 * 注意跨进程时序：**事件是异步到达的**，断言前一律 `waitFor`。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness } from '../helpers/harness'

/** 与 `apps/kernel/src/{window_visibility,kernel}.rs` 对齐的合同值 */
const HIDE_FALLBACK_MS = 500
const SHOW_ANIMATION_MS = 80
const SELECTION_MAX_CHARS = 400

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms))

const h = await createHarness({ label: 'shell-link', fakeShell: true })
const shell = h.shell
if (!shell) throw new Error('fakeShell 未启用')

/** 收一份内核广播出来的可见性序列（SSE，UI 走的同一条路） */
async function recordVisibility(): Promise<{ seen: Array<boolean | undefined>; stop: () => void }> {
  const seen: Array<boolean | undefined> = []
  const sub = h.subscribe((event) => {
    if (event.event === 'shell/visibility') seen.push((event.data as { visible?: boolean } | undefined)?.visible)
  })
  await sub.ready
  return { seen, stop: sub.stop }
}

test('壳通知 window/toggled(visible) 后，内核不得再自行切换显隐', async () => {
  shell.sent.length = 0
  shell.notify('window/toggled', { visible: true })
  await sleep(150)
  assert(
    !shell.sent.includes('window.hide'),
    `内核不应自行隐藏窗口（否则热键唤出会被立刻撤销），实际发出：${shell.sent.join(', ') || '无'}`,
  )
})

test('window/toggled(visible=false) 先广播、不落地；等到 UI 回执才隐藏（且只隐藏一次）', async () => {
  shell.sent.length = 0
  shell.notify('window/toggled', { visible: false })
  await sleep(150)
  assertEqual(
    shell.sent.length,
    0,
    `内核只能先广播：回执没来就落地会把淡出砍在中间（旧画面留在窗口里 = 下次唤出闪一下），实际发出：${shell.sent.join(', ')}`,
  )
  await h.api('/api/window/hidden', { method: 'POST', body: JSON.stringify({ opacity: 0, elapsedMs: 150 }) })
  await shell.waitFor('window.hide')
  assertEqual(shell.sent.filter((m) => m === 'window.hide').length, 1, '一次隐藏应当且只应当落地一次')
})

test('失焦仍是内核的职责：壳通知 window/blurred 时按 hideOnBlur 隐藏', async () => {
  shell.sent.length = 0
  shell.notify('window/blurred', {})
  await shell.waitFor('window.hide')
  assertEqual(shell.sent.filter((m) => m === 'window.hide').length, 1, '失焦应当且只应当隐藏一次')
})

test('hideOnBlur=false 时，壳通知失焦也不隐藏', async () => {
  await h.patchConfig({ hideOnBlur: false })
  shell.sent.length = 0
  shell.notify('window/blurred', {})
  await sleep(150)
  assertEqual(shell.sent.length, 0, `关掉失焦隐藏后不应有壳侧调用，实际：${shell.sent.join(', ')}`)
})

// ── 离场动画：隐藏要「先广播、演完再走」────────────────────────

test('失焦隐藏先广播、等回执；回执之前绝不落地', async () => {
  await h.patchConfig({ hideOnBlur: true })
  shell.sent.length = 0
  shell.notify('window/blurred', {})
  await sleep(150)
  assert(
    !shell.sent.includes('window.hide'),
    `UI 还没回执就落地会把淡出砍在中间（半透明的一帧留在窗口里 = 下次唤出闪一下），实际发出：${shell.sent.join(', ')}`,
  )
  await h.api('/api/window/hidden', { method: 'POST', body: JSON.stringify({ opacity: 0, elapsedMs: 150 }) })
  await shell.waitFor('window.hide')
  assertEqual(shell.sent.filter((m) => m === 'window.hide').length, 1, '一场离场应当且只应当隐藏一次')
})

test('离场动画途中重新唤出：排队中的隐藏必须作废（迟到的回执也不能把窗口偷走）', async () => {
  shell.sent.length = 0
  shell.notify('window/blurred', {})
  await sleep(80)
  // 用户又按了一次热键（壳已经显示，这里只是把结果报给内核）
  shell.notify('window/toggled', { visible: true })
  await sleep(60)
  // UI 那次「离场演完了」的回执照旧发出来，但它属于已经被撤销的那一次隐藏
  await h.api('/api/window/hidden', { method: 'POST', body: JSON.stringify({ opacity: 0, elapsedMs: 140 }) })
  await sleep(HIDE_FALLBACK_MS + 120)
  assertEqual(
    shell.sent.filter((m) => m === 'window.hide').length,
    0,
    `重新唤出后不该再把窗口藏回去（热键连按会被偷走窗口），实际发出：${shell.sent.join(', ') || '无'}`,
  )
})

/**
 * 回执不能是唯一的路：UI 没了 / SSE 断了 / 回执丢了，窗口也必须收得掉 ——
 * 「按了热键窗口消失不了」比「闪一下」严重得多。
 */
test('回执一直不来时，兜底时长到点也要落地（且只落地一次）', async () => {
  shell.sent.length = 0
  shell.notify('window/blurred', {})
  await shell.waitFor('window.hide', HIDE_FALLBACK_MS + 900)
  assertEqual(shell.sent.filter((m) => m === 'window.hide').length, 1, '兜底到点应当且只应当隐藏一次')
})

test('hide 与 show 都广播可见性（UI 的弹窗动效靠它触发）', async () => {
  const shown = await recordVisibility()
  await h.api('/api/window/show', { method: 'POST' })
  await h.waitFor(() => shown.seen.length >= 1, 2000, '显示广播')
  shown.stop()
  assertEqual(shown.seen.length, 1, `内核自己唤出窗口也要广播，实际广播了 ${shown.seen.length} 次`)
  assertEqual(shown.seen[0], true, '内核唤出时必须广播 visible=true，否则 UI 会停在透明态')

  shell.sent.length = 0
  const hidden = await recordVisibility()
  await h.api('/api/window/hide', { method: 'POST' })
  await h.waitFor(() => hidden.seen.length >= 1, 2000, '隐藏广播')
  hidden.stop()
  assertEqual(hidden.seen.length, 1, `隐藏前必须先广播一次，实际 ${hidden.seen.length} 次`)
  assertEqual(hidden.seen[0], false, '隐藏时必须广播 visible=false')
})

/**
 * 显示广播**不能立刻发**。
 *
 * 壳的 `show()` 返回 ≠ 窗口已经上屏、webview 已经恢复绘制；而 CSS 的时间线不会等，
 * 立刻广播就会让 UI 的入场动画在窗口还没有画面时播完（实测反馈：动效好像没实现）。
 * 这条守的是「晚一点广播」，不是具体数值 —— 数值由 SHOW_ANIMATION_MS 决定。
 */
test('显示广播要等窗口上屏：晚一点才发 visible=true', async () => {
  const { seen, stop } = await recordVisibility()
  shell.notify('window/toggled', { visible: true })
  await sleep(Math.floor(SHOW_ANIMATION_MS / 2))
  assertEqual(
    seen.length,
    0,
    `窗口还没上屏就不该广播可见（否则入场动画会被吞掉），实际广播了 ${seen.length} 次`,
  )
  await h.waitFor(() => seen.length >= 1, 1000, '延迟的显示广播')
  stop()
  assertEqual(seen[seen.length - 1], true, '晚一点必须补上 visible=true')
})

test('/api/window/visible 如实回答窗口当前是否可见', async () => {
  const res = await h.api<{ ok: boolean; visible: boolean | null }>('/api/window/visible')
  assertEqual(res.visible, true, '假壳固定回答可见，UI 靠它校正启动时的状态')
})

/**
 * 「问不到壳」必须和「窗口不可见」区分开。
 *
 * 这一条是实测抓出来的：`isVisible()` 原本把请求异常吞成 `false`，
 * standalone（`pnpm dev` / 浏览器开发）下没有壳，于是 UI 每次启动都得出「窗口是隐藏的」，
 * 把整个界面设成 opacity 0 —— 浏览器里开发启动台直接白屏，且现象完全不指向根因。
 */
test('没有壳时 /api/window/visible 必须回答 null，不能退化成 false', async () => {
  const bare = await createHarness({ label: 'no-shell' })
  try {
    const res = await bare.api<{ ok: boolean; visible: boolean | null }>('/api/window/visible')
    assertEqual(
      res.visible,
      null,
      `问不到壳时要回答 null（UI 据此保持可见），实际：${JSON.stringify(res.visible)}`,
    )
  } finally {
    await bare.stop()
  }
})

/**
 * 显示这条路也要「回报」，只是方向反过来：**敲壳失败也绝不能吞掉广播**。
 *
 * 漏报的后果不是少一次动画，而是 UI 停在 `opacity: 0` —— 那是一块透明窗口，
 * 用户会以为启动台压根没打开（比"没有动效"严重得多）。所以 `showWindowAnimated`
 * 把广播放在 `finally` 里：显示这条路径只加不减。
 */
test('敲壳唤出失败（壳没连上）时，仍必须广播 visible=true', async () => {
  const bare = await createHarness({ label: 'no-shell-show' })
  try {
    const seen: Array<boolean | undefined> = []
    const sub = bare.subscribe((event) => {
      if (event.event === 'shell/visibility') seen.push((event.data as { visible?: boolean } | undefined)?.visible)
    })
    await sub.ready
    await bare.api('/api/window/show', { method: 'POST' }).catch(() => undefined)
    await bare.waitFor(() => seen.length >= 1, 2000, '敲壳失败后的显示广播')
    sub.stop()
    assertEqual(seen.length, 1, `敲壳失败也要广播一次，实际广播了 ${seen.length} 次`)
    assertEqual(seen[0], true, '广播必须是 visible=true，否则 UI 会停在透明态')
  } finally {
    await bare.stop()
  }
})

/**
 * 唤出时带上「前台选中的文本」（requirements §3.1）。
 *
 * 两件事必须一起成立，缺一个都是坏体验：
 *  - **带得上**：用户在别的 App 里选了一段文字再按热键，就是想让启动台拿它去搜；
 *  - **不越界**：搜索框里已经有用户打了一半的字时**绝不覆盖** ——
 *    选区大多数时候只是顺带的上下文，正在输的内容才是明确意图。
 *
 * 读取只能发生在**窗口上屏之前**（壳侧 `selection.rs`）：窗口一显示，前台就是自己，
 * 选区随之消失。所以选区是随 `window.show` 的返回值 / `window/toggled` 通知回来的，
 * 不是内核回头去问。
 */
test('唤出时把选中文本带进搜索框（壳读、内核决定填不填）', async () => {
  const seen: string[] = []
  const sub = h.subscribe((event) => {
    if (event.event === 'ui/searchContent') seen.push(String((event.data as { value?: string } | undefined)?.value ?? ''))
  })
  await sub.ready

  const clearContent = () => h.api('/api/search', { method: 'POST', body: JSON.stringify({ query: '' }) })
  const waitForEvent = (count: number) => h.waitFor(() => seen.length >= count, 2000, '搜索框内容广播')

  // 热键路径：壳在 window/toggled 里把"上屏之前"读到的选区一起带回来
  await clearContent()
  shell.notify('window/toggled', { visible: true, selection: 'createLogger' })
  await waitForEvent(1)
  assertEqual(seen.length, 1, `应当广播一次搜索框内容，实际 ${seen.length} 次`)
  assertEqual(seen[0], 'createLogger', '选中文本应当被填进搜索框')

  // 内核自己唤出的路径（托盘 / `/api/window/show`）：选区来自 window.show 的返回值
  shell.showSelection = 'from-show-result'
  await clearContent()
  seen.length = 0
  await h.api('/api/window/show', { method: 'POST' })
  await waitForEvent(1)
  assertEqual(seen.length, 1, `window.show 路径也应当带上，实际 ${seen.length} 次`)
  assertEqual(seen[0], 'from-show-result', 'window.show 返回值里的选区同样要带上')

  // 搜索框非空 ⇒ 不覆盖（用户已经开始打字）
  shell.showSelection = 'should-not-replace'
  await h.api('/api/search', { method: 'POST', body: JSON.stringify({ query: '用户打了一半' }) })
  seen.length = 0
  await h.api('/api/window/show', { method: 'POST' })
  await sleep(200)
  assertEqual(seen.length, 0, '搜索框非空时不得覆盖用户输入')

  // 超长（选了一整篇文档）⇒ 不带：那只会变成一次必然搜不到的查询
  shell.showSelection = 'x'.repeat(SELECTION_MAX_CHARS + 1)
  await clearContent()
  seen.length = 0
  await h.api('/api/window/show', { method: 'POST' })
  await sleep(200)
  assertEqual(seen.length, 0, `超过 ${SELECTION_MAX_CHARS} 字的选中文本不带`)

  sub.stop()
  shell.showSelection = null
  await clearContent()
})

/**
 * 状态条要回答的是"启动台一共占多少"：内存必须是**壳 + 内核两进程之和**，
 * 而壳那一半只有壳自己知道（`app.usage`）。
 *
 * 少了它的后果不是少一个数字，而是让用户低估占用 —— 而"轻不轻"正是这个数字存在的理由。
 */
test('状态条把壳的那一半算进去（app.usage → /api/system/stats）', async () => {
  const res = await h.api<{
    ok: boolean
    stats: { app: { rss: number; rssShell: number; rssKernel: number } }
  }>('/api/system/stats')

  assertEqual(res.stats.app.rssShell, shell.usage.rss, '壳的内存应当来自 app.usage')
  assert(res.stats.app.rssKernel > 0, '内核自己那一半也要报出来')
  assertEqual(res.stats.app.rss, res.stats.app.rssShell + res.stats.app.rssKernel, '总量必须是两进程之和')
  assert(shell.sent.includes('app.usage'), '内核必须真的去问壳要占用，而不是只报自己')
})

test('独立窗口外观：初次加载、实时事件与原生标题栏都收到当前主题', async () => {
  const seen: string[] = []
  const sub = h.subscribe(({ event, data }) => {
    if (event === 'ui/theme') seen.push((data as { theme: string }).theme)
  })
  await sub.ready
  try {
    for (const theme of ['light', 'dark']) {
      shell.sent.length = 0
      const count = seen.length
      await h.api('/api/ui/theme', { method: 'POST', body: JSON.stringify({ theme }) })
      await h.waitFor(() => seen.length > count, 2000, '独立页主题事件')
      assertEqual(seen[count], theme)
      assertEqual((await h.api<{ theme: string }>('/api/bootstrap')).theme, theme)
      assert(shell.sent.includes('window.setDetachedTheme'), '同步原生标题栏')
    }
  } finally {
    sub.stop()
  }
})

const failed = await run('壳 ↔ 内核 通知契约')
await h.stop()
if (failed > 0) process.exit(1)
