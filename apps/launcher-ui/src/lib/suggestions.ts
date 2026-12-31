import type { PluginRuntimeInfo } from '@launcher/plugin-manifest'
import type { RankedResult } from './types'

/** 只根据输入和本机清单生成入口，选择前不调用插件。 */
export function suggestPlugins(query: string, plugins: PluginRuntimeInfo[], matches: RankedResult[]): RankedResult[] {
  const text = query.trim()
  if (!text) return []
  const ids = []
  if (/^(?:\{|\[|"\{)/.test(text)) {
    ids.push('json-tools')
  } else if (/^[\d\s.+*/%()^×÷-]+$/.test(text) && /\d\s*[+*/%^×÷-]/.test(text)) {
    ids.push('calc-pad')
  }
  ids.push('file-search')
  if (ids.length === 1 && /\p{L}/u.test(text) && !/[\\/]|\.\w+$/.test(text)) {
    ids.push('translate')
    if (text.length <= 80 && /提醒|记得|待办|明天|今天|下周|\btodo\b/i.test(text)) ids.push('todo')
  }

  const suggestions: RankedResult[] = []
  for (const id of ids) {
    if (matches.some(match => match.pluginId === id)) continue
    const plugin = plugins.find(p => p.id === id && p.state === 'active')
    const view = plugin?.commands.find(c => c.mode === 'view' && c.searchable && !c.hidden && !c.error)
    if (!plugin || !view) continue
    suggestions.push({
      pluginId: id, pluginTitle: plugin.title, command: view.name,
      itemKey: `suggest:${id}:${view.name}`, score: 0, suggestion: true,
      item: {
        id: `command:${view.name}`, title: plugin.title, icon: plugin.icon,
        action: { type: 'command', command: view.name },
      },
    })
  }
  return suggestions
}
