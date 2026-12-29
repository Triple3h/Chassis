/**
 * 临界阻尼弹簧（ζ = 1.0）闭式解析步进。
 *
 * 从静止起跑时严格单调、零过冲；因为是 ODE 的精确解析解，
 * 无论 60Hz、120Hz 还是掉帧合帧，相同累计时间落点完全一致。
 */
export interface SpringState {
  x: number
  v: number
}

export function stepCriticallyDampedSpring(
  x: number,
  v: number,
  target: number,
  dtSec: number,
  responseSec: number,
): SpringState {
  if (dtSec <= 0) return { x, v }
  const w0 = (2 * Math.PI) / Math.max(responseSec, 0.01)
  const y0 = x - target
  const e = Math.exp(-w0 * dtSec)
  const b = v + w0 * y0
  return {
    x: target + e * (y0 + b * dtSec),
    v: e * (v - w0 * dtSec * b),
  }
}

export function isSpringAtRest(
  x: number,
  v: number,
  target: number,
  posEps = 0.5,
  velEps = 8,
): boolean {
  return Math.abs(x - target) <= posEps && Math.abs(v) <= velEps
}
