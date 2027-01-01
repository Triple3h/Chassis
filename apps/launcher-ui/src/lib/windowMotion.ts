import { api, type HostGeometry } from './api'
import { isSpringAtRest, stepCriticallyDampedSpring } from './spring'

export { isSpringAtRest, stepCriticallyDampedSpring } from './spring'
export type { SpringState } from './spring'

/**
 * 窗口高度物理跟随。
 *
 * 结果行数一变窗口就跟着变高变矮，直接发一次 `setHeight` 是「啪」地跳一下 ——
 * 在一整套弹窗动效里这是最扎眼的一处，因为它是整块画面在动。
 *
 * 用临界阻尼弹簧（ζ = 1.0，零过冲、帧率无关）配合单条 rAF 循环顺序发送 `setHeight`：
 * 绝不并发发 IPC（并发会让到达顺序不确定、窗口来回抖），中途改目标只刷新 `targetHeight`，
 * 保留当前高度与速度自然转向，连续打字不再归零重启。
 * 幅度过大（换了一屏内容）时不做缓动 —— 那本来就该是一步到位，慢慢拉过去反而像卡住。
 */

/** 与面板内容同相位：默认 220ms 换算为临界阻尼响应周期（duration * 1.15） */
const DURATION_MS = 220
const RESPONSE_SCALE = 1.15
/** 超过这个幅度就一步到位：这不是「调整」，是「换了一屏」 */
const MAX_ANIMATED_DELTA = 280
/** 单帧最大步长，避免切后台或掉帧时一次跳太大 */
const MAX_DT_SEC = 0.08

let currentHeight = 0
let targetHeight = 0
let velocity = 0
let responseSec = (DURATION_MS / 1000) * RESPONSE_SCALE
let running = false
let lastSentHeight = Number.NaN
/** 每次打断或直落 +1，用于让旧循环退出 */
let generation = 0
/** 首帧不缓动：启动时窗口的初始高度和算出来的目标高度差一截，那不该被看见 */
let started = false

const nextFrame = (): Promise<void> => new Promise((resolve) => requestAnimationFrame(() => resolve()))

const prefersReducedMotion = (): boolean =>
  window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** 终止正在进行的高度跟随（如窗口开始离场时，不再继续拉高窗口） */
export function cancelWindowHeightAnimation(): void {
  generation += 1
  running = false
  velocity = 0
}

let currentDetent: 'collapsed' | 'expanded' | undefined
let hostMetricsListener: ((host: HostGeometry) => void) | undefined
const pendingHeights = new Set<Promise<void>>()

/** 插件接管窗口前，等已发往壳的最后几帧落定。 */
export async function finishHostResize(): Promise<void> {
  cancelWindowHeightAnimation()
  await Promise.all(pendingHeights)
}

function sendHeight(
  height: number,
  options: { detent?: 'collapsed' | 'expanded'; reposition?: boolean; onHost?: (host: HostGeometry) => void },
): Promise<void> {
  const sent = api
    .setWindowHeight(height, { detent: options.detent, reposition: options.reposition })
    .then((res) => {
      if (res?.host) options.onHost?.(res.host)
    })
    .catch(() => undefined)
  pendingHeights.add(sent)
  return sent.finally(() => pendingHeights.delete(sent))
}

/**
 * 把窗口高度调到 `target`（逻辑像素），保持宿主 North Gravity 顶边零位移。
 * 同一个高度重复调用会被忽略；带 `immediate` 时直接落位不缓动；
 * `force` 连「同一个高度」的判断也跳过；`reposition` 用于从插件页原子切回当前屏宿主态。
 */
export function setWindowHeight(
  target: number,
  options: {
    immediate?: boolean
    force?: boolean
    durationMs?: number
    animateLarge?: boolean
    detent?: 'collapsed' | 'expanded'
    reposition?: boolean
    onHost?: (host: HostGeometry) => void
  } = {},
): void {
  const to = Math.round(target)
  const settledAtTarget = !running && Math.round(currentHeight) === to
  if (
    started &&
    options.force !== true &&
    options.immediate !== true &&
    options.reposition !== true &&
    to === targetHeight &&
    (running || settledAtTarget)
  ) {
    return
  }

  const from = running ? currentHeight : Math.round(window.innerHeight)
  const nextResponseSec = ((options.durationMs ?? DURATION_MS) / 1000) * RESPONSE_SCALE
  if (options.onHost) hostMetricsListener = options.onHost
  currentDetent = options.detent

  const snap =
    options.immediate === true ||
    options.force === true ||
    options.reposition === true ||
    !started ||
    (options.animateLarge !== true && Math.abs(to - from) > MAX_ANIMATED_DELTA) ||
    prefersReducedMotion()
  started = true

  if (snap) {
    generation += 1
    running = false
    velocity = 0
    currentHeight = to
    targetHeight = to
    responseSec = nextResponseSec
    lastSentHeight = to
    void sendHeight(to, {
      detent: options.detent,
      reposition: options.reposition,
      onHost: hostMetricsListener,
    })
    return
  }

  if (running) {
    targetHeight = to
    responseSec = nextResponseSec
    return
  }

  currentHeight = from
  targetHeight = to
  velocity = 0
  responseSec = nextResponseSec
  running = true
  lastSentHeight = Math.round(from)
  const token = ++generation
  void runSpringLoop(token)
}

async function runSpringLoop(token: number): Promise<void> {
  let lastMs = performance.now()
  for (;;) {
    await nextFrame()
    if (token !== generation) return
    const now = performance.now()
    const dtSec = Math.min(MAX_DT_SEC, Math.max(0, (now - lastMs) / 1000))
    lastMs = now

    const next = stepCriticallyDampedSpring(currentHeight, velocity, targetHeight, dtSec, responseSec)
    currentHeight = next.x
    velocity = next.v

    if (isSpringAtRest(currentHeight, velocity, targetHeight)) {
      const finalTarget = targetHeight
      currentHeight = finalTarget
      velocity = 0
      running = false
      if (lastSentHeight !== finalTarget) {
        lastSentHeight = finalTarget
        await sendHeight(finalTarget, { detent: currentDetent, onHost: hostMetricsListener })
      }
      return
    }

    const rounded = Math.round(currentHeight)
    if (rounded !== lastSentHeight) {
      lastSentHeight = rounded
      await sendHeight(rounded, { detent: currentDetent, onHost: hostMetricsListener })
      if (token !== generation) return
    }
  }
}
