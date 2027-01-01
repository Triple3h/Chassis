<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import ActionsMenu from './components/ActionsMenu.vue'
import DetailPanel from './components/DetailPanel.vue'
import FooterBar from './components/FooterBar.vue'
import IconGlyph from './components/IconGlyph.vue'
import PluginView from './components/PluginView.vue'
import ResultGrid from './components/ResultGrid.vue'
import SearchBox from './components/SearchBox.vue'
import SystemStats from './components/SystemStats.vue'
import WindowResizeHandles from './components/WindowResizeHandles.vue'
import { api, subscribeEvents, type HostGeometry, type SurfaceRegion, type WindowSizePair } from './lib/api'
import {
  COLLAPSED_HEIGHT,
  DEFAULT_HOST_WIDTH,
  FOOTER_HEIGHT,
  GRID_METRICS,
  MAX_WINDOW_HEIGHT,
  MIN_WINDOW_HEIGHT,
  PANEL_PADDING,
  SEARCH_BAR_HEIGHT,
  SEARCH_CAPSULE_HEIGHT,
  SEARCH_ROW_PADDING_X,
  SEARCH_ROW_TOP,
  SHORTCUT_BTN_GAP,
  SHORTCUT_BTN_SIZE,
  SHORTCUT_CLUSTER_GAP,
  buildGridRows,
  buildSections,
  columnsFor,
  flattenItems,
  moveItem,
  moveVertical,
  rowHeightOf,
  type GridMetrics,
  type ResultGroup,
} from './lib/grid'
import { formatKeys, matchChord } from './lib/keys'
import { createHoverGate } from './lib/pointerGate'
import { buildShortcutViews } from './lib/shortcuts'
import { fileSearchArgs, isFileQuery, suggestPlugins } from './lib/suggestions'
import { cancelWindowHeightAnimation, finishHostResize, setWindowHeight } from './lib/windowMotion'
import { useDataStore } from './stores/data'
import { t, pluginName, shortcutLabel, setLanguage } from './lib/locale'
import { useUiStore, type FooterButtonView, type PluginViewState } from './stores/ui'
import type { ActionResult, ResultItem } from '@launcher/plugin-manifest'
import type { RankedResult, ShortcutView } from './lib/types'

const data = useDataStore()
const ui = useUiStore()

const searchBox = ref<InstanceType<typeof SearchBox> | null>(null)
const clipboardKind = ref<'text' | 'image' | ''>('')
const canReadImage = computed(() => data.plugins.some(plugin =>
  plugin.id === 'ocr' && plugin.builtin && plugin.state === 'active' &&
  plugin.capabilities.includes('clipboard.read') && !plugin.deniedCapabilities.includes('clipboard.read'),
))

function onClipboardKind(event: Event): void {
  const kind: unknown = (event as CustomEvent).detail
  clipboardKind.value = kind === 'text' || kind === 'image' ? kind : ''
}

async function useClipboard(kind: 'text' | 'image'): Promise<void> {
  if (ui.query || ui.inPluginView) return
  const token = visibilityToken
  try {
    if (kind === 'image') {
      if (!canReadImage.value) {
        ui.showToast(t('请启用文字识别并允许读取剪贴板', 'Enable OCR and allow clipboard access'))
        return
      }
      const { result } = await api.invoke('ocr:ocr', { source: 'clipboard' })
      if (token === visibilityToken && !ui.query && !ui.inPluginView) handleResult(result)
      else if (result.kind === 'view') {
        const view = result.data as PluginViewState
        await api.closeSession(view.sid)
      }
      return
    }
    const text = (await navigator.clipboard.readText()).trim().replace(/[\r\n]+/g, ' ')
    if (token !== visibilityToken || ui.query || ui.inPluginView) return
    if (!text || text.length > 4096) {
      ui.showToast(t('请复制 1 至 4096 个字符后重试', 'Copy 1 to 4096 characters and try again'))
      return
    }
    ui.setQuery(text)
    searchBox.value?.focus()
  } catch {
    ui.showToast(t('无法读取剪贴板，请重新复制后再试', 'Clipboard unavailable. Copy and try again.'))
  }
}
type PluginViewExposed = InstanceType<typeof PluginView>
const pluginRef = ref<PluginViewExposed | null>(null)
const keptPluginRefs = new Map<string, PluginViewExposed>()
const viewportHeight = ref(420)
/** 网格容器实测逻辑宽度 → 自适应列数（小屏 6 列 / 14 寸 7 列 / 大屏 8–9 列） */
const containerWidth = ref(DEFAULT_HOST_WIDTH)
/** 壳层按当前屏 Work Area 流体求解出的宿主宽度与展开高度上限（无壳开发态回退 720×560） */
const hostWidth = ref(DEFAULT_HOST_WIDTH)
const hostExpandedMaxHeight = ref(MAX_WINDOW_HEIGHT)
const hostMinExpandedHeight = ref(MIN_WINDOW_HEIGHT)
let disposeEvents: (() => void) | null = null

/**
 * 空闲揭示（DESIGN §16.8）：唤醒先落入干净的搜索胶囊，短顿 180ms 后让
 * 固定快捷圆钮 + 设置圆钮优雅滑出；任意按键 / 点击都会取消本次揭示并重新计时。
 */
const revealed = ref(false)
const REVEAL_DELAY_MS = 180
let revealTimer = 0
/**
 * 唤出后补焦（对标 Spotlight：热键一按就能打字）。
 * 壳把 App / 窗口变成 key 有延迟（0 / 150ms 两次 set_focus），UI 第一次 focus 可能被系统吞掉；
 * 这里在揭示后补几次，直到焦点真的落进输入框。用户一旦点击 / 隐藏就停。
 */
let focusRetryToken = 0
let focusRetryTimers: number[] = []
/** 点击过搜索型插件圆钮后的占位提示（"搜索应用"），输入或换焦点即清掉 */
const scopeHint = ref('')
/**
 * 键盘导航模式：只有 Tab 触发的焦点才画搜索胶囊的外环。
 * 唤醒时输入框是程序化聚焦、鼠标点击后也是指针焦点，这两种情况只保留光标与中性边，
 * 避免每次唤出都有一圈比内容更亮的蓝环（a11y 的可见焦点在键盘路径上仍然保留）。
 */
const keyboardNav = ref(false)
/** 回车时最新一轮搜索还没出结果：先挂起，落地后再执行（避免打开上一轮的选中项） */
const activatePending = ref(false)
/** hover 门控：结果在静止指针下重排会补发 mouseenter，坐标没变就不改选中 */
const hoverGate = createHoverGate()
/** 正在执行「交棒给外部应用」的结果：隐藏广播到达时播启动动效，而不是普通收起 */
const launchPending = ref(false)
/** 启动动效正在播放（模板把 class 挂到 .shell） */
const launching = ref(false)
let launchTimer = 0
/**
 * 插件页在当前屏 Work Area 下的标称默认尺寸与生效尺寸（由壳层 Center Gravity 求解回传）：
 * - 用户显式「保存当前大小」后以 `config.windowSizes` 覆盖（切屏时仍受当前 Work Area 约束）；
 * - 「恢复默认大小」删除覆盖、重新按当前屏求解；拖动本身不记忆。
 */
const pluginDefaultSize = ref<WindowSizePair>({ width: 720, height: 560 })
const pluginSolvedEffectiveSize = ref<WindowSizePair | null>(null)
/** 当前插件有没有用户保存过的尺寸覆盖 */
const pluginSizeOverride = computed(() => {
  const view = ui.pluginView
  return view ? data.config?.windowSizes?.[view.pluginId] : undefined
})
// 两个按钮在插件页**常驻**：用户可能用窗口边缘拉大（不经过自绘把手），
// 按「本次拖过才露」会让人找不到入口。宿主态不出现。
const canSaveSize = computed(() => ui.inPluginView)
const canResetSize = computed(() => ui.inPluginView)
/** 当前插件页该用的生效尺寸（壳已按当前屏 Work Area 求解时以壳结果为准） */
const effectivePluginSize = computed(() => pluginSolvedEffectiveSize.value ?? pluginSizeOverride.value ?? pluginDefaultSize.value)
/** 尺寸和「当前生效值」一样时，保存没有意义（置灰） */
const saveDisabled = computed(() => {
  const size = currentSize.value
  const target = effectivePluginSize.value
  return Math.abs(size.width - target.width) <= 1 && Math.abs(size.height - target.height) <= 1
})
/** 没有保存的覆盖、且尺寸也没偏离当前屏求解默认尺寸时，恢复没有意义（置灰） */
const resetDisabled = computed(() => {
  if (pluginSizeOverride.value !== undefined) return false
  const size = currentSize.value
  const target = pluginDefaultSize.value
  return Math.abs(size.width - target.width) <= 1 && Math.abs(size.height - target.height) <= 1
})

function applyHostGeometry(host?: HostGeometry): void {
  if (!host) return
  const prevWidth = hostWidth.value
  if (Number.isFinite(host.width) && host.width >= 480) {
    hostWidth.value = Math.round(host.width)
    document.documentElement.style.setProperty('--cx-window-width', `${hostWidth.value}px`)
  }
  if (Number.isFinite(host.expandedHeight) && host.expandedHeight >= COLLAPSED_HEIGHT) {
    hostExpandedMaxHeight.value = Math.round(host.expandedHeight)
  }
  if (Number.isFinite(host.minExpandedHeight) && host.minExpandedHeight >= COLLAPSED_HEIGHT) {
    hostMinExpandedHeight.value = Math.round(host.minExpandedHeight)
  }
  if (!ui.inPluginView && !windowHidden.value && isCollapsed.value && hostWidth.value !== prevWidth) {
    syncNativeSurface(0)
  }
}

function setHostWindowHeight(
  height: number,
  options: {
    immediate?: boolean
    force?: boolean
    durationMs?: number
    animateLarge?: boolean
    detent?: 'collapsed' | 'expanded'
    reposition?: boolean
  } = {},
): void {
  setWindowHeight(height, {
    ...options,
    detent: options.detent ?? (ui.expanded ? 'expanded' : 'collapsed'),
    onHost: applyHostGeometry,
  })
}

/** 进入、切换或恢复插件页时调用壳层 Center Gravity 原子居中（先按安全区 resize 再居中 + 同步原生表面） */
async function applyPluginWindowBounds(view: PluginViewState, useOverride = true): Promise<void> {
  await finishHostResize()
  if (ui.pluginView?.sid !== view.sid || windowHidden.value) return
  const fallback: WindowSizePair = { width: view.width ?? 720, height: view.height ?? 560 }
  pluginDefaultSize.value = fallback
  const override = useOverride ? data.config?.windowSizes?.[view.pluginId] : undefined
  pluginSolvedEffectiveSize.value = override ?? fallback
  void api
    .setWindowBounds({
      gravity: 'center',
      ...(view.windowSize ? { sizeHint: view.windowSize } : { width: fallback.width, height: fallback.height }),
      ...(override ? { overrideSize: override } : {}),
    })
    .then((res) => {
      if (ui.pluginView?.sid !== view.sid) return
      if (res?.defaultSize) pluginDefaultSize.value = res.defaultSize
      if (res?.effectiveSize) pluginSolvedEffectiveSize.value = res.effectiveSize
      requestAnimationFrame(() => measure())
    })
    .catch(() => undefined)
}

/**
 * 窗口是否已被壳藏起来 —— 整个「弹窗动效」的总开关。
 *
 * 初值取 `false`（当作可见）是刻意的：万一可见性事件因为任何原因没到，
 * 最坏结果只是少一次入场动画，而反过来（默认不可见）会让整个启动台变成一片透明。
 * 挂载时再问内核一次，把「用户提前按了热键」这种情况校正回来。
 */
const windowHidden = ref(false)
/** 是否已经收到过 shell/visibility；事件永远比启动时的查询新，收到过就不再采纳查询结果 */
let sawVisibilityEvent = false
/** 显隐相位的令牌：等待揭示的过程中又来了新的一次显隐，旧回调要自己作废 */
let visibilityToken = 0
/** 进入隐藏态的时刻（`performance.now()`）：用来识别「离场还没演完，用户又按了一次」 */
let hiddenAtMs = 0
/** 本次隐藏落地后是否已完成折叠搜索态复位（避免重复清空刚到达的选中文本） */
let resetOnHidden = false
/**
 * 在这个窗口内重新唤出 = 用户在撤销那次隐藏（热键连按），不该重播入场动画。
 *
 * 上限必须**小于**「离场演完 + 回执」的耗时（≈140+100ms）：再晚窗口就已经真的藏了，
 * 那时必须走「等窗口能画」的正常路径，否则入场动画会在没有画面的时候被吞掉。
 */
const REVEAL_FAST_MS = 180
/** 离场回执的定时器（同一时刻只有一个） */
let exitAckTimer = 0
/** 回执余量：离场时长之外再留给合成器两帧 + IPC 抖动 */
const EXIT_ACK_MARGIN_MS = 100

/**
 * 隐藏落地 / 唤出 = 回到首页：插件页不跨窗口留在前台（声明了 keepAlive 的插件页停靠后台保留会话与内存态，
 * 如密码库后台免密计时；普通插件页关闭会话）；查询默认清空，`keepQuery`（设置「唤出时保留上次输入」）打开时留着。
 * 只在真正隐藏落地或重新唤出时调用 —— 热键连按打断离场的快速路径保持原样。
 */
function resetToHome(): void {
  ui.actionsOpen = false
  ui.detailOpen = false
  scopeHint.value = ''
  if (data.config?.keepQuery) {
    ui.parkOrClosePluginView()
    return
  }
  ui.setQuery('')
}

/**
 * 在窗口已藏到屏外时立刻复位为折叠搜索态（DOM、窗口尺寸、阴影、原生玻璃同步落位），
 * 保证下次唤出时壳的 North Gravity 定位、窗口高度与玻璃区域都已就位，绝不出现「从大变小」闪烁。
 */
function resetWhileHidden(): void {
  resetToHome()
  const shouldExpand = Boolean(data.config?.keepQuery && ui.query.trim())
  ui.setExpanded(shouldExpand)
  setHostWindowHeight(shouldExpand ? desiredHeight.value : COLLAPSED_HEIGHT, {
    immediate: true,
    force: true,
    detent: shouldExpand ? 'expanded' : 'collapsed',
  })
  syncWindowChrome(0)
  resetOnHidden = true
}

function onKeptLoaded(sid: string): void {
  if (ui.pluginView?.sid === sid) ui.pluginLoading = false
}

function setKeptPluginRef(sid: string, el: unknown): void {
  if (el) keptPluginRefs.set(sid, el as PluginViewExposed)
  else keptPluginRefs.delete(sid)
}

function getPluginRef(sid: string): PluginViewExposed | null {
  if (ui.pluginView?.sid === sid && !ui.pluginView.keepAlive) return pluginRef.value
  return keptPluginRefs.get(sid) ?? null
}

function allPluginRefs(): PluginViewExposed[] {
  const list = [...keptPluginRefs.values()]
  if (pluginRef.value && ui.pluginView && !ui.pluginView.keepAlive) list.push(pluginRef.value)
  return list
}

let pluginFocusTimers: number[] = []

function cancelPluginFocusRetries(): void {
  for (const timer of pluginFocusTimers) window.clearTimeout(timer)
  pluginFocusTimers = []
}

function focusActivePluginView(): void {
  cancelPluginFocusRetries()
  const sid = ui.pluginView?.sid
  if (!sid) return
  const tryFocus = (): void => {
    if (windowHidden.value || ui.pluginView?.sid !== sid) return
    getPluginRef(sid)?.focus()
  }
  void nextTick(tryFocus)
  for (const delay of [80, 180]) {
    pluginFocusTimers.push(window.setTimeout(tryFocus, delay))
  }
}

/** 撤掉「下一次隐藏要播启动动效」的标记（成功交棒前它只是临时状态） */
function clearLaunchPending(): void {
  if (launchTimer) window.clearTimeout(launchTimer)
  launchTimer = 0
  launchPending.value = false
}

/**
 * 窗口显隐 → 界面相位。**隐藏立刻做，显示要等到「窗口真的能画」了再做。**
 *
 * 为什么显示不能立刻摘掉隐藏态：窗口一旦被壳藏起来，webview 的绘制会被系统挂起，
 * 而 CSS transition 的时钟照走 —— 立刻摘掉的话，等绘制恢复，动画早跑完了，
 * 用户看到的只是「啪」一下整块出现（也就是"动效好像没实现"）。
 *
 * 等待拆成两段：
 *   ① 页面还被系统标成 `hidden`（窗口还没上屏）就先等 `visibilitychange`，另有 400ms 兜底；
 *   ② 再等「webview 真的开始在画了」（`waitForPaint()`：页面可见后等两帧），
 *      动画才有一个已经被画出来的起点。
 */
function setWindowVisible(visible: boolean): void {
  const token = ++visibilityToken
  window.clearTimeout(exitAckTimer)
  exitAckTimer = 0
  if (!visible) {
    clipboardKind.value = ''
    windowHidden.value = true
    resetOnHidden = false
    cancelWindowHeightAnimation()
    cancelReveal()
    cancelFocusRetries()
    cancelPluginFocusRetries()
    revealed.value = false
    keyboardNav.value = false
    activatePending.value = false
    if (ui.pluginView?.keepAlive) {
      getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: false })
    }
    // 刚执行完「打开应用 / 文件 / 链接」：这一次收起是交棒，不是被取消
    if (launchPending.value) {
      clearLaunchPending()
      launching.value = true
    }
    hiddenAtMs = performance.now()
    syncNativeSurface(140)
    armExitAck(token)
    return
  }
  // 重新可见：上一位主人的启动动效、挂起的回车、静止指针的旧坐标都不该跨窗口保留
  clearLaunchPending()
  launching.value = false
  activatePending.value = false
  hoverGate.reset()
  if (!windowHidden.value) return
  // 离场还在演（多半是热键连按，壳那边也刚撤掉排队中的隐藏）：立刻恢复可见。
  // transition 会从当前值自然反向，视觉上就是「淡出到一半又淡回来」；
  // 再走一遍「等窗口能画」的流程反而会让用户看到「闪一下又回来」。
  if (performance.now() - hiddenAtMs < REVEAL_FAST_MS) {
    windowHidden.value = false
    syncNativeSurface(200)
    if (ui.pluginView?.keepAlive) {
      getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: true })
      focusActivePluginView()
    }
    return
  }
  // 真正的重新唤出（离场已经演完，不是热键连按）：
  // 每次唤出都回到搜索框启动台（keepAlive 插件页已停靠在后台保持会话与免密计时）。
  // 正常路径已在隐藏落地后完成复位；这里兜底处理回执未完成或内核超时兜底隐藏的情况，
  // 并在 waitForPaint 之前以 0 时长先落位，杜绝上屏后从大变小。
  if (!resetOnHidden) {
    resetWhileHidden()
  }
  resetOnHidden = false
  const reveal = (): void => {
    if (token !== visibilityToken) return
    void waitForPaint().then(() => {
      if (token !== visibilityToken) return
      windowHidden.value = false
      revealed.value = false
      // 托盘「设置… / 插件管理… / 检查更新…」会在唤出后立刻发 ui/openView：按插件 Size Hint 原子居中展示。
      if (ui.inPluginView && ui.pluginView) {
        applyPluginWindowBounds(ui.pluginView, true)
        syncWindowChrome(240)
        scheduleReveal()
        if (ui.pluginView.keepAlive) {
          getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: true })
          focusActivePluginView()
        } else {
          focusSearchAfterShow()
        }
        return
      }
      // 每次唤出都从折叠态开始；只有「唤出时保留上次输入」或选中文本带入导致有查询时才直接展开
      const hadQuery = Boolean(ui.query.trim())
      ui.setExpanded(hadQuery)
      // 唤出 = 回到宿主当前屏的 Fluid Clamping 宽度 + North Gravity 顶边锚点
      if (hadQuery) {
        setHostWindowHeight(desiredHeight.value, { immediate: true, force: true, detent: 'expanded' })
      } else {
        setHostWindowHeight(COLLAPSED_HEIGHT, { immediate: true, force: true, detent: 'collapsed' })
      }
      syncWindowChrome(240)
      scheduleReveal()
      // 从插件页复位回来时 SearchBox 刚重新挂载，DOM 焦点跟着旧 iframe 一起没了；
      // 等窗口真的能画之后再拿焦点，否则打不进字；壳的激活还可能晚一步，所以要补几次。
      focusSearchAfterShow()
    })
  }
  if (document.visibilityState === 'hidden') {
    const onVisible = (): void => {
      if (document.visibilityState !== 'visible') return
      document.removeEventListener('visibilitychange', onVisible)
      reveal()
    }
    document.addEventListener('visibilitychange', onVisible)
    window.setTimeout(() => {
      document.removeEventListener('visibilitychange', onVisible)
      reveal()
    }, 400)
    return
  }
  reveal()
}

/**
 * 离场回执：等「离场动画的最后一帧已经画出来了」再让内核真正把窗口藏起来。
 *
 * 为什么必须是回执而不是固定时长：隐藏广播要穿过 内核 → SSE → webview 才会变成
 * CSS 的起点，这段延迟不可控（几毫秒到几十毫秒都有）。固定时长一旦砍在淡出中途，
 * webview 就会把「半透明面板」留成最后一帧 —— 下次唤出时合成器先亮它：
 * 用户看到的是「闪一下，像打开了两次」。
 *
 * 等待 = 离场时长（`--motion-fast`，含减弱动态效果的降级值）+ 两帧余量，
 * 让合成器有时间把最后那帧（opacity 0）提交上去；回执里带 `opacity` 只是留证据。
 */
function armExitAck(token: number): void {
  const startedAt = performance.now()
  window.clearTimeout(exitAckTimer)
  exitAckTimer = window.setTimeout(() => {
    exitAckTimer = 0
    // 等待期间又被唤出（或又隐了一次）：这次的回执作废，别把窗口藏了
    if (token !== visibilityToken) return
    const shell = document.querySelector<HTMLElement>('.shell')
    const opacity = shell ? Number(getComputedStyle(shell).opacity) : 0
    void api
      .confirmWindowHidden({ opacity, elapsedMs: Math.round(performance.now() - startedAt) })
      .catch(() => undefined)
      .finally(() => {
        if (token !== visibilityToken || !windowHidden.value) return
        resetWhileHidden()
      })
  }, exitAckDelayMs())
}

/** 离场时长 + 余量：从 CSS 令牌 `--motion-fast` 读，避免和样式表两处维护 */
function exitAckDelayMs(): number {
  const raw = getComputedStyle(document.documentElement).getPropertyValue('--motion-fast').trim()
  const value = Number.parseFloat(raw)
  const duration = Number.isFinite(value) ? (raw.endsWith('ms') ? value : value * 1000) : 140
  return Math.round(duration + EXIT_ACK_MARGIN_MS)
}

/**
 * 等「webview 真的在画了」：页面可见之后再等两帧就够。
 *
 * 窗口被藏起来时 WebKit 会停渲染、rAF 跟着停；页面上屏后 rAF 重新跑起来这件事本身
 * 就是「帧循环已经转起来了」的信号 —— 再等一帧，隐藏态（opacity 0）已经被画出来，
 * 入场动画就有了一个真实的起点。
 *
 * 为什么不再等「恢复后的那个长帧」（实测录屏）：从旧画面被擦掉到动画开始是一段**空窗**，
 * 用户盯着空窗口等 200ms —— 比入场动画本身还长。上限 `maxMs` 只防 rAF 因为任何原因不来；
 * 最后还有一道 setTimeout 保险 —— 无论 rAF 走不走，界面都必须被显出来：
 * **白屏比没有动画严重得多**。
 */
function waitForPaint(maxMs = 120): Promise<void> {
  return new Promise((resolve) => {
    let settled = false
    const finish = (): void => {
      if (settled) return
      settled = true
      resolve()
    }
    window.setTimeout(finish, maxMs + 200)
    const start = performance.now()
    let frames = 0
    const tick = (): void => {
      if (settled) return
      frames += 1
      if (frames >= 2 || performance.now() - start >= maxMs) {
        finish()
        return
      }
      requestAnimationFrame(tick)
    }
    requestAnimationFrame(tick)
  })
}

/**
 * 兜底：窗口自己拿到焦点 ⇒ 它不可能是隐藏的。
 *
 * 兜的是「事件丢了」这一类意外（SSE 还没连上 / 断线重连期间刚好唤出）。
 * 一旦漏掉那次广播，界面会停在 opacity 0 —— 窗口是出来了，但用户看到的是一片透明，
 * 比少一次动画严重得多。焦点事件在宿主、webview、UI 三处都不需要额外协议，代价为零。
 * 它和广播走同一条揭示路径（一样等绘制恢复），所以不会把入场动画抢跑掉。
 */
function clearHiddenByFocus(): void {
  const wasHidden = windowHidden.value
  if (wasHidden) setWindowVisible(true)
  // 壳在窗口可见后约 150ms 才真正把 Accessory App 激活；reveal 路径里的首次 focus 会落空。
  // 窗口成为 key 后补输入焦点，保证唤出即可直接打字。
  if (ui.inPluginView) {
    // 系统对话框 / 系统截图结束后窗口重新聚焦：把焦点还给当前插件页（尤其是 OCR 截图后恢复原界面）
    focusActivePluginView()
  } else if (!ui.actionsOpen && !ui.detailOpen) {
    if (wasHidden) focusSearchAfterShow()
    else searchBox.value?.focus()
  }
}

const metrics = computed<GridMetrics>(() => GRID_METRICS[data.config?.density === 'compact' ? 'compact' : 'comfortable'])
const columns = computed(() => columnsFor(containerWidth.value))

const sections = computed(() =>
  buildSections({
    query: ui.query.trim(),
    pinned: data.pinnedResults,
    best: data.results,
    suggestions: (data.config?.extendedSearch && !isFileQuery(ui.query)) || data.searchPending || !data.response
      ? []
      : suggestPlugins(ui.query, data.plugins, [...data.pinnedResults, ...data.results]),
    recent: data.recentResults,
    plugins: data.pluginResults,
    columns: columns.value,
    expanded: ui.expandedGroups,
  }),
)

/** 插件 id → 清单简介：网格 hover 时展示；结果项本身不带顶层 description */
const pluginDescriptions = computed<Record<string, string>>(() => {
  const map: Record<string, string> = {}
  for (const plugin of data.plugins) {
    if (plugin.description) map[plugin.id] = plugin.description
  }
  return map
})
const rows = computed(() => buildGridRows(sections.value, columns.value))
const items = computed(() => flattenItems(rows.value))
const selectedResult = computed<RankedResult | null>(() => items.value[ui.selected] ?? null)
const pinnedSection = computed(() => sections.value.find((section) => section.group === 'pinned'))

/** 圆钮 = 面板「常用」分区的同一份固定项（最多 4 个）；没有固定项时回退到设置里的插件入口 */
const shortcuts = computed<ShortcutView[]>(() =>
  buildShortcutViews({
    pinned: data.pinnedResults,
    shortcutIds: data.config?.pinnedShortcuts,
    plugins: data.plugins,
  }).map(shortcutLabel),
)
const clipboardAction = computed(() => {
  if (ui.query || (clipboardKind.value === 'image' && !canReadImage.value)) return ''
  // 窄屏优先保留用户固定项，展开面板后再提供剪贴板按钮。
  const count = shortcuts.value.length + 2
  const required = 240 + 2 * SEARCH_ROW_PADDING_X + SHORTCUT_CLUSTER_GAP +
    count * SHORTCUT_BTN_SIZE + (count - 1) * SHORTCUT_BTN_GAP
  return ui.expanded || hostWidth.value >= required ? clipboardKind.value : ''
})
/** 固定项拖拽重排：只在「空输入 + 已展开 + 不止一条」时开放 */
const pinDraggable = computed(
  () => !ui.query.trim() && pinnedSection.value?.expanded === true && data.pinnedResults.length > 1,
)

const desiredHeight = computed(() => {
  // 折叠态 = 96px；展开只向下长高、顶边零位移，上限跟随当前屏 Work Area 流体求解结果
  if (!ui.expanded) return COLLAPSED_HEIGHT
  const content = rows.value.reduce((sum, row) => sum + rowHeightOf(row, metrics.value), 0)
  const chrome = SEARCH_BAR_HEIGHT + FOOTER_HEIGHT + PANEL_PADDING
  const maxH = hostExpandedMaxHeight.value
  const minH = Math.min(hostMinExpandedHeight.value, maxH)
  return Math.min(maxH, Math.max(minH, content + chrome))
})

/** 折叠态（= 窗口无壳）：只有一行搜索与圆钮 */
const isCollapsed = computed(() => !ui.inPluginView && !ui.expanded)

// ── 折叠 / 展开 / 空闲揭示 ─────────────────────────────────
function canReveal(): boolean {
  return (
    !windowHidden.value &&
    !ui.inPluginView &&
    // 揭示组只属于折叠态：结果面板展开后搜索行不再出现圆钮
    !ui.expanded &&
    !ui.query.trim() &&
    !ui.actionsOpen &&
    !ui.detailOpen
  )
}

function cancelReveal(): void {
  window.clearTimeout(revealTimer)
  revealTimer = 0
}

/** 空闲 800ms 后揭示；不满足条件时立即收掉 */
function scheduleReveal(delay = REVEAL_DELAY_MS): void {
  cancelReveal()
  if (!canReveal()) {
    revealed.value = false
    return
  }
  revealTimer = window.setTimeout(() => {
    revealTimer = 0
    if (canReveal()) revealed.value = true
  }, delay)
}

function cancelFocusRetries(): void {
  focusRetryToken += 1
  for (const timer of focusRetryTimers) window.clearTimeout(timer)
  focusRetryTimers = []
}

/** 唤出 / 窗口获得焦点后补几次输入焦点：壳激活晚于 UI 的第一次 focus */
function focusSearchAfterShow(): void {
  cancelFocusRetries()
  const token = focusRetryToken
  const tryFocus = (): void => {
    if (token !== focusRetryToken) return
    if (windowHidden.value || ui.inPluginView || ui.actionsOpen || ui.detailOpen) return
    searchBox.value?.focus()
  }
  tryFocus()
  for (const delay of [80, 180, 320, 600]) {
    focusRetryTimers.push(window.setTimeout(tryFocus, delay))
  }
}

/** 任意按键 / 点击：取消本次揭示，重新计时（鼠标移动、悬停不算） */
function noteActivity(): void {
  if (ui.inPluginView) return
  revealed.value = false
  scheduleReveal()
}

/** 计算当前形态下壳层原生玻璃的逻辑区域（折叠态 = 胶囊 + 独立圆钮；展开态 / 插件页 = 整窗） */
function computeSurfaceRegions(): SurfaceRegion[] {
  const alpha = windowHidden.value ? 0 : 1
  const winW = window.innerWidth || hostWidth.value
  const winH = window.innerHeight || COLLAPSED_HEIGHT

  if (ui.inPluginView || ui.expanded) {
    return [
      {
        x: 0,
        y: 0,
        width: winW,
        height: winH,
        radius: 24,
        alpha,
        style: 'regular',
        fillWindow: true,
      },
    ]
  }

  // 折叠态宿主宽度取壳层按当前屏 Work Area 流体求解的 hostWidth（而非硬编码 720）：
  // 从宽插件页隐藏复位时 window.innerWidth 可能尚未收到 resize，按 hostWidth 算胶囊宽度避免原生玻璃过宽。
  const targetW = hostWidth.value || winW
  const innerW = Math.max(240, targetW - SEARCH_ROW_PADDING_X * 2)
  const btnCount = revealed.value ? shortcuts.value.length + 1 + Number(Boolean(clipboardAction.value)) : 0
  const clusterTotal =
    btnCount > 0
      ? SHORTCUT_CLUSTER_GAP + btnCount * SHORTCUT_BTN_SIZE + (btnCount - 1) * SHORTCUT_BTN_GAP
      : 0
  const capsuleW = Math.max(240, innerW - clusterTotal)

  const regions: SurfaceRegion[] = [
    {
      x: SEARCH_ROW_PADDING_X,
      y: SEARCH_ROW_TOP,
      width: capsuleW,
      height: SEARCH_CAPSULE_HEIGHT,
      radius: SEARCH_CAPSULE_HEIGHT / 2,
      alpha,
      style: 'regular',
      interactive: false,
    },
  ]

  if (btnCount > 0) {
    const btnY = SEARCH_ROW_TOP + (SEARCH_CAPSULE_HEIGHT - SHORTCUT_BTN_SIZE) / 2
    const step = SHORTCUT_BTN_SIZE + SHORTCUT_BTN_GAP
    const startX = SEARCH_ROW_PADDING_X + capsuleW + SHORTCUT_CLUSTER_GAP
    for (let i = 0; i < btnCount; i += 1) {
      regions.push({
        x: startX + i * step,
        y: btnY,
        width: SHORTCUT_BTN_SIZE,
        height: SHORTCUT_BTN_SIZE,
        radius: SHORTCUT_BTN_SIZE / 2,
        alpha,
        style: 'regular',
        interactive: true,
      })
    }
  }
  return regions
}

/** 同步原生液态玻璃 / Vibrancy 表面与主题外观；非 macOS 或开发态静默回落 CSS */
function syncNativeSurface(durationMs = 0): void {
  const theme = document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light'
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches
  void api
    .setWindowSurface({
      regions: computeSurfaceRegions(),
      theme,
      spacing: isCollapsed.value ? 8 : 0,
      durationMs: reduced ? 0 : durationMs,
    })
    .then((res) => {
      if (res?.mode) {
        document.documentElement.dataset.nativeSurface = res.mode
      }
    })
    .catch(() => undefined)
}

/** 窗口装饰只属于展开态（折叠态是透明无壳 + 独立原生玻璃体） */
function syncWindowChrome(surfaceDurationMs = 180): void {
  void api.setWindowShadow(!isCollapsed.value).catch(() => undefined)
  // 宿主搜索态固定（720 宽 + 内容高度），只有插件页开放原生缩放
  void api.setWindowResizable(ui.inPluginView).catch(() => undefined)
  syncNativeSurface(surfaceDurationMs)
}

/**
 * 展开 / 收起（DESIGN §16.2 / §16.4）：只改高度，顶边不动。
 * 用户手动调过的尺寸在折叠时先记下，展开时原样还原。
 */
function setExpanded(value: boolean): void {
  if (ui.inPluginView || value === ui.expanded) return
  if (!value) {
    ui.setExpanded(false)
    scopeHint.value = ''
    syncWindowChrome(0)
    setHostWindowHeight(COLLAPSED_HEIGHT, { immediate: true, force: true, detent: 'collapsed' })
    // 收起后只剩搜索框：焦点交还输入，接着就能直接打字
    searchBox.value?.focus()
    return
  }
  ui.setExpanded(true)
  syncWindowChrome(0)
  setHostWindowHeight(
    desiredHeight.value,
    windowHidden.value
      ? { immediate: true, force: true, detent: 'expanded' }
      : { durationMs: 220, animateLarge: true, detent: 'expanded' },
  )
}

/** 点击胶囊（不是里面的按钮）：展开面板并把焦点交还输入框（已展开时也要回到输入） */
function onSearchActivate(): void {
  scopeHint.value = ''
  setExpanded(true)
  searchBox.value?.focus()
}

/**
 * 搜索行圆钮：已固定项直接执行（与网格里点固定项同一条路径）；
 * 没有固定项时的回退插件入口则打开该插件第一个可搜索 view 命令，
 * 搜索型插件把焦点带回搜索框，用其命令占位提示下一步。
 */
async function openShortcut(shortcut: ShortcutView): Promise<void> {
  keyboardNav.value = false
  if (shortcut.unavailable) {
    ui.showToast(shortcut.reason ?? t('该插件当前不可用', 'This plugin is unavailable'))
    return
  }
  if (shortcut.result) {
    await executeResult(shortcut.result)
    return
  }
  const plugin = data.plugins.find((item) => item.id === shortcut.id)
  const view = plugin?.commands?.find((command) => command.mode === 'view' && !command.hidden)
  if (plugin && view) {
    try {
      const res = await api.invoke(`${plugin.id}:${view.name}`, fileSearchArgs(plugin, view.name, ui.query))
      handleResult(res.result)
    } catch (err) {
      ui.showToast(err instanceof Error ? err.message : t('打开插件失败', 'Could not open plugin'))
    }
    return
  }
  const placeholder = plugin?.commands?.find((command) => command.searchable && command.placeholder)?.placeholder
  scopeHint.value = placeholder ?? ''
  setExpanded(true)
  await nextTick()
  searchBox.value?.focus()
}

/** 失焦 / 点击窗口任意处：动作事件（圆钮内部已 stopPropagation，不会走到这里） */
function onWindowPointerDown(event: PointerEvent): void {
  keyboardNav.value = false
  cancelFocusRetries()
  const target = event.target as HTMLElement | null
  // 折叠态点击搜索胶囊即将展开面板：不在 pointerdown 提前触发揭示退场动画，
  // 避免先播一遍折叠态胶囊拉宽 + 隐藏设置钮，几十毫秒后松手又切展开态造成双重抖动
  if (isCollapsed.value && target?.closest('.search') && !target.closest('button')) return
  noteActivity()
}

// 原生拖放仅交给当前有选择权限的出厂基础视图，不发送给驻留 iframe。
function activeDropSid(): string | null {
  const view = ui.pluginView
  if (!view || windowHidden.value) return null
  const plugin = data.plugins.find(item => item.id === view.pluginId)
  if (!plugin?.builtin || !plugin.essential || !plugin.capabilities.includes('dialog.pick') ||
      plugin.deniedCapabilities.includes('dialog.pick')) return null
  return view.sid
}

function onNativeDrop(event: Event): void {
  const sid = activeDropSid()
  if (!sid) return
  const paths: unknown = (event as CustomEvent).detail
  if (Array.isArray(paths) && paths.every(path => typeof path === 'string')) {
    getPluginRef(sid)?.postEvent('dialog/drop', { paths })
  }
}

function onNativeDragEnter(event: Event): void {
  const sid = activeDropSid()
  if (!sid) return
  const count = Number((event as CustomEvent).detail)
  getPluginRef(sid)?.postEvent('dialog/drag-enter', { count: Number.isFinite(count) ? count : 0 })
}

function onNativeDragLeave(): void {
  const sid = activeDropSid()
  if (!sid) return
  getPluginRef(sid)?.postEvent('dialog/drag-leave', {})
}

// ── 初始化 ───────────────────────────────────────────────────
onMounted(async () => {
  window.addEventListener('chassis:clipboard-kind', onClipboardKind)
  systemScheme.addEventListener('change', onSystemSchemeChange)
  window.addEventListener('chassis:drop', onNativeDrop)
  window.addEventListener('chassis:drag-enter', onNativeDragEnter)
  window.addEventListener('chassis:drag-leave', onNativeDragLeave)
  applyTheme()
  try {
    await data.init()
    await data.runSearch('')
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('内核未连接', 'Kernel disconnected'))
  }
  disposeEvents = subscribeAll()
  window.addEventListener('keydown', onKeydown, true)
  window.addEventListener('resize', onWindowResize)
  window.addEventListener('focus', clearHiddenByFocus)
  window.addEventListener('pointerdown', onWindowPointerDown)
  window.addEventListener('pointermove', onPanelPointerMove)
  window.addEventListener('pointerup', onPanelPointerUp)
  measure()
  void api
    .windowBounds()
    .then((res) => {
      if (res?.host) applyHostGeometry(res.host)
    })
    .catch(() => undefined)
  // 挂载时也应用一次：UI 可能刚重载（内核重启 / 手动刷新），而窗口尺寸还停在上一次的模式上
  // （`inPluginView` 此刻必然是空的，所以这里应用的就是宿主态该有的尺寸）。
  const hadQuery = Boolean(ui.query.trim())
  ui.setExpanded(hadQuery)
  setHostWindowHeight(hadQuery ? desiredHeight.value : COLLAPSED_HEIGHT, {
    immediate: true,
    force: true,
    detent: hadQuery ? 'expanded' : 'collapsed',
  })
  syncWindowChrome()
  searchBox.value?.focus()
  scheduleReveal()
  // 触发点可能是「壳在 UI 加载完之前就显示过窗口」：只有问内核才知道当前该不该播入场动画。
  // 只在**明确**回答 false 时收起界面 —— null 表示内核问不到壳（standalone / `pnpm dev`），
  // 那种情况下根本没有"窗口隐藏"这回事，当成隐藏就是把自己藏没了。
  void api
    .windowVisible()
    .then((res) => {
      if (!sawVisibilityEvent && res.visible === false) {
        windowHidden.value = true
        resetOnHidden = true
        syncNativeSurface(0)
      }
    })
    .catch(() => undefined)
})

onUnmounted(() => {
  window.removeEventListener('chassis:clipboard-kind', onClipboardKind)
  systemScheme.removeEventListener('change', onSystemSchemeChange)
  window.removeEventListener('chassis:drop', onNativeDrop)
  window.removeEventListener('chassis:drag-enter', onNativeDragEnter)
  window.removeEventListener('chassis:drag-leave', onNativeDragLeave)
  disposeEvents?.()
  // 作废还在等「窗口能画」的那次揭示、还在等回执的那次离场：组件都卸载了，别再动相位
  visibilityToken += 1
  window.clearTimeout(exitAckTimer)
  cancelReveal()
  cancelFocusRetries()
  cancelPluginFocusRetries()
  window.removeEventListener('keydown', onKeydown, true)
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('focus', clearHiddenByFocus)
  window.removeEventListener('pointerdown', onWindowPointerDown)
  window.removeEventListener('pointermove', onPanelPointerMove)
  window.removeEventListener('pointerup', onPanelPointerUp)
})

/** 当前窗口实际尺寸（跟随 resize 更新）：判断「保存 / 恢复」是否有意义 */
const currentSize = ref({ width: window.innerWidth, height: window.innerHeight })

function measure(): void {
  currentSize.value = { width: window.innerWidth, height: window.innerHeight }
  viewportHeight.value = Math.max(
    120,
    window.innerHeight - SEARCH_BAR_HEIGHT - FOOTER_HEIGHT - PANEL_PADDING,
  )
}

/** 窗口尺寸变了：重算可视区（折叠态宽度变化时同步原生玻璃区域） */
function onWindowResize(): void {
  measure()
  if (isCollapsed.value) syncNativeSurface(0)
}

/** 内容高度 → 窗口高度；折叠态永远 96px。插件页尺寸由清单声明 / 用户缩放决定，不跟内容走 */
watch(desiredHeight, (height) => {
  if (ui.inPluginView || windowHidden.value) return
  if (!ui.expanded) {
    setHostWindowHeight(COLLAPSED_HEIGHT, { immediate: true, force: true, detent: 'collapsed' })
    return
  }
  setHostWindowHeight(height, { durationMs: 220, animateLarge: true, detent: 'expanded' })
})

/** 回到宿主态：直接原子切回当前鼠标所在屏的 North Gravity 展开/折叠态 */
function restoreHostGeometry(): void {
  const expanded = ui.expanded
  setHostWindowHeight(expanded ? desiredHeight.value : COLLAPSED_HEIGHT, {
    immediate: true,
    force: true,
    detent: expanded ? 'expanded' : 'collapsed',
    reposition: true,
  })
}

/** 「保存当前大小」：把当前尺寸显式写进配置（覆盖清单默认值，切屏时仍受当前 Work Area 约束） */
async function saveWindowSize(): Promise<void> {
  const view = ui.pluginView
  if (!view) return
  const known = data.config?.windowSizes ?? {}
  const size = { width: Math.round(window.innerWidth), height: Math.round(window.innerHeight) }
  try {
    await api.patchConfig({ windowSizes: { ...known, [view.pluginId]: size } })
    await data.loadConfig()
    pluginSolvedEffectiveSize.value = size
    ui.showToast(t('已保存当前大小', 'Window size saved'))
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('保存失败', 'Could not save'))
  }
}

/** 「恢复默认大小」：删掉保存的覆盖，重新按当前屏 Work Area 原子求解并居中 */
async function resetWindowSize(): Promise<void> {
  const view = ui.pluginView
  if (view && pluginSizeOverride.value !== undefined) {
    const known = { ...(data.config?.windowSizes ?? {}) }
    delete known[view.pluginId]
    try {
      await api.patchConfig({ windowSizes: known })
      await data.loadConfig()
    } catch {
      /* 内核没连上：尺寸仍回到默认，覆盖下次再说 */
    }
  }
  if (view) applyPluginWindowBounds(view, false)
}

/**
 * 鼠标手势：宿主搜索态固定在屏幕中间 —— 胶囊只认「点击」（展开 / 聚焦），
 * 不搬窗口；插件页仍可按住顶缘 / 自绘标题栏移动窗口（iframe 内的按下由 plugin-api 处理）。
 *
 * 结果网格、详情面板、菜单都**不**参与任何窗口手势 —— 那里每一次 mousedown 都有正经用途
 * （选中、拖拽固定项、点空白回搜索框）。
 */
const CLICK_SLOP = 4
let capsulePress: { x: number; y: number } | null = null

function onPanelMouseDown(event: MouseEvent): void {
  if (event.button !== 0) return
  const target = event.target as HTMLElement | null
  if (!target) return
  if (ui.inPluginView) {
    if (!target.closest('[data-drag-region]')) return
    if (target.closest('input, textarea, button, a, select, [contenteditable="true"]')) return
    event.preventDefault()
    void api.startWindowDrag().catch(() => undefined)
    return
  }
  if (target.closest('button, a, select, textarea, [contenteditable="true"]')) return
  if (!target.closest('.search')) return
  capsulePress = { x: event.clientX, y: event.clientY }
  // 输入框上不 preventDefault：光标 / 焦点照常落下
  if (!target.closest('input')) event.preventDefault()
}

function onPanelPointerMove(event: PointerEvent): void {
  const press = capsulePress
  if (!press) return
  // 移动超过阈值就不是点击了（文本选择 / 误触），松开不再展开
  if (Math.abs(event.clientX - press.x) >= CLICK_SLOP || Math.abs(event.clientY - press.y) >= CLICK_SLOP) {
    capsulePress = null
    if (isCollapsed.value) noteActivity()
  }
}

function onPanelPointerUp(): void {
  const press = capsulePress
  capsulePress = null
  if (press) onSearchActivate()
}

watch(() => data.config?.language, setLanguage, { immediate: true })

// 外观三项都要盯住：设置页改主题色 / 密度后内核会广播 `config/changed`，
// 只监听 theme 的话另外两项要等下次重载才生效（用户看到的就是「改了没反应」）。
watch(
  () => [data.config?.theme, data.config?.accent, data.config?.density],
  () => applyTheme(),
)

watch(
  () => ui.query,
  (value) => {
    // 回车之后又敲了一个字：那次回车属于旧文本，作废
    activatePending.value = false
    data.scheduleSearch(value)
    if (ui.inPluginView) return
    if (value.trim()) {
      // 输入即展开：圆钮先退场，结果面板再出来（DESIGN §16.8）
      revealed.value = false
      cancelReveal()
      scopeHint.value = ''
      setExpanded(true)
      return
    }
    // 清空后保持展开（输入法上屏时不抖动）；空闲 800ms 可再次揭示
    scheduleReveal()
  },
)

/** 最新一轮搜索落地后再执行被挂起的回车：打开的一定是最新查询的结果 */
watch(
  () => data.searchPending,
  (pending) => {
    if (pending || !activatePending.value) return
    activatePending.value = false
    if (!ui.expanded || ui.inPluginView) return
    void activate(ui.selected)
  },
)

/** 展开态收起揭示组（键盘 ⌘↓ 等不经过指针活动，也要立刻退场）；收起后重新计时 */
watch(
  () => ui.expanded,
  (expanded) => {
    if (expanded) {
      cancelReveal()
      revealed.value = false
      return
    }
    scheduleReveal()
  },
)

/** 折叠态圆钮揭示 / 收起 / 数量变化时同步原生液态玻璃区域 */
watch(revealed, (isRevealed) => {
  if (!isCollapsed.value || windowHidden.value) return
  syncNativeSurface(isRevealed ? 240 : 140)
})

watch(
  [() => shortcuts.value.length, clipboardAction],
  () => {
    if (!isCollapsed.value || !revealed.value || windowHidden.value) return
    syncNativeSurface(180)
  },
)

/** 菜单 / 详情 / 插件页打开时不揭示；关掉后重新开始 800ms 计时 */
watch(
  () => [ui.actionsOpen, ui.detailOpen, ui.inPluginView] as const,
  ([, , inView]) => {
    if (inView) {
      cancelReveal()
      revealed.value = false
      syncWindowChrome(0)
      return
    }
    if (!canReveal()) {
      revealed.value = false
      cancelReveal()
      return
    }
    scheduleReveal()
  },
)

watch(
  () => items.value.length,
  (count) => {
    ui.clampSelection(count)
  },
)

const systemScheme = window.matchMedia('(prefers-color-scheme: dark)')
function onSystemSchemeChange(): void {
  if (data.config?.theme === 'system') applyTheme()
}

function applyTheme(): void {
  const preference = data.config?.theme ?? 'system'
  const systemDark = systemScheme.matches
  const theme = preference === 'system' ? (systemDark ? 'dark' : 'light') : preference
  document.documentElement.dataset.theme = theme
  document.documentElement.dataset.density = data.config?.density ?? 'comfortable'
  if (data.config?.accent) document.documentElement.style.setProperty('--color-accent', data.config.accent)
  void api.reportTheme(theme).catch(() => undefined)
  syncNativeSurface(0)
  for (const frame of allPluginRefs()) {
    frame.postEvent('theme/changed', { theme, accent: data.config?.accent ?? '' })
  }
}

// ── 事件 ─────────────────────────────────────────────────────
function subscribeAll(): () => void {
  return subscribeEvents(
    (event, payload) => {
      data.handleEvent(event, payload)
      handleKernelEvent(event, payload)
    },
    (connected) => {
      data.connected = connected
    },
  )
}

function handleKernelEvent(event: string, payload: unknown): void {
  if (event === 'search/query') {
    const data = payload as { sid: string; query: string; token: number }
    if (ui.pluginView && data?.sid === ui.pluginView.sid) {
      getPluginRef(data.sid)?.postEvent('search/query', data)
    }
    return
  }
  if (event === 'ui/footer') {
    const data = payload as { sid: string; buttons: FooterButtonView[] }
    if (data?.sid) ui.setFooterForSid(data.sid, data.buttons ?? [])
    return
  }
  if (event === 'ui/searchContent') {
    const info = payload as { value?: string; source?: string; sid?: string } | undefined
    if (info?.source === 'selection' && ui.inPluginView) return
    const value = info?.value ?? ''
    // 插件读完初始输入后可清空搜索框。setQuery 会退出当前页面，只用于新的搜索。
    if (ui.pluginView && info?.sid && value === '') {
      if (ui.pluginView.sid === info.sid) ui.query = ''
      return
    }
    if (ui.pluginView?.keepAlive) {
      getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: false })
    }
    ui.setQuery(value)
    return
  }
  if (event === 'shell/visibility') {
    sawVisibilityEvent = true
    const info = payload as { visible?: boolean; host?: HostGeometry } | undefined
    if (info?.host) applyHostGeometry(info.host)
    const visible = info?.visible !== false
    setWindowVisible(visible)
    // 每次唤出都让首页（空查询）重查一次。
    // 否则会卡在「query 已清空、response 还是上一次带查询的结果」这种不一致里：
    // 带查询的响应没有 `groups.plugins`（内核只在空输入给「已安装插件」分组），
    // 渲染出来就是空态「还没有安装任何插件」，而且没有任何事件会把它救回来。
    if (visible && !ui.inPluginView && !ui.query) void data.runSearch('').catch(() => undefined)
    return
  }
  if (event === 'ui/hide') {
    void api.hideWindow().catch(() => undefined)
  }
  // 内核主动让 UI 打开插件页（托盘「设置…」「插件管理…」）：载荷 = invoke 的 ActionResult，
  // 复用同一条处理 —— 打开 iframe，失败时 toast
  if (event === 'ui/openView') {
    handleResult(payload as ActionResult)
    return
  }
  // 插件页会话被内核关掉：停用 / 卸载 ⇒ 直接卸载 iframe；重载 ⇒ 等 plugin/reloaded 后重开
  if (event === 'session/closed') {
    const info = payload as { sid?: string; reason?: string }
    if (!info?.sid) return
    const view = ui.pluginView
    const isForeground = view?.sid === info.sid
    const isKept = ui.keptViews.some((item) => item.sid === info.sid)
    if (!isForeground && !isKept) return
    if (isForeground && info.reason === 'reload') return
    if (!isForeground) {
      ui.destroyViewBySid(info.sid, false)
      return
    }
    // `ui` 是插件页自己关自己（插件主动调 commands.close）：
    // 彻底关闭会话并走「返回」收尾（含焦点交还搜索框）。
    if (info.reason === 'ui') {
      void leavePluginView(true)
      return
    }
    ui.destroyViewBySid(info.sid, false)
    restoreHostGeometry()
    const notice = info.reason === 'uninstall' ? t('插件已卸载，页面已关闭', 'Plugin uninstalled. Page closed.') : info.reason === 'disable' ? t('插件已停用，页面已关闭', 'Plugin disabled. Page closed.') : ''
    if (notice) ui.showToast(notice)
    return
  }
  // 插件重载完成：旧会话与旧端口都失效了，用同一命令换一个新会话重开
  if (event === 'plugin/reloaded') {
    const info = payload as { pluginId?: string; commands?: string[]; ok?: boolean }
    if (!info?.pluginId) return
    const view = ui.pluginView
    const foregroundMatches = Boolean(view && view.pluginId === info.pluginId)
    for (const kept of [...ui.keptViews]) {
      if (kept.pluginId !== info.pluginId) continue
      if (foregroundMatches && kept.sid === view?.sid) continue
      ui.destroyViewBySid(kept.sid, false)
    }
    if (!view || !foregroundMatches) return
    if (info.ok === false) {
      ui.destroyViewBySid(view.sid, false)
      restoreHostGeometry()
      ui.showToast(t('插件重载失败，页面已关闭', 'Could not reload plugin. Page closed.'))
      return
    }
    if (Array.isArray(info.commands) && !info.commands.includes(view.command)) {
      ui.destroyViewBySid(view.sid, false)
      restoreHostGeometry()
      ui.showToast(t('插件已重载，但该页面命令已不存在', 'This command is no longer available after reload.'))
      return
    }
    void reopenPluginView(view)
  }
}

// ── 键盘 ─────────────────────────────────────────────────────
function onKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return
  if (event.key === 'Tab') keyboardNav.value = true
  if (ui.inPluginView) {
    if (matchChord(event, 'Escape') || matchChord(event, 'Mod+W')) {
      event.preventDefault()
      event.stopPropagation()
      void leavePluginView()
      return
    }
    if (matchChord(event, 'Mod+,')) {
      event.preventDefault()
      void openSettings()
    }
    return
  }

  const target = event.target as HTMLElement | null
  // 任意按键都算「动作」：取消本次揭示并重新计时（DESIGN §16.8）。
  // 键盘操作揭示组里的圆钮除外 —— 按下 Enter 的那一刻把它藏掉就没法触发点击了。
  if (!target?.closest('[data-shortcut], .settings-btn')) noteActivity()

  if (ui.actionsOpen) {
    // Esc 交给 ActionsMenu 自己处理：先解除原位二次确认，再按才关闭菜单
    if (matchChord(event, 'Mod+K')) {
      event.preventDefault()
      ui.actionsOpen = false
    }
    return
  }

  // 系统状态胶囊已展开时，Esc 先收起状态面板，不直接折叠或隐藏启动台
  if (matchChord(event, 'Escape') && target?.closest('.stats')?.querySelector('[aria-expanded="true"]')) {
    return
  }

  // 焦点在按钮 / 链接上：Enter / Space 交给控件自己（别再被下方的「执行结果」抢走）
  if ((event.key === 'Enter' || event.key === ' ') && target?.closest('button, a, [role="button"]')) return

  // 网格里方向键 / 点击后焦点可能不在输入框：直接打字符就把焦点交还搜索框（不拦截这次输入）
  if (
    event.key.length === 1 &&
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey &&
    !event.isComposing &&
    !target?.closest('input, textarea, [contenteditable="true"]')
  ) {
    searchBox.value?.focus()
  }

  if (matchChord(event, 'Mod+ArrowDown')) {
    event.preventDefault()
    setExpanded(true)
    return
  }
  if (matchChord(event, 'Mod+ArrowUp')) {
    event.preventDefault()
    setExpanded(false)
    return
  }

  // 方向键按「格子」移动：↑↓ 同列换行，←→ 逐格
  if (ui.expanded && matchChord(event, 'ArrowDown')) {
    event.preventDefault()
    ui.selected = moveVertical(rows.value, ui.selected, 1)
    return
  }
  if (ui.expanded && matchChord(event, 'ArrowUp')) {
    event.preventDefault()
    ui.selected = moveVertical(rows.value, ui.selected, -1)
    return
  }
  if (ui.expanded && matchChord(event, 'ArrowRight')) {
    event.preventDefault()
    ui.selected = moveItem(rows.value, ui.selected, 1)
    return
  }
  if (ui.expanded && matchChord(event, 'ArrowLeft')) {
    event.preventDefault()
    ui.selected = moveItem(rows.value, ui.selected, -1)
    return
  }
  if (matchChord(event, 'Tab')) {
    // 折叠态 / 搜索行内：让原生 Tab 顺序走（输入框 → 圆钮 → 设置）
    if (!ui.expanded || target?.closest('.search-row')) return
    event.preventDefault()
    ui.selected = moveItem(rows.value, ui.selected, event.shiftKey ? -1 : 1)
    return
  }
  if (ui.expanded && event.key === 'Enter') {
    // 这里不用 matchChord：⇧/⌘ + Enter 要能命中同一分支
    event.preventDefault()
    if (event.shiftKey || event.metaKey || event.ctrlKey) void runSecondary()
    else void activate(ui.selected, true)
    return
  }
  if (ui.expanded && matchChord(event, 'Mod+K')) {
    event.preventDefault()
    openActionsFromKeyboard()
    return
  }
  if (matchChord(event, 'Mod+,')) {
    event.preventDefault()
    void openSettings()
    return
  }
  if (ui.expanded && matchChord(event, 'Mod+I')) {
    if (selectedResult.value?.item.detail) {
      event.preventDefault()
      ui.detailOpen = !ui.detailOpen
    }
    return
  }
  if (matchChord(event, 'Escape')) {
    event.preventDefault()
    stepwiseEscape()
  }
}

/** Esc 分级（DESIGN §16.6）：关详情 → 清空输入 → 收起面板 → 隐藏窗口 */
function stepwiseEscape(): void {
  if (ui.detailOpen) {
    ui.detailOpen = false
    return
  }
  if (ui.query) {
    ui.setQuery('')
    searchBox.value?.focus()
    return
  }
  if (ui.expanded) {
    setExpanded(false)
    return
  }
  // Esc 收起：哪怕刚执行过打开动作，这也是「取消」而不是交棒
  clearLaunchPending()
  void api.hideWindow().catch(() => undefined)
}

function openActionsFromKeyboard(): void {
  const el = document.querySelector<HTMLElement>('[data-selected="true"]')
  const rect = el?.getBoundingClientRect()
  ui.actionsAnchor = rect
    ? { x: rect.left + 24, y: rect.top + rect.height }
    : { x: window.innerWidth / 2 - 110, y: 120 }
  ui.actionsOpen = true
}

// ── 执行 ─────────────────────────────────────────────────────
/**
 * 执行一格结果。
 * `waitForLatest`：键盘 Enter 专用 —— 最新一轮搜索还没落地（防抖 / 请求 / 重试）时先挂起，
 * 否则「敲字后立刻回车」会打开上一轮结果里的那一项。点击不等待：用户点的就是眼前这一格。
 */
async function activate(index: number, waitForLatest = false): Promise<void> {
  if (waitForLatest && data.searchPending) {
    activatePending.value = true
    return
  }
  const result = items.value[index]
  if (result) await executeResult(result)
}

/** 网格点击与搜索行圆钮共用：执行一个结果项并刷新历史 / 固定 */
async function executeResult(result: RankedResult): Promise<void> {
  // 已经显式执行了一格：挂起的回车作废，别在结果回来后再开一次
  activatePending.value = false
  if (result.stale) {
    ui.showToast(t('该插件已不可用', 'Plugin unavailable'))
    return
  }
  const plugin = data.plugins.find(item => item.id === result.pluginId)
  if (result.suggestion || (result.pluginId === 'file-search' && result.command === 'panel')) {
    const args = plugin && fileSearchArgs(plugin, result.command, ui.query)
    const res = await api.invoke(`${result.pluginId}:${result.command}`, args)
    handleResult(res.result)
    await data.refreshLists()
    return
  }
  const item: ResultItem = result.item
  const payload: Parameters<typeof api.exec>[0] = { pluginId: result.pluginId, command: result.command, item }
  if (item.action.type === 'command' && item.action.args !== undefined) payload.args = item.action.args
  // 打开外部目标（应用 / 文件 / 链接，或显式声明 handsOff 的命令）会把焦点交出去：
  // 隐藏广播到达时改播启动动效。
  const handsOff = item.action.type === 'open' || (item.action.type === 'command' && item.action.handsOff === true)
  if (handsOff) {
    clearLaunchPending()
    launchPending.value = true
    // 兜底：目标没抢焦点（隐藏广播不来）时撤掉标记，别让下一次 Esc 误播启动动效
    launchTimer = window.setTimeout(() => {
      launchTimer = 0
      launchPending.value = false
    }, 1500)
  }
  try {
    const res = await api.exec(payload)
    if (!res.ok || res.result?.ok === false) clearLaunchPending()
    handleResult(res.result)
  } catch (err) {
    clearLaunchPending()
    throw err
  }
  await data.refreshLists()
}

async function runSecondary(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  const action = result.item.actions?.[0]
  if (!action) {
    ui.showToast(t('该项没有第二动作', 'No secondary action'))
    return
  }
  const res = await api.exec({ pluginId: result.pluginId, command: result.command, action })
  handleResult(res.result)
}

function handleResult(result?: ActionResult): void {
  if (!result) return
  if (!result.ok) {
    ui.showToast(result.error?.message ?? t('执行失败', 'Command failed'))
    return
  }
  if (result.kind === 'view' && result.data) {
    openViewWithSize(result.data as PluginViewState)
    return
  }
  if (result.kind === 'script' && result.data && typeof result.data === 'object') {
    const payload = result.data as { ok?: unknown; message?: unknown }
    if (payload.ok === false && typeof payload.message === 'string' && payload.message) {
      clearLaunchPending()
      ui.showToast(payload.message)
    }
  }
}

/**
 * 打开或切换插件页：交由壳层按当前屏 Work Area 使用 Center Window Gravity
 * 在单次原子几何更新中完成安全区缩容、正中定位与原生玻璃表面同步；再开放手动缩放。
 */
function openViewWithSize(view: PluginViewState): void {
  const existing = view.keepAlive ? ui.findKeptView(view.pluginId, view.command) : undefined
  if (existing) {
    if (ui.pluginView && ui.pluginView.sid !== existing.sid) {
      if (ui.pluginView.keepAlive) {
        getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: false })
      } else {
        void api.closeSession(ui.pluginView.sid).catch(() => undefined)
      }
    }
    if (view.windowSize) existing.windowSize = view.windowSize
    ui.activateKeptView(existing.sid)
    if (view.sid !== existing.sid) void api.closeSession(view.sid).catch(() => undefined)
    applyPluginWindowBounds(existing, true)
    getPluginRef(existing.sid)?.postEvent('view/visibility', { visible: true })
    focusActivePluginView()
    return
  }
  if (ui.pluginView && ui.pluginView.sid !== view.sid) {
    if (ui.pluginView.keepAlive) {
      getPluginRef(ui.pluginView.sid)?.postEvent('view/visibility', { visible: false })
    } else {
      void api.closeSession(ui.pluginView.sid).catch(() => undefined)
    }
  }
  ui.openPluginView(view)
  applyPluginWindowBounds(view, true)
}

/**
 * 插件重载后自动重开当前插件页（例如在插件管理页点「重载」重载了它自己 / 全部重载）。
 * 旧会话已被内核关闭、旧端口也停了，只有换新会话 + 新 URL 才能继续用。
 */
async function reopenPluginView(view: PluginViewState): Promise<void> {
  let result: ActionResult | undefined
  try {
    result = (await api.invoke(`${view.pluginId}:${view.command}`)).result
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('插件页重开失败', 'Could not reopen plugin'))
    ui.destroyViewBySid(view.sid, false)
    return
  }
  ui.removeKeptView(view.sid)
  if (ui.pluginView?.sid !== view.sid) {
    // 等待期间用户已经离开这个页面：把刚建的会话关掉，别留孤儿
    const fresh = result?.data as PluginViewState | undefined
    if (fresh?.sid) void api.closeSession(fresh.sid).catch(() => undefined)
    return
  }
  if (result?.ok && result.kind === 'view' && result.data) {
    openViewWithSize(result.data as PluginViewState)
    return
  }
  ui.showToast(result?.error?.message ?? t('插件页重开失败', 'Could not reopen plugin'))
  ui.destroyViewBySid(view.sid, false)
  restoreHostGeometry()
}

/**
 * 离开插件页回到搜索态（footer 的「返回」按钮、`Esc`、`⌘W` 都走这一条）。
 *
 * 必须 `await nextTick()` 再聚焦：插件页开着的时候 SearchBox 是卸载状态，
 * 它的模板 ref 是 null，同步调用 `.focus()` 只会静默失败 ——
 * 表现就是"回来了但键盘打不进字，还得用鼠标点一下"。
 */
async function leavePluginView(forceClose = false): Promise<void> {
  cancelPluginFocusRetries()
  keyboardNav.value = false
  const current = ui.pluginView
  if (current?.keepAlive && !forceClose) {
    getPluginRef(current.sid)?.postEvent('view/visibility', { visible: false })
  }
  if (forceClose && current) {
    ui.destroyViewBySid(current.sid, false)
  } else {
    ui.parkOrClosePluginView()
  }
  // 插件页返回 = 回到展开态（保留收起前的查询与选中项，DESIGN §16.4）
  ui.setExpanded(true)
  syncWindowChrome()
  scheduleReveal()
  restoreHostGeometry()
  await nextTick()
  searchBox.value?.focus()
}

/**
 * 把当前插件页移到独立窗口：会话交给新窗口持有（宿主**不关会话**），启动台回首页。
 * 独立窗口用原生标题栏，拖动 / 缩放完全交给系统，也不再有任何尺寸记忆。
 */
async function detachPluginView(): Promise<void> {
  const view = ui.pluginView
  if (!view) return
  try {
    await api.detachView(view.sid)
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('无法移到独立窗口', 'Could not open a separate window'))
    return
  }
  cancelPluginFocusRetries()
  keyboardNav.value = false
  ui.destroyViewBySid(view.sid, false)
  ui.setExpanded(true)
  syncWindowChrome()
  scheduleReveal()
  restoreHostGeometry()
  await nextTick()
  searchBox.value?.focus()
}

const DISMISSED_UPDATE_KEY = 'chassis.update.dismissedSignature'
const dismissedUpdateSignature = ref('')
try {
  dismissedUpdateSignature.value = localStorage.getItem(DISMISSED_UPDATE_KEY) ?? ''
} catch {
  /* ignore */
}

/** 展开态底栏左侧的克制更新提示（折叠态零红点，按版本签名可暂隐直到出现更新） */
const updateNoticeLabel = computed(() => {
  const summary = data.updateSummary
  if (!summary || summary.totalCount <= 0 || summary.busy) return ''
  if (summary.signature && summary.signature === dismissedUpdateSignature.value) return ''
  if (summary.totalCount === 1 && summary.app?.latest) return t(`发现应用 v${summary.app.latest}`, `Chassis v${summary.app.latest} available`)
  if (summary.totalCount === 1 && summary.kernel?.latest) return t(`发现内核 v${summary.kernel.latest}`, `Kernel v${summary.kernel.latest} available`)
  if (summary.totalCount === summary.plugins.length) return t(`${summary.plugins.length} 个插件可更新`, `${summary.plugins.length} plugin update${summary.plugins.length === 1 ? "" : "s"}`)
  return t(`发现 ${summary.totalCount} 项更新`, `${summary.totalCount} updates`)
})

function dismissUpdateNotice(): void {
  const sig = data.updateSummary?.signature ?? ''
  if (!sig) return
  dismissedUpdateSignature.value = sig
  try {
    localStorage.setItem(DISMISSED_UPDATE_KEY, sig)
  } catch {
    /* ignore */
  }
}

async function openSettings(): Promise<void> {
  keyboardNav.value = false
  try {
    const res = await api.invoke('internal-settings:settings')
    handleResult(res.result)
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('无法打开设置', 'Could not open settings'))
  }
}

async function openUpdateCenter(): Promise<void> {
  keyboardNav.value = false
  try {
    const res = await api.invoke('internal-store:updates')
    handleResult(res.result)
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('无法打开更新中心', 'Could not open Updates'))
  }
}

// ── 结果项操作 ───────────────────────────────────────────────
/** 网格 hover：只有指针真的移动过才改选中（结果在光标下重排会补发 mouseenter） */
function onGridHover(index: number, event: MouseEvent): void {
  if (!hoverGate.accept(event.clientX, event.clientY)) return
  ui.selected = index
}

function onContext(index: number, event: MouseEvent): void {
  ui.selected = index
  ui.actionsAnchor = { x: event.clientX, y: event.clientY }
  ui.actionsOpen = true
}

function onToggleGroup(group: string): void {
  ui.toggleGroup(group as ResultGroup)
  ui.clampSelection(items.value.length)
}

function focusSearch(): void {
  searchBox.value?.focus()
}

function onMeasure(width: number): void {
  if (width > 0) containerWidth.value = width
}

/** 固定项拖拽重排 */
async function onReorder(payload: { from: RankedResult; to: RankedResult }): Promise<void> {
  const keys = data.pinnedResults.map((result) => result.itemKey)
  const from = keys.indexOf(payload.from.itemKey)
  const to = keys.indexOf(payload.to.itemKey)
  if (from < 0 || to < 0 || from === to) return
  keys.splice(to, 0, ...keys.splice(from, 1))
  try {
    await api.reorderPinned(keys)
    await data.refreshLists()
    await data.runSearch(ui.query)
    ui.selected = to
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('排序失败', 'Could not reorder items'))
  }
}

async function togglePin(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  try {
    await api.togglePin(ui.pinPayload(result, result.itemKey))
    await data.refreshLists()
    await data.runSearch(ui.query)
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('操作失败', 'Action failed'))
  }
}

async function copyTitle(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  try {
    await navigator.clipboard.writeText(result.item.title)
    ui.showToast(t('已复制标题', 'Title copied'))
  } catch {
    ui.showToast(t('复制失败', 'Copy failed'))
  }
}

async function removeFromHistory(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  await api.removeHistory(result.itemKey)
  await data.refreshLists()
  await data.runSearch(ui.query)
}

async function revealPlugin(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  await api.pluginAction({ action: 'reveal', id: result.pluginId })
}

async function disablePlugin(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  await api.pluginAction({ action: 'disable', id: result.pluginId })
  await data.loadConfig()
}

async function uninstallPlugin(): Promise<void> {
  const result = selectedResult.value
  if (!result) return
  try {
    await api.pluginAction({ action: 'uninstall', id: result.pluginId })
    await data.loadConfig()
  } catch (err) {
    ui.showToast(err instanceof Error ? err.message : t('卸载失败', 'Could not uninstall plugin'))
  }
}

async function runExtraAction(action: Parameters<typeof api.exec>[0]['action']): Promise<void> {
  const result = selectedResult.value
  if (!result || !action) return
  const res = await api.exec({ pluginId: result.pluginId, command: result.command, action })
  handleResult(res.result)
}

async function onFooterAction(button: FooterButtonView): Promise<void> {
  if (!ui.pluginView) return
  getPluginRef(ui.pluginView.sid)?.postEvent('footer/click', { id: button.id })
}

const extraActions = computed(() => {
  const result = selectedResult.value
  if (!result?.item.actions?.length) return []
  return result.item.actions.map((action, index) => ({
    label: actionLabel(action, index),
    action,
    icon: action.type === 'copy' ? 'copy' : action.type === 'open' ? 'globe' : 'chevron-right',
  }))
})

function actionLabel(action: { type: string; title?: string }, index: number): string {
  if (typeof action.title === 'string' && action.title.trim()) return action.title.trim()
  switch (action.type) {
    case 'copy':
      return t('复制', 'Copy')
    case 'open':
      return t('打开', 'Open')
    case 'command':
      return t('执行命令', 'Run command')
    case 'invoke':
      return t('调用其它插件命令', 'Run plugin command')
    default:
      return t(`动作 ${index + 1}`, `Action ${index + 1}`)
  }
}

const defaultHints = computed(() => {
  if (ui.inPluginView) {
    // 插件视图里宿主只有一个动作（返回），它和它的两个快捷键都在左下角那个按钮上，
    // 这一侧再写一遍就是同一个词在一行里出现两次
    return []
  }
  const hints = [
    { keys: ['↑', '↓', '←', '→'], label: t('选择', 'Select') },
    { keys: ['↵'], label: t('执行', 'Run') },
  ]
  if (selectedResult.value?.item.detail) hints.push({ keys: formatKeys(['Mod+I']), label: t('详情', 'Details') })
  if (selectedResult.value?.item.actions?.length) hints.push({ keys: formatKeys(['Shift+Enter']), label: t('次动作', 'Alternate') })
  hints.push({ keys: formatKeys(['Mod+K']), label: t('更多', 'More') })
  return hints
})

/** 没有结果时底栏只留状态条，不摆一排用不上的键位提示 */
const panelHints = computed(() => (items.value.length > 0 ? defaultHints.value : []))
</script>

<template>
  <div
    class="shell"
    :class="{
      'is-window-hidden': windowHidden,
      'is-collapsed': isCollapsed,
      'is-launching': launching,
      'is-plugin-view': ui.inPluginView,
    }"
    @mousedown="onPanelMouseDown"
  >
    <!-- 顶缘拖拽热区：插件页按住搬窗口（宿主搜索态固定在屏幕中间，不参与） -->
    <div v-if="ui.inPluginView" class="drag-strip" data-drag-region />

    <!-- 保活插件视图：切回搜索态或失焦后后台留驻 DOM，不销毁 iframe 与内存状态 -->
    <PluginView
      v-for="kept in ui.keptViews"
      v-show="ui.pluginView?.sid === kept.sid"
      :key="kept.sid"
      :ref="(el) => setKeptPluginRef(kept.sid, el)"
      :state="kept"
      @loaded="onKeptLoaded(kept.sid)"
      @crash="(reason) => ui.showToast(reason)"
      @back="() => void leavePluginView()"
    />

    <!-- 普通插件视图 -->
    <PluginView
      v-if="ui.pluginView && !ui.pluginView.keepAlive"
      ref="pluginRef"
      :state="ui.pluginView"
      @loaded="ui.pluginLoading = false"
      @crash="(reason) => ui.showToast(reason)"
    />

    <FooterBar
      v-if="ui.inPluginView && ui.pluginView"
      :buttons="ui.footer"
      :default-hints="defaultHints"
      back
      :can-reset-size="canResetSize"
      :can-save-size="canSaveSize"
      :save-disabled="saveDisabled"
      :reset-disabled="resetDisabled"
      @action="onFooterAction"
      @back="leavePluginView()"
      @reset-size="resetWindowSize"
      @save-size="saveWindowSize"
      @detach="detachPluginView"
    />

    <!-- 启动台 -->
    <template v-if="!ui.inPluginView">
      <SearchBox
        ref="searchBox"
        :model-value="ui.query"
        :busy="data.searching"
        :expanded="ui.expanded"
        :revealed="revealed"
        :keyboard-nav="keyboardNav"
        :shortcuts="shortcuts"
        :placeholder="scopeHint || undefined"
        :clipboard-kind="clipboardAction"
        @clipboard="useClipboard"
        @update:model-value="ui.setQuery"
        @settings="openSettings"
        @open-shortcut="openShortcut"
      />
      <Transition name="motion-panel" :css="!windowHidden" :duration="{ enter: 220, leave: 140 }">
        <div v-if="ui.expanded" class="launcher-panel flex flex-1 min-h-0 flex-col">
          <div class="relative flex-1 min-h-0 flex">
            <ResultGrid
              v-if="items.length > 0"
              :rows="rows"
              :selected-index="ui.selected"
              :metrics="metrics"
              :columns="columns"
              :viewport-height="viewportHeight"
              :pin-draggable="pinDraggable"
              :plugin-descriptions="pluginDescriptions"
              @hover="onGridHover"
              @activate="activate"
              @context="onContext"
              @toggle="onToggleGroup"
              @reorder="onReorder"
              @measure="onMeasure"
              @background="focusSearch"
            />
            <div v-else class="empty-state flex-1 flex flex-col items-center justify-center gap-2">
              <span class="empty-state-icon">
                <IconGlyph name="search" :size="40" variant="duotone" />
              </span>
              <span class="empty-state-title">{{
                ui.query ? t(`没有匹配「${ui.query}」的结果`, `No results for “${ui.query}”`) : t('还没有安装任何插件', 'No plugins installed')
              }}</span>
              <span v-if="ui.query" class="empty-state-text">{{ t('换个关键词，或检查插件是否已启用', 'Try another keyword or check that the plugin is enabled.') }}</span>
            </div>

            <Transition name="motion-slide-right" :css="!windowHidden" :duration="{ enter: 220, leave: 140 }">
              <DetailPanel
                v-if="ui.detailOpen && selectedResult?.item.detail"
                :title="selectedResult.item.title"
                :text="selectedResult.item.detail"
                @close="ui.detailOpen = false"
              />
            </Transition>
          </div>
          <FooterBar
            :buttons="ui.footer"
            :default-hints="panelHints"
            :can-reset-size="canResetSize"
            :can-save-size="canSaveSize"
            @action="onFooterAction"
            @reset-size="resetWindowSize"
            @save-size="saveWindowSize"
          >
            <template #leading>
              <div v-if="updateNoticeLabel" class="update-pill">
                <button
                  type="button"
                  class="update-pill-main"
                  :title="t('打开更新中心查看详情', 'View available updates')"
                  @click="openUpdateCenter"
                >
                  <span class="update-pill-dot" aria-hidden="true" />
                  <span>{{ updateNoticeLabel }}</span>
                </button>
                <button
                  type="button"
                  class="update-pill-close"
                  :title="t('忽略此版本提醒', 'Dismiss this update')"
                  :aria-label="t('忽略此版本提醒', 'Dismiss this update')"
                  @click.stop="dismissUpdateNotice"
                >
                  <IconGlyph name="x" :size="10" />
                </button>
              </div>
            </template>
            <template #trailing>
              <!-- 系统状态胶囊：从搜索行移到宿主底栏右侧（DESIGN §7.1 / §15.2） -->
              <SystemStats :active="!windowHidden" placement="up" />
            </template>
          </FooterBar>
        </div>
      </Transition>
    </template>

    <Transition name="motion-menu" :css="!windowHidden" :duration="{ enter: 140, leave: 140 }">
      <ActionsMenu
        v-if="ui.actionsOpen && selectedResult"
        :x="ui.actionsAnchor.x"
        :y="ui.actionsAnchor.y"
        :pinned="Boolean(selectedResult.pinned)"
        :can-pin="!selectedResult.suggestion"
        :from-history="Boolean(selectedResult.fromHistory)"
        :can-reveal="!selectedResult.stale"
        :can-disable="!selectedResult.stale"
        :plugin-id="selectedResult.pluginId"
        :plugin-title="pluginName(selectedResult.pluginId, selectedResult.pluginTitle)"
        :extra="extraActions"
        @close="ui.actionsOpen = false"
        @toggle-pin="togglePin"
        @copy-title="copyTitle"
        @remove-history="removeFromHistory"
        @reveal="revealPlugin"
        @disable="disablePlugin"
        @uninstall="uninstallPlugin"
        @run-extra="runExtraAction"
      />
    </Transition>

    <Transition name="motion-toast" :duration="{ enter: 180, leave: 140 }">
      <div v-if="ui.toast" class="toast fixed bottom-5 left-1/2 -translate-x-1/2 px-4 py-3 text-body">
        {{ ui.toast }}
      </div>
    </Transition>

    <!-- 四边 / 四角的缩放把手（无边框窗口没有系统边框可抓）；折叠态固定 64px，不开放缩放 -->
    <WindowResizeHandles v-if="ui.inPluginView" />
  </div>
</template>

<style scoped>

/* 空态（DESIGN §7.10）：40px 线性图标，不套磁贴；标题 13/500，说明 11.5 */
.empty-state {
  max-width: 320px;
  margin: 0 auto;
  text-align: center;
}

.empty-state-icon {
  display: grid;
  place-items: center;
  color: var(--cx-text-quaternary);
}

.empty-state-title {
  font-size: var(--cx-text-body);
  font-weight: 500;
  color: var(--cx-text-secondary);
}

.empty-state-text {
  font-size: var(--cx-text-caption);
  color: var(--cx-text-tertiary);
}

/* 展开态底栏左侧更新轻胶囊：克制低噪，与右侧系统状态对称，不抢焦点 */
.update-pill {
  display: inline-flex;
  align-items: center;
  border-radius: var(--cx-radius-capsule, 999px);
  border: 1px solid color-mix(in srgb, var(--cx-accent) 28%, var(--cx-border-soft));
  background: color-mix(in srgb, var(--cx-accent) 10%, transparent);
  color: var(--cx-text-secondary);
  transition:
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    border-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    color var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.update-pill:hover {
  background: color-mix(in srgb, var(--cx-accent) 16%, transparent);
  border-color: color-mix(in srgb, var(--cx-accent) 44%, var(--cx-border-soft));
  color: var(--cx-text-primary);
}

.update-pill-main {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 2px 6px 2px 8px;
  border-radius: var(--cx-radius-capsule, 999px);
  color: inherit;
}

.update-pill-main:focus-visible,
.update-pill-close:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: 1px;
}

.update-pill-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--cx-accent);
  flex: none;
}

.update-pill-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  margin-right: 2px;
  border-radius: 50%;
  color: var(--cx-text-tertiary);
  transition:
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    color var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.update-pill-close:hover {
  background: var(--cx-control-hover);
  color: var(--cx-text-primary);
}

.toast {
  z-index: 60;
  min-height: 36px;
  max-width: min(480px, calc(100vw - 40px));
  border-radius: var(--cx-radius-control);
  border: 1px solid var(--cx-border);
  background: var(--cx-menu);
  box-shadow: var(--cx-shadow-menu);
  -webkit-backdrop-filter: blur(20px) saturate(180%);
  backdrop-filter: blur(20px) saturate(180%);
  color: var(--cx-text-primary);
  font-weight: 500;
  text-align: center;
}
</style>
