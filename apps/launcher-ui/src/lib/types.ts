import type { MatchSpan, ResultItem } from '@launcher/plugin-manifest'

export interface RankedResult {
  pluginId: string
  pluginTitle: string
  command: string
  item: ResultItem
  itemKey: string
  score: number
  titleMatch?: MatchSpan | null
  pinned?: boolean
  fromHistory?: boolean
  stale?: boolean
  /** 只在当前查询展示，不可固定。 */
  suggestion?: boolean
}

/** 搜索行右侧的固定快捷入口（揭示组里的 40px 圆钮） */
export interface ShortcutView {
  id: string
  title: string
  icon?: string
  /** 插件已加载失败 / 平台不匹配：圆钮 40% 不透明度 + 斜杠角标，点击只提示原因 */
  unavailable?: boolean
  reason?: string
  /** 来自「已固定」结果项：点击直接执行它；没有时才是设置里的插件入口 */
  result?: RankedResult
}

export interface SearchResponse {
  token: number
  query: string
  groups: {
    pinned: RankedResult[]
    best: RankedResult[]
    recent: RankedResult[]
    /** 空输入时的「已安装插件」入口（内核按最近打开倒序排好） */
    plugins: RankedResult[]
  }
  pending: string[]
}

export type { ResultItem, MatchSpan }
