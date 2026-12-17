/**
 * Web Worker 计算调度器（带主线程同步降级路径，见 docs/plugin-dev-guide.md §5.8）。
 * 小于 256 KB 的数据直接主线程瞬时完成，大图/大文件丢进 Worker 避免阻塞 UI。
 */

import { decodeToBytes, encodeBytes, type DecodeResult, type EncodeOptions } from './base64'

const WORKER_THRESHOLD = 256 * 1024

interface PendingJob {
  resolve: (value: unknown) => void
  reject: (err: unknown) => void
}

let worker: Worker | null = null
let workerBroken = false
let seq = 0
const pending = new Map<number, PendingJob>()

function ensureWorker(): Worker | null {
  if (workerBroken || typeof Worker === 'undefined') return null
  if (worker) return worker
  try {
    const instance = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' })
    instance.onmessage = (event: MessageEvent<{ id: number }>) => {
      const data = event.data
      const job = pending.get(data.id)
      if (!job) return
      pending.delete(data.id)
      job.resolve(data)
    }
    instance.onerror = (err) => {
      workerBroken = true
      worker = null
      for (const [, job] of pending) job.reject(err)
      pending.clear()
    }
    worker = instance
    return instance
  } catch {
    workerBroken = true
    return null
  }
}

export async function runEncodeBytes(bytes: Uint8Array, options: EncodeOptions = {}): Promise<string> {
  if (bytes.length < WORKER_THRESHOLD) {
    return encodeBytes(bytes, options)
  }
  const w = ensureWorker()
  if (!w) return encodeBytes(bytes, options)

  const id = ++seq
  try {
    const copy = bytes.slice()
    const res = (await new Promise<unknown>((resolve, reject) => {
      pending.set(id, { resolve, reject })
      w.postMessage({ id, op: 'encode', bytes: copy, options }, [copy.buffer])
    })) as { ok: true; output: string }
    return res.output
  } catch {
    return encodeBytes(bytes, options)
  }
}

export async function runDecodeToBytes(input: string): Promise<DecodeResult> {
  if (input.length < WORKER_THRESHOLD) {
    return decodeToBytes(input)
  }
  const w = ensureWorker()
  if (!w) return decodeToBytes(input)

  const id = ++seq
  try {
    const res = (await new Promise<unknown>((resolve, reject) => {
      pending.set(id, { resolve, reject })
      w.postMessage({ id, op: 'decode', input })
    })) as DecodeResult
    return res
  } catch {
    return decodeToBytes(input)
  }
}
