import { ref, type Ref } from 'vue'
import { storage } from '@launcher/api'
import { APP } from '../locales/zh-CN'
import { HISTORY_KEY, type HistoryInput } from '../core/history'
import { HistoryManager } from '../core/historyManager'
import type { HistoryEntry } from '../core/types'
import type { ToastLike } from './types'

/**
 * 识别历史：默认关闭；所有写入走 HistoryManager 串行队列，失败回滚并提示。
 * 关闭历史后仍保留内存中的已存记录，以便用户清空此前落盘的数据。
 */
export function useHistory(toast: ToastLike, saveHistory: Ref<boolean>) {
  const entries = ref<HistoryEntry[]>([])
  const busy = ref(false)
  const manager = new HistoryManager({
    port: {
      save: async (list) => {
        await storage.set(
          HISTORY_KEY,
          list.map((entry) => ({ ...entry })),
        )
      },
      remove: async () => {
        await storage.remove(HISTORY_KEY)
      },
    },
    isSaveEnabled: () => saveHistory.value,
    onEntries: (list) => {
      entries.value = list
    },
    onBusy: (value) => {
      busy.value = value
    },
    onError: (op) => {
      const message =
        op === 'save' ? APP.history.saveFailed : op === 'delete' ? APP.history.deleteFailed : APP.history.clearFailed
      toast.err(message)
    },
  })

  return {
    entries,
    busy,
    load: (raw: unknown) => manager.load(raw),
    append: (input: HistoryInput) => manager.append(input),
    remove: (id: string) => manager.remove(id),
    clear: () => manager.clear(),
  }
}
