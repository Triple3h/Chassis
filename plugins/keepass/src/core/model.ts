import type { Kdbx, KdbxEntry, KdbxGroup } from 'kdbxweb'
import { otpStringFromFields } from './totp'

export const STANDARD_KEYS = ['Title', 'UserName', 'Password', 'URL', 'Notes'] as const
export const OTP_KEY = 'otp'

export interface CustomField {
  key: string
  value: string
  secret: boolean
}

export interface AttachmentView {
  name: string
  size: number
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
  icon: number
  expires: boolean
  expiryTime: number
  attachments: AttachmentView[]
  historyCount: number
  createdAt: number
  updatedAt: number
  usageCount: number
  lastAccessAt: number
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
  icon: number
  expires: boolean
  expiryTime: number
  custom: Array<{ key: string; value: string; secret: boolean }>
  attachmentsAdd: Array<{ name: string; bytes: Uint8Array }>
  attachmentsRemove: string[]
}

export interface GroupView {
  uuid: string
  name: string
  path: string
  depth: number
  icon: number
  isRecycle: boolean
  children: GroupView[]
  entries: EntryView[]
  total: number
}

export interface VaultSnapshot {
  rootUuid: string
  /** 根组本体（`groups` 是它的子组；根行的条数与名字从这取） */
  root: GroupView
  groups: GroupView[]
  /** 回收站（存在才有；其中的条目不进 `entries`，搜索不命中） */
  recycle: GroupView | null
  entries: EntryView[]
  entryObjects: Map<string, KdbxEntry>
  groupObjects: Map<string, KdbxGroup>
}

export function emptySnapshot(): VaultSnapshot {
  const root: GroupView = {
    uuid: '',
    name: '密码库',
    path: '密码库',
    depth: 0,
    icon: 0,
    isRecycle: false,
    children: [],
    entries: [],
    total: 0,
  }
  return { rootUuid: '', root, groups: [], recycle: null, entries: [], entryObjects: new Map(), groupObjects: new Map() }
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

function binarySize(value: unknown): number {
  if (!value || typeof value !== 'object') return 0
  const holder = value as { value?: unknown }
  const inner = (holder.value ?? value) as { byteLength?: number; length?: number } | null
  if (!inner || typeof inner !== 'object') return 0
  return inner.byteLength ?? inner.length ?? 0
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

  const attachments = [...entry.binaries.entries()]
    .map(([name, value]) => ({ name, size: binarySize(value) }))
    .sort((a, b) => a.name.localeCompare(b.name, 'zh-Hans-CN'))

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
    icon: entry.icon ?? 0,
    expires: entry.times.expires === true,
    expiryTime: entry.times.expiryTime?.getTime() ?? 0,
    attachments,
    historyCount: entry.history.length,
    createdAt: entry.times.creationTime?.getTime() ?? 0,
    updatedAt: entry.times.lastModTime?.getTime() ?? 0,
    usageCount: entry.times.usageCount ?? 0,
    lastAccessAt: entry.times.lastAccessTime?.getTime() ?? 0,
  }
}

export function buildSnapshot(db: Kdbx): VaultSnapshot {
  const root = db.getDefaultGroup()
  const recycleId = db.meta.recycleBinUuid?.id
  const entries: EntryView[] = []
  const entryObjects = new Map<string, KdbxEntry>()
  const groupObjects = new Map<string, KdbxGroup>()

  const walk = (
    group: KdbxGroup,
    depth: number,
    parents: string[],
    isRoot: boolean,
    collect: boolean,
    isRecycle: boolean,
  ): GroupView => {
    const name = group.name?.trim() || (isRoot ? '密码库' : '未命名分组')
    const pathNames = isRoot || isRecycle ? [] : [...parents, name]
    const path = pathNames.length ? pathNames.join(' / ') : name
    groupObjects.set(group.uuid.id, group)

    const own = group.entries
      .map((entry) => {
        entryObjects.set(entry.uuid.id, entry)
        return toEntryView(entry, group.uuid.id, path)
      })
      .sort(byTitle)
    if (collect) entries.push(...own)

    const children = group.groups
      .filter((child) => child.uuid.id !== recycleId)
      .map((child) => walk(child, depth + 1, pathNames, false, collect, false))
      .sort((a, b) => a.name.localeCompare(b.name, 'zh-Hans-CN'))

    const total = own.length + children.reduce((sum, child) => sum + child.total, 0)
    return { uuid: group.uuid.id, name, path, depth, icon: group.icon ?? 0, isRecycle, children, entries: own, total }
  }

  const rootView = walk(root, 0, [], true, true, false)
  const recycleGroup = recycleId ? root.groups.find((group) => group.uuid.id === recycleId) : undefined
  const recycleView = recycleGroup ? walk(recycleGroup, 0, [], false, false, true) : null
  entries.sort(byTitle)
  return {
    rootUuid: root.uuid.id,
    root: rootView,
    groups: rootView.children,
    recycle: recycleView,
    entries,
    entryObjects,
    groupObjects,
  }
}

/** 搜索：语法与匹配在 `search.ts`（这里保留旧导出名，调用方不用改）。 */
export { parseQuery, searchEntries, tokenizeQuery, type ParsedQuery } from './search'

/** 历史版本（kdbxweb 按「旧 → 新」追加；视图与这里都按旧→新返回，界面自行倒序显示）。 */
export function entryHistoryViews(entry: KdbxEntry, groupUuid: string, groupPath: string): EntryView[] {
  return entry.history.map((item) => toEntryView(item, groupUuid, groupPath))
}

/**
 * 推历史：kdbxweb 的 `copyFrom` 不带附件表，这里补一层，否则历史只剩字段、附件永远回不去。
 * 注意 `pushHistory` 是**追加**到末尾（history[last] = 最新），不是 unshift。
 */
export function pushHistoryEntry(entry: KdbxEntry): void {
  entry.pushHistory()
  const latest = entry.history[entry.history.length - 1]
  if (latest) latest.binaries = new Map(entry.binaries)
}

/** 恢复某个历史版本：先把「当前」推进历史（含附件），再整体换回快照。 */
export function restoreHistoryEntry(entry: KdbxEntry, index: number): boolean {
  const snapshot = entry.history[index]
  if (!snapshot) return false
  pushHistoryEntry(entry)
  entry.copyFrom(snapshot)
  entry.binaries = new Map(snapshot.binaries)
  entry.times.update()
  return true
}

/** 移入回收站前记录原分组，恢复时能回到原处（kdbxweb 自己不会写这个字段）。 */
export function moveToRecycleBin(db: Kdbx, entry: KdbxEntry): void {
  const parent = entry.parentGroup
  if (parent) entry.previousParentGroup = parent.uuid
  db.remove(entry)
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

export interface GroupRow {
  group: GroupView
  expanded: boolean
}

/** 组树行（只含组；根行由视图自己画）。折叠的组不再展开子组。 */
export function groupTreeRows(groups: GroupView[], collapsed: Set<string>): GroupRow[] {
  const rows: GroupRow[] = []
  const push = (group: GroupView): void => {
    const expanded = !collapsed.has(group.uuid)
    rows.push({ group, expanded })
    if (!expanded) return
    for (const child of group.children) push(child)
  }
  for (const group of groups) push(group)
  return rows
}

/** 某个组域下的条目：自身 + 全部子组，按标题排序。 */
export function collectEntries(group: GroupView): EntryView[] {
  const out = [...group.entries]
  for (const child of group.children) out.push(...collectEntries(child))
  return out.sort(byTitle)
}

/** 从顶层到该组的祖先链（不含自己）：移动条目后自动展开用。 */
export function groupAncestors(groups: GroupView[], uuid: string, trail: string[] = []): string[] | null {
  for (const group of groups) {
    if (group.uuid === uuid) return trail
    const found = groupAncestors(group.children, uuid, [...trail, group.uuid])
    if (found) return found
  }
  return null
}

/** 直接父组（顶层组的父组为 null）。 */
export function groupParent(groups: GroupView[], uuid: string, parent: GroupView | null = null): GroupView | null {
  for (const group of groups) {
    if (group.uuid === uuid) return parent
    const found = groupParent(group.children, uuid, group)
    if (found) return found
  }
  return null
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

/** 剥离协议、www. 与末尾斜杠，供列表网址列展示。 */
export function displayHost(rawUrl: string): string {
  const trimmed = rawUrl.trim()
  if (!trimmed) return ''
  return trimmed
    .replace(/^https?:\/\//i, '')
    .replace(/^www\./i, '')
    .replace(/\/+$/, '')
}

/** 列表短日期：同年显示 MM-DD，跨年显示 YYYY-MM，无时间戳返回 —。 */
export function formatShortDate(timestamp: number, now: number): string {
  if (!timestamp || timestamp <= 0) return '—'
  const date = new Date(timestamp)
  if (Number.isNaN(date.getTime())) return '—'
  const year = date.getFullYear()
  const nowYear = new Date(now).getFullYear()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return year === nowYear ? `${month}-${day}` : `${year}-${month}`
}
