import { cleanTempFiles, cleanupSessionTemp, sweepTempFiles, touchTempSession } from '../core/api'
import type { CleanupReport, ScriptFailure } from '../core/types'

const HEARTBEAT_INTERVAL_MS = 25_000

interface UseTempSessionOptions {
  inHost: boolean
  session: string
}

/**
 * 会话临时图生命周期（OCR-09）：
 * - 进入页面执行 sweep（清理异常/失联残留，保护其它活跃会话）；
 * - 后台 Worker + 可见/聚焦即时续约，页面隐藏或后台时不停止心跳；
 * - 关闭/卸载/`pagehide` 尽力清理当前会话临时图并停止心跳。
 */
export function useTempSession(options: UseTempSessionOptions) {
  let worker: Worker | null = null
  let fallbackTimer = 0
  let alive = true
  let started = false
  let beatInFlight = false
  let pendingBeat = false
  let cleanupRequested = false

  async function beat(): Promise<void> {
    if (!alive || !options.inHost) return
    if (beatInFlight) {
      pendingBeat = true
      return
    }
    beatInFlight = true
    try {
      await touchTempSession(options.session)
    } finally {
      beatInFlight = false
      if (pendingBeat) {
        pendingBeat = false
        if (alive) void beat()
      }
    }
  }

  function startFallbackTimer(): void {
    if (fallbackTimer || !alive) return
    fallbackTimer = window.setInterval(() => void beat(), HEARTBEAT_INTERVAL_MS)
  }

  function startWorker(): void {
    if (typeof Worker === 'undefined') {
      startFallbackTimer()
      return
    }
    try {
      const next = new Worker(new URL('../core/heartbeatWorker.ts', import.meta.url), { type: 'module' })
      next.onmessage = () => void beat()
      next.onerror = () => {
        next.terminate()
        if (worker === next) worker = null
        startFallbackTimer()
      }
      worker = next
    } catch {
      startFallbackTimer()
    }
  }

  function onVisibility(): void {
    // 无论隐藏还是恢复都立即续约一次：恢复时补上休眠/节流期间可能落后的心跳
    if (document.visibilityState === 'visible') void beat()
  }

  function onFocus(): void {
    void beat()
  }

  function start(): void {
    if (!options.inHost || started) return
    started = true
    alive = true
    cleanupRequested = false
    void sweepTempFiles(options.session)
    void beat()
    startWorker()
    startFallbackTimer()
    document.addEventListener('visibilitychange', onVisibility)
    window.addEventListener('focus', onFocus)
  }

  function stop(): void {
    alive = false
    if (fallbackTimer) {
      window.clearInterval(fallbackTimer)
      fallbackTimer = 0
    }
    worker?.terminate()
    worker = null
    document.removeEventListener('visibilitychange', onVisibility)
    window.removeEventListener('focus', onFocus)
  }

  function cleanup(): void {
    if (!options.inHost || cleanupRequested) return
    cleanupRequested = true
    void cleanupSessionTemp(options.session)
  }

  async function clean(): Promise<CleanupReport | ScriptFailure> {
    return cleanTempFiles(options.session)
  }

  return { start, stop, cleanup, beat, clean }
}
