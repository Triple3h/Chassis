import { api } from './api'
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

/**
 * 把窗口高度调到 `target`（逻辑像素）。
 * 同一个高度重复调用会被忽略；带 `immediate` 时直接落位不缓动；
 * `force` 连「同一个高度」的判断也跳过 —— 用于用户手动缩放之后**恢复默认尺寸**：
 * 这时窗口真实尺寸早已不是缓存记的那个值，不强制发一次就复位不了。
 */
export function setWindowHeight(
  target: number,
  options: { immediate?: boolean; force?: boolean; durationMs?: number; animateLarge?: boolean } = {},
): void {
  const to = Math.round(target)
  const settledAtTarget = !running && Math.round(currentHeight) === to
  if (started && options.force !== true && options.immediate !== true && to === targetHeight && (running || settledAtTarget)) {
    return
  }

  const from = running ? currentHeight : Math.round(window.innerHeight)
  const nextResponseSec = ((options.durationMs ?? DURATION_MS) / 1000) * RESPONSE_SCALE

  const snap =
    options.immediate === true ||
    options.force === true ||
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
    void api.setWindowHeight(to).catch(() => undefined)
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
        await api.setWindowHeight(finalTarget).catch(() => undefined)
      }
      return
    }

    const rounded = Math.round(currentHeight)
    if (rounded !== lastSentHeight) {
      lastSentHeight = rounded
      await api.setWindowHeight(rounded).catch(() => undefined)
      if (token !== generation) return
    }
  }
}
