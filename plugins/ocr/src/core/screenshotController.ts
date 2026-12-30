import { screenshotFailureFromError } from './errors'
import type { GrabResult, ScriptFailure } from './types'

export const SHOT_WAIT_TOTAL_MS = 90_000
export const SHOT_POLL_MS = 2_000

function isFailure(value: GrabResult | ScriptFailure | number): value is ScriptFailure {
  return typeof value === 'object' && value !== null && (value as ScriptFailure).ok === false
}

export interface ScreenshotDeps {
  grabToken: () => Promise<number | ScriptFailure>
  startScreenshot: () => Promise<boolean>
  grabClipboard: (token: number, waitMs: number) => Promise<GrabResult | ScriptFailure>
  recognize: (path: string) => Promise<void>
  onBusy: (busy: boolean) => void
  onWaiting: (waiting: boolean) => void
  onFailure: (error: ScriptFailure) => void
  /** 是否按 macOS 阻塞式截图语义（选区结束才返回，不需要轮询等待）。 */
  blocking: () => boolean
  now?: () => number
  totalWaitMs?: number
  pollMs?: number
}

/**
 * 截图识字状态机（与 Vue / OCR 逻辑解耦，便于测试取消、超时、重复调用）。
 *
 * 流程：取剪贴板基线 token → 宿主截图 → 轮询等待新图 → 交给 OCR。
 * - 重复调用直接忽略，不会并发两次截图；
 * - 取消/释放后，即使异步调用随后返回也不会继续识别或回写状态；
 * - 任何失败都通过 `onFailure` 上报，且不会读取上一张剪贴板旧图。
 */
export class ScreenshotController {
  private active = false
  private cancelled = false
  private disposed = false
  private waiting = false

  constructor(private readonly deps: ScreenshotDeps) {}

  get isActive(): boolean {
    return this.active
  }

  get isWaiting(): boolean {
    return this.waiting
  }

  async run(): Promise<void> {
    if (this.active || this.disposed) return
    this.active = true
    this.cancelled = false
    this.waiting = true
    this.deps.onBusy(true)
    this.deps.onWaiting(true)
    try {
      const tokenResult = await this.deps.grabToken()
      if (this.cancelled || this.disposed) return
      if (isFailure(tokenResult)) {
        this.deps.onFailure(tokenResult)
        return
      }
      const token = tokenResult
      let started: boolean
      try {
        started = await this.deps.startScreenshot()
      } catch (error) {
        if (this.cancelled || this.disposed) return
        // 宿主结构化失败（超时 / 权限拒绝 / 任务冲突 / 系统调用失败）必须按码区分，不能吞成取消
        this.deps.onFailure(screenshotFailureFromError(error))
        return
      }
      if (this.cancelled || this.disposed) return
      if (!started) {
        this.deps.onFailure({ ok: false, code: 'CANCELLED', message: '' })
        return
      }
      const blocking = this.deps.blocking()
      const now = this.deps.now ?? Date.now
      const totalWaitMs = this.deps.totalWaitMs ?? SHOT_WAIT_TOTAL_MS
      const pollMs = this.deps.pollMs ?? SHOT_POLL_MS
      const deadline = now() + totalWaitMs
      let grabbed: GrabResult | null = null
      let pollFailure: ScriptFailure | null = null
      while (!this.cancelled && !this.disposed) {
        const res = await this.deps.grabClipboard(token, blocking ? 0 : pollMs)
        if (this.cancelled || this.disposed) return
        if (!isFailure(res)) {
          grabbed = res
          break
        }
        if (!blocking && res.code === 'CLIPBOARD_UNCHANGED') {
          if (now() >= deadline) {
            pollFailure = { ok: false, code: 'TIMEOUT', message: '' }
            break
          }
          continue
        }
        pollFailure = res
        break
      }
      if (this.cancelled || this.disposed) return
      if (!grabbed) {
        this.deps.onFailure(pollFailure ?? { ok: false, code: 'TIMEOUT', message: '' })
        return
      }
      await this.deps.recognize(grabbed.path)
    } finally {
      this.waiting = false
      this.active = false
      if (!this.disposed) {
        this.deps.onWaiting(false)
        this.deps.onBusy(false)
      }
    }
  }

  /** 用户取消等待：返回是否确实取消了一轮进行中的任务。 */
  cancel(): boolean {
    if (!this.waiting) return false
    this.cancelled = true
    this.waiting = false
    this.deps.onWaiting(false)
    return true
  }

  /** 插件卸载/关闭：作废在途任务，且不再回调任何界面状态。 */
  dispose(): void {
    this.disposed = true
    this.cancelled = true
    this.waiting = false
  }
}
