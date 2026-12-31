<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import * as kdbxweb from 'kdbxweb'
import type { Kdbx, KdbxEntry, KdbxEntryField, KdbxGroup } from 'kdbxweb'
import AppShell from '@launcher/ui/AppShell.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { isTypingTarget, matchKey, modLabel } from '@launcher/ui/keys'
import { copyText } from '@launcher/ui/clipboard'
import { clipboard, dialog as dialogApi, host, hostUi, LauncherError, onViewVisibility, shell } from '@launcher/api'
import ConfirmDialog from './components/ConfirmDialog.vue'
import DetailPane from './components/DetailPane.vue'
import EntryDialog from './components/EntryDialog.vue'
import EntryTable, { type SortKey } from './components/EntryTable.vue'
import GroupTree from './components/GroupTree.vue'
import HistoryDialog from './components/HistoryDialog.vue'
import ImportCsvDialog from './components/ImportCsvDialog.vue'
import MergeDialog from './components/MergeDialog.vue'
import NewDatabaseDialog from './components/NewDatabaseDialog.vue'
import PasswordGeneratorDialog from './components/PasswordGeneratorDialog.vue'
import PrefsDialog from './components/PrefsDialog.vue'
import PromptDialog from './components/PromptDialog.vue'
import ReportDialog from './components/ReportDialog.vue'
import ToolsMenu, { type ToolItem } from './components/ToolsMenu.vue'
import UnlockScreen from './components/UnlockScreen.vue'
import { formatCountdown, idleRemainingSeconds, isIdleExpired } from './core/idle'
import { assignGroupColors, type GroupColorMap } from './core/groupColor'
import { entriesToCsv, type CsvDraft } from './core/csv'
import { createVault, describeVaultError, openVault, saveVault } from './core/kdbx'
import { buildReport } from './core/report'
import {
  bumpEntryUsage,
  compareEntries,
  emptyVaultUsage,
  getEntryUsage,
  sortGroupsByUsage,
  type VaultUsage,
} from './core/usage'
import {
  buildSnapshot,
  collectEntries,
  emptySnapshot,
  entryHistoryViews,
  fileNameOf,
  findGroup,
  formatRelative,
  groupAncestors,
  groupOptions,
  groupParent,
  groupTreeRows,
  moveToRecycleBin,
  parseQuery,
  pushHistoryEntry,
  restoreHistoryEntry,
  searchEntries,
  STANDARD_KEYS,
  tokenizeQuery,
  type EntryDraft,
  type EntryView,
  type GroupView,
} from './core/model'
import {
  DEFAULT_GENERATOR_PREFS,
  DEFAULT_PREFS,
  loadGeneratorPrefs,
  loadGroupColors,
  loadKeyFilePath,
  loadPrefs,
  loadVaultPath,
  loadVaultUsage,
  saveGeneratorPrefs,
  saveGroupColors,
  saveKeyFilePath,
  savePrefs,
  saveVaultPath,
  saveVaultUsage,
  type GeneratorPrefs,
  type Prefs,
} from './core/prefs'
import { parseOtp, totpCode, totpSecondsLeft } from './core/totp'
import { readAnyFile, readVaultFile, statVaultFile, VaultFileError, writeNewFile, writeVaultFile, type VaultFileMeta } from './core/vaultFile'

const TOTP_SCOPE_ID = '__totp__'
const EXPIRED_SCOPE_ID = '__expired__'
const FILTER_PREFIXES = new Set(['title', 'user', 'username', 'url', 'tag', 'tags', 'group', 'notes', 'field'])

type DialogKind =
  | 'entry'
  | 'group-new'
  | 'group-rename'
  | 'prefs'
  | 'confirm'
  | 'history'
  | 'report'
  | 'new-db'
  | 'import-csv'
  | 'merge'
  | 'generator'
  | null

const toast = useToast()
const inLauncher = host.isLauncher()
const phase = ref<'locked' | 'unlocked'>('locked')
const busy = ref(false)
const busyLabel = ref('')
const unlockError = ref('')

const vaultPath = ref('')
const keyFilePath = ref('')
const password = ref('')
let keyFileBytes: Uint8Array | null = null
const db = shallowRef<Kdbx | null>(null)
const meta = ref<VaultFileMeta | null>(null)
const snapshot = shallowRef(emptySnapshot())
const selectedGroupId = ref('')
const selectedEntryId = ref<string | null>(null)
const focusedPane = ref<'tree' | 'table'>('table')
const collapsed = ref<Set<string>>(new Set())
const query = ref('')
const pendingQuery = ref('')
const searchEl = ref<HTMLInputElement | null>(null)
const unlockScreenRef = ref<InstanceType<typeof UnlockScreen> | null>(null)
const sortKey = ref<SortKey>('usage')
const sortDir = ref<1 | -1>(-1)
const vaultUsage = ref<VaultUsage>(emptyVaultUsage())
const groupColors = ref<GroupColorMap>({})
const detailOpen = ref(true)
const isNarrow = ref(false)
const narrowPane = ref<'tree' | 'table'>('table')

const saving = ref(false)
const saveProgress = ref(0)
const savedAt = ref(0)
const saveError = ref('')
const stale = ref(false)

const prefs = ref<Prefs>(DEFAULT_PREFS)
const generatorPrefs = ref<GeneratorPrefs>(DEFAULT_GENERATOR_PREFS)
const now = ref(Date.now())
const totpView = ref<{ code: string; secondsLeft: number; period: number } | null>(null)

const dialog = ref<DialogKind>(null)
const editing = ref<EntryView | null>(null)
const historyEntry = ref<EntryView | null>(null)
const historyItems = ref<EntryView[]>([])
const newEntryGroupId = ref('')
const targetGroupId = ref('')
const promptValue = ref('')
const confirmState = ref<{ title: string; message: string; confirmLabel: string; action: () => void } | null>(null)

/* ------------------------------------------------------------- 派生数据 */

const filtered = computed(() => (query.value.trim() ? searchEntries(snapshot.value.entries, query.value) : []))
const queryFilters = computed(() =>
  parseQuery(query.value)
    .filters.slice(0, 4)
    .map((filter) => filter.field + ':' + filter.value),
)

const totpEntries = computed(() => snapshot.value.entries.filter((entry) => Boolean(entry.otp)))
const expiredEntries = computed(() =>
  snapshot.value.entries.filter((entry) => entry.expires && entry.expiryTime > 0 && entry.expiryTime < now.value),
)

const isSmartScope = computed(
  () => selectedGroupId.value === TOTP_SCOPE_ID || selectedGroupId.value === EXPIRED_SCOPE_ID,
)

/** 当前是回收站视图（其中的条目只在回收站里出现） */
const scopeRecycle = computed<GroupView | null>(() =>
  selectedGroupId.value && snapshot.value.recycle?.uuid === selectedGroupId.value ? snapshot.value.recycle : null,
)

/** 当前组域（根组也在这里归一） */
const scopeGroup = computed<GroupView>(() => {
  if (scopeRecycle.value) return scopeRecycle.value
  if (selectedGroupId.value === snapshot.value.rootUuid || isSmartScope.value) return snapshot.value.root
  return findGroup(snapshot.value.groups, selectedGroupId.value) ?? snapshot.value.root
})

const scopeLabel = computed(() => {
  if (query.value.trim()) return '搜索结果'
  if (selectedGroupId.value === TOTP_SCOPE_ID) return '两步验证'
  if (selectedGroupId.value === EXPIRED_SCOPE_ID) return '已过期'
  if (scopeRecycle.value) return '回收站'
  return scopeGroup.value.uuid === snapshot.value.rootUuid ? '全部条目' : scopeGroup.value.name
})

const sortedGroups = computed(() => sortGroupsByUsage(snapshot.value.groups, vaultUsage.value))

/** 表格内容：搜索时是全局命中，否则是智能视图或当前组域（含子组）的条目 */
const tableEntries = computed<EntryView[]>(() => {
  const list = query.value.trim()
    ? filtered.value
    : selectedGroupId.value === TOTP_SCOPE_ID
      ? totpEntries.value
      : selectedGroupId.value === EXPIRED_SCOPE_ID
        ? expiredEntries.value
        : collectEntries(scopeGroup.value)
  const key = sortKey.value
  const dir = sortDir.value
  const usage = vaultUsage.value
  return [...list].sort((a, b) => compareEntries(a, b, key, dir, usage))
})

const groupRows = computed(() => groupTreeRows(sortedGroups.value, collapsed.value))

const entryObjects = computed(() => snapshot.value.entryObjects)
const groupObjects = computed(() => snapshot.value.groupObjects)

/** 全局可选中条目：主库 + 回收站（回收站条目不在 snapshot.entries 里） */
const allEntries = computed<EntryView[]>(() =>
  snapshot.value.recycle
    ? snapshot.value.entries.concat(collectEntries(snapshot.value.recycle))
    : snapshot.value.entries,
)

const selectedEntry = computed<EntryView | null>(() =>
  selectedEntryId.value ? allEntries.value.find((entry) => entry.uuid === selectedEntryId.value) ?? null : null,
)

const passwordUsageMap = computed(() => {
  const map = new Map<string, number>()
  for (const entry of snapshot.value.entries) {
    if (!entry.password) continue
    map.set(entry.password, (map.get(entry.password) ?? 0) + 1)
  }
  return map
})

const selectedDuplicateCount = computed(() => {
  const pw = selectedEntry.value?.password
  if (!pw) return 0
  return passwordUsageMap.value.get(pw) ?? 0
})

/** 选中的非根分组（重命名 / 删除用；根组、智能视图与回收站没有这些动作） */
const selectedGroup = computed<GroupView | null>(() =>
  selectedGroupId.value &&
  selectedGroupId.value !== snapshot.value.rootUuid &&
  !isSmartScope.value &&
  !scopeRecycle.value
    ? findGroup(snapshot.value.groups, selectedGroupId.value)
    : null,
)

const isRootScope = computed(
  () => scopeGroup.value.uuid === snapshot.value.rootUuid && !scopeRecycle.value && !isSmartScope.value,
)
const groupTitle = computed(() => {
  if (selectedGroupId.value === TOTP_SCOPE_ID) return '两步验证'
  if (selectedGroupId.value === EXPIRED_SCOPE_ID) return '已过期'
  if (scopeRecycle.value) return '回收站'
  return isRootScope.value ? '全部条目' : scopeGroup.value.name
})

const groupChoices = computed(() => [
  { id: snapshot.value.rootUuid, label: '根组' },
  ...groupOptions(sortedGroups.value),
])

const scopeGroupTone = computed<number | null>(() =>
  selectedGroup.value ? (groupColors.value[selectedGroup.value.uuid] ?? null) : null,
)
const selectedEntryGroupTone = computed<number | null>(() =>
  selectedEntry.value ? (groupColors.value[selectedEntry.value.groupUuid] ?? null) : null,
)
const selectedEntryUsageCount = computed<number>(() =>
  selectedEntry.value ? getEntryUsage(selectedEntry.value, vaultUsage.value).count : 0,
)

const entryCount = computed(() => snapshot.value.entries.length)

const saveLabel = computed(() => {
  if (saving.value) return '保存中 ' + Math.round(saveProgress.value * 100) + '%'
  if (saveError.value) return '上次保存失败'
  if (savedAt.value) return '已保存 · ' + formatRelative(savedAt.value, now.value)
  return '未修改'
})

const LOCK_RING_CIRCUMFERENCE = 31.42
const remainingLockSeconds = computed(() =>
  phase.value === 'unlocked'
    ? idleRemainingSeconds(lastActiveAt.value, now.value, prefs.value.autoLockSeconds)
    : null,
)
const lockCountdownText = computed(() =>
  remainingLockSeconds.value === null ? '已关闭' : formatCountdown(remainingLockSeconds.value),
)
const lockTone = computed<'normal' | 'warn' | 'danger'>(() => {
  const left = remainingLockSeconds.value
  if (left === null) return 'normal'
  if (left <= 10) return 'danger'
  if (left <= 30) return 'warn'
  return 'normal'
})
const lockRingOffset = computed(() => {
  const total = prefs.value.autoLockSeconds
  const left = remainingLockSeconds.value
  if (!total || total <= 0 || left === null) return 0
  const ratio = Math.max(0, Math.min(1, left / total))
  return LOCK_RING_CIRCUMFERENCE * (1 - ratio)
})

/* ------------------------------------------------------------- 解锁 / 锁定 */

async function unlock(path: string, master: string, keyPath = ''): Promise<void> {
  if (busy.value) return
  busy.value = true
  unlockError.value = ''
  try {
    busyLabel.value = '读取密码库…'
    const file = await readVaultFile(path)
    const keyFile = keyPath ? (await readAnyFile(keyPath, 1024 * 1024)).bytes : null
    busyLabel.value = '解密中（约 1-2 秒）…'
    const opened = await openVault(file.bytes, master, keyFile)
    db.value = opened
    password.value = master
    keyFileBytes = keyFile
    keyFilePath.value = keyPath
    meta.value = file.meta
    vaultPath.value = file.meta.path || path
    await saveVaultPath(vaultPath.value)
    await saveKeyFilePath(keyPath)
    refresh()
    await loadVaultState(snapshot.value.rootUuid)
    selectFirst()
    phase.value = 'unlocked'
    savedAt.value = 0
    saveError.value = ''
    stale.value = false
    if (pendingQuery.value) {
      query.value = pendingQuery.value
      pendingQuery.value = ''
    }
    touchIdle()
  } catch (err) {
    unlockError.value = describeVaultError(err)
  } finally {
    busy.value = false
  }
}

function lock(reason?: string): void {
  db.value = null
  password.value = ''
  keyFileBytes = null
  meta.value = null
  snapshot.value = emptySnapshot()
  vaultUsage.value = emptyVaultUsage()
  groupColors.value = {}
  selectedGroupId.value = ''
  selectedEntryId.value = null
  focusedPane.value = 'table'
  totpView.value = null
  query.value = ''
  dialog.value = null
  editing.value = null
  stale.value = false
  saveError.value = ''
  savedAt.value = 0
  lastActiveAt.value = 0
  autoLockedWhileHidden = false
  window.clearTimeout(idleTimer)
  window.clearTimeout(clipboardTimer)
  clipboardToken += 1
  phase.value = 'locked'
  if (reason) toast.info(reason)
}

let idleTimer = 0
let clock = 0
const lastActiveAt = ref(0)
let viewVisible = true
let autoLockedWhileHidden = false

/** 解锁成功：免密窗口从这一刻开始计。之后的点击 / 按键 / 收起 / 唤出都不再重置，前台后台共用同一个倒计时 */
function touchIdle(): void {
  if (phase.value !== 'unlocked') return
  const ts = Date.now()
  now.value = ts
  lastActiveAt.value = ts
  armIdleTimer()
}

/** 只按「距解锁还剩多久」重设定时器，不重置起点 */
function armIdleTimer(): void {
  window.clearTimeout(idleTimer)
  const seconds = prefs.value.autoLockSeconds
  if (phase.value !== 'unlocked' || !seconds || seconds <= 0) return
  const left = Math.max(0, seconds * 1000 - (Date.now() - lastActiveAt.value))
  idleTimer = window.setTimeout(() => {
    checkIdleLock()
  }, left + 50)
}

function checkIdleLock(): boolean {
  if (phase.value !== 'unlocked') return false
  if (!isIdleExpired(lastActiveAt.value, Date.now(), prefs.value.autoLockSeconds)) return false
  // 正在编辑条目或写盘时先不锁（锁定会丢掉未保存的草稿），关掉抽屉 / 写完后由 1 秒钟表立刻补锁
  if (dialog.value === 'entry' || saving.value) return false
  if (viewVisible) {
    lock('免密时间已到，已自动锁定')
  } else {
    lock()
    autoLockedWhileHidden = true
  }
  return true
}

/* ------------------------------------------------------------- 快照刷新 */

function refresh(): void {
  if (!db.value) {
    snapshot.value = emptySnapshot()
    return
  }
  snapshot.value = buildSnapshot(db.value)
  if (!selectedGroupId.value) selectedGroupId.value = snapshot.value.rootUuid
  const recycleAlive = snapshot.value.recycle?.uuid === selectedGroupId.value
  const groupAlive =
    recycleAlive ||
    selectedGroupId.value === TOTP_SCOPE_ID ||
    selectedGroupId.value === EXPIRED_SCOPE_ID ||
    selectedGroupId.value === snapshot.value.rootUuid ||
    findGroup(snapshot.value.groups, selectedGroupId.value) !== null
  if (!groupAlive) {
    selectedGroupId.value = snapshot.value.rootUuid
    selectedEntryId.value = null
  }
  if (selectedEntryId.value && !allEntries.value.some((entry) => entry.uuid === selectedEntryId.value)) {
    selectedEntryId.value = null
  }
  reconcileGroupColors()
}

function reconcileGroupColors(): void {
  const rootUuid = snapshot.value.rootUuid
  if (!rootUuid) return
  const { map, changed } = assignGroupColors(snapshot.value.groups, groupColors.value)
  if (!changed) return
  groupColors.value = map
  void saveGroupColors(rootUuid, map)
}

async function loadVaultState(rootUuid: string): Promise<void> {
  if (!rootUuid) {
    vaultUsage.value = emptyVaultUsage()
    groupColors.value = {}
    return
  }
  const [usage, colors] = await Promise.all([loadVaultUsage(rootUuid), loadGroupColors(rootUuid)])
  if (snapshot.value.rootUuid !== rootUuid) return
  vaultUsage.value = usage
  groupColors.value = colors
  reconcileGroupColors()
}

function selectFirst(): void {
  selectedGroupId.value = snapshot.value.rootUuid
  selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
  focusedPane.value = 'table'
}

/* ------------------------------------------------------------- 保存 */

let saveQueue: Promise<void> = Promise.resolve()

function persist(): void {
  saveQueue = saveQueue.then(() => persistOnce()).catch(() => undefined)
}

async function persistOnce(): Promise<void> {
  const current = db.value
  const currentMeta = meta.value
  const path = vaultPath.value
  if (!current || !currentMeta || !path) return
  saving.value = true
  saveProgress.value = 0
  saveError.value = ''
  try {
    // 回收删掉的附件等孤立二进制（只清 binaries，不动历史）
    try {
      current.cleanup({ binaries: true })
    } catch {
      /* 清理失败不影响本次保存 */
    }
    const bytes = await saveVault(current)
    if (db.value !== current) return
    const saved = await writeVaultFile(path, bytes, currentMeta.sha256, (written) => {
      saveProgress.value = bytes.length ? written / bytes.length : 1
    })
    meta.value = saved.meta
    savedAt.value = Date.now()
    stale.value = false
    toast.ok(saved.backupPath ? '已保存 · 上一版在 ' + fileNameOf(saved.backupPath) : '已保存')
  } catch (err) {
    if (err instanceof VaultFileError && err.code === 'STALE') {
      stale.value = true
      return
    }
    saveError.value = describeVaultError(err)
    toast.err('保存失败：' + saveError.value)
  } finally {
    saving.value = false
  }
}

async function reloadFromDisk(): Promise<void> {
  stale.value = false
  busy.value = true
  busyLabel.value = '重新读取…'
  try {
    const file = await readVaultFile(vaultPath.value)
    db.value = await openVault(file.bytes, password.value, keyFileBytes)
    meta.value = file.meta
    refresh()
    toast.info('已按磁盘上的版本重新载入')
  } catch (err) {
    toast.err(describeVaultError(err))
  } finally {
    busy.value = false
  }
}

async function overwriteDisk(): Promise<void> {
  stale.value = false
  try {
    const fresh = await statVaultFile(vaultPath.value)
    meta.value = fresh
    await persistOnce()
  } catch (err) {
    toast.err(describeVaultError(err))
  }
}

/* ------------------------------------------------------------- 条目 / 分组编辑 */

function writeField(fields: Map<string, KdbxEntryField>, key: string, value: string, protect: boolean): void {
  if (!value) {
    fields.delete(key)
    return
  }
  fields.set(key, protect ? kdbxweb.ProtectedValue.fromString(value) : value)
}

async function applyDraft(draft: EntryDraft): Promise<void> {
  const current = db.value
  if (!current) return
  const group = groupObjects.value.get(draft.groupId) ?? current.getDefaultGroup()
  const existing = draft.uuid ? entryObjects.value.get(draft.uuid) : undefined

  let entry: KdbxEntry
  if (existing) {
    pushHistoryEntry(existing)
    entry = existing
  } else {
    entry = current.createEntry(group)
  }
  if (entry.parentGroup && entry.parentGroup.uuid.id !== group.uuid.id) current.move(entry, group)

  const fields = entry.fields
  fields.set('Title', draft.title)
  writeField(fields, 'UserName', draft.username, false)
  writeField(fields, 'Password', draft.password, true)
  writeField(fields, 'URL', draft.url.trim(), false)
  writeField(fields, 'Notes', draft.notes, false)
  writeField(fields, 'otp', draft.otp, true)

  for (const key of [...fields.keys()]) {
    if ((STANDARD_KEYS as readonly string[]).includes(key) || key.toLowerCase() === 'otp') continue
    fields.delete(key)
  }
  const reserved = ['title', 'username', 'password', 'url', 'notes', 'otp']
  for (const field of draft.custom) {
    const key = field.key.trim()
    const lower = key.toLowerCase()
    if (!key || !field.value || reserved.includes(lower)) continue
    fields.set(key, field.secret ? kdbxweb.ProtectedValue.fromString(field.value) : field.value)
  }

  entry.icon = draft.icon
  entry.times.expires = draft.expires
  if (draft.expires) {
    entry.times.expiryTime = new Date(draft.expiryTime > 0 ? draft.expiryTime : Date.now())
  }

  for (const name of draft.attachmentsRemove) entry.binaries.delete(name)
  for (const attachment of draft.attachmentsAdd) {
    const bytes = attachment.bytes
    const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer
    const binary = await current.createBinary(buffer)
    entry.binaries.set(attachment.name, binary)
  }

  entry.tags = draft.tags
  entry.times.update()
  refresh()
  const chain = groupAncestors(snapshot.value.groups, group.uuid.id)
  if (chain?.length) {
    const next = new Set(collapsed.value)
    for (const uuid of chain) next.delete(uuid)
    collapsed.value = next
  }
  if (!isSmartScope.value) selectedGroupId.value = group.uuid.id
  selectedEntryId.value = entry.uuid.id
  focusedPane.value = 'table'
  recordEntryUsage(entry.uuid.id)
  persist()
}

function openNewEntry(): void {
  if (!db.value) return
  newEntryGroupId.value =
    scopeRecycle.value || isSmartScope.value
      ? snapshot.value.rootUuid
      : selectedGroup.value?.uuid ??
        selectedEntry.value?.groupUuid ??
        sortedGroups.value[0]?.uuid ??
        snapshot.value.rootUuid
  editing.value = null
  dialog.value = 'entry'
}

function openEditEntry(uuid?: string): void {
  if (scopeRecycle.value) return
  const entry = uuid ? allEntries.value.find((item) => item.uuid === uuid) ?? null : selectedEntry.value
  if (!entry) return
  if (snapshot.value.recycle && collectEntries(snapshot.value.recycle).some((item) => item.uuid === entry.uuid)) return
  selectedEntryId.value = entry.uuid
  editing.value = entry
  newEntryGroupId.value = entry.groupUuid
  dialog.value = 'entry'
}

function saveDraft(draft: EntryDraft): void {
  dialog.value = null
  editing.value = null
  void applyDraft(draft)
}

function openNewGroup(): void {
  targetGroupId.value = selectedGroup.value?.uuid ?? snapshot.value.rootUuid
  promptValue.value = ''
  dialog.value = 'group-new'
}

function openRenameGroup(groupId?: string): void {
  const id = groupId ?? selectedGroup.value?.uuid
  const group = id ? findGroup(snapshot.value.groups, id) : null
  if (!group) return
  targetGroupId.value = group.uuid
  promptValue.value = group.name
  dialog.value = 'group-rename'
}

function submitGroupPrompt(name: string): void {
  const current = db.value
  if (!current) return
  if (dialog.value === 'group-new') {
    const parentId = targetGroupId.value || snapshot.value.rootUuid
    const parent = groupObjects.value.get(parentId) ?? current.getDefaultGroup()
    const created = current.createGroup(parent, name)
    const next = new Set(collapsed.value)
    next.delete(parent.uuid.id)
    collapsed.value = next
    selectedGroupId.value = created.uuid.id
    selectedEntryId.value = null
    focusedPane.value = 'tree'
  } else {
    const target = targetGroupId.value ? groupObjects.value.get(targetGroupId.value) : undefined
    if (!target) return
    target.name = name
    target.times.update()
    selectedGroupId.value = target.uuid.id
  }
  dialog.value = null
  refresh()
  persist()
}

function askConfirm(title: string, message: string, confirmLabel: string, action: () => void): void {
  confirmState.value = { title, message, confirmLabel, action }
  dialog.value = 'confirm'
}

function runConfirm(): void {
  const state = confirmState.value
  dialog.value = null
  confirmState.value = null
  state?.action()
}

function askDeleteEntry(entry: EntryView): void {
  if (scopeRecycle.value) {
    askDeletePermanent(entry)
    return
  }
  askConfirm('删除条目', '把「' + entry.title + '」移入回收站？', '移入回收站', () => {
    const current = db.value
    const target = entryObjects.value.get(entry.uuid)
    if (!current || !target) return
    moveToRecycleBin(current, target)
    selectedEntryId.value = null
    refresh()
    if (!selectedEntryId.value) selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
    persist()
    toast.info('已移入回收站')
  })
}

/* ------------------------------------------------------------- 回收站 */

/** 永久删除：临时关掉回收站再 remove（否则 remove 会又把它送回回收站）。 */
function purgeEntries(entries: KdbxEntry[], groups: KdbxGroup[]): void {
  const current = db.value
  if (!current) return
  const enabled = current.meta.recycleBinEnabled
  current.meta.recycleBinEnabled = false
  try {
    for (const entry of entries) current.remove(entry)
    for (const group of groups) current.remove(group)
  } finally {
    current.meta.recycleBinEnabled = enabled
  }
}

function askDeletePermanent(entry: EntryView): void {
  askConfirm('永久删除', '「' + entry.title + '」将被永久删除，无法恢复。', '永久删除', () => {
    const target = entryObjects.value.get(entry.uuid)
    if (!target) return
    purgeEntries([target], [])
    selectedEntryId.value = null
    refresh()
    if (!selectedEntryId.value) selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
    persist()
    toast.info('已永久删除')
  })
}

function restoreEntry(entry: EntryView): void {
  const current = db.value
  const target = entryObjects.value.get(entry.uuid)
  if (!current || !target) return
  const previous = target.previousParentGroup as unknown
  const parentId = typeof previous === 'string' ? previous : (previous as { id?: string } | undefined)?.id
  const dest = (parentId ? groupObjects.value.get(parentId) : undefined) ?? current.getDefaultGroup()
  current.move(target, dest)
  refresh()
  selectedGroupId.value = dest.uuid.id
  selectedEntryId.value = entry.uuid
  focusedPane.value = 'table'
  persist()
  toast.info('已恢复到「' + dest.name + '」')
}

function askEmptyRecycle(): void {
  const recycle = snapshot.value.recycle
  if (!recycle || recycle.total === 0) return
  askConfirm(
    '清空回收站',
    '回收站里的 ' + recycle.total + ' 个条目会被永久删除，无法恢复。',
    '清空',
    () => {
      const bin = groupObjects.value.get(recycle.uuid)
      if (!bin) return
      purgeEntries([...bin.entries], [...bin.groups])
      selectedEntryId.value = null
      refresh()
      persist()
      toast.info('回收站已清空')
    },
  )
}

/* ------------------------------------------------------------- 拖拽换组 */

function moveEntryToGroup(uuid: string, groupId: string): void {
  const current = db.value
  const entry = entryObjects.value.get(uuid)
  if (!current || !entry) return
  const recycleId = snapshot.value.recycle?.uuid
  if (groupId === recycleId) {
    if (entry.parentGroup?.uuid.id === recycleId) return
    moveToRecycleBin(current, entry)
    selectedEntryId.value = null
    refresh()
    persist()
    toast.info('已移入回收站')
    return
  }
  const group = groupObjects.value.get(groupId)
  if (!group || entry.parentGroup?.uuid.id === groupId) return
  current.move(entry, group)
  refresh()
  const chain = groupAncestors(snapshot.value.groups, groupId)
  if (chain?.length) {
    const next = new Set(collapsed.value)
    for (const node of chain) next.delete(node)
    collapsed.value = next
  }
  selectedGroupId.value = groupId
  selectedEntryId.value = uuid
  focusedPane.value = 'table'
  persist()
  toast.ok('已移动到「' + group.name + '」')
}

/* ------------------------------------------------------------- 历史 / 附件 */

function openHistory(entry: EntryView): void {
  const target = entryObjects.value.get(entry.uuid)
  if (!target) return
  historyEntry.value = entry
  historyItems.value = entryHistoryViews(target, entry.groupUuid, entry.groupPath)
  dialog.value = 'history'
}

function applyHistory(index: number): void {
  const entry = historyEntry.value
  const target = entry ? entryObjects.value.get(entry.uuid) : undefined
  if (!entry || !target) return
  if (!restoreHistoryEntry(target, index)) return
  dialog.value = null
  refresh()
  selectedEntryId.value = entry.uuid
  persist()
  toast.ok('已恢复历史版本')
}

async function exportAttachment(entry: EntryView, name: string): Promise<void> {
  const target = entryObjects.value.get(entry.uuid)
  const binary = target?.binaries.get(name) as { value?: unknown; getBinary?: () => Uint8Array } | undefined
  if (!target || !binary) {
    toast.err('找不到附件')
    return
  }
  const holder = (binary.value ?? binary) as { getBinary?: () => Uint8Array }
  const bytes = typeof holder.getBinary === 'function' ? holder.getBinary() : (holder as Uint8Array)
  try {
    const path = await dialogApi.saveFile({ title: '导出附件', fileName: name })
    if (!path) return
    await writeNewFile(path, bytes, { kind: 'any', overwrite: true })
    toast.ok('已导出 · ' + fileNameOf(path))
  } catch (err) {
    const code = err instanceof LauncherError ? err.code : ''
    if (code === 'INTERNAL' || code === 'NOT_FOUND') {
      toast.err('当前版本还不支持保存对话框，请更新 App')
      return
    }
    toast.err(describeVaultError(err))
  }
}

function askDeleteGroup(groupId?: string): void {
  const id = groupId ?? selectedGroup.value?.uuid
  const group = id ? findGroup(snapshot.value.groups, id) : null
  if (!group) return
  const current = db.value
  if (!current) return
  const toBin = current.meta.recycleBinEnabled !== false
  askConfirm(
    '删除分组',
    '删除分组「' + group.name + '」及其中的 ' + group.total + ' 个条目？' + (toBin ? '会移入回收站。' : '回收站已关闭，将直接删除。'),
    toBin ? '移入回收站' : '删除',
    () => {
      const target = groupObjects.value.get(group.uuid)
      if (!target || !db.value) return
      db.value.remove(target)
      if (selectedGroupId.value === group.uuid) {
        selectedGroupId.value = snapshot.value.rootUuid
        selectedEntryId.value = null
      }
      refresh()
      if (!selectedEntryId.value) selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
      persist()
      toast.info(toBin ? '分组已移入回收站' : '分组已删除')
    },
  )
}

/* ------------------------------------------------------------- 选择与导航 */

function toggleCollapse(uuid: string): void {
  const next = new Set(collapsed.value)
  if (next.has(uuid)) next.delete(uuid)
  else next.add(uuid)
  collapsed.value = next
}

function selectGroup(uuid: string): void {
  if (query.value.trim()) query.value = ''
  selectedGroupId.value = uuid
  selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
  focusedPane.value = 'tree'
  if (isNarrow.value) narrowPane.value = 'table'
}

function selectEntry(uuid: string): void {
  selectedEntryId.value = uuid
  focusedPane.value = 'table'
}

function sortBy(key: SortKey): void {
  if (sortKey.value === key) {
    sortDir.value = sortDir.value === 1 ? -1 : 1
    return
  }
  sortKey.value = key
  sortDir.value = key === 'usage' || key === 'updatedAt' ? -1 : 1
}

function removeQueryFilter(filterIndex: number): void {
  const tokens = tokenizeQuery(query.value.trim())
  let seen = 0
  const kept: string[] = []
  for (const token of tokens) {
    const colon = token.indexOf(':')
    const prefix = colon > 0 ? token.slice(0, colon).toLowerCase() : ''
    const value = colon > 0 ? token.slice(colon + 1) : ''
    if (colon > 0 && FILTER_PREFIXES.has(prefix) && value) {
      if (seen === filterIndex) {
        seen += 1
        continue
      }
      seen += 1
    }
    kept.push(/\s/.test(token) ? '"' + token.replace(/"/g, '\\"') + '"' : token)
  }
  query.value = kept.join(' ')
}

function currentTreeGroup(): GroupView | null {
  if (
    selectedGroupId.value === snapshot.value.rootUuid ||
    isSmartScope.value ||
    scopeRecycle.value
  ) {
    return null
  }
  return findGroup(sortedGroups.value, selectedGroupId.value)
}

function moveTree(delta: number): void {
  const list: GroupView[] = [snapshot.value.root, ...groupRows.value.map((row) => row.group)]
  if (!list.length) return
  const index = list.findIndex((group) => group.uuid === selectedGroupId.value)
  const nextIndex =
    index < 0 ? (delta > 0 ? 0 : list.length - 1) : Math.min(list.length - 1, Math.max(0, index + delta))
  const group = list[nextIndex]
  if (!group) return
  selectedGroupId.value = group.uuid
  selectedEntryId.value = tableEntries.value[0]?.uuid ?? null
  void nextTick(() => {
    document.querySelector<HTMLElement>('[data-group="' + group.uuid + '"]')?.scrollIntoView({ block: 'nearest' })
  })
}

function moveTable(delta: number): void {
  const list = tableEntries.value
  if (!list.length) return
  const index = list.findIndex((entry) => entry.uuid === selectedEntryId.value)
  const nextIndex =
    index < 0 ? (delta > 0 ? 0 : list.length - 1) : Math.min(list.length - 1, Math.max(0, index + delta))
  const entry = list[nextIndex]
  if (!entry) return
  selectedEntryId.value = entry.uuid
  void nextTick(() => {
    document.querySelector<HTMLElement>('[data-entry="' + entry.uuid + '"]')?.scrollIntoView({ block: 'nearest' })
  })
}

/** 树内 →：展开，已展开时进第一个子组 */
function treeRight(): void {
  const group = currentTreeGroup()
  if (!group) {
    const first = sortedGroups.value[0]
    if (first) selectGroup(first.uuid)
    return
  }
  if (!group.children.length) return
  if (collapsed.value.has(group.uuid)) {
    toggleCollapse(group.uuid)
    return
  }
  selectGroup(group.children[0].uuid)
}

/** 树内 ←：折叠，已折叠时回父组（顶层回「全部条目」） */
function treeLeft(): void {
  const group = currentTreeGroup()
  if (!group) return
  if (group.children.length && !collapsed.value.has(group.uuid)) {
    toggleCollapse(group.uuid)
    return
  }
  const parent = groupParent(snapshot.value.groups, group.uuid)
  selectGroup(parent?.uuid ?? snapshot.value.rootUuid)
}

/* ------------------------------------------------------------- 工具（报告 / 导出） */

const reportData = computed(() => buildReport(snapshot.value.entries, now.value))
const reportIssueCount = computed(
  () => reportData.value.weak.length + reportData.value.duplicates.length + reportData.value.expired.length,
)

const toolItems = computed<ToolItem[]>(() => [
  { id: 'report', label: '安全报告…', icon: 'shield-check', badge: reportIssueCount.value },
  { id: 'new-db', label: '新建密码库…', icon: 'plus', separator: true },
  { id: 'import-csv', label: '导入 CSV…', icon: 'upload' },
  { id: 'merge', label: '合并密码库…', icon: 'git-compare' },
  { id: 'export-csv', label: '导出 CSV…', icon: 'download', separator: true },
  { id: 'save-as', label: '另存为 KDBX…', icon: 'save' },
  { id: 'prefs', label: '偏好设置…', icon: 'settings', separator: true },
])

function vaultBaseName(): string {
  const name = fileNameOf(vaultPath.value)
  return name.replace(/\.kdbx$/i, '') || '密码库'
}

/** 保存对话框的统一降级：老壳没有 dialog.save 时提示升级，而不是假装失败。 */
async function chooseSavePath(title: string, fileName: string, extensions: string[]): Promise<string | null> {
  try {
    return await dialogApi.saveFile({ title, fileName, extensions })
  } catch (err) {
    const code = err instanceof LauncherError ? err.code : ''
    if (code === 'INTERNAL' || code === 'NOT_FOUND' || code === 'CAPABILITY_DENIED') {
      toast.err('当前版本还不支持保存对话框，请更新 App')
      return null
    }
    toast.err(describeVaultError(err))
    return null
  }
}

async function exportCsv(): Promise<void> {
  if (!db.value) return
  const path = await chooseSavePath('导出 CSV', vaultBaseName() + '-导出.csv', ['csv'])
  if (!path) return
  try {
    const text = entriesToCsv(snapshot.value.entries)
    const bytes = new TextEncoder().encode(text)
    await writeNewFile(path, bytes, { kind: 'any', overwrite: true })
    toast.ok('已导出 ' + snapshot.value.entries.length + ' 条 · ' + fileNameOf(path))
  } catch (err) {
    toast.err(describeVaultError(err))
  }
}

async function saveAsKdbx(): Promise<void> {
  const current = db.value
  if (!current) return
  const path = await chooseSavePath('另存为 KDBX', vaultBaseName() + '.kdbx', ['kdbx'])
  if (!path) return
  busy.value = true
  busyLabel.value = '导出密码库…'
  try {
    const bytes = await saveVault(current)
    await writeNewFile(path, bytes, { kind: 'kdbx', overwrite: true })
    toast.ok('已另存为 · ' + fileNameOf(path))
  } catch (err) {
    toast.err(describeVaultError(err))
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

function onToolPick(id: string): void {
  if (id === 'report') {
    if (db.value) dialog.value = 'report'
    return
  }
  if (id === 'prefs') {
    dialog.value = 'prefs'
    return
  }
  if (id === 'export-csv') {
    void exportCsv()
    return
  }
  if (id === 'save-as') {
    void saveAsKdbx()
    return
  }
  if (id === 'new-db') {
    dialog.value = 'new-db'
    return
  }
  if (id === 'import-csv') {
    if (db.value) dialog.value = 'import-csv'
    return
  }
  if (id === 'merge') {
    if (db.value) dialog.value = 'merge'
  }
}

async function createDatabase(payload: {
  path: string
  name: string
  password: string
  keyFile: Uint8Array | null
  keyFilePath: string
  kdf: 'argon2' | 'aes'
}): Promise<void> {
  busy.value = true
  busyLabel.value = '创建密码库…'
  try {
    const created = await createVault({ name: payload.name, password: payload.password, keyFile: payload.keyFile, kdf: payload.kdf })
    const bytes = await saveVault(created)
    await writeNewFile(payload.path, bytes, { kind: 'kdbx', overwrite: true })
    const written = await statVaultFile(payload.path)
    db.value = created
    password.value = payload.password
    keyFileBytes = payload.keyFile
    keyFilePath.value = payload.keyFilePath
    meta.value = written
    vaultPath.value = payload.path
    await saveVaultPath(payload.path)
    await saveKeyFilePath(payload.keyFilePath)
    refresh()
    await loadVaultState(snapshot.value.rootUuid)
    selectedGroupId.value = snapshot.value.rootUuid
    selectedEntryId.value = null
    phase.value = 'unlocked'
    dialog.value = null
    savedAt.value = 0
    saveError.value = ''
    stale.value = false
    touchIdle()
    toast.ok('已创建密码库 · ' + fileNameOf(payload.path))
  } catch (err) {
    toast.err('创建失败：' + describeVaultError(err))
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

function createGroupByPath(current: Kdbx, base: KdbxGroup, path: string): KdbxGroup {
  let parent = base
  for (const part of path.split('/').map((item) => item.trim()).filter(Boolean)) {
    parent = parent.groups.find((group) => group.name === part) ?? current.createGroup(parent, part)
  }
  return parent
}

function importCsvDrafts(payload: { drafts: CsvDraft[]; targetGroupId: string; keepGroups: boolean }): void {
  const current = db.value
  if (!current) return
  const root = current.getDefaultGroup()
  const base = groupObjects.value.get(payload.targetGroupId) ?? root
  let count = 0
  for (const draft of payload.drafts) {
    const group = payload.keepGroups && draft.groupPath ? createGroupByPath(current, base, draft.groupPath) : base
    const entry = current.createEntry(group)
    entry.fields.set('Title', draft.title)
    if (draft.username) entry.fields.set('UserName', draft.username)
    if (draft.password) entry.fields.set('Password', kdbxweb.ProtectedValue.fromString(draft.password))
    if (draft.url) entry.fields.set('URL', draft.url)
    if (draft.notes) entry.fields.set('Notes', draft.notes)
    if (draft.otp) entry.fields.set('otp', kdbxweb.ProtectedValue.fromString(draft.otp))
    if (draft.tags.length) entry.tags = draft.tags
    count += 1
  }
  dialog.value = null
  refresh()
  persist()
  toast.ok('已导入 ' + count + ' 条')
}

function mergeVaults(payload: { source: Kdbx; name: string; filePath: string }): void {
  const current = db.value
  if (!current) return
  busy.value = true
  busyLabel.value = '合并中…'
  try {
    const sameRoot = current.getDefaultGroup().uuid.id === payload.source.getDefaultGroup().uuid.id
    let imported = 0
    if (sameRoot) {
      current.merge(payload.source)
    } else {
      const dest = current.createGroup(current.getDefaultGroup(), '导入 · ' + payload.name.replace(/\.kdbx$/i, ''))
      const copyGroup = (src: KdbxGroup, target: KdbxGroup): void => {
        for (const entry of src.entries) {
          current.importEntry(entry, target, payload.source)
          imported += 1
        }
        for (const child of src.groups) copyGroup(child, current.createGroup(target, child.name || '未命名分组'))
      }
      copyGroup(payload.source.getDefaultGroup(), dest)
    }
    dialog.value = null
    refresh()
    persist()
    toast.ok(sameRoot ? '已合并密码库' : '已导入 ' + imported + ' 条到新分组')
  } catch (err) {
    toast.err('合并失败：' + describeVaultError(err))
  } finally {
    busy.value = false
    busyLabel.value = ''
  }
}

function jumpToEntry(uuid: string): void {
  const entry = allEntries.value.find((item) => item.uuid === uuid)
  if (!entry) return
  dialog.value = null
  const recycle = snapshot.value.recycle
  const inBin = recycle ? collectEntries(recycle).some((item) => item.uuid === uuid) : false
  if (!inBin) {
    const chain = groupAncestors(snapshot.value.groups, entry.groupUuid)
    if (chain?.length) {
      const next = new Set(collapsed.value)
      for (const node of chain) next.delete(node)
      collapsed.value = next
    }
  }
  selectedGroupId.value = inBin ? recycle!.uuid : entry.groupUuid
  selectedEntryId.value = uuid
  focusedPane.value = 'table'
}

/* ------------------------------------------------------------- 复制与剪贴板 */

let clipboardTimer = 0
let clipboardToken = 0

async function writeClipboard(text: string): Promise<boolean> {
  if (host.isLauncher()) {
    try {
      await clipboard.writeText(text)
      return true
    } catch {
      /* 落到浏览器剪贴板 */
    }
  }
  return copyText(text)
}

function armClipboardClear(value: string): void {
  window.clearTimeout(clipboardTimer)
  const seconds = prefs.value.clipboardClearSeconds
  if (!seconds || seconds <= 0) return
  const token = ++clipboardToken
  clipboardTimer = window.setTimeout(() => {
    if (token !== clipboardToken) return
    void (async () => {
      try {
        const current = await clipboard.readText()
        if (current === value) await clipboard.writeText('')
      } catch {
        /* 读不到就不动剪贴板，避免清掉别的内容 */
      }
    })()
  }, seconds * 1000)
}

function isInRecycle(uuid: string): boolean {
  const recycle = snapshot.value.recycle
  return recycle ? collectEntries(recycle).some((item) => item.uuid === uuid) : false
}

function recordEntryUsage(entryUuid: string): void {
  const rootUuid = snapshot.value.rootUuid
  if (!rootUuid || !entryUuid || isInRecycle(entryUuid)) return
  const next = bumpEntryUsage(vaultUsage.value, entryUuid, Date.now())
  vaultUsage.value = next
  void saveVaultUsage(rootUuid, next)
}

async function copyValue(value: string, label: string, secret: boolean): Promise<boolean> {
  if (!value) return false
  const ok = await writeClipboard(value)
  if (!ok) {
    toast.err('复制失败')
    return false
  }
  if (secret) armClipboardClear(value)
  const seconds = prefs.value.clipboardClearSeconds
  toast.ok(secret && seconds > 0 ? '已复制' + label + ' · ' + seconds + ' 秒后清空剪贴板' : '已复制' + label)
  return true
}

async function copyEntryValue(entry: EntryView, value: string, label: string, secret: boolean): Promise<void> {
  const ok = await copyValue(value, label, secret)
  if (ok) recordEntryUsage(entry.uuid)
}

function copySelectedPassword(): void {
  const entry = selectedEntry.value
  if (!entry) return
  if (!entry.password) {
    toast.info('这个条目没有密码')
    return
  }
  void copyEntryValue(entry, entry.password, '密码', true)
}

function copySelectedUsername(): void {
  const entry = selectedEntry.value
  if (!entry) return
  if (!entry.username) {
    toast.info('这个条目没有用户名')
    return
  }
  void copyEntryValue(entry, entry.username, '用户名', false)
}

function openUrl(raw: string): boolean {
  const text = raw.trim()
  if (!text) return false
  const url = /^[a-z][a-z0-9+.-]*:/i.test(text) ? text : 'https://' + text
  if (!/^https?:/i.test(url)) {
    toast.err('只支持打开 http(s) 网址')
    return false
  }
  shell.openUrl(url).catch(() => toast.err('打不开这个网址'))
  return true
}

function openSelectedUrl(raw: string): void {
  if (openUrl(raw) && selectedEntry.value) {
    recordEntryUsage(selectedEntry.value.uuid)
  }
}

async function pickVaultPath(): Promise<void> {
  if (busy.value) return
  try {
    const chosen = await dialogApi.pickFile({ title: '选择密码库文件' })
    if (!chosen) return
    vaultPath.value = chosen
    unlockError.value = ''
  } catch (err) {
    const code = err instanceof LauncherError ? err.code : ''
    if (code === 'CAPABILITY_DENIED' || code === 'NOT_FOUND') {
      toast.err('当前版本还不支持系统选择框，请直接粘贴路径')
      return
    }
    toast.err(describeVaultError(err))
  }
}

async function pickKeyFile(): Promise<void> {
  try {
    const chosen = await dialogApi.pickFile({ title: '选择密钥文件' })
    if (!chosen) return
    keyFilePath.value = chosen
    await saveKeyFilePath(chosen)
  } catch (err) {
    const code = err instanceof LauncherError ? err.code : ''
    if (code === 'CAPABILITY_DENIED' || code === 'NOT_FOUND') {
      toast.err('当前版本还不支持系统选择框，请直接粘贴路径')
      return
    }
    toast.err(describeVaultError(err))
  }
}

function clearKeyFile(): void {
  keyFilePath.value = ''
  void saveKeyFilePath('')
}

function revealInFinder(path: string): void {
  if (!path) return
  shell.reveal(path).catch(() => toast.err('打不开所在位置'))
}

/* ------------------------------------------------------------- TOTP */

let totpRequest = 0

async function refreshTotp(): Promise<void> {
  const entry = selectedEntry.value
  const at = now.value
  if (!entry?.otp) {
    totpView.value = null
    return
  }
  const params = parseOtp(entry.otp)
  if (!params) {
    totpView.value = null
    return
  }
  const request = ++totpRequest
  try {
    const code = await totpCode(params, at)
    if (request !== totpRequest) return
    totpView.value = { code, secondsLeft: totpSecondsLeft(params, at), period: params.period }
  } catch {
    if (request === totpRequest) totpView.value = null
  }
}

watch([selectedEntry, now], () => void refreshTotp(), { immediate: true })

watch(filtered, (list) => {
  if (!query.value.trim()) return
  if (selectedEntryId.value && list.some((entry) => entry.uuid === selectedEntryId.value)) return
  selectedEntryId.value = list[0]?.uuid ?? null
})

/* ------------------------------------------------------------- 偏好 */

async function savePrefsAndClose(next: Prefs): Promise<void> {
  prefs.value = await savePrefs(next)
  dialog.value = null
  armIdleTimer()
  toast.ok('偏好已保存')
}

function updateGeneratorPrefs(next: GeneratorPrefs): void {
  generatorPrefs.value = next
  void saveGeneratorPrefs(next)
}

/* ------------------------------------------------------------- 键盘 */

function onKeydown(event: KeyboardEvent): void {
  if (matchKey(event, 'Mod+Shift+g')) {
    event.preventDefault()
    if (!dialog.value) dialog.value = 'generator'
    return
  }
  if (phase.value !== 'unlocked') return
  const typing = isTypingTarget(event.target)

  if (matchKey(event, 'Mod+Shift+n')) {
    event.preventDefault()
    openNewGroup()
    return
  }
  if (matchKey(event, 'Mod+n')) {
    event.preventDefault()
    openNewEntry()
    return
  }
  if (matchKey(event, 'Mod+e')) {
    event.preventDefault()
    openEditEntry()
    return
  }
  if (matchKey(event, 'Mod+l')) {
    event.preventDefault()
    lock()
    return
  }
  if (matchKey(event, 'Mod+f')) {
    event.preventDefault()
    void nextTick(() => {
      searchEl.value?.focus()
      searchEl.value?.select()
    })
    return
  }
  if (typing) return
  if (dialog.value) return
  if (matchKey(event, 'Mod+c')) {
    event.preventDefault()
    copySelectedPassword()
    return
  }
  if (matchKey(event, 'Mod+u')) {
    event.preventDefault()
    copySelectedUsername()
    return
  }
  if (matchKey(event, 'Mod+Backspace') && selectedEntry.value) {
    event.preventDefault()
    askDeleteEntry(selectedEntry.value)
    return
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    const delta = event.key === 'ArrowDown' ? 1 : -1
    if (focusedPane.value === 'tree') moveTree(delta)
    else moveTable(delta)
    return
  }
  if (focusedPane.value === 'tree' && event.key === 'ArrowRight') {
    event.preventDefault()
    treeRight()
    return
  }
  if (focusedPane.value === 'tree' && event.key === 'ArrowLeft') {
    event.preventDefault()
    treeLeft()
    return
  }
  if (event.key === 'Enter') {
    event.preventDefault()
    copySelectedPassword()
    return
  }
  if (event.key === 'Escape' && query.value) {
    event.preventDefault()
    query.value = ''
  }
}

/* ------------------------------------------------------------- 生命周期 */

const TRIGGERS = ['密码库', '密码', 'keepass', 'kdbx', 'vault', 'password', '口令']

let mediaQuery: MediaQueryList | null = null
let mediaListener: (() => void) | null = null
let disposeVisibility: (() => void) | null = null

function onAnyActivity(): void {
  // 免密窗口从解锁起计，操作不再顺延；保留占位以免改动监听结构
}

function onDocumentVisibilityChange(): void {
  if (document.visibilityState === 'visible') {
    now.value = Date.now()
    checkIdleLock()
  }
}

function onWindowFocus(): void {
  now.value = Date.now()
  checkIdleLock()
}

function handleViewVisibility(visible: boolean): void {
  viewVisible = visible
  if (!visible) return
  now.value = Date.now()
  const lockedNow = checkIdleLock()
  if (lockedNow || autoLockedWhileHidden) {
    autoLockedWhileHidden = false
    toast.info('免密时间已到，已自动锁定')
    void nextTick(() => unlockScreenRef.value?.focusPassword())
    return
  }
  if (phase.value === 'unlocked') {
    // 唤出窗口不算操作：免密倒计时从上次操作起连续计算（前台 + 后台总时长）
    armIdleTimer()
  } else {
    void nextTick(() => unlockScreenRef.value?.focusPassword())
  }
}

function looksLikeTrigger(text: string): boolean {
  return TRIGGERS.includes(text.trim().toLowerCase())
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('keydown', onAnyActivity, true)
  window.addEventListener('pointerdown', onAnyActivity, true)
  window.addEventListener('focus', onWindowFocus)
  document.addEventListener('visibilitychange', onDocumentVisibilityChange)
  disposeVisibility = onViewVisibility(handleViewVisibility)
  // <700：三栏放不下，树与表共用左栏（工具栏切换）
  mediaQuery = window.matchMedia('(min-width: 700px)')
  mediaListener = () => {
    const narrow = !mediaQuery!.matches
    if (narrow && !isNarrow.value) narrowPane.value = 'table'
    isNarrow.value = narrow
  }
  mediaListener()
  mediaQuery.addEventListener('change', mediaListener)
  clock = window.setInterval(() => {
    now.value = Date.now()
    checkIdleLock()
  }, 1000)

  prefs.value = await loadPrefs()
  generatorPrefs.value = await loadGeneratorPrefs()
  vaultPath.value = await loadVaultPath()
  keyFilePath.value = await loadKeyFilePath()
  try {
    const seed = (await hostUi.getSearchContent()).trim()
    if (seed && !looksLikeTrigger(seed)) pendingQuery.value = seed
  } catch {
    /* 非宿主环境没有搜索框 */
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('keydown', onAnyActivity, true)
  window.removeEventListener('pointerdown', onAnyActivity, true)
  window.removeEventListener('focus', onWindowFocus)
  document.removeEventListener('visibilitychange', onDocumentVisibilityChange)
  disposeVisibility?.()
  disposeVisibility = null
  if (mediaQuery && mediaListener) mediaQuery.removeEventListener('change', mediaListener)
  window.clearInterval(clock)
  window.clearTimeout(idleTimer)
  window.clearTimeout(clipboardTimer)
  clipboardToken += 1
})
</script>

<template>
  <AppShell>
    <PageHeader>
      <button
        v-if="phase === 'unlocked' && isNarrow"
        type="button"
        class="kdbx-icon-btn"
        :class="narrowPane === 'tree' ? 'is-active' : ''"
        :title="narrowPane === 'tree' ? '切换到条目列表' : '切换到分组列表'"
        @click="narrowPane = narrowPane === 'tree' ? 'table' : 'tree'"
      >
        <UiIcon :name="narrowPane === 'tree' ? 'list' : 'folder'" :size="14" />
      </button>

      <span class="grid h-7 w-7 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-accentink">
        <UiIcon name="key" :size="15" />
      </span>
      <span class="text-body font-semibold whitespace-nowrap">密码库</span>
      <span v-if="phase === 'unlocked'" class="launcher-chip max-w-44 truncate">{{ fileNameOf(vaultPath) }}</span>
      <span v-else class="launcher-chip">KDBX 3.1 / 4.x</span>

      <template v-if="phase === 'unlocked'">
        <label class="kdbx-search mx-auto">
          <UiIcon name="search" :size="13" class="shrink-0 text-faint" />
          <input
            ref="searchEl"
            v-model="query"
            class="kdbx-search-input"
            placeholder="搜索条目、用户名或网址 (⌘F)"
            spellcheck="false"
            title="语法：title: user: url: tag: group: notes: field: re:，引号支持空格"
          />
          <button
            v-if="query"
            type="button"
            class="kdbx-icon-btn kdbx-icon-btn-sm"
            title="清除搜索"
            aria-label="清除搜索"
            @click="query = ''"
          >
            <UiIcon name="x" :size="11" />
          </button>
        </label>

        <div class="flex shrink-0 items-center gap-1.5">
          <button type="button" class="launcher-btn primary" title="新建条目 (⌘N)" @click="openNewEntry">
            <UiIcon name="plus" :size="13" />
            <span>新建条目</span>
          </button>
          <button
            type="button"
            class="kdbx-icon-btn"
            title="随机密码生成器 (⌘⇧G)"
            aria-label="随机密码生成器"
            @click="dialog = 'generator'"
          >
            <UiIcon name="wand" :size="14" />
          </button>
          <ToolsMenu label="工具" :items="toolItems" @pick="onToolPick" />
          <button
            type="button"
            class="kdbx-icon-btn"
            :title="detailOpen ? '收起详情' : '展开详情'"
            :aria-label="detailOpen ? '收起详情' : '展开详情'"
            @click="detailOpen = !detailOpen"
          >
            <UiIcon :name="detailOpen ? 'chevron-right' : 'chevron-left'" :size="14" />
          </button>
          <button type="button" class="kdbx-icon-btn" title="锁定密码库 (⌘L)" aria-label="锁定密码库" @click="lock()">
            <UiIcon name="lock" :size="14" />
          </button>
        </div>
      </template>

      <div v-else class="ml-auto flex items-center gap-2">
        <button
          type="button"
          class="launcher-btn ghost"
          title="随机密码生成器 (⌘⇧G)"
          @click="dialog = 'generator'"
        >
          <UiIcon name="wand" :size="13" />
          <span class="hidden min-[700px]:inline">密码生成器</span>
        </button>
        <button type="button" class="launcher-btn" @click="dialog = 'new-db'">
          <UiIcon name="plus" :size="13" />
          <span>新建密码库</span>
        </button>
      </div>
    </PageHeader>

    <div v-if="!inLauncher" class="shrink-0 border-b border-line bg-panel2 px-3 py-1 text-caption text-muted">
      浏览器预览：密码库文件的读写要经启动台的 script 命令，请在启动台里打开这个插件
    </div>

    <UnlockScreen
      v-if="phase === 'locked'"
      ref="unlockScreenRef"
      :path="vaultPath"
      :key-file-path="keyFilePath"
      :error="unlockError"
      :busy="busy"
      :phase="busyLabel"
      @unlock="unlock"
      @reveal="revealInFinder"
      @pick="pickVaultPath"
      @pick-key="pickKeyFile"
      @clear-key="clearKeyFile"
      @new-db="dialog = 'new-db'"
      @open-generator="dialog = 'generator'"
    />

    <div v-else class="kdbx-workspace flex min-h-0 flex-1">
      <GroupTree
        v-if="!isNarrow || narrowPane === 'tree'"
        :groups="sortedGroups"
        :group-colors="groupColors"
        :recycle="snapshot.recycle"
        :collapsed="collapsed"
        :selected-id="selectedGroupId"
        :root-uuid="snapshot.rootUuid"
        :root-total="entryCount"
        :totp-count="totpEntries.length"
        :expired-count="expiredEntries.length"
        :query-active="!!query.trim()"
        :class="isNarrow ? 'w-full' : ''"
        @select="selectGroup"
        @toggle="toggleCollapse"
        @drop-entry="moveEntryToGroup"
        @new-group="openNewGroup"
        @rename-group="openRenameGroup"
        @delete-group="askDeleteGroup"
      />

      <EntryTable
        v-if="!isNarrow || narrowPane === 'table'"
        :entries="tableEntries"
        :selected-id="selectedEntryId"
        :query-active="!!query.trim()"
        :filters="queryFilters"
        :scope-label="scopeLabel"
        :scope-group-tone="scopeGroupTone"
        :show-group-badge="!!query.trim() || isRootScope || isSmartScope"
        :root-uuid="snapshot.rootUuid"
        :group-colors="groupColors"
        :is-recycle="!!scopeRecycle"
        :sort-key="sortKey"
        :sort-dir="sortDir"
        :now="now"
        @select="selectEntry"
        @edit="openEditEntry"
        @sort="sortBy"
        @clear-query="query = ''"
        @remove-filter="removeQueryFilter"
        @new-entry="openNewEntry"
        @empty-recycle="askEmptyRecycle"
        @copy-user="copyEntryValue($event, $event.username, '用户名', false)"
        @copy-pass="copyEntryValue($event, $event.password, '密码', true)"
      />

      <DetailPane
        v-if="detailOpen"
        :entry="selectedEntry"
        :group="scopeGroup"
        :group-tone="selectedEntryGroupTone"
        :usage-count="selectedEntryUsageCount"
        :group-title="groupTitle"
        :is-root-group="isRootScope"
        :is-smart-scope="isSmartScope"
        :readonly-group="!!scopeRecycle"
        :is-recycle="!!scopeRecycle"
        :duplicate-count="selectedDuplicateCount"
        :totp="totpView"
        :now="now"
        @copy="(value, label, secret) => (selectedEntry ? copyEntryValue(selectedEntry, value, label, secret) : copyValue(value, label, secret))"
        @reveal="selectedEntry && recordEntryUsage(selectedEntry.uuid)"
        @edit="openEditEntry()"
        @remove="selectedEntry && askDeleteEntry(selectedEntry)"
        @restore="selectedEntry && restoreEntry(selectedEntry)"
        @remove-permanent="selectedEntry && askDeletePermanent(selectedEntry)"
        @open="openSelectedUrl"
        @new-entry="openNewEntry"
        @rename-group="openRenameGroup()"
        @delete-group="askDeleteGroup()"
        @history="selectedEntry && openHistory(selectedEntry)"
        @export-attachment="selectedEntry && exportAttachment(selectedEntry, $event)"
        @filter-tag="query = 'tag:' + $event"
      />
    </div>

    <PageFooter>
      <template v-if="phase === 'unlocked'">
        <span><span class="launcher-kbd">{{ modLabel }}N</span> 新建</span>
        <span><span class="launcher-kbd">Enter</span> 复制密码</span>
        <span class="hidden min-[760px]:inline"><span class="launcher-kbd">{{ modLabel }}⇧G</span> 随机密码</span>
        <span class="hidden min-[860px]:inline"><span class="launcher-kbd">{{ modLabel }}L</span> 锁定</span>
        <span class="ml-auto truncate tabular-nums" :class="saveError ? 'text-danger' : ''">{{ saveLabel }}</span>
        <div
          class="kdbx-lock-box"
          :class="lockTone === 'danger' ? 'is-danger' : lockTone === 'warn' ? 'is-warn' : ''"
        >
          <button
            type="button"
            class="kdbx-lock-main"
            :title="
              remainingLockSeconds !== null
                ? '解锁后 ' + Math.round(prefs.autoLockSeconds / 60) + ' 分钟内（含窗口收起的时间）再次打开都免密，点击调整时长'
                : '自动锁定已关闭，点击调整'
            "
            @click="dialog = 'prefs'"
          >
            <svg v-if="remainingLockSeconds !== null" width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
              <circle cx="7" cy="7" r="5" fill="none" stroke="var(--launcher-line-strong)" stroke-width="1.6" />
              <circle
                cx="7"
                cy="7"
                r="5"
                fill="none"
                class="kdbx-lock-ring-arc"
                :stroke="
                  lockTone === 'danger'
                    ? 'var(--launcher-danger)'
                    : lockTone === 'warn'
                      ? 'var(--launcher-warn)'
                      : 'var(--launcher-accent)'
                "
                stroke-width="1.6"
                stroke-linecap="round"
                :stroke-dasharray="LOCK_RING_CIRCUMFERENCE"
                :stroke-dashoffset="lockRingOffset"
                transform="rotate(-90 7 7)"
              />
            </svg>
            <UiIcon v-else name="unlock" :size="11" class="text-muted" />
            <span class="text-muted">{{ remainingLockSeconds !== null ? '免密' : '不自动锁' }}</span>
            <span
              v-if="remainingLockSeconds !== null"
              class="font-mono font-semibold tabular-nums"
              :class="lockTone === 'danger' ? 'text-danger' : lockTone === 'warn' ? 'text-warn' : 'text-fg'"
            >
              {{ lockCountdownText }}
            </span>
          </button>
          <button
            type="button"
            class="kdbx-lock-now"
            title="立即锁定密码库 (⌘L)"
            aria-label="立即锁定密码库"
            @click.stop="lock()"
          >
            <UiIcon name="lock" :size="11" />
          </button>
        </div>
      </template>
      <template v-else>
        <span><span class="launcher-kbd">Enter</span> 解锁</span>
        <span><span class="launcher-kbd">{{ modLabel }}⇧G</span> 随机密码</span>
        <span class="ml-auto">主密码只在本机内存里使用，不落盘</span>
      </template>
    </PageFooter>

    <Transition name="kdbx-drawer" :duration="{ enter: 220, leave: 140 }">
      <EntryDialog
        v-if="dialog === 'entry'"
        :entry="editing"
        :groups="groupChoices"
        :default-group-id="newEntryGroupId"
        :generator-prefs="generatorPrefs"
        @update:generator-prefs="updateGeneratorPrefs"
        @copy="copyValue"
        @save="saveDraft"
        @close="dialog = null"
      />
    </Transition>
    <PasswordGeneratorDialog
      v-if="dialog === 'generator'"
      :model-value="generatorPrefs"
      @update:model-value="updateGeneratorPrefs"
      @copy="copyValue($event, '随机密码', true)"
      @close="dialog = null"
    />
    <PromptDialog
      v-if="dialog === 'group-new'"
      title="新建分组"
      label="分组名称"
      placeholder="例如：工作 / 社交"
      confirm-label="创建"
      @confirm="submitGroupPrompt"
      @close="dialog = null"
    />
    <PromptDialog
      v-if="dialog === 'group-rename'"
      title="重命名分组"
      label="分组名称"
      :value="promptValue"
      confirm-label="保存"
      @confirm="submitGroupPrompt"
      @close="dialog = null"
    />
    <ConfirmDialog
      v-if="dialog === 'confirm' && confirmState"
      :title="confirmState.title"
      :message="confirmState.message"
      :confirm-label="confirmState.confirmLabel"
      @confirm="runConfirm"
      @close="dialog = null"
    />
    <PrefsDialog v-if="dialog === 'prefs'" :prefs="prefs" @save="savePrefsAndClose" @close="dialog = null" />

    <HistoryDialog
      v-if="dialog === 'history' && historyEntry"
      :entry="historyEntry"
      :items="historyItems"
      :now="now"
      @restore="applyHistory"
      @copy="copyValue"
      @close="dialog = null"
    />

    <ReportDialog
      v-if="dialog === 'report'"
      :report="reportData"
      :now="now"
      @select="jumpToEntry"
      @close="dialog = null"
    />

    <NewDatabaseDialog
      v-if="dialog === 'new-db'"
      :generator-prefs="generatorPrefs"
      @update:generator-prefs="updateGeneratorPrefs"
      @copy="copyValue"
      @create="createDatabase"
      @close="dialog = null"
    />

    <ImportCsvDialog
      v-if="dialog === 'import-csv'"
      :groups="groupChoices"
      :default-group-id="selectedGroupId && !isSmartScope ? selectedGroupId : snapshot.rootUuid"
      @apply="importCsvDrafts"
      @close="dialog = null"
    />

    <MergeDialog v-if="dialog === 'merge'" @merge="mergeVaults" @close="dialog = null" />

    <UiDialog v-if="stale" title="密码库已在别处修改" size="sm" @close="stale = false">
      <p class="text-ui leading-5 text-muted">
        打开之后，磁盘上的密码库被其它程序（或另一台设备同步）改过了。为了不覆盖那些改动，本次保存已经停下。
      </p>
      <template #footer>
        <button type="button" class="launcher-btn ghost" @click="stale = false">稍后再说</button>
        <button type="button" class="launcher-btn ml-auto" @click="overwriteDisk">仍然覆盖</button>
        <button type="button" class="launcher-btn primary" @click="reloadFromDisk">重新读取</button>
      </template>
    </UiDialog>
  </AppShell>
</template>
