import type { RankedResult } from './types'
import { isFileQuery } from './suggestions'

/**
 * 结果网格：分区标题 + 每行 N 个「图标 + 名称」格子，方向键按格子移动。
 */

export type ResultGroup = 'pinned' | 'best' | 'recent' | 'plugins'

export interface GridMetrics {
  /** 图标边长 px */
  icon: number
  /** 名称字号 px */
  name: number
  /** 整格高度 px（含上下内边距，必须与 CSS 里算出来的一致） */
  itemHeight: number
}

export const GRID_METRICS: Record<'comfortable' | 'compact', GridMetrics> = {
  comfortable: { icon: 48, name: 12, itemHeight: 96 },
  compact: { icon: 40, name: 11, itemHeight: 88 },
}

export const GRID_HEADER_HEIGHT = 28
/** 左右内边距（列表容器 px-3） */
export const GRID_PADDING_X = 12
/** 上下内边距（列表容器 py-2，DESIGN §7.4） */
export const GRID_PADDING_Y = 8
/** 每格最小宽度：列数由容器逻辑宽度除以它得出（小屏 640 → 6 列，经典 720 → 7 列，大屏 860 → 9 列） */
export const GRID_MIN_CELL = 90
export const GRID_MAX_COLUMNS = 9
/** 无壳开发态回退宿主宽度（真壳在线时由壳层 Display-Aware Geometry Policy 动态求解） */
export const DEFAULT_HOST_WIDTH = 720
/** 搜索行几何常量（与 SearchBox.vue 样式及原生玻璃表面坐标共用唯一真源） */
export const SEARCH_ROW_PADDING_X = 16
export const SEARCH_ROW_TOP = 16
export const SEARCH_CAPSULE_HEIGHT = 56
export const SHORTCUT_BTN_SIZE = 52
export const SHORTCUT_BTN_GAP = 8
export const SHORTCUT_CLUSTER_GAP = 10
/** 搜索行：顶部 16px + 56px 胶囊 + 底部 8px（展开态面板从这一行之后开始） */
export const SEARCH_BAR_HEIGHT = 80
export const FOOTER_HEIGHT = 32
/**
 * 折叠态窗口高度（与展开态共用同一条顶边：搜索胶囊顶边固定在 y = 16px）。
 *
 * 顶部 16px + 胶囊 56px + 底部 24px 透明安全区 = 96px：
 * 为原生 Liquid Glass 边缘折射光晕、降级投影及 2px 焦点环留足呼吸空间，绝不被窗口边界裁切。
 */
export const COLLAPSED_HEIGHT = 96
export const MIN_WINDOW_HEIGHT = 220
export const MAX_WINDOW_HEIGHT = 560
/** 面板内容与窗口边缘之间的呼吸空间（与 ResultGrid 上下 padding 8px×2 对齐） */
export const PANEL_PADDING = 16

/** 折叠时保留的行数；0 = 不折叠 */
const COLLAPSE_ROWS: Record<ResultGroup, number> = { pinned: 1, best: 3, recent: 2, plugins: 2 }

/** 容器逻辑宽度 → 自适应网格列数（上限 9 列，requirements §3.2） */
export function columnsFor(width: number): number {
  const usable = Math.max(0, width - GRID_PADDING_X * 2)
  const cols = Math.floor(usable / GRID_MIN_CELL)
  return Math.max(1, Math.min(GRID_MAX_COLUMNS, cols || 1))
}

export interface GridSection {
  key: string
  group: ResultGroup
  label: string
  /** 该分区的全部条数（折叠时也如实显示） */
  total: number
  expanded: boolean
  collapsible: boolean
  /** 折叠时被藏起来的条数 */
  hidden: number
  /** 实际渲染的条目（已按折叠状态裁剪） */
  items: RankedResult[]
}

export interface BuildSectionsInput {
  query: string
  pinned: RankedResult[]
  best: RankedResult[]
  suggestions?: RankedResult[]
  recent: RankedResult[]
  /** 已安装插件入口（空输入时用，内核已按最近打开倒序排好） */
  plugins: RankedResult[]
  columns: number
  expanded: Record<ResultGroup, boolean>
}

export function buildSections(input: BuildSectionsInput): GridSection[] {
  const { columns, query } = input
  const out: GridSection[] = []

  const push = (group: ResultGroup, label: string, items: RankedResult[]): void => {
    if (items.length === 0) return
    const rows = COLLAPSE_ROWS[group]
    const limit = rows * columns
    const collapsible = limit > 0 && items.length > limit
    const expanded = !collapsible || input.expanded[group]
    const visible = expanded ? items : items.slice(0, limit)
    out.push({
      key: group,
      group,
      label,
      total: items.length,
      expanded,
      collapsible,
      hidden: items.length - visible.length,
      items: visible,
    })
  }

  if (query) {
    const suggestions = input.suggestions ?? []
    const fileFirst = isFileQuery(query) && suggestions[0]?.pluginId === 'file-search'
    if (fileFirst) push('plugins', '用插件处理', suggestions)
    push('pinned', '常用', input.pinned)
    push('best', '最佳匹配', input.best)
    if (!fileFirst) push('plugins', '用插件处理', suggestions)
    push('recent', '最近使用', input.recent)
  } else {
    // 空输入 = 启动台首页：固定项在最上，下面是全部插件（按最近打开倒序，内核已排好）
    push('pinned', '常用', input.pinned)
    push('plugins', '已安装插件', input.plugins)
  }
  return out
}

export type GridRow =
  | {
      kind: 'header'
      key: string
      label: string
      total: number
      hidden: number
      expanded: boolean
      collapsible: boolean
      group: ResultGroup
    }
  | {
      kind: 'items'
      key: string
      group: ResultGroup
      items: RankedResult[]
      /** 本行首项在扁平条目列表里的下标（选中态用扁平下标表示） */
      start: number
    }

/** 分区 → 扁平行（标题行 + 每 columns 个一行的格子行） */
export function buildGridRows(sections: GridSection[], columns: number): GridRow[] {
  const rows: GridRow[] = []
  let cursor = 0
  const size = Math.max(1, columns)
  for (const section of sections) {
    rows.push({
      kind: 'header',
      key: `h:${section.key}`,
      label: section.label,
      total: section.total,
      hidden: section.hidden,
      expanded: section.expanded,
      collapsible: section.collapsible,
      group: section.group,
    })
    for (let i = 0; i < section.items.length; i += size) {
      const items = section.items.slice(i, i + size)
      rows.push({ kind: 'items', key: `${section.key}:${i}`, group: section.group, items, start: cursor })
      cursor += items.length
    }
  }
  return rows
}

export function flattenItems(rows: GridRow[]): RankedResult[] {
  const out: RankedResult[] = []
  for (const row of rows) if (row.kind === 'items') out.push(...row.items)
  return out
}

export function rowHeightOf(row: GridRow, metrics: GridMetrics): number {
  return row.kind === 'header' ? GRID_HEADER_HEIGHT : metrics.itemHeight
}

function clamp(value: number, max: number): number {
  if (max < 0) return 0
  return Math.max(0, Math.min(max, value))
}

/** 扁平下标 → 所在格子行的位置（行下标 + 行内列号）；没有条目时返回 null */
export function locate(rows: GridRow[], itemIndex: number): { row: number; col: number } | null {
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i]
    if (row && row.kind === 'items' && itemIndex >= row.start && itemIndex < row.start + row.items.length) {
      return { row: i, col: itemIndex - row.start }
    }
  }
  return null
}

/** 选中项所在格子行在 rows 里的下标（虚拟滚动用），找不到返回 0 */
export function displayRowIndex(rows: GridRow[], itemIndex: number): number {
  return locate(rows, itemIndex)?.row ?? 0
}

/** 同列上下移动：落点行比当前行短时贴到该行末尾 */
export function moveVertical(rows: GridRow[], itemIndex: number, dir: 1 | -1): number {
  const at = locate(rows, itemIndex)
  if (!at) return itemIndex
  for (let i = at.row + dir; i >= 0 && i < rows.length; i += dir) {
    const row = rows[i]
    if (row?.kind !== 'items') continue
    return row.start + clamp(at.col, row.items.length - 1)
  }
  return itemIndex
}

/** 左右（或在同一行内逐格）移动，跨分区连续 */
export function moveItem(rows: GridRow[], itemIndex: number, delta: number): number {
  const total = rows.reduce((sum, row) => sum + (row.kind === 'items' ? row.items.length : 0), 0)
  return clamp(itemIndex + delta, total - 1)
}
