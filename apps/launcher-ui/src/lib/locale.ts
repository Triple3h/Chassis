import type { RankedResult, ShortcutView } from './types'
import { pluginName, t } from '@launcher/ui/locale'

export { language, pluginName, setLanguage, t, type Language } from '@launcher/ui/locale'

// 只替换插件入口的展示名。应用、文件、固定项的原始标题与命令载荷保持不变。
export function resultName(result: RankedResult): string {
  const { item, pluginId, command } = result
  return item.id === 'command:' + command ? pluginName(pluginId, item.title) : item.title
}

export function shortcutLabel(shortcut: ShortcutView): ShortcutView {
  const title = shortcut.result ? resultName(shortcut.result) : pluginName(shortcut.id, shortcut.title)
  const reason = shortcut.reason === '插件不可用' ? t(shortcut.reason, 'Plugin unavailable')
    : shortcut.reason === '加载失败' ? t(shortcut.reason, 'Failed to load')
    : shortcut.reason === '不可用' ? t(shortcut.reason, 'Unavailable') : shortcut.reason
  return { ...shortcut, title, reason }
}
