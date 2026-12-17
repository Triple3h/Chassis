import { api } from './api'

/**
 * 窗口高度缓动。
 *
 * 结果行数一变窗口就跟着变高变矮，直接发一次 `setHeight` 是「啪」地跳一下 ——
 * 在一整套弹窗动效里这是最扎眼的一处，因为它是整块画面在动。
 *
 * 做法就是逐帧发 `setHeight`：**顺序发、每帧一次**，绝不并发。
 * 并发发出去的话壳那边的到达顺序无法保证，窗口会来回抖。
 * 幅度过大（换了一屏内容）时不做缓动 —— 那本来就该是一步到位，慢慢拉过去反而像卡住。
 */

/** 与面板内容同相位：内容 180ms + 40ms 延迟，高度 220ms（DESIGN §16.5） */
const DURATION_MS = 220
/** 超过这个幅度就一步到位：这不是「调整」，是「换了一屏」 */
const MAX_ANIMATED_DELTA = 280

let latest = 0
/** 每次调用 +1，用于让上一个还没跑完的 tween 自己退出 */
let generation = 0
/** 首帧不缓动：启动时窗口的初始高度和算出来的目标高度差一截，那不该被看见 */
let started = false

const nextFrame = (): Promise<void> => new Promise((resolve) => requestAnimationFrame(() => resolve()))

/** cubic-bezier(0.2, 0, 0, 1)，与 --cx-ease-emphasized / 窗口进场同一条。 */
function easeEmphasized(t: number): number {
  const x1 = 0.2
  const y1 = 0
  const x2 = 0
  const y2 = 1
  let u = t
  for (let i = 0; i < 6; i += 1) {
    const x = sampleBezier(u, x1, x2) - t
    const dx = sampleBezierDeriv(u, x1, x2)
    if (Math.abs(dx) < 1e-4) break
    u = Math.min(1, Math.max(0, u - x / dx))
  }
  return sampleBezier(u, y1, y2)
}

function sampleBezier(u: number, p1: number, p2: number): number {
  const v = 1 - u
  return 3 * v * v * u * p1 + 3 * v * u * u * p2 + u * u * u
}

function sampleBezierDeriv(u: number, p1: number, p2: number): number {
  const v = 1 - u
  return 3 * v * v * p1 + 6 * v * u * (p2 - p1) + 3 * u * u * (1 - p2)
}
const prefersReducedMotion = (): boolean =>
  window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** 终止正在进行的高度补间（如窗口开始离场时，不再继续拉高窗口） */
export function cancelWindowHeightAnimation(): void {
  generation += 1
}

/**
 * 把窗口高度调到 `target`（逻辑像素）。
 * 同一个高度重复调用会被忽略；带 `immediate` 时直接落位不缓动；
 * `force` 连「同一个高度」的判断也跳过 —— 用于用户手动缩放之后**恢复默认尺寸**：
 * 这时窗口真实尺寸早已不是 `latest` 记的那个值，不强制发一次就复位不了。
 */
export function setWindowHeight(
  target: number,
  options: { immediate?: boolean; force?: boolean; durationMs?: number; animateLarge?: boolean } = {},
): void {
  const to = Math.round(target)
  if (to === latest && started && options.force !== true) return
  const from = Math.round(window.innerHeight)
  latest = to

  const snap =
    options.immediate === true ||
    options.force === true ||
    !started ||
    (options.animateLarge !== true && Math.abs(to - from) > MAX_ANIMATED_DELTA) ||
    prefersReducedMotion()
  started = true
  const token = ++generation

  if (snap) {
    void api.setWindowHeight(to).catch(() => undefined)
    return
  }
  void animateHeight(from, to, token, options.durationMs ?? DURATION_MS)
}

async function animateHeight(from: number, to: number, token: number, durationMs: number): Promise<void> {
  const startedAt = performance.now()
  for (;;) {
    if (token !== generation) return // 期间来了新目标，交给新的一次接管
    const progress = Math.min(1, (performance.now() - startedAt) / durationMs)
    const value = Math.round(from + (to - from) * easeEmphasized(progress))
    await api.setWindowHeight(value).catch(() => undefined)
    if (progress >= 1) return
    await nextFrame()
  }
}
