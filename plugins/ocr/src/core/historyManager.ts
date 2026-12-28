import { makeHistoryEntry, parseHistory, trimHistory } from './history'
import { SerialQueue } from './serial'
import type { HistoryInput } from './history'
import type { HistoryEntry as HistoryRecord } from './types'

export interface HistoryPort {
  save(entries: HistoryRecord[]): Promise<unknown>
  remove(): Promise<unknown>
}

export type HistoryErrorOp = 'save' | 'delete' | 'clear'

export interface HistoryManagerOptions {
  port: HistoryPort
  isSaveEnabled: () => boolean
  onEntries: (entries: HistoryRecord[]) => void
  onBusy: (busy: boolean) => void
  onError: (op: HistoryErrorOp) => void
}

export type AppendOutcome = 'saved' | 'skipped' | 'stale' | 'failed'
export type RemoveOutcome = 'removed' | 'missing' | 'failed'
export type ClearOutcome = 'cleared' | 'empty' | 'failed'

/**
 * 历史持久化控制器（不依赖 Vue）。
 *
 * - 所有写操作串行执行，避免并发覆盖；
 * - 新增失败回滚列表；删除失败保留原记录；清空失败保留原列表；
 * - 清空会推进 epoch，作废尚未执行的旧保存任务；已经在途的保存会先完成，再由清空覆盖落盘；
 * - `busy` 在任一写操作期间为 true，UI 用它禁止重复提交。
 */
export class HistoryManager {
  private entries: HistoryRecord[] = []
  private readonly queue = new SerialQueue()
  private epoch = 0
  private pending = 0

  constructor(private readonly options: HistoryManagerOptions) {}

  load(raw: unknown): void {
    this.entries = parseHistory(raw)
    this.options.onEntries([...this.entries])
  }

  get list(): HistoryRecord[] {
    return [...this.entries]
  }

  private setBusy(delta: number): void {
    this.pending = Math.max(0, this.pending + delta)
    this.options.onBusy(this.pending > 0)
  }

  private emit(): void {
    this.options.onEntries([...this.entries])
  }

  append(input: HistoryInput): Promise<AppendOutcome> {
    if (!this.options.isSaveEnabled()) return Promise.resolve('skipped')
    const myEpoch = this.epoch
    this.setBusy(1)
    return this.queue.run(async () => {
      try {
        if (myEpoch !== this.epoch) return 'stale'
        if (!this.options.isSaveEnabled()) return 'skipped'
        const entryInput = { ...input }
        const entry = makeHistoryEntry(entryInput)
        const previous = this.entries
        const next = trimHistory([entry, ...previous])
        this.entries = next
        this.emit()
        try {
          await this.options.port.save(next.map((item) => ({ ...item })))
          return 'saved'
        } catch {
          this.entries = previous
          this.emit()
          this.options.onError('save')
          return 'failed'
        }
      } finally {
        this.setBusy(-1)
      }
    })
  }

  remove(id: string): Promise<RemoveOutcome> {
    this.setBusy(1)
    return this.queue.run(async () => {
      try {
        const next = this.entries.filter((entry) => entry.id !== id)
        if (next.length === this.entries.length) return 'missing'
        try {
          await this.options.port.save(next.map((item) => ({ ...item })))
        } catch {
          this.options.onError('delete')
          return 'failed'
        }
        this.entries = next
        this.emit()
        return 'removed'
      } finally {
        this.setBusy(-1)
      }
    })
  }

  clear(): Promise<ClearOutcome> {
    if (this.entries.length === 0) return Promise.resolve('empty')
    // 立刻作废尚未执行的旧保存任务；已开始的保存会排在清空之前完成，随后被清空覆盖
    this.epoch += 1
    this.setBusy(1)
    return this.queue.run(async () => {
      try {
        try {
          await this.options.port.remove()
        } catch {
          this.options.onError('clear')
          return 'failed'
        }
        this.entries = []
        this.emit()
        return 'cleared'
      } finally {
        this.setBusy(-1)
      }
    })
  }
}
