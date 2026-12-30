import { computeStats, type TextStats } from './textStats'

interface PendingRequest {
  text: string
  resolve: (stats: TextStats) => void
}

/**
 * 长文本统计调度：超过阈值丢进 Worker，短文本直接算；
 * Worker 创建失败或运行时报错时，自动回退到主线程计算同一份纯函数（CSP/老 WebView 兜底）。
 */
export class StatsRunner {
  private worker: Worker | null = null
  private seq = 0
  private pending = new Map<number, PendingRequest>()
  private workerFailed = false

  private ensureWorker(): Worker | null {
    if (this.worker) return this.worker
    if (this.workerFailed || typeof Worker === 'undefined') return null
    try {
      const worker = new Worker(new URL('./statsWorker.ts', import.meta.url), { type: 'module' })
      worker.onmessage = (event: MessageEvent<{ id: number; stats: TextStats }>) => {
        const { id, stats } = event.data ?? {}
        const request = this.pending.get(id)
        if (!request) return
        this.pending.delete(id)
        request.resolve(stats)
      }
      worker.onerror = () => this.fallbackAll()
      this.worker = worker
      return worker
    } catch {
      this.workerFailed = true
      return null
    }
  }

  private fallbackAll(): void {
    this.workerFailed = true
    this.worker?.terminate()
    this.worker = null
    const requests = [...this.pending.values()]
    this.pending.clear()
    for (const request of requests) request.resolve(computeStats(request.text))
  }

  compute(text: string, resolve: (stats: TextStats) => void): void {
    if (text.length < 20_000) {
      resolve(computeStats(text))
      return
    }
    const worker = this.ensureWorker()
    if (!worker) {
      resolve(computeStats(text))
      return
    }
    const id = ++this.seq
    this.pending.set(id, { text, resolve })
    try {
      worker.postMessage({ id, text })
    } catch {
      this.pending.delete(id)
      resolve(computeStats(text))
    }
  }

  dispose(): void {
    this.pending.clear()
    this.worker?.terminate()
    this.worker = null
  }
}
