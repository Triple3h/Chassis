import { ref } from 'vue'
import { storage } from '@launcher/api'
import { APP } from '../locales/zh-CN'
import { DEFAULT_PREFS, PREFS_KEY } from '../core/history'
import { PreferencesController } from '../core/preferences'
import type { Prefs } from '../core/types'
import type { ToastLike } from './types'

/**
 * 偏好设置（识别语言 / 历史开关）。
 * 修改先更新界面，落盘失败时回滚到上一次成功配置并提示；同一时刻只允许一个保存在途。
 */
export function usePreferences(toast: ToastLike) {
  const language = ref('')
  const saveHistory = ref(false)
  const saving = ref(false)
  const controller = new PreferencesController(
    {
      save: async (prefs: Prefs) => {
        await storage.set(PREFS_KEY, prefs)
      },
    },
    DEFAULT_PREFS,
  )

  function applyLoaded(prefs: Prefs): void {
    controller.load(prefs)
    language.value = prefs.language
    saveHistory.value = prefs.saveHistory
  }

  async function update(patch: Partial<Prefs>): Promise<boolean> {
    if (saving.value) return false
    const previous: Prefs = { language: language.value, saveHistory: saveHistory.value }
    const next: Prefs = { ...previous, ...patch }
    language.value = next.language
    saveHistory.value = next.saveHistory
    saving.value = true
    try {
      const result = await controller.update(patch)
      if (result.busy) {
        language.value = previous.language
        saveHistory.value = previous.saveHistory
        return false
      }
      language.value = result.prefs.language
      saveHistory.value = result.prefs.saveHistory
      if (!result.ok) {
        toast.err(APP.settings.prefsSaveFailed)
        return false
      }
      return true
    } finally {
      saving.value = false
    }
  }

  return {
    language,
    saveHistory,
    saving,
    applyLoaded,
    updateLanguage: (value: string) => update({ language: value }),
    updateSaveHistory: (value: boolean) => update({ saveHistory: value }),
  }
}
