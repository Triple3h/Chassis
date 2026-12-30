import { DEFAULT_PREFS } from './history'
import type { Prefs } from './types'

export interface PrefsPort {
  save(prefs: Prefs): Promise<void>
}

/**
 * 偏好设置写入控制器：保存失败时回滚到上一次成功保存的配置，避免内存与落盘不一致。
 * 同一时刻只允许一个保存在途（由调用方 `saving` 状态一并门控）。
 */
export class PreferencesController {
  private current: Prefs
  private saving = false

  constructor(private readonly port: PrefsPort, initial: Prefs = DEFAULT_PREFS) {
    this.current = { ...initial }
  }

  get value(): Prefs {
    return { ...this.current }
  }

  load(prefs: Prefs): void {
    this.current = { ...prefs }
  }

  async update(patch: Partial<Prefs>): Promise<{ ok: boolean; prefs: Prefs; busy: boolean }> {
    if (this.saving) return { ok: false, prefs: { ...this.current }, busy: true }
    const previous = { ...this.current }
    const next = { ...previous, ...patch }
    this.current = next
    this.saving = true
    try {
      await this.port.save({ ...next })
      return { ok: true, prefs: { ...next }, busy: false }
    } catch {
      this.current = previous
      return { ok: false, prefs: { ...previous }, busy: false }
    } finally {
      this.saving = false
    }
  }
}
