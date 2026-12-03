import type { PluginRuntimeInfo } from '@launcher/plugin-manifest'
import type { RankedResult, ShortcutView } from './types'

/** 搜索行圆钮上限（已固定项优先；没有固定项时回退到插件入口） */
export const MAX_SHORTCUTS = 4
/** 默认推荐插件入口：只在还没有任何固定项时显示 */
export const RECOMMENDED_SHORTCUTS = ['app-launcher', 'file-search', 'snips']

interface BuildShortcutInput {
  /** 内核搜索返回的「常用」分区（空输入时 = 全部固定项，按固定顺序） */
  pinned: RankedResult[]
  /** config.pinnedShortcuts：没有固定项时的回退插件入口 */
  shortcutIds?: string[]
  plugins: PluginRuntimeInfo[]
}

/**
 * 圆钮来源与面板「常用」分区是同一份数据：已固定结果项按 order 取前 4 个，
 * 点击直接执行该项。一个固定项都没有时才回退到设置里的插件入口（打开插件首页）。
 */
export function buildShortcutViews(input: BuildShortcutInput): ShortcutView[] {
  const pinned = input.pinned.slice(0, MAX_SHORTCUTS)
  if (pinned.length > 0) {
    return pinned.map((result) => ({
      id: result.itemKey,
      title: result.item.title,
      icon: result.item.icon,
      unavailable: Boolean(result.stale),
      reason: result.stale ? '插件不可用' : undefined,
      result,
    }))
  }

  const ids = input.shortcutIds ?? RECOMMENDED_SHORTCUTS
  const out: ShortcutView[] = []
  for (const id of ids) {
    if (out.length >= MAX_SHORTCUTS) break
    const plugin = input.plugins.find((item) => item.id === id)
    if (!plugin || plugin.state === 'disabled') continue
    const healthy = !plugin.state || plugin.state === 'active' || plugin.state === 'degraded'
    out.push({
      id,
      title: plugin.title,
      icon: plugin.icon,
      unavailable: !healthy,
      reason: healthy ? undefined : plugin.state === 'error' ? '加载失败' : '不可用',
    })
  }
  return out
}
