import type { EntryView, GroupView } from './model'

export type EntrySortKey = 'usage' | 'title' | 'username' | 'url' | 'updatedAt'

export interface UsageRecord {
  count: number
  lastUsedAt: number
}

export interface VaultUsage {
  entries: Record<string, UsageRecord>
}

export function emptyVaultUsage(): VaultUsage {
  return { entries: {} }
}

export function bumpEntryUsage(usage: VaultUsage, entryUuid: string, now: number): VaultUsage {
  if (!entryUuid) return usage
  const prev = usage.entries[entryUuid]
  const count = (prev?.count ?? 0) + 1
  const lastUsedAt = Math.max(prev?.lastUsedAt ?? 0, now)
  return {
    entries: {
      ...usage.entries,
      [entryUuid]: { count, lastUsedAt },
    },
  }
}

export function getEntryUsage(
  entry: Pick<EntryView, 'uuid' | 'usageCount' | 'lastAccessAt'>,
  usage: VaultUsage,
): UsageRecord {
  const local = usage.entries[entry.uuid]
  const kdbxCount = Math.max(0, entry.usageCount ?? 0)
  const kdbxLast = kdbxCount > 0 ? Math.max(0, entry.lastAccessAt ?? 0) : 0
  return {
    count: Math.max(0, local?.count ?? 0) + kdbxCount,
    lastUsedAt: Math.max(local?.lastUsedAt ?? 0, kdbxLast),
  }
}

export function compareEntries(
  a: EntryView,
  b: EntryView,
  sortKey: EntrySortKey,
  sortDir: 1 | -1,
  usage: VaultUsage,
): number {
  if (sortKey === 'usage') {
    const ua = getEntryUsage(a, usage)
    const ub = getEntryUsage(b, usage)
    if (ua.count !== ub.count) return (ua.count - ub.count) * sortDir
    if (ua.lastUsedAt !== ub.lastUsedAt) return (ua.lastUsedAt - ub.lastUsedAt) * sortDir
    return a.title.localeCompare(b.title, 'zh-Hans-CN')
  }
  if (sortKey === 'updatedAt') {
    const diff = a.updatedAt - b.updatedAt
    if (diff !== 0) return diff * sortDir
    return a.title.localeCompare(b.title, 'zh-Hans-CN')
  }
  const left = (sortKey === 'title' ? a.title : sortKey === 'username' ? a.username : a.url).toLowerCase()
  const right = (sortKey === 'title' ? b.title : sortKey === 'username' ? b.username : b.url).toLowerCase()
  const cmp = left.localeCompare(right, 'zh-Hans-CN')
  if (cmp !== 0) return cmp * sortDir
  return a.title.localeCompare(b.title, 'zh-Hans-CN')
}

export function groupUsageStats(group: GroupView, usage: VaultUsage): UsageRecord {
  let count = 0
  let lastUsedAt = 0
  for (const entry of group.entries) {
    const item = getEntryUsage(entry, usage)
    count += item.count
    if (item.lastUsedAt > lastUsedAt) lastUsedAt = item.lastUsedAt
  }
  for (const child of group.children) {
    const childStats = groupUsageStats(child, usage)
    count += childStats.count
    if (childStats.lastUsedAt > lastUsedAt) lastUsedAt = childStats.lastUsedAt
  }
  return { count, lastUsedAt }
}

/** 按使用次数降序 -> 最近使用时间降序 -> 中文名称升序排列分组树（不修改入参）。 */
export function sortGroupsByUsage(groups: GroupView[], usage: VaultUsage): GroupView[] {
  const withStats = groups.map((group) => {
    const children = sortGroupsByUsage(group.children, usage)
    const nextGroup: GroupView = children === group.children ? { ...group } : { ...group, children }
    return {
      group: nextGroup,
      stats: groupUsageStats(nextGroup, usage),
    }
  })

  withStats.sort((a, b) => {
    if (a.stats.count !== b.stats.count) return b.stats.count - a.stats.count
    if (a.stats.lastUsedAt !== b.stats.lastUsedAt) return b.stats.lastUsedAt - a.stats.lastUsedAt
    return a.group.name.localeCompare(b.group.name, 'zh-Hans-CN')
  })

  return withStats.map((item) => item.group)
}
