export function isIdleExpired(lastActiveAt: number, nowMs: number, autoLockSeconds: number): boolean {
  if (!autoLockSeconds || autoLockSeconds <= 0) return false
  if (lastActiveAt <= 0 || nowMs < lastActiveAt) return false
  return nowMs - lastActiveAt >= autoLockSeconds * 1000
}

/** 计算免密剩余秒数；关闭自动锁定或未激活时返回 null。 */
export function idleRemainingSeconds(lastActiveAt: number, nowMs: number, autoLockSeconds: number): number | null {
  if (!autoLockSeconds || autoLockSeconds <= 0) return null
  if (lastActiveAt <= 0) return null
  const elapsedMs = Math.max(0, nowMs - lastActiveAt)
  const remainingMs = autoLockSeconds * 1000 - elapsedMs
  return Math.max(0, Math.ceil(remainingMs / 1000))
}

/** 将秒数格式化为 MM:SS 倒计时。 */
export function formatCountdown(seconds: number): string {
  const clamped = Math.max(0, Math.floor(seconds))
  const mins = Math.floor(clamped / 60)
  const secs = clamped % 60
  return String(mins).padStart(2, '0') + ':' + String(secs).padStart(2, '0')
}
