<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import * as kdbxweb from 'kdbxweb'
import type { Kdbx, KdbxEntry, KdbxEntryField } from 'kdbxweb'
import AppShell from '@launcher/ui/AppShell.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { isTypingTarget, matchKey, modLabel } from '@launcher/ui/keys'
import { copyText } from '@launcher/ui/clipboard'
import { clipboard, dialog as dialogApi, host, hostUi, LauncherError, shell } from '@launcher/api'
import ConfirmDialog from './components/ConfirmDialog.vue'
import EntryDetail from './components/EntryDetail.vue'
import EntryDialog from './components/EntryDialog.vue'
import PrefsDialog from './components/PrefsDialog.vue'
import PromptDialog from './components/PromptDialog.vue'
import UnlockScreen from './components/UnlockScreen.vue'
import { describeVaultError, openVault, saveVault } from './core/kdbx'
import {
  buildSnapshot,
  emptySnapshot,
  fileNameOf,
  findGroup,
  formatRelative,
  groupOptions,
  searchEntries,
  STANDARD_KEYS,
  treeRows,
  type EntryDraft,
  type EntryView,
  type GroupView,
  type TreeRow,
} from './core/model'
import { DEFAULT_PREFS, loadPrefs, loadVaultPath, savePrefs, saveVaultPath, type Prefs } from './core/prefs'
import { parseOtp, totpCode, totpSecondsLeft } from './core/totp'
import { readVaultFile, statVaultFile, VaultFileError, writeVaultFile, type VaultFileMeta } from './core/vaultFile'

type DialogKind = 'entry' | 'group-new' | 'group-rename' | 'prefs' | 'confirm' | null

const toast = useToast()
const inLauncher = host.isLauncher()
const phase = ref<'locked' | 'unlocked'>('locked')
const busy = ref(false)
const busyLabel = ref('')
const unlockError = ref('')

const vaultPath = ref('')
const password = ref('')
const db = shallowRef<Kdbx | null>(null)
const meta = ref<VaultFileMeta | null>(null)
const snapshot = shallowRef(emptySnapshot())
const selected = ref<{ kind: 'entry' | 'group'; id: string } | null>(null)
const collapsed = ref<Set<string>>(new Set())
const query = ref('')
const pendingQuery = ref('')
const searchEl = ref<HTMLInputElement | null>(null)
const listEl = ref<HTMLElement | null>(null)

const saving = ref(false)
const saveProgress = ref(0)
const savedAt = ref(0)
const saveError = ref('')
const stale = ref(false)

const prefs = ref<Prefs>(DEFAULT_PREFS)
const now = ref(Date.now())
const totpView = ref<{ code: string; secondsLeft: number } | null>(null)

const dialog = ref<DialogKind>(null)
const editing = ref<EntryView | null>(null)
const newEntryGroupId = ref('')
const promptValue = ref('')
const confirmState = ref<{ title: string; message: string; confirmLabel: string; action: () => void } | null>(null)

/* ------------------------------------------------------------- 派生数据 */

const filtered = computed(() => (query.value.trim() ? searchEntries(snapshot.value.entries, query.value) : []))

const rows = computed<TreeRow[]>(() =>
  query.value.trim()
    ? filtered.value.map((entry) => ({ kind: 'entry' as const, entry, depth: 0 }))
    : treeRows(snapshot.value.groups, collapsed.value),
)

const entryObjects = computed(() => snapshot.value.entryObjects)
const groupObjects = computed(() => snapshot.value.groupObjects)

const selectedEntry = computed<EntryView | null>(() =>
  selected.value?.kind === 'entry'
    ? snapshot.value.entries.find((entry) => entry.uuid === selected.value?.id) ?? null
    : null,
)

const selectedGroup = computed<GroupView | null>(() =>
  selected.value?.kind === 'group' ? findGroup(snapshot.value.groups, selected.value.id) : null,
)

const groupChoices = computed(() => [
  { id: snapshot.value.rootUuid, label: '根组' },
  ...groupOptions(snapshot.value.groups),
])

const entryCount = computed(() => snapshot.value.entries.length)

const saveLabel = computed(() => {
  if (saving.value) return '保存中 ' + Math.round(saveProgress.value * 100) + '%'
  if (saveError.value) return '上次保存失败'
  if (savedAt.value) return '已保存 · ' + formatRelative(savedAt.value, now.value)
  return '未修改'
})

/* ------------------------------------------------------------- 解锁 / 锁定 */

async function unlock(path: string, master: string): Promise<void> {
  if (busy.value) return
  busy.value = true
  unlockError.value = ''
  try {
    busyLabel.value = '读取密码库…'
    const file = await readVaultFile(path)
    busyLabel.value = '解密中（约 1-2 秒）…'
    const opened = await openVault(file.bytes, master)
    db.value = opened
    password.value = master
    meta.value = file.meta
    vaultPath.value = file.meta.path || path
    await saveVaultPath(vaultPath.value)
    refresh()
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
  meta.value = null
  snapshot.value = emptySnapshot()
  selected.value = null
  totpView.value = null
  query.value = ''
  dialog.value = null
  editing.value = null
  stale.value = false
  saveError.value = ''
  savedAt.value = 0
  window.clearTimeout(idleTimer)
  window.clearTimeout(clipboardTimer)
  clipboardToken += 1
  phase.value = 'locked'
  if (reason) toast.info(reason)
}

let idleTimer = 0
let clock = 0

function touchIdle(): void {
  if (phase.value !== 'unlocked') return
  window.clearTimeout(idleTimer)
  const seconds = prefs.value.autoLockSeconds
  if (!seconds || seconds <= 0) return
  idleTimer = window.setTimeout(() => lock('闲置太久，已自动锁定'), seconds * 1000)
}

/* ------------------------------------------------------------- 快照刷新 */

function refresh(): void {
  if (!db.value) {
    snapshot.value = emptySnapshot()
    return
  }
  snapshot.value = buildSnapshot(db.value)
  const current = selected.value
  if (!current) return
  if (current.kind === 'entry' && !snapshot.value.entries.some((entry) => entry.uuid === current.id)) {
    selected.value = null
  }
  if (current.kind === 'group' && !findGroup(snapshot.value.groups, current.id)) {
    selected.value = null
  }
}

function selectFirst(): void {
  const entry = snapshot.value.entries[0]
  if (entry) {
    selected.value = { kind: 'entry', id: entry.uuid }
    return
  }
  const group = snapshot.value.groups[0]
  selected.value = group ? { kind: 'group', id: group.uuid } : null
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
    db.value = await openVault(file.bytes, password.value)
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

function applyDraft(draft: EntryDraft): void {
  const current = db.value
  if (!current) return
  const group = groupObjects.value.get(draft.groupId) ?? current.getDefaultGroup()
  const existing = draft.uuid ? entryObjects.value.get(draft.uuid) : undefined

  let entry: KdbxEntry
  if (existing) {
    existing.pushHistory()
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
    fields.set(key, field.value)
  }

  entry.tags = draft.tags
  entry.times.update()
  refresh()
  selected.value = { kind: 'entry', id: entry.uuid.id }
  persist()
}

function openNewEntry(): void {
  if (!db.value) return
  newEntryGroupId.value =
    selectedGroup.value?.uuid ??
    selectedEntry.value?.groupUuid ??
    snapshot.value.groups[0]?.uuid ??
    snapshot.value.rootUuid
  editing.value = null
  dialog.value = 'entry'
}

function openEditEntry(): void {
  const entry = selectedEntry.value
  if (!entry) return
  editing.value = entry
  newEntryGroupId.value = entry.groupUuid
  dialog.value = 'entry'
}

function saveDraft(draft: EntryDraft): void {
  dialog.value = null
  editing.value = null
  applyDraft(draft)
}

function openNewGroup(): void {
  promptValue.value = ''
  dialog.value = 'group-new'
}

function openRenameGroup(): void {
  const group = selectedGroup.value
  if (!group) return
  promptValue.value = group.name
  dialog.value = 'group-rename'
}

function submitGroupPrompt(name: string): void {
  const current = db.value
  if (!current) return
  if (dialog.value === 'group-new') {
    const parentId = selectedGroup.value?.uuid ?? snapshot.value.rootUuid
    const parent = groupObjects.value.get(parentId) ?? current.getDefaultGroup()
    const created = current.createGroup(parent, name)
    const next = new Set(collapsed.value)
    next.delete(parent.uuid.id)
    collapsed.value = next
    selected.value = { kind: 'group', id: created.uuid.id }
  } else {
    const target = selectedGroup.value ? groupObjects.value.get(selectedGroup.value.uuid) : undefined
    if (!target) return
    target.name = name
    target.times.update()
    selected.value = { kind: 'group', id: target.uuid.id }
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
  askConfirm('删除条目', '把「' + entry.title + '」移入回收站？', '移入回收站', () => {
    const current = db.value
    const target = entryObjects.value.get(entry.uuid)
    if (!current || !target) return
    current.remove(target)
    selected.value = null
    refresh()
    persist()
    toast.info('已移入回收站')
  })
}

function askDeleteGroup(): void {
  const group = selectedGroup.value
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
      selected.value = null
      refresh()
      persist()
      toast.info(toBin ? '分组已移入回收站' : '分组已删除')
    },
  )
}

/* ------------------------------------------------------------- 选择与导航 */

function rowKey(row: TreeRow): string {
  return row.kind === 'group' ? 'group:' + row.group.uuid : 'entry:' + row.entry.uuid
}

function isSelected(row: TreeRow): boolean {
  return selected.value?.kind === row.kind && selected.value.id === (row.kind === 'group' ? row.group.uuid : row.entry.uuid)
}

function toggleCollapse(uuid: string): void {
  const next = new Set(collapsed.value)
  if (next.has(uuid)) next.delete(uuid)
  else next.add(uuid)
  collapsed.value = next
}

function selectRow(row: TreeRow): void {
  if (row.kind === 'group') {
    selected.value = { kind: 'group', id: row.group.uuid }
    toggleCollapse(row.group.uuid)
    return
  }
  selected.value = { kind: 'entry', id: row.entry.uuid }
}

function moveSelection(delta: number): void {
  const list = rows.value
  if (!list.length) return
  const currentKey = selected.value ? selected.value.kind + ':' + selected.value.id : ''
  const index = list.findIndex((row) => rowKey(row) === currentKey)
  const nextIndex =
    index < 0 ? (delta > 0 ? 0 : list.length - 1) : Math.min(list.length - 1, Math.max(0, index + delta))
  const row = list[nextIndex]
  if (!row) return
  selected.value = { kind: row.kind, id: row.kind === 'group' ? row.group.uuid : row.entry.uuid }
  void nextTick(() => {
    const key = rowKey(row)
    const node = listEl.value?.querySelector<HTMLElement>('[data-row="' + key + '"]')
    node?.scrollIntoView({ block: 'nearest' })
  })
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

async function copyValue(value: string, label: string, secret: boolean): Promise<void> {
  if (!value) return
  const ok = await writeClipboard(value)
  if (!ok) {
    toast.err('复制失败')
    return
  }
  if (secret) armClipboardClear(value)
  const seconds = prefs.value.clipboardClearSeconds
  toast.ok(secret && seconds > 0 ? '已复制' + label + ' · ' + seconds + ' 秒后清空剪贴板' : '已复制' + label)
}

function copySelectedPassword(): void {
  const entry = selectedEntry.value
  if (!entry) return
  if (!entry.password) {
    toast.info('这个条目没有密码')
    return
  }
  void copyValue(entry.password, '密码', true)
}

function copySelectedUsername(): void {
  const entry = selectedEntry.value
  if (!entry) return
  if (!entry.username) {
    toast.info('这个条目没有用户名')
    return
  }
  void copyValue(entry.username, '用户名', false)
}

function openUrl(raw: string): void {
  const text = raw.trim()
  if (!text) return
  const url = /^[a-z][a-z0-9+.-]*:/i.test(text) ? text : 'https://' + text
  if (!/^https?:/i.test(url)) {
    toast.err('只支持打开 http(s) 网址')
    return
  }
  shell.openUrl(url).catch(() => toast.err('打不开这个网址'))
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
    totpView.value = { code, secondsLeft: totpSecondsLeft(params, at) }
  } catch {
    if (request === totpRequest) totpView.value = null
  }
}

watch([selectedEntry, now], () => void refreshTotp(), { immediate: true })

watch(filtered, (list) => {
  if (!query.value.trim()) return
  const current = selected.value
  if (current?.kind === 'entry' && list.some((entry) => entry.uuid === current.id)) return
  selected.value = list[0] ? { kind: 'entry', id: list[0].uuid } : null
})

/* ------------------------------------------------------------- 偏好 */

async function savePrefsAndClose(next: Prefs): Promise<void> {
  prefs.value = await savePrefs(next)
  dialog.value = null
  touchIdle()
  toast.ok('偏好已保存')
}

/* ------------------------------------------------------------- 键盘 */

function onKeydown(event: KeyboardEvent): void {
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
    void nextTick(() => searchEl.value?.focus())
    return
  }
  if (typing) return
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
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    moveSelection(event.key === 'ArrowDown' ? 1 : -1)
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

function looksLikeTrigger(text: string): boolean {
  return TRIGGERS.includes(text.trim().toLowerCase())
}

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('pointerdown', touchIdle, true)
  clock = window.setInterval(() => {
    now.value = Date.now()
  }, 1000)

  prefs.value = await loadPrefs()
  vaultPath.value = await loadVaultPath()
  try {
    const seed = (await hostUi.getSearchContent()).trim()
    if (seed && !looksLikeTrigger(seed)) pendingQuery.value = seed
  } catch {
    /* 非宿主环境没有搜索框 */
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('pointerdown', touchIdle, true)
  window.clearInterval(clock)
  window.clearTimeout(idleTimer)
  window.clearTimeout(clipboardTimer)
  clipboardToken += 1
})
</script>

<template>
  <AppShell>
    <PageHeader>
      <span class="grid h-7 w-7 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-accentink">
        <UiIcon name="key" :size="15" />
      </span>
      <span class="text-[13px] font-semibold">密码库</span>
      <span v-if="phase === 'unlocked'" class="launcher-chip max-w-[180px] truncate">{{ fileNameOf(vaultPath) }}</span>
      <span v-else class="launcher-chip">KDBX 3.1 / 4.x</span>
      <div class="ml-auto flex items-center gap-1.5">
        <template v-if="phase === 'unlocked'">
          <div class="relative">
            <UiIcon
              name="search"
              :size="13"
              class="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-faint"
            />
            <input
              ref="searchEl"
              v-model="query"
              class="launcher-input h-7 w-[180px] pl-7"
              placeholder="搜索条目"
              spellcheck="false"
            />
          </div>
          <span class="launcher-chip">{{ entryCount }} 条</span>
          <button class="launcher-btn ghost" title="偏好设置" @click="dialog = 'prefs'">
            <UiIcon name="sliders" :size="13" />
          </button>
          <button class="launcher-btn ghost" title="锁定（⌘L）" @click="lock()">
            <UiIcon name="lock" :size="13" />
          </button>
        </template>
      </div>
    </PageHeader>

    <div v-if="!inLauncher" class="shrink-0 border-b border-line bg-panel2 px-3 py-1 text-[11px] text-muted">
      浏览器预览：密码库文件的读写要经启动台的 script 命令，请在启动台里打开这个插件
    </div>

    <UnlockScreen
      v-if="phase === 'locked'"
      :path="vaultPath"
      :error="unlockError"
      :busy="busy"
      :phase="busyLabel"
      @unlock="unlock"
      @reveal="revealInFinder"
      @pick="pickVaultPath"
    />

    <div v-else class="flex min-h-0 flex-1">
      <aside class="flex w-[244px] shrink-0 flex-col border-r border-line max-[600px]:w-[200px]">
        <div class="flex items-center gap-0.5 border-b border-line px-1.5 py-1">
          <button class="launcher-btn ghost" title="新建条目（⌘N）" @click="openNewEntry">
            <UiIcon name="plus" :size="13" />
          </button>
          <button class="launcher-btn ghost" title="新建分组（⌘⇧N）" @click="openNewGroup">
            <UiIcon name="folder" :size="13" />
          </button>
          <button class="launcher-btn ghost" title="偏好设置" @click="dialog = 'prefs'">
            <UiIcon name="sliders" :size="13" />
          </button>
          <span class="ml-auto pr-1 text-[10.5px] text-faint">{{ entryCount }} 条</span>
        </div>

        <div ref="listEl" class="launcher-scroll min-h-0 flex-1 overflow-y-auto py-1">
          <EmptyState
            v-if="!rows.length"
            icon="key"
            :title="query ? '没有匹配的条目' : '密码库是空的'"
            :hint="query ? '换个关键词试试' : '按 ⌘N 新建第一条'"
          />
          <template v-for="row in rows" :key="rowKey(row)">
            <button
              v-if="row.kind === 'group'"
              :data-row="rowKey(row)"
              class="kdbx-row flex w-full items-center gap-1 py-1 pr-2 text-left"
              :class="isSelected(row) ? 'bg-active' : 'hover:bg-hover'"
              :style="{ paddingLeft: 8 + row.group.depth * 12 + 'px' }"
              @click="selectRow(row)"
            >
              <UiIcon
                :name="row.expanded ? 'chevron-down' : 'chevron-right'"
                :size="12"
                class="shrink-0 text-faint"
              />
              <UiIcon name="folder" :size="13" class="shrink-0 text-muted" />
              <span class="truncate text-[12px] font-medium">{{ row.group.name }}</span>
              <span class="ml-auto shrink-0 text-[10.5px] text-faint">{{ row.group.total }}</span>
            </button>
            <button
              v-else
              :data-row="rowKey(row)"
              class="kdbx-row flex w-full flex-col gap-0.5 py-1 pr-2 text-left"
              :class="isSelected(row) ? 'bg-active' : 'hover:bg-hover'"
              :style="{ paddingLeft: 8 + row.depth * 12 + 'px' }"
              @click="selectRow(row)"
            >
              <span class="truncate text-[12px]">{{ row.entry.title }}</span>
              <span class="truncate text-[10.5px] text-muted">
                {{ query ? row.entry.groupPath : row.entry.username || row.entry.url || '—' }}
              </span>
            </button>
          </template>
        </div>
      </aside>

      <section class="flex min-w-0 flex-1 flex-col">
        <EntryDetail
          v-if="selectedEntry"
          :entry="selectedEntry"
          :totp="totpView"
          :now="now"
          @copy="copyValue"
          @edit="openEditEntry"
          @remove="askDeleteEntry(selectedEntry)"
          @open="openUrl"
        />

        <div v-else-if="selectedGroup" class="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-6 text-center">
          <UiIcon name="folder" :size="24" class="text-faint" />
          <div class="text-[13px] font-medium">{{ selectedGroup.name }}</div>
          <div class="text-[11.5px] text-muted">{{ selectedGroup.path }}</div>
          <div class="text-[11px] text-faint">{{ selectedGroup.total }} 个条目</div>
          <div class="mt-1 flex items-center gap-1.5">
            <button class="launcher-btn primary" @click="openNewEntry">在此新建条目</button>
            <button class="launcher-btn" @click="openRenameGroup">重命名</button>
            <button class="launcher-btn ghost danger" @click="askDeleteGroup">删除</button>
          </div>
        </div>

        <EmptyState
          v-else
          icon="key"
          :title="entryCount ? '选择左侧的条目' : '还没有条目'"
          :hint="entryCount ? '↑↓ 移动，Enter 复制密码' : '按 ⌘N 新建第一条'"
        />
      </section>
    </div>

    <PageFooter>
      <template v-if="phase === 'unlocked'">
        <span><span class="launcher-kbd">{{ modLabel }}N</span> 新建</span>
        <span><span class="launcher-kbd">{{ modLabel }}E</span> 编辑</span>
        <span><span class="launcher-kbd">Enter</span> 复制密码</span>
        <span><span class="launcher-kbd">{{ modLabel }}L</span> 锁定</span>
        <span class="ml-auto" :class="saveError ? 'text-danger' : ''">{{ saveLabel }}</span>
      </template>
      <template v-else>
        <span><span class="launcher-kbd">Enter</span> 解锁</span>
        <span class="ml-auto">主密码只在本机内存里使用，不落盘</span>
      </template>
    </PageFooter>

    <EntryDialog
      v-if="dialog === 'entry'"
      :entry="editing"
      :groups="groupChoices"
      :default-group-id="newEntryGroupId"
      @save="saveDraft"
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

    <UiDialog v-if="stale" title="密码库已在别处修改" size="sm" @close="stale = false">
      <p class="text-[12px] leading-5 text-muted">
        打开之后，磁盘上的密码库被其它程序（或另一台设备同步）改过了。为了不覆盖那些改动，本次保存已经停下。
      </p>
      <template #footer>
        <button class="launcher-btn ghost" @click="stale = false">稍后再说</button>
        <button class="launcher-btn ml-auto" @click="overwriteDisk">仍然覆盖</button>
        <button class="launcher-btn primary" @click="reloadFromDisk">重新读取</button>
      </template>
    </UiDialog>
  </AppShell>
</template>
