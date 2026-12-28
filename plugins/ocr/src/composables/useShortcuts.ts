import { onMounted, onUnmounted } from 'vue'
import { matchKey } from '@launcher/ui/keys'

interface UseShortcutsOptions {
  blocked: () => boolean
  onScreenshot: () => void
  onCopy: () => void
  onRerun: () => void
}

/** 页面内快捷键（不注册全局热键）：Mod+Shift+S 截图、Mod+Shift+C 复制、Mod+Enter 重新识别。 */
export function useShortcuts(options: UseShortcutsOptions): void {
  function onKeydown(event: KeyboardEvent): void {
    if (options.blocked()) return
    if (matchKey(event, 'Mod+Shift+S')) {
      event.preventDefault()
      options.onScreenshot()
      return
    }
    if (matchKey(event, 'Mod+Shift+C')) {
      event.preventDefault()
      options.onCopy()
      return
    }
    if (matchKey(event, 'Mod+Enter')) {
      event.preventDefault()
      options.onRerun()
    }
  }

  onMounted(() => window.addEventListener('keydown', onKeydown))
  onUnmounted(() => window.removeEventListener('keydown', onKeydown))
}
