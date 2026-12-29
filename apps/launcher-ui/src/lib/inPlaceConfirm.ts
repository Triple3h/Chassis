/**
 * 危险操作的原位二次确认状态机（零 DOM 依赖）。
 *
 * 首次触发进入武装态；在防误双击窗口（默认 300ms）内的连点被忽略；
 * 超过保护窗且未到超时（默认 4000ms）再次触发才确认执行；超时或换目标自动重置。
 */
export type ConfirmOutcome = 'armed' | 'ignored' | 'confirmed'

export interface InPlaceConfirmOptions {
  guardMs?: number
  timeoutMs?: number
}

export interface InPlaceConfirmController {
  readonly armedId: string | null
  trigger(id: string, nowMs: number): ConfirmOutcome
  isArmed(id: string, nowMs: number): boolean
  disarm(): boolean
}

const DEFAULT_GUARD_MS = 300
const DEFAULT_TIMEOUT_MS = 4000

interface ArmedState {
  id: string
  at: number
}

export function createInPlaceConfirm(options: InPlaceConfirmOptions = {}): InPlaceConfirmController {
  const guardMs = options.guardMs ?? DEFAULT_GUARD_MS
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS
  let armed: ArmedState | null = null

  return {
    get armedId(): string | null {
      return armed?.id ?? null
    },
    trigger(id: string, nowMs: number): ConfirmOutcome {
      if (armed === null || armed.id !== id || nowMs - armed.at >= timeoutMs) {
        armed = { id, at: nowMs }
        return 'armed'
      }
      if (nowMs - armed.at < guardMs) {
        return 'ignored'
      }
      armed = null
      return 'confirmed'
    },
    isArmed(id: string, nowMs: number): boolean {
      if (armed === null) return false
      if (nowMs - armed.at >= timeoutMs) {
        armed = null
        return false
      }
      return armed.id === id
    },
    disarm(): boolean {
      if (armed === null) return false
      armed = null
      return true
    },
  }
}
