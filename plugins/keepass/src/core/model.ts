import type { Kdbx, KdbxEntry, KdbxGroup } from 'kdbxweb'
import { otpStringFromFields } from './totp'

export const STANDARD_KEYS = ['Title', 'UserName', 'Password', 'URL', 'Notes'] as const
export const OTP_KEY = 'otp'

export interface CustomField {
  key: string
  value: string
  secret: boolean
}

export interface EntryView {
  uuid: string
  groupUuid: string
  groupPath: string
  title: string
  username: string
  password: string
  url: string
  notes: string
  otp: string
  tags: string[]
  custom: CustomField[]
  createdAt: number
  updatedAt: number
}

export interface EntryDraft {
  uuid?: string
  title: string
  username: string
  password: string
  url: string
  notes: string
  otp: string
  tags: string[]
  groupId: string
  custom: Array<{ key: string; value: string }>
}

export interface GroupView {
  uuid: string
  name: string
  path: string
  depth: number
  children: GroupView[]
  entries: EntryView[]
  total: number
}

export interface VaultSnapshot {
  rootUuid: string
  groups: GroupView[]
  entries: EntryView[]
  entryObjects: Map<string, KdbxEntry>
  groupObjects: Map<string, KdbxGroup>
}

export function emptySnapshot(): VaultSnapshot {
  return { rootUuid: '', groups: [], entries: [], entryObjects: new Map(), groupObjects: new Map() }
}

function textOf(value: unknown): string {
  if (typeof value === 'string') return value
  if (value && typeof (value as { getText?: () => string }).getText === 'function') {
    return (value as { getText: () => string }).getText()
  }
  return ''
}

function byTitle(a: EntryView, b: EntryView): number {
  return a.title.localeCompare(b.title, 'zh-Hans-CN')
}

function toEntryView(entry: KdbxEntry, groupUuid: string, groupPath: string): EntryView {
  const fields = entry.fields
  const custom: CustomField[] = []
  for (const [key, value] of fields.entries()) {
    if ((STANDARD_KEYS as readonly string[]).includes(key)) continue
    if (key.toLowerCase() === OTP_KEY) continue
    const trimmed = key.trim()
    if (!trimmed) continue
    custom.push({ key: trimmed, value: textOf(value), secret: typeof value !== 'string' })
  }
  custom.sort((a, b) => a.key.localeCompare(b.key, 'zh-Hans-CN'))

  return {
    uuid: entry.uuid.id,
    groupUuid,
    groupPath,
    title: textOf(fields.get('Title')).trim() || '未命名条目',
    username: textOf(fields.get('UserName')),
    password: textOf(fields.get('Password')),
    url: textOf(fields.get('URL')).trim(),
    notes: textOf(fields.get('Notes')),
    otp: otpStringFromFields(fields),
    tags: [...entry.tags],
    custom,
    createdAt: entry.times.creationTime?.getTime() ?? 0,
    updatedAt: entry.times.lastModTime?.getTime() ?? 0,
  }
}

export function buildSnapshot(db: Kdbx): VaultSnapshot {
  const root = db.getDefaultGroup()
  const recycleId = db.meta.recycleBinUuid?.id
  const entries: EntryView[] = []
  const entryObjects = new Map<string, KdbxEntry>()
  const groupObjects = new Map<string, KdbxGroup>()

  const walk = (group: KdbxGroup, depth: number, parents: string[], isRoot: boolean): GroupView => {
    const name = group.name?.trim() || (isRoot ? '密码库' : '未命名分组')
    const pathNames = isRoot ? [] : [...parents, name]
    const path = pathNames.length ? pathNames.join(' / ') : name
    groupObjects.set(group.uuid.id, group)

    const own = group.entries
      .map((entry) => {
        entryObjects.set(entry.uuid.id, entry)
        return toEntryView(entry, group.uuid.id, path)
      })
      .sort(byTitle)
    entries.push(...own)

    const children = group.groups
      .filter((child) => child.uuid.id !== recycleId)
      .map((child) => walk(child, depth + 1, pathNames, false))
      .sort((a, b) => a.name.localeCompare(b.name, 'zh-Hans-CN'))

    const total = own.length + children.reduce((sum, child) => sum + child.total, 0)
    return { uuid: group.uuid.id, name, path, depth, children, entries: own, total }
  }

  const rootView = walk(root, 0, [], true)
  entries.sort(byTitle)
  return { rootUuid: root.uuid.id, groups: rootView.children, entries, entryObjects, groupObjects }
}

export function searchEntries(entries: EntryView[], query: string): EntryView[] {
  const needle = query.trim().toLowerCase()
  if (!needle) return []
  return entries.filter((entry) => {
    const haystack = [
      entry.title,
      entry.username,
      entry.url,
      entry.groupPath,
      entry.tags.join(' '),
      entry.notes,
      ...entry.custom.filter((field) => !field.secret).map((field) => field.key + ' ' + field.value),
    ]
    return haystack.some((text) => text.toLowerCase().includes(needle))
  })
}

export interface GroupOption {
  id: string
  label: string
}

export function groupOptions(groups: GroupView[], depth = 0): GroupOption[] {
  const out: GroupOption[] = []
  for (const group of groups) {
    out.push({ id: group.uuid, label: '　'.repeat(depth) + group.name })
    out.push(...groupOptions(group.children, depth + 1))
  }
  return out
}

export type TreeRow =
  | { kind: 'group'; group: GroupView; expanded: boolean }
  | { kind: 'entry'; entry: EntryView; depth: number }

/** 侧栏行：分组树 + 展开后的条目；搜索时换成扁平的命中列表。 */
export function treeRows(groups: GroupView[], collapsed: Set<string>): TreeRow[] {
  const rows: TreeRow[] = []
  const pushGroup = (group: GroupView): void => {
    const expanded = !collapsed.has(group.uuid)
    rows.push({ kind: 'group', group, expanded })
    if (!expanded) return
    for (const child of group.children) pushGroup(child)
    for (const entry of group.entries) rows.push({ kind: 'entry', entry, depth: group.depth + 1 })
  }
  for (const group of groups) pushGroup(group)
  return rows
}

export function findGroup(groups: GroupView[], uuid: string): GroupView | null {
  for (const group of groups) {
    if (group.uuid === uuid) return group
    const found = findGroup(group.children, uuid)
    if (found) return found
  }
  return null
}

export function formatRelative(timestamp: number, now: number): string {
  if (!timestamp) return '未知'
  const diff = Math.max(0, now - timestamp)
  const minute = 60_000
  const hour = 60 * minute
  const day = 24 * hour
  if (diff < minute) return '刚刚'
  if (diff < hour) return Math.round(diff / minute) + ' 分钟前'
  if (diff < day) return Math.round(diff / hour) + ' 小时前'
  if (diff < 30 * day) return Math.round(diff / day) + ' 天前'
  return new Date(timestamp).toLocaleDateString('zh-CN')
}

export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]/)
  return parts[parts.length - 1] || path
}
