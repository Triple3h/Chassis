import { computed, onUnmounted, ref, type Ref } from 'vue'
import { screenshot } from '@launcher/api'
import { APP } from '../locales/zh-CN'
import { grabClipboard, grabToken } from '../core/api'
import { makeFailure } from '../core/errors'
import { ScreenshotController, SHOT_POLL_MS, SHOT_WAIT_TOTAL_MS } from '../core/screenshotController'
import type { BusyKind, RetryTarget, ScriptFailure, SourceKind, StatusResult } from '../core/types'
import type { ToastLike } from './types'

export const SHOT_START_TIMEOUT_MS = 180_000

interface UseScreenshotOptions {
  toast: ToastLike
  inHost: boolean
  language: Ref<string>
  session: string
  status: Ref<StatusResult | null>
  available: Ref<boolean>
  busy: Ref<BusyKind>
  clearFailure: () => void
  setFailure: (error: ScriptFailure, target: RetryTarget) => void
  recognizeFromPath: (path: string, sourceKind: SourceKind, language: string) => Promise<void>
}

/** 截图识字：把纯状态机 `ScreenshotController` 接到宿主 API 与界面状态。 */
export function useScreenshot(options: UseScreenshotOptions) {
  const { toast, language, session } = options
  const waitShot = ref(false)

  const screenNotice = computed(() => {
    if (options.status.value?.available) {
      if (!options.status.value.clipboardRead) return APP.clipboardDenied
      if (!options.status.value.screenshotAllowed) return APP.screenshotDenied
    }
    const permission = options.status.value?.screenPermission
    if (!permission?.supported || permission.granted !== false) return ''
    return permission.hint ?? ''
  })

  const screenshotBlocked = computed(
    () => !options.available.value || options.busy.value !== '' || Boolean(screenNotice.value),
  )

  const controller = new ScreenshotController({
    grabToken,
    startScreenshot: () => screenshot.start({ timeoutMs: SHOT_START_TIMEOUT_MS }),
    grabClipboard: (token, waitMs) => grabClipboard(token, waitMs, session),
    recognize: (path) => options.recognizeFromPath(path, 'screenshot', language.value),
    onBusy: (busy) => {
      if (busy) {
        options.busy.value = 'screenshot'
      } else if (options.busy.value === 'screenshot') {
        options.busy.value = ''
      }
    },
    onWaiting: (waiting) => {
      waitShot.value = waiting
    },
    onFailure: (error) => {
      options.setFailure(error, { kind: 'screenshot' })
    },
    blocking: () => options.status.value?.engine === 'vision',
    totalWaitMs: SHOT_WAIT_TOTAL_MS,
    pollMs: SHOT_POLL_MS,
  })

  async function takeScreenshot(): Promise<void> {
    if (!options.inHost || controller.isActive || !options.available.value) return
    if (options.busy.value) {
      // 与其它 OCR/系统任务冲突时明确提示，不伪装成用户取消
      options.setFailure(makeFailure('SCREENSHOT_BUSY'), { kind: 'screenshot' })
      return
    }
    if (screenNotice.value) {
      const code = options.status.value?.clipboardRead && options.status.value.screenshotAllowed
        ? 'PERMISSION_DENIED' : 'CAPABILITY_DENIED'
      options.setFailure(makeFailure(code, screenNotice.value), { kind: 'status' })
      return
    }
    options.clearFailure()
    await controller.run()
  }

  function cancelScreenshotWait(): void {
    if (controller.cancel()) toast.info(APP.actions.cancel)
  }

  onUnmounted(() => {
    controller.dispose()
    waitShot.value = false
  })

  return {
    waitShot,
    screenNotice,
    screenshotBlocked,
    takeScreenshot,
    cancelScreenshotWait,
  }
}
