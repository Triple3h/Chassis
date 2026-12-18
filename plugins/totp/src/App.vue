<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useVirtualList } from '@launcher/ui/virtual'
import { useToast } from '@launcher/ui/toast'
import { copyText, readClipboardText } from '@launcher/ui/clipboard'
import { hostUi } from '@launcher/api'
import { isMac, isMod } from '@launcher/ui/keys'
import { useTheme } from '@launcher/ui/theme'
import { accountInitial, accountTone } from './core/avatar'
import { hotp, TotpCache } from './core/totp'
import { isMigrationUri, isOtpAuthUri, parseAccountInput } from './core/otpauth'
import { warmupQr } from './core/qr'
import { decryptJson, encryptJson, type VaultBlob } from './core/vault'
import { clearVault, loadState, saveAccounts, saveSettings, saveVault } from './core/store'
import { byName, DEFAULT_SETTINGS, moveAccount, normalizeAccount, newId, shiftedSlot, type Account, type Settings } from './core/types'
import AccountDialog from './components/AccountDialog.vue'
import ExportDialog from './components/ExportDialog.vue'
import ImportDialog from './components/ImportDialog.vue'
import SettingsDialog, { type VaultDone } from './components/SettingsDialog.vue'

/** 虚拟滚动行高 = 卡片高 64px + 8px 间隙（严格落 4px 间距网格） */
const ROW = 72
const CARD_H = 64
/** 32px 倒计时环周长：r = 12.5 => 2πr ≈ 78.54，取 79，与 app.css `stroke-dasharray` 同值 */
const RING_DASH = 79

const modKey = (k: string) => (isMac ? `⌘${k}` : `Ctrl+${k}`)

const accounts = ref<Account[]>([])
const settings = ref<Settings>({ ...DEFAULT_SETTINGS })
const vault = ref<VaultBlob | null>(null)
const unlocked = ref(true)
const passphrase = ref('')
const showPassphrase = ref(false)
const unlockError = ref('')
const now = ref(Date.now())
const query = ref('')
const selected = ref(0)
/** 分组筛选：'' = 全部；分组名来自账户的 group 字段（标签页只在其非空时出现） */
const groupFilter = ref('')
/** 刚复制过的账户 id（1.4s 内该行打勾反馈） */
const copiedId = ref('')
const dialog = ref<'none' | 'import' | 'export' | 'account' | 'settings'>('none')
const editing = ref<Account | null>(null)
const exportInitialIds = ref<string[] | undefined>(undefined)
const seed = ref('')
const loading = ref(true)
const codeMap = shallowRef(new Map<string, string>())
const hotpCodes = shallowRef(new Map<string, string>())
const searchEl = ref<HTMLInputElement | null>(null)
const unlockEl = ref<HTMLInputElement | null>(null)
const listEl = ref<HTMLElement | null>(null)
/** 列表内部的定位容器（虚拟滚动的坐标原点，拖动时按它算落点行） */
const contentEl = ref<HTMLElement | null>(null)
const toast = useToast()
// 主题由宿主裁决（会话 URL 的 ?theme=），本页只跟随、不提供切换
useTheme()
const cache = new TotpCache()

let alive = true
let clearTimer = 0
let tickTimer = 0
let copiedTimer = 0

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  const group = groupFilter.value
  const list = accounts.value.filter((a) => {
    if (group && a.group !== group) return false
    if (!q) return true
    return [a.issuer, a.name, a.group, a.note].some((v) => v && v.toLowerCase().includes(q))
  })
  return settings.value.sortByName ? [...list].sort(byName) : list
})

const hasActiveFilter = computed(() => Boolean(query.value.trim() || groupFilter.value))

/** 分组标签（含各自账户数）—— 没有任何账户填过分组时整条标签栏不出现 */
const groups = computed(() => {
  const counts = new Map<string, number>()
  for (const a of accounts.value) {
    const name = (a.group || '').trim()
    if (name) counts.set(name, (counts.get(name) ?? 0) + 1)
  }
  return [...counts.entries()]
    .map(([name, count]) => ({ name, count }))
    .sort((x, y) => x.name.localeCompare(y.name, 'zh-Hans-CN'))
})

// 过滤条件变化后选中项可能越界（换分组 / 输入关键词），夹回合法区间并立刻刷新验证码
watch(filtered, (list) => {
  if (selected.value > list.length - 1) selected.value = Math.max(0, list.length - 1)
  if (unlocked.value) void refreshCodes()
})

// 当前选中的分组在编辑/删除后消失时自动退回「全部」
watch(groups, (list) => {
  if (groupFilter.value && !list.some((g) => g.name === groupFilter.value)) {
    groupFilter.value = ''
  }
})

const { startIndex, endIndex, totalHeight, scrollToIndex } = useVirtualList(listEl, {
  count: computed(() => filtered.value.length),
  rowHeight: ROW,
})

const visibleRows = computed(() => filtered.value.slice(startIndex.value, endIndex.value))

/* --------------------------------------------------------------- 验证码 */

function paramsOf(a: Account) {
  return { secret: a.secret, algorithm: a.algorithm, digits: a.digits, period: a.period }
}

async function refreshCodes() {
  if (!unlocked.value) return
  const next = new Map<string, string>()
  for (const a of filtered.value) {
    if (a.type === 'hotp') continue
    try {
      const res = await cache.code(a.id, paramsOf(a), now.value)
      next.set(a.id, res.code)
    } catch {
      // 单个损坏密钥不影响其余账户刷新
      next.set(a.id, '------')
    }
  }
  codeMap.value = next
}

async function ensureHotp(a: Account) {
  if (hotpCodes.value.has(a.id)) return
  try {
    const code = await hotp(paramsOf(a), a.counter)
    hotpCodes.value = new Map(hotpCodes.value).set(a.id, code)
  } catch {
    hotpCodes.value = new Map(hotpCodes.value).set(a.id, '------')
  }
}

function codeOf(a: Account): string {
  if (a.type === 'hotp') return hotpCodes.value.get(a.id) ?? '······'
  return codeMap.value.get(a.id) ?? '······'
}

function remainingSeconds(a: Account): number {
  const period = (a.period || 30) * 1000
  return Math.ceil((period - (now.value % period)) / 1000)
}

function progressOf(a: Account): number {
  const period = (a.period || 30) * 1000
  return (period - (now.value % period)) / period
}

function formatCode(code: string): string {
  return code.length === 8 ? `${code.slice(0, 4)} ${code.slice(4)}` : `${code.slice(0, 3)} ${code.slice(3)}`
}

function codeVisible(rowIndex: number): boolean {
  return !settings.value.hideCodes || selected.value === rowIndex
}

/** 拆分成前后两组，用于 22px 等宽双组排版（6 位 3+3，8 位 4+4） */
function codeParts(a: Account, rowIndex: number): [string, string] {
  if (!codeVisible(rowIndex)) {
    return a.digits === 8 ? ['••••', '••••'] : ['•••', '•••']
  }
  const code = codeOf(a)
  const split = code.length === 8 ? 4 : 3
  return [code.slice(0, split), code.slice(split)]
}

function displayCodeKey(a: Account, rowIndex: number): string {
  return codeVisible(rowIndex) ? codeOf(a) : `masked-${a.digits}`
}

function subtitleOf(a: Account): string {
  const parts = [a.name?.trim(), a.note?.trim()].filter(Boolean) as string[]
  if (!parts.length) return '未填写账号'
  if (parts.length === 2 && parts[0] === parts[1]) return parts[0]
  return parts.join(' · ')
}

/* ------------------------------------------------------------------ 外观 */

/** 临期提示：最后 10 秒转警示色，最后 5 秒转危险色并轻微呼吸 */
function urgency(a: Account): '' | 'is-warn' | 'is-danger' {
  if (a.type !== 'totp') return ''
  const left = remainingSeconds(a)
  if (left <= 5) return 'is-danger'
  if (left <= 10) return 'is-warn'
  return ''
}

function ringOffset(a: Account): string {
  return `${RING_DASH * (1 - progressOf(a))}px`
}

/** 刚跨过时间步的账户：这一帧要瞬时把环复位到满圈 */
const ringReset = ref<Set<string>>(new Set())
/** 各账户上次落笔的时间步序号（用来发现「刚跨了一步」） */
const ringStep = new Map<string, number>()

function markStepReset(): void {
  const resets = new Set<string>()
  for (const a of filtered.value) {
    if (a.type !== 'totp') continue
    const step = Math.floor(now.value / ((a.period || 30) * 1000))
    const prev = ringStep.get(a.id)
    ringStep.set(a.id, step)
    if (prev !== undefined && prev !== step) resets.add(a.id)
  }
  ringReset.value = resets
}

/* ------------------------------------------------------------------ 交互 */

function setGroup(name: string) {
  groupFilter.value = name
  selected.value = 0
  if (listEl.value) listEl.value.scrollTop = 0
}

function resetFilters() {
  query.value = ''
  groupFilter.value = ''
  selected.value = 0
}

function toggleSort() {
  if (!unlocked.value) return
  void updateSettings({ ...settings.value, sortByName: !settings.value.sortByName })
}

/**
 * 整行单击 = 选中 + 复制。
 * 双击的第二次 click 丢掉：`detail > 1` 只让第一次生效，否则 HOTP 行会被扣掉两个计数器。
 * 刚拖完的那一次 click 也丢掉（指针落回原行时浏览器仍会补一次 click，不丢就变成误复制）。
 */
function onRowClick(e: MouseEvent, index: number, a: Account) {
  if (performance.now() - dragEndedAt < 300) return
  selected.value = index
  if (e.detail > 1) return
  void copyAccount(a)
}

/* ── 拖动排序 ────────────────────────────────────────────────────── */

const drag = ref<{ id: string; from: number; to: number; active: boolean } | null>(null)
const settling = ref(false)
let dragOrigin = { x: 0, y: 0 }
const dragPoint = ref({ x: 0, y: 0 })
let grabOffset = 0
let dragRaf = 0
let settleTimer = 0
let dragEndedAt = 0

function startDrag(e: MouseEvent, index: number, a: Account) {
  if (e.button !== 0 || (e.target as HTMLElement).closest('button')) return
  stopDrag()
  const top = contentEl.value?.getBoundingClientRect().top ?? 0
  dragOrigin = { x: e.clientX, y: e.clientY }
  dragPoint.value = { x: e.clientX, y: e.clientY }
  grabOffset = e.clientY - (top + index * ROW)
  drag.value = { id: a.id, from: index, to: index, active: false }
  window.addEventListener('mousemove', onDragMove)
  window.addEventListener('mouseup', endDrag)
}

function onDragMove(e: MouseEvent) {
  const state = drag.value
  if (!state) return
  dragPoint.value = { x: e.clientX, y: e.clientY }
  if (!state.active) {
    if (Math.abs(e.clientX - dragOrigin.x) < 5 && Math.abs(e.clientY - dragOrigin.y) < 5) return
    state.active = true
    document.body.style.userSelect = 'none'
    dragRaf = requestAnimationFrame(dragAutoScroll)
  }
  updateDropTarget()
}

function slotY(index: number, a: Account): number {
  const state = drag.value
  if (!state?.active) return index * ROW
  if (a.id === state.id) {
    const top = contentEl.value?.getBoundingClientRect().top ?? 0
    return dragPoint.value.y - grabOffset - top
  }
  return shiftedSlot(index, state.from, state.to) * ROW
}

function rowTransform(index: number, a: Account): string {
  const lifted = drag.value?.active === true && drag.value.id === a.id
  return `translateY(${slotY(index, a)}px)${lifted ? ' scale(1.015)' : ''}`
}

function rowIndexAt(clientY: number): number {
  const el = contentEl.value
  if (!el) return -1
  const y = clientY - el.getBoundingClientRect().top
  return Math.max(0, Math.min(filtered.value.length - 1, Math.floor(y / ROW)))
}

function updateDropTarget() {
  const state = drag.value
  if (!state) return
  state.to = rowIndexAt(dragPoint.value.y)
}

function dragAutoScroll() {
  const state = drag.value
  const el = listEl.value
  if (!state?.active || !el) return
  const rect = el.getBoundingClientRect()
  const EDGE = 24
  const step = dragPoint.value.y < rect.top + EDGE ? -6 : dragPoint.value.y > rect.bottom - EDGE ? 6 : 0
  if (step) {
    const before = el.scrollTop
    el.scrollTop = before + step
    if (el.scrollTop !== before) updateDropTarget()
  }
  dragRaf = requestAnimationFrame(dragAutoScroll)
}

function endDrag() {
  const state = drag.value
  const moved = state?.active === true
  const fromId = state?.id ?? ''
  const toId = moved && state ? (filtered.value[state.to]?.id ?? '') : ''
  stopDrag()
  if (!moved || !toId || toId === fromId) return
  dragEndedAt = performance.now()
  void applyReorder(fromId, toId)
}

function stopDrag() {
  const wasActive = drag.value?.active === true
  drag.value = null
  document.body.style.userSelect = ''
  if (dragRaf) {
    cancelAnimationFrame(dragRaf)
    dragRaf = 0
  }
  window.removeEventListener('mousemove', onDragMove)
  window.removeEventListener('mouseup', endDrag)
  if (!wasActive) return
  settling.value = true
  clearTimeout(settleTimer)
  settleTimer = window.setTimeout(() => (settling.value = false), 260)
}

async function applyReorder(fromId: string, toId: string) {
  const base = settings.value.sortByName ? [...accounts.value].sort(byName) : accounts.value
  const next = moveAccount(base, fromId, toId)
  if (next === accounts.value) return
  const prevAccounts = accounts.value
  const prevSettings = settings.value
  const nextSettings = prevSettings.sortByName ? { ...prevSettings, sortByName: false } : prevSettings
  accounts.value = next
  settings.value = nextSettings
  try {
    await persist(next)
    if (nextSettings !== prevSettings) await saveSettings(nextSettings)
  } catch (err) {
    accounts.value = prevAccounts
    settings.value = prevSettings
    toast.err(`排序保存失败：${errorText(err)}`)
    return
  }
  const at = filtered.value.findIndex((a) => a.id === fromId)
  if (at >= 0) selected.value = at
}

function togglePrivacy() {
  if (!unlocked.value) return
  void updateSettings({ ...settings.value, hideCodes: !settings.value.hideCodes })
}

async function copyAccount(a: Account) {
  const code = codeOf(a)
  if (code.includes('·') || code.includes('-')) return
  const ok = await copyText(code)
  if (!ok) {
    toast.err('复制失败，请手动输入')
    return
  }
  toast.ok(a.type === 'hotp' ? `已复制 ${code}（计数器 +1）` : `已复制 ${formatCode(code)}`)
  flashCopied(a.id)
  if (a.type === 'hotp') {
    const nextCounter = a.counter + 1
    try {
      await persist(accounts.value.map((x) => (x.id === a.id ? { ...x, counter: nextCounter } : x)))
    } catch (err) {
      toast.err(`计数器保存失败：${errorText(err)}`)
    }
    const nextHotp = new Map(hotpCodes.value)
    nextHotp.delete(a.id)
    hotpCodes.value = nextHotp
    await ensureHotp({ ...a, counter: nextCounter })
  }
  scheduleClear(code)
}

/** 复制后按设置延时清空剪贴板（仅在剪贴板里还是这段验证码时才清） */
function scheduleClear(code: string) {
  clearTimeout(clearTimer)
  const seconds = settings.value.clearClipboardAfter
  if (!seconds) return
  clearTimer = window.setTimeout(async () => {
    const current = await readClipboardText()
    if (current === code) await copyText('')
  }, seconds * 1000)
}

/** 复制成功的行内回执：按钮换成对勾、卡片描边泛绿，1.4 秒后复原 */
function flashCopied(id: string) {
  clearTimeout(copiedTimer)
  copiedId.value = id
  copiedTimer = window.setTimeout(() => (copiedId.value = ''), 1400)
}

/* ------------------------------------------------------------------ 存储 */

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}

/** 落库成功后才更新内存 —— 写失败时界面不该展示一个并未保存的状态。 */
async function persist(list: Account[]) {
  if (vault.value && passphrase.value) {
    const blob = await encryptJson(passphrase.value, list)
    await saveVault(blob)
    vault.value = blob
  } else {
    await saveAccounts(list)
  }
  accounts.value = list
}

async function updateSettings(next: Settings) {
  try {
    await saveSettings(next)
  } catch (err) {
    toast.err(`设置保存失败：${errorText(err)}`)
    return
  }
  settings.value = next
}

async function enableVault(password: string, done: VaultDone) {
  try {
    const blob = await encryptJson(password, accounts.value)
    await saveVault(blob)
    passphrase.value = password
    vault.value = blob
    toast.ok('已开启口令保护')
    done(true, '已开启口令保护，之后每次打开都要输入口令')
  } catch (err) {
    const msg = `开启加密失败：${errorText(err)}`
    toast.err(msg)
    done(false, msg)
  }
}

async function disableVault(password: string, done: VaultDone) {
  try {
    await decryptJson(password, vault.value as VaultBlob)
  } catch {
    const msg = '口令不正确，未关闭加密'
    toast.err(msg)
    done(false, msg)
    return
  }
  try {
    // 先把明文账户安全落盘，再删掉密文键 —— 中途失败绝不丢账户
    await saveAccounts(accounts.value)
    await clearVault()
    vault.value = null
    passphrase.value = ''
    toast.ok('已关闭口令保护')
    done(true, '已关闭口令保护')
  } catch (err) {
    const msg = `关闭加密失败：${errorText(err)}`
    toast.err(msg)
    done(false, msg)
  }
}

async function tryUnlock() {
  if (!vault.value || !passphrase.value) return
  try {
    const list = await decryptJson<Account[]>(passphrase.value, vault.value)
    accounts.value = (Array.isArray(list) ? list : []).map(normalizeAccount)
    unlocked.value = true
    unlockError.value = ''
    await refreshCodes()
    for (const a of accounts.value) if (a.type === 'hotp') void ensureHotp(a)
    void syncFooter()
  } catch {
    unlockError.value = '口令不正确，请重新输入'
  }
}

function openExport(ids?: string[]) {
  if (!unlocked.value) return
  if (!accounts.value.length) {
    toast.info('当前没有可导出的账户')
    return
  }
  exportInitialIds.value = ids?.length ? ids : undefined
  dialog.value = 'export'
}

async function clearAll() {
  try {
    await persist([])
  } catch (err) {
    toast.err(`清空失败：${errorText(err)}`)
    return
  }
  codeMap.value = new Map()
  hotpCodes.value = new Map()
  ringStep.clear()
  cache.clear()
  toast.info('已清空全部账户')
}

/* ------------------------------------------------------------------ 操作 */

function openAdd() {
  if (!unlocked.value) return
  editing.value = null
  dialog.value = 'account'
}

function openEdit(a: Account) {
  if (!unlocked.value) return
  editing.value = a
  dialog.value = 'account'
}

function openImport(initialSeed = '') {
  if (!unlocked.value) return
  seed.value = initialSeed
  dialog.value = 'import'
}

function closeImport() {
  seed.value = ''
  dialog.value = 'none'
}

function openSettings() {
  if (!unlocked.value) return
  dialog.value = 'settings'
}

async function saveAccount(account: Account) {
  const exists = accounts.value.some((a) => a.id === account.id)
  const list = exists ? accounts.value.map((a) => (a.id === account.id ? account : a)) : [...accounts.value, account]
  try {
    await persist(list)
  } catch (err) {
    toast.err(`保存失败：${errorText(err)}`)
    return
  }
  cache.invalidate(account.id)
  if (hotpCodes.value.has(account.id)) {
    const nextHotp = new Map(hotpCodes.value)
    nextHotp.delete(account.id)
    hotpCodes.value = nextHotp
  }
  dialog.value = 'none'
  await refreshCodes()
  if (account.type === 'hotp') void ensureHotp(account)
  toast.ok(exists ? '已保存' : '已添加')
}

async function removeAccount(id: string) {
  try {
    await persist(accounts.value.filter((a) => a.id !== id))
  } catch (err) {
    toast.err(`删除失败：${errorText(err)}`)
    return
  }
  cache.invalidate(id)
  ringStep.delete(id)
  if (hotpCodes.value.has(id)) {
    const nextHotp = new Map(hotpCodes.value)
    nextHotp.delete(id)
    hotpCodes.value = nextHotp
  }
  dialog.value = 'none'
  toast.info('已删除')
}

async function importAccounts(list: Account[]) {
  const merged = [...accounts.value]
  let imported = 0
  let skipped = 0
  for (const item of list) {
    if (merged.some((a) => a.secret === item.secret && a.issuer === item.issuer && a.name === item.name)) {
      skipped++
      continue
    }
    merged.push({ ...item, id: newId() })
    imported++
  }
  if (!imported) {
    toast.info('选中的账户均已存在，未重复导入')
    closeImport()
    return
  }
  try {
    await persist(merged)
  } catch (err) {
    toast.err(`导入失败：${errorText(err)}`)
    return
  }
  closeImport()
  await refreshCodes()
  for (const a of merged) if (a.type === 'hotp') void ensureHotp(a)
  toast.ok(skipped ? `已导入 ${imported} 个账户（跳过 ${skipped} 个重复）` : `已导入 ${imported} 个账户`)
}

/* ---------------------------------------------------------------- 键盘交互 */

function onKeydown(e: KeyboardEvent) {
  if (!unlocked.value || dialog.value !== 'none') return
  if (isMod(e) && e.key.toLowerCase() === 'n') {
    e.preventDefault()
    openAdd()
    return
  }
  if (isMod(e) && e.key.toLowerCase() === 'i') {
    e.preventDefault()
    openImport()
    return
  }
  if (isMod(e) && e.key.toLowerCase() === 'e') {
    e.preventDefault()
    openExport()
    return
  }
  if (isMod(e) && e.key === ',') {
    e.preventDefault()
    openSettings()
    return
  }
  if (isMod(e) && e.key.toLowerCase() === 'f') {
    e.preventDefault()
    searchEl.value?.focus()
    return
  }
  const tag = (e.target as HTMLElement | null)?.tagName
  const typing = tag === 'INPUT' || tag === 'TEXTAREA'
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault()
    const delta = e.key === 'ArrowDown' ? 1 : -1
    selected.value = Math.max(0, Math.min(filtered.value.length - 1, selected.value + delta))
    scrollToIndex(selected.value)
    return
  }
  if (e.key === 'Enter' && !typing) {
    e.preventDefault()
    const account = filtered.value[selected.value]
    if (account) void copyAccount(account)
    return
  }
  if (e.key === 'Escape' && query.value) {
    // 标记「已消费」：SDK 只把没人认领的 Esc 交还宿主（退回启动台），清搜索词时不退
    e.preventDefault()
    query.value = ''
  }
}

/* ------------------------------------------------------------- 宿主集成 */

async function syncFooter() {
  if (!unlocked.value) {
    await hostUi.setFooter([])
    return
  }
  await hostUi.setFooter([
    {
      type: 'button',
      id: 'copy',
      label: '复制验证码',
      icon: 'Copy',
      keys: ['Enter'],
      onClick: () => {
        const account = filtered.value[selected.value]
        if (account) void copyAccount(account)
      },
    },
    { type: 'button', id: 'add', label: '添加', icon: 'Plus', keys: ['Mod+N'], onClick: openAdd },
    { type: 'button', id: 'import', label: '导入', icon: 'QrCode', keys: ['Mod+I'], onClick: () => openImport() },
    {
      type: 'action-panel',
      id: 'more',
      label: '更多',
      icon: 'Sliders',
      keys: ['Mod+K'],
      title: '双重验证',
      items: [
        { id: 'export', name: '导出账户（可选）', onSelect: () => openExport() },
        { id: 'settings', name: '设置', onSelect: openSettings },
        {
          id: 'hide',
          name: settings.value.hideCodes ? '关闭隐私模式' : '开启隐私模式',
          onSelect: togglePrivacy,
        },
      ],
    },
  ])
}

/** 对齐到「整秒边界」再自排下一次，避免 setInterval 漂移导致环与数字错位。 */
function scheduleTick() {
  if (!alive) return
  tickTimer = window.setTimeout(async () => {
    if (!alive) return
    now.value = Date.now()
    markStepReset()
    await refreshCodes()
    if (alive) scheduleTick()
  }, 1000 - (Date.now() % 1000))
}

function isAutoImportSeed(text: string): boolean {
  return isOtpAuthUri(text) || isMigrationUri(text) || Boolean(parseAccountInput(text))
}

let stopWatch: (() => void) | null = null

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  const state = await loadState()
  accounts.value = state.accounts
  settings.value = state.settings
  vault.value = state.vault
  unlocked.value = !state.vault
  loading.value = false
  scheduleTick()
  if (unlocked.value) {
    await refreshCodes()
    for (const a of accounts.value) if (a.type === 'hotp') void ensureHotp(a)
  } else {
    await nextTick()
    unlockEl.value?.focus()
  }
  void warmupQr().catch(() => undefined)
  void syncFooter()

  // 用户在宿主搜索框里粘的链接 / 密钥，解锁状态下直接送进导入面板
  const fromSearch = (await hostUi.getSearchContent()).trim()
  if (unlocked.value && fromSearch && isAutoImportSeed(fromSearch)) {
    openImport(fromSearch)
    void hostUi.clearSearchContent()
  }
  stopWatch = hostUi.watchSearchContent((val) => {
    const text = val.trim()
    if (unlocked.value && text && isAutoImportSeed(text)) {
      openImport(text)
    }
  })
})

onUnmounted(() => {
  alive = false
  window.removeEventListener('keydown', onKeydown)
  stopDrag()
  clearTimeout(settleTimer)
  clearTimeout(tickTimer)
  clearTimeout(clearTimer)
  clearTimeout(copiedTimer)
  stopWatch?.()
})

watch(settings, () => void syncFooter())
watch(selected, (i) => {
  const account = filtered.value[i]
  if (account?.type === 'hotp') void ensureHotp(account)
})
</script>

<template>
  <AppShell>
    <!-- ══ 顶栏：精密陶瓷品牌标 / 居中搜索胶囊 / 主次分层动作 ════════ -->
    <PageHeader>
      <div class="flex shrink-0 items-center gap-2">
        <span class="totp-brand-tile launcher-tile" data-tone="teal">
          <UiIcon name="shield-check" :size="16" variant="duotone" />
        </span>
        <span class="text-body font-semibold text-fg">双重验证器</span>
        <span class="launcher-chip tabular-nums">{{ accounts.length }}</span>
        <span v-if="vault" class="launcher-chip totp-badge-ok" title="已开启口令保护">
          <UiIcon name="lock" :size="11" />已加密
        </span>
      </div>

      <div class="totp-search mx-auto">
        <UiIcon name="search" :size="14" class="text-faint" />
        <input
          ref="searchEl"
          v-model="query"
          class="totp-search-input"
          placeholder="搜索服务、账号或分组…"
          spellcheck="false"
        />
        <button
          v-if="query"
          type="button"
          class="totp-search-clear"
          title="清空搜索"
          aria-label="清空搜索"
          @click="query = ''"
        >
          <UiIcon name="x" :size="12" />
        </button>
        <span v-else class="launcher-kbd shrink-0">{{ modKey('F') }}</span>
      </div>

      <div class="flex shrink-0 items-center gap-2">
        <button type="button" class="launcher-btn" :title="`导入账户（${modKey('I')}）`" @click="openImport()">
          <UiIcon name="qr-code" :size="14" />导入
        </button>
        <button type="button" class="launcher-btn primary" :title="`添加账户（${modKey('N')}）`" @click="openAdd">
          <UiIcon name="plus" :size="14" />添加
        </button>
        <span class="launcher-vsep" />
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="totp-icon-btn"
            :disabled="!accounts.length"
            :title="`导出账户（${modKey('E')}）`"
            aria-label="导出账户"
            @click="openExport()"
          >
            <UiIcon name="download" :size="16" />
          </button>
          <button
            type="button"
            class="totp-icon-btn"
            :class="{ 'is-active': settings.hideCodes }"
            :title="settings.hideCodes ? '关闭隐私模式' : '开启隐私模式'"
            :aria-label="settings.hideCodes ? '关闭隐私模式' : '开启隐私模式'"
            :aria-pressed="settings.hideCodes"
            @click="togglePrivacy"
          >
            <UiIcon :name="settings.hideCodes ? 'eye-off' : 'eye'" :size="16" />
          </button>
          <button
            type="button"
            class="totp-icon-btn"
            :title="`设置（${modKey(',')}）`"
            aria-label="设置"
            @click="openSettings"
          >
            <UiIcon name="sliders-horizontal" :size="16" />
          </button>
        </div>
      </div>
    </PageHeader>

    <!-- ══ 分组标签栏（仅当存在分组时展示，右侧附排序切换） ═══════════ -->
    <div v-if="groups.length" class="launcher-tabbar gap-2">
      <div class="launcher-noscroll flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
        <button
          type="button"
          class="launcher-tab shrink-0"
          :class="{ 'is-active': !groupFilter }"
          @click="setGroup('')"
        >
          全部<span class="launcher-tab-n">{{ accounts.length }}</span>
        </button>
        <button
          v-for="g in groups"
          :key="g.name"
          type="button"
          class="launcher-tab shrink-0"
          :class="{ 'is-active': groupFilter === g.name }"
          @click="setGroup(g.name)"
        >
          {{ g.name }}<span class="launcher-tab-n">{{ g.count }}</span>
        </button>
      </div>

      <button
        type="button"
        class="totp-pill shrink-0"
        :class="{ 'is-active': settings.sortByName }"
        :title="settings.sortByName ? '当前按名称排序，点击切回自定义拖拽顺序' : '当前自定义顺序，点击按名称排序'"
        @click="toggleSort"
      >
        <UiIcon name="sort-asc" :size="13" />
        {{ settings.sortByName ? '按名称' : '自定义序' }}
      </button>
    </div>

    <!-- ══ 账户卡片列表（主舞台） ═══════════════════════════════════ -->
    <div ref="listEl" class="launcher-scroll relative min-h-0 flex-1 px-4 py-3">
      <div
        ref="contentEl"
        class="relative"
        :class="{ 'launcher-list-moving': drag?.active === true || settling }"
        :style="{ height: totalHeight + 'px' }"
      >
        <div
          v-for="(account, i) in visibleRows"
          :key="account.id"
          class="totp-card absolute inset-x-0 top-0 flex cursor-pointer items-center gap-3 px-4"
          :class="{
            'is-selected': startIndex + i === selected,
            'is-copied': copiedId === account.id,
            'is-dragging': drag?.active === true && drag.id === account.id,
          }"
          :style="{ transform: rowTransform(startIndex + i, account), height: CARD_H + 'px' }"
          @mousedown="startDrag($event, startIndex + i, account)"
          @click="onRowClick($event, startIndex + i, account)"
        >
          <span class="totp-avatar launcher-tile" :data-tone="accountTone(account)">
            {{ accountInitial(account) }}
          </span>

          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <span class="truncate text-body font-semibold text-fg">
                {{ account.issuer || '未命名服务' }}
              </span>
              <span v-if="account.group" class="launcher-chip shrink-0">{{ account.group }}</span>
              <span v-if="account.type === 'hotp'" class="launcher-chip shrink-0 tabular-nums">
                HOTP · {{ account.counter }}
              </span>
            </div>
            <div class="mt-1 truncate text-caption text-muted">
              {{ subtitleOf(account) }}
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-3">
            <button
              type="button"
              class="totp-code-btn"
              :class="{ 'is-copied': copiedId === account.id }"
              :title="codeVisible(startIndex + i) ? '点击复制验证码' : '隐私模式：选中该行查看'"
              @click.stop="copyAccount(account)"
            >
              <span
                :key="displayCodeKey(account, startIndex + i)"
                class="totp-code-digits launcher-code-swap"
                :class="codeVisible(startIndex + i) ? 'text-fg' : 'is-masked'"
              >
                <span>{{ codeParts(account, startIndex + i)[0] }}</span>
                <span>{{ codeParts(account, startIndex + i)[1] }}</span>
              </span>
              <span v-if="copiedId === account.id" class="launcher-chip totp-badge-ok">
                <UiIcon name="check" :size="11" />已复制
              </span>
            </button>

            <!-- 32px 仪表盘式倒计时环（HOTP 行保留等宽槽位以保证纵向对齐） -->
            <span class="totp-timer">
              <template v-if="account.type === 'totp'">
                <svg v-if="settings.showRing" class="launcher-ring" width="32" height="32" viewBox="0 0 32 32">
                  <circle class="track" cx="16" cy="16" r="12.5" />
                  <circle
                    class="progress"
                    :class="[urgency(account), ringReset.has(account.id) ? 'is-reset' : '']"
                    cx="16"
                    cy="16"
                    r="12.5"
                    :style="{ strokeDashoffset: ringOffset(account) }"
                  />
                </svg>
                <span class="totp-timer-n" :class="urgency(account)">
                  {{ remainingSeconds(account) }}
                </span>
              </template>
              <UiIcon v-else name="hash" :size="14" class="text-faint" />
            </span>

            <span class="totp-row-actions">
              <button
                type="button"
                class="totp-icon-btn"
                :class="{ 'is-success': copiedId === account.id }"
                :title="copiedId === account.id ? '已复制' : '复制验证码'"
                aria-label="复制验证码"
                @click.stop="copyAccount(account)"
              >
                <UiIcon :name="copiedId === account.id ? 'check' : 'copy'" :size="15" />
              </button>
              <button
                type="button"
                class="totp-icon-btn"
                title="导出二维码"
                aria-label="导出二维码"
                @click.stop="openExport([account.id])"
              >
                <UiIcon name="qr-code" :size="15" />
              </button>
              <button
                type="button"
                class="totp-icon-btn"
                title="编辑账户"
                aria-label="编辑账户"
                @click.stop="openEdit(account)"
              >
                <UiIcon name="pencil" :size="15" />
              </button>
            </span>
          </div>
        </div>
      </div>

      <!-- 空状态 / 无筛选结果 -->
      <div v-if="!loading && !filtered.length" class="absolute inset-0 grid place-items-center px-6">
        <EmptyState
          :title="hasActiveFilter ? '没有匹配的账户' : '还没有双重验证账户'"
          :hint="
            hasActiveFilter
              ? '试试更换搜索关键词，或切换到其他分组'
              : '支持扫码导入 Google Authenticator 迁移二维码、备份文件或手动输入密钥'
          "
        >
          <template #icon>
            <span class="totp-hero-tile launcher-tile" :data-tone="hasActiveFilter ? 'slate' : 'teal'">
              <UiIcon :name="hasActiveFilter ? 'search' : 'shield-check'" :size="26" variant="duotone" />
            </span>
          </template>
          <template #actions>
            <button v-if="hasActiveFilter" type="button" class="launcher-btn" @click="resetFilters">
              <UiIcon name="x" :size="13" />清空筛选条件
            </button>
            <template v-else>
              <button type="button" class="launcher-btn primary" @click="openImport()">
                <UiIcon name="qr-code" :size="14" />扫码 / 导入账户
              </button>
              <button type="button" class="launcher-btn" @click="openAdd">
                <UiIcon name="plus" :size="14" />手动添加
              </button>
            </template>
          </template>
        </EmptyState>
      </div>
    </div>

    <!-- ══ 页脚 ════════════════════════════════════════════════════ -->
    <PageFooter>
      <span class="launcher-hint"><span class="launcher-kbd">↑</span><span class="launcher-kbd">↓</span>选择</span>
      <span class="launcher-hint"><span class="launcher-kbd">↵</span>复制</span>
      <span class="launcher-hint"><span class="launcher-kbd">{{ modKey('E') }}</span>导出</span>
      <span v-if="settings.clearClipboardAfter" class="launcher-hint tabular-nums">
        {{ settings.clearClipboardAfter }} 秒后清空剪贴板
      </span>
      <span class="launcher-hint ml-auto">
        <UiIcon name="lock" :size="12" />纯本地离线存储
      </span>
    </PageFooter>

    <!-- ══ 加密保险库解锁门面 ═══════════════════════════════════════ -->
    <div v-if="!unlocked" class="absolute inset-0 z-30 grid place-items-center bg-bg p-6">
      <div class="totp-unlock-card launcher-dialog-pop">
        <div class="flex flex-col items-center text-center">
          <span class="totp-hero-tile launcher-tile" data-tone="teal">
            <UiIcon name="lock" :size="26" variant="duotone" />
          </span>
          <h2 class="mt-4 text-title font-semibold text-fg">解锁双重验证器</h2>
          <p class="mt-1 text-caption text-muted">
            账户表已加密保护，输入口令仅在本机内存解密
          </p>
          <span class="launcher-chip mt-2">PBKDF2 · AES-GCM-256</span>
        </div>

        <div class="mt-4 space-y-3">
          <div class="totp-input-wrap">
            <input
              ref="unlockEl"
              v-model="passphrase"
              class="launcher-input"
              :type="showPassphrase ? 'text' : 'password'"
              placeholder="输入解锁口令…"
              autocomplete="current-password"
              @keydown.enter="tryUnlock"
            />
            <button
              type="button"
              class="totp-icon-btn totp-icon-btn-sm totp-input-eye"
              :title="showPassphrase ? '隐藏口令' : '显示口令'"
              :aria-label="showPassphrase ? '隐藏口令' : '显示口令'"
              @click="showPassphrase = !showPassphrase"
            >
              <UiIcon :name="showPassphrase ? 'eye-off' : 'eye'" :size="14" />
            </button>
          </div>

          <div v-if="unlockError" class="totp-banner is-danger">
            <UiIcon name="alert-circle" :size="14" class="shrink-0" />
            <span>{{ unlockError }}</span>
          </div>

          <button
            type="button"
            class="launcher-btn primary w-full justify-center py-2"
            :disabled="!passphrase"
            @click="tryUnlock"
          >
            <UiIcon name="unlock" :size="14" />解锁验证器
          </button>
        </div>
      </div>
    </div>

    <AccountDialog
      v-if="dialog === 'account'"
      :account="editing"
      @close="dialog = 'none'"
      @save="saveAccount"
      @delete="removeAccount"
      @export="(id) => openExport([id])"
    />
    <ImportDialog
      v-else-if="dialog === 'import'"
      :existing="accounts"
      :seed="seed"
      @close="closeImport"
      @import="importAccounts"
    />
    <ExportDialog
      v-else-if="dialog === 'export'"
      :accounts="accounts"
      :initial-ids="exportInitialIds"
      @close="dialog = 'none'"
    />
    <SettingsDialog
      v-else-if="dialog === 'settings'"
      :settings="settings"
      :accounts="accounts"
      :has-vault="!!vault"
      @close="dialog = 'none'"
      @update="updateSettings"
      @enable-vault="enableVault"
      @disable-vault="disableVault"
      @export="openExport()"
      @clear-all="clearAll"
    />
  </AppShell>
</template>
