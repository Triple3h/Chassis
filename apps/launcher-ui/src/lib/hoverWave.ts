/**
 * 折叠态快捷圆钮组的余弦波浪权重计算（零 DOM 依赖）。
 *
 * 升余弦核：指针正上方权重为 1，距离超过 `rangePx` 归零，中间按
 * `0.5 * (1 + cos(π * d / rangePx))` 平滑衰减，仅输出原位微缩放与轻上浮。
 */
export interface WaveSample {
  weight: number
  scale: number
  liftPx: number
}

export interface HoverWaveOptions {
  rangePx?: number
  maxScaleDelta?: number
  maxLiftPx?: number
}

const DEFAULT_RANGE_PX = 110
const DEFAULT_MAX_SCALE_DELTA = 0.08
const DEFAULT_MAX_LIFT_PX = 2

export function computeWaveWeights(
  pointerX: number | null,
  centers: readonly number[],
  options: HoverWaveOptions = {},
): WaveSample[] {
  const rangePx = options.rangePx ?? DEFAULT_RANGE_PX
  const maxScaleDelta = options.maxScaleDelta ?? DEFAULT_MAX_SCALE_DELTA
  const maxLiftPx = options.maxLiftPx ?? DEFAULT_MAX_LIFT_PX

  if (pointerX === null || !Number.isFinite(pointerX) || rangePx <= 0) {
    return centers.map(() => ({ weight: 0, scale: 1, liftPx: 0 }))
  }

  return centers.map((cx) => {
    if (!Number.isFinite(cx)) return { weight: 0, scale: 1, liftPx: 0 }
    const d = Math.abs(pointerX - cx)
    if (d >= rangePx) return { weight: 0, scale: 1, liftPx: 0 }
    const weight = 0.5 * (1 + Math.cos((Math.PI * d) / rangePx))
    return {
      weight,
      scale: 1 + maxScaleDelta * weight,
      liftPx: weight === 0 ? 0 : -maxLiftPx * weight,
    }
  })
}
