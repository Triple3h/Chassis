<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { useToast } from '@launcher/ui/toast'
import { copyText } from '@launcher/ui/clipboard'
import { matchKey, modLabel } from '@launcher/ui/keys'
import { useTheme } from '@launcher/ui/theme'
import { clipboard, dialog, host, hostUi, screenshot, storage } from '@launcher/api'
import { APP } from './locales/zh-CN'
import {
  cleanTempFiles,
  fetchStatus,
  grabClipboard,
  grabToken,
  isScriptFailure,
  recognizeClipboard,
  recognizeFile,
} from './core/api'
import { errorView, type ErrorView } from './core/errors'
import {
  engineLabel,
  formatBytes,
  formatConfidence,
  formatElapsed,
  hasChineseLanguage,
  isChineseLanguage,
  languageLabel,
  sourceLabel,
} from './core/format'
import { HISTORY_KEY, PREFS_KEY, makeHistoryEntry, parseHistory, parsePrefs, trimHistory } from './core/history'
import { StatsRunner } from './core/statsRunner'
import { computeStats, type TextStats } from './core/textStats'
import type {
  GrabResult,
  HistoryEntry,
  OcrLine,
  OcrMetadata,
  OcrResult,
  ScriptFailure,
  SourceKind,
  StatusResult,
} from './core/types'
import HistoryDialog from './components/HistoryDialog.vue'
import SettingsDialog from './components/SettingsDialog.vue'

const SHOT_WAIT_TOTAL_MS = 90_000
const SHOT_POLL_MS = 2_000
const SHOT_START_TIMEOUT_MS = 180_000
const STATS_DEBOUNCE_MS = 120
const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'bmp', 'webp', 'gif']

interface CurrentResult {
  text: string
  originalText: string
  engine: 'vision' | 'winrt'
  language?: string
  lines: OcrLine[]
  metadata: OcrMetadata
  sourceKind: SourceKind
  /** 可重新识别的来源路径；历史记录不带原图，故为空串。 */
  sourcePath: string
  preview: string
  fromHistory: boolean
  recognizedAt: number
}

type BusyKind = '' | 'status' | 'screenshot' | 'pick' | 'clipboard' | 'recognize'

type RetryTarget =
  | { kind: 'status' }
  | { kind: 'screenshot' }
  | { kind: 'pick' }
  | { kind: 'clipboard' }
  | { kind: 'recognize'; path: string; source: SourceKind }

const inHost = host.isLauncher()
useTheme()
const toast = useToast()

const status = ref<StatusResult | null>(null)
const statusLoading = ref(false)
const busy = ref<BusyKind>('')
const waitShot = ref(false)
const language = ref('')
const saveHistory = ref(false)
const history = ref<HistoryEntry[]>([])
const current = ref<CurrentResult | null>(null)
const failure = ref<ScriptFailure | null>(null)
const retryTarget = ref<RetryTarget | null>(null)
const historyOpen = ref(false)
const settingsOpen = ref(false)
const stats = ref<TextStats>({ chars: 0, lines: 0, nonEmptyLines: 0 })

const statsRunner = new StatsRunner()
let alive = true
let shotCancelled = false
let statsTimer = 0

/* ------------------------------------------------------------- 计算属性 */

const busyAny = computed(() => busy.value !== '')
const available = computed(() => status.value?.available === true)
const canAct = computed(() => inHost && available.value && !busyAny.value && !statusLoading.value)
const languageOptions = computed(() => [
  { value: '', label: APP.toolbar.languageAuto },
  ...(status.value?.languages ?? []).map((item) => ({ value: item.tag, label: `${item.name}（${item.canonical}）` })),
])
const engineText = computed(() => engineLabel(status.value?.engine))
const currentLanguageText = computed(() => {
  if (!language.value) return APP.toolbar.languageAuto
  return languageLabel(status.value?.languages.find((item) => item.tag === language.value)?.canonical ?? language.value)
})
const errorInfo = computed<ErrorView | null>(() => (failure.value ? errorView(failure.value) : null))
const summaryText = computed(() =>
  APP.pane.linesSummary
    .replace('{chars}', String(stats.value.chars))
    .replace('{lines}', String(stats.value.lines)),
)
const isEdited = computed(() => Boolean(current.value && current.value.text !== current.value.originalText))
const imageMetaText = computed(() => {
  const image = current.value?.metadata.image
  if (!image) return ''
  return APP.pane.sourceImage
    .replace('{w}', String(image.width))
    .replace('{h}', String(image.height))
    .replace('{size}', formatBytes(image.bytes))
})
const statusWarning = computed(() => {
  const value = status.value
  if (!value || !value.available || value.languages.length === 0) return ''
  if (language.value || hasChineseLanguage(value.languages)) return ''
  return APP.fallbackLanguageHint.replace('{langs}', value.languages.map((item) => item.canonical).join(' / '))
})
const screenNotice = computed(() => {
  const permission = status.value?.screenPermission
  if (!permission?.supported || permission.granted !== false) return ''
  return permission.hint ?? ''
})
const fallbackWarning = computed(() => {
  const cur = current.value
  if (!cur || cur.metadata.fallback !== true) return ''
  const lang = cur.language ?? ''
  if (isChineseLanguage(lang)) return ''
  return APP.result.fallback.replace('{lang}', languageLabel(lang) || lang || 'OCR')
})
const footerStatus = computed(() => {
  if (!status.value?.available) return APP.title
  return `${APP.footer.offline} · ${APP.footer.engineReady}`
})

/* ------------------------------------------------------------- 基础工具 */

function fail(code: string, message = '', hint?: string): ScriptFailure {
  return hint ? { ok: false, code, message, hint } : { ok: false, code, message }
}

function hostError(error: unknown, fallbackCode: string): ScriptFailure {
  const code = (error as { code?: unknown } | null)?.code
  return fail(code === 'CAPABILITY_DENIED' ? 'CAPABILITY_DENIED' : fallbackCode)
}

function setFailure(error: ScriptFailure, target: RetryTarget): void {
  failure.value = error
  retryTarget.value = target
}

function clearFailure(): void {
  failure.value = null
  retryTarget.value = null
}

async function safeStorageGet(key: string): Promise<unknown> {
  try {
    return await storage.get(key)
  } catch {
    return null
  }
}

async function persistPrefs(): Promise<boolean> {
  try {
    await storage.set(PREFS_KEY, { language: language.value, saveHistory: saveHistory.value })
    return true
  } catch {
    return false
  }
}

async function persistHistory(entries: HistoryEntry[]): Promise<boolean> {
  try {
    await storage.set(HISTORY_KEY, entries.map((entry) => ({ ...entry })))
    return true
  } catch {
    return false
  }
}

/* ------------------------------------------------------------- 状态与历史 */

async function loadStatus(): Promise<void> {
  if (!inHost || busy.value && busy.value !== 'status') return
  busy.value = 'status'
  statusLoading.value = true
  clearFailure()
  try {
    const next = await fetchStatus()
    if (!alive) return
    status.value = next
    if (next.languages.length && language.value) {
      const exists = next.languages.some((item) => item.tag.toLowerCase() === language.value.toLowerCase())
      if (!exists) {
        language.value = ''
        void persistPrefs()
      }
    }
    if (!next.available || next.error) {
      setFailure(next.error ?? fail('ENGINE_MISSING'), { kind: 'status' })
    }
  } finally {
    if (alive) {
      statusLoading.value = false
      if (busy.value === 'status') busy.value = ''
    }
  }
}

async function initHost(): Promise<void> {
  busy.value = 'status'
  statusLoading.value = true
  const [prefsRaw, historyRaw, statusResult] = await Promise.all([
    safeStorageGet(PREFS_KEY),
    safeStorageGet(HISTORY_KEY),
    fetchStatus(),
  ])
  if (!alive) return
  const prefs = parsePrefs(prefsRaw)
  language.value = prefs.language
  saveHistory.value = prefs.saveHistory
  history.value = parseHistory(historyRaw)
  status.value = statusResult
  if (statusResult.languages.length && language.value) {
    const exists = statusResult.languages.some((item) => item.tag.toLowerCase() === language.value.toLowerCase())
    if (!exists) language.value = ''
  }
  statusLoading.value = false
  if (!statusResult.available || statusResult.error) {
    setFailure(statusResult.error ?? fail('ENGINE_MISSING'), { kind: 'status' })
  }
  if (busy.value === 'status') busy.value = ''
  syncFooter()
}

function onLanguageChange(value: string | number): void {
  language.value = String(value)
  void persistPrefs()
}

async function onToggleHistory(value: boolean): Promise<void> {
  const previous = saveHistory.value
  saveHistory.value = value
  const ok = await persistPrefs()
  if (!ok) {
    saveHistory.value = previous
    toast.err(APP.history.saveFailed)
  }
}

async function appendHistory(result: CurrentResult): Promise<void> {
  if (!saveHistory.value) return
  const entry = makeHistoryEntry({
    text: result.text,
    language: result.language,
    engine: result.engine,
    source: result.sourceKind,
    elapsedMs: typeof result.metadata.elapsedMs === 'number' ? result.metadata.elapsedMs : undefined,
  })
  const next = trimHistory([entry, ...history.value])
  history.value = next
  const ok = await persistHistory(next)
  if (!ok) toast.err(APP.history.saveFailed)
}

function onHistorySelect(entry: HistoryEntry): void {
  historyOpen.value = false
  clearFailure()
  current.value = {
    text: entry.text,
    originalText: entry.text,
    engine: entry.engine,
    language: entry.language,
    lines: [],
    metadata: { elapsedMs: entry.elapsedMs, truncated: false, confidence: null },
    sourceKind: entry.source,
    sourcePath: '',
    preview: '',
    fromHistory: true,
    recognizedAt: entry.createdAt,
  }
}

async function removeHistory(id: string): Promise<void> {
  const next = history.value.filter((entry) => entry.id !== id)
  history.value = next
  const ok = await persistHistory(next)
  if (!ok) toast.err(APP.history.saveFailed)
}

async function clearHistory(): Promise<void> {
  const had = history.value.length > 0
  history.value = []
  try {
    await storage.remove(HISTORY_KEY)
  } catch {
    // 清空失败时以存储为准；内存列表已清空，结果区域不受影响
  }
  if (had) toast.ok(APP.history.clearedToast)
}

async function cleanTemp(): Promise<void> {
  const result = await cleanTempFiles()
  if (isScriptFailure(result)) {
    toast.err(result.message || APP.settings.cleanTempFailedToast)
    return
  }
  const cur = current.value
  if (cur?.metadata.tempPath && cur.sourcePath === cur.metadata.tempPath) cur.sourcePath = ''
  toast.ok(APP.settings.cleanedTempToast.replace('{n}', String(result.removed)))
}

/* ------------------------------------------------------------- 识别流程 */

function openHistory(): void {
  if (!inHost) return
  historyOpen.value = true
  settingsOpen.value = false
}

function openSettings(): void {
  if (!inHost) return
  settingsOpen.value = true
  historyOpen.value = false
}

function applyResult(result: OcrResult, sourceKind: SourceKind, chosenPath: string): void {
  const metadata = result.metadata ?? {}
  const preview = typeof metadata.preview === 'string' ? metadata.preview : ''
  const tempPath = typeof metadata.tempPath === 'string' ? metadata.tempPath : ''
  const sourcePath = tempPath || chosenPath
  const state: CurrentResult = {
    text: result.text,
    originalText: result.text,
    engine: result.engine,
    language: result.language,
    lines: result.lines ?? [],
    metadata,
    sourceKind,
    sourcePath,
    preview,
    fromHistory: false,
    recognizedAt: Date.now(),
  }
  current.value = state
  clearFailure()
  void appendHistory(state)
}

async function recognizeFromPath(path: string, sourceKind: SourceKind, selectedLanguage: string): Promise<void> {
  if (!inHost || !path) return
  clearFailure()
  busy.value = 'recognize'
  try {
    const result = await recognizeFile(path, selectedLanguage)
    if (!alive) return
    if (isScriptFailure(result)) {
      setFailure(result, { kind: 'recognize', path, source: sourceKind })
      return
    }
    applyResult(result, sourceKind, path)
  } finally {
    if (alive && busy.value === 'recognize') busy.value = ''
  }
}

function cancelScreenshotWait(): void {
  if (!waitShot.value) return
  shotCancelled = true
  waitShot.value = false
  toast.info(APP.actions.cancel)
}

async function takeScreenshot(): Promise<void> {
  if (!inHost || busy.value || !available.value) return
  if (screenNotice.value) {
    const hint = status.value?.screenPermission.hint
    setFailure(fail('PERMISSION_DENIED', '', hint), { kind: 'status' })
    return
  }
  clearFailure()
  busy.value = 'screenshot'
  waitShot.value = true
  shotCancelled = false
  try {
    const tokenResult = await grabToken()
    if (!alive || shotCancelled) return
    if (isScriptFailure(tokenResult)) {
      setFailure(tokenResult, { kind: 'screenshot' })
      return
    }
    const token = tokenResult
    const startedOk = await screenshot.start({ timeoutMs: SHOT_START_TIMEOUT_MS }).catch(() => false)
    if (!alive || shotCancelled) return
    if (!startedOk) {
      setFailure(fail('SCREENSHOT_FAILED'), { kind: 'screenshot' })
      return
    }
    // macOS 的 screenshot.start 会阻塞到选区结束；Windows 唤起即返回，需要短轮询等待剪贴板出现新图
    const blocking = status.value?.engine === 'vision'
    const deadline = Date.now() + SHOT_WAIT_TOTAL_MS
    let grabbed: GrabResult | null = null
    let pollFailure: ScriptFailure | null = null
    while (!shotCancelled) {
      const waitMs = blocking ? 0 : SHOT_POLL_MS
      const grab = await grabClipboard(token, waitMs)
      if (!alive || shotCancelled) return
      if (!isScriptFailure(grab)) {
        grabbed = grab
        break
      }
      if (!blocking && grab.code === 'CLIPBOARD_UNCHANGED') {
        if (Date.now() >= deadline) {
          pollFailure = fail('TIMEOUT')
          break
        }
        continue
      }
      pollFailure = grab
      break
    }
    if (shotCancelled) return
    if (!grabbed) {
      setFailure(pollFailure ?? fail('TIMEOUT'), { kind: 'screenshot' })
      return
    }
    await recognizeFromPath(grabbed.path, 'screenshot', language.value)
  } finally {
    if (alive) {
      waitShot.value = false
      if (busy.value === 'screenshot') busy.value = ''
    }
  }
}

async function pickAndRecognize(): Promise<void> {
  if (!inHost || busy.value || !available.value) return
  clearFailure()
  busy.value = 'pick'
  try {
    let path: string | null = null
    try {
      path = await dialog.pickFile({
        mode: 'file',
        title: APP.toolbar.pick,
        extensions: IMAGE_EXTENSIONS,
      })
    } catch (error) {
      if (alive) setFailure(hostError(error, 'DIALOG_FAILED'), { kind: 'pick' })
      return
    }
    if (!alive || !path) return
    await recognizeFromPath(path, 'file', language.value)
  } finally {
    if (alive && busy.value === 'pick') busy.value = ''
  }
}

async function takeClipboard(): Promise<void> {
  if (!inHost || busy.value || !available.value) return
  clearFailure()
  busy.value = 'clipboard'
  try {
    const result = await recognizeClipboard(language.value)
    if (!alive) return
    if (isScriptFailure(result)) {
      setFailure(result, { kind: 'clipboard' })
      return
    }
    applyResult(result, 'clipboard', '')
  } finally {
    if (alive && busy.value === 'clipboard') busy.value = ''
  }
}

function rerunCurrent(): void {
  const cur = current.value
  if (!cur || !cur.sourcePath || busy.value) return
  void recognizeFromPath(cur.sourcePath, cur.sourceKind, language.value)
}

function handleErrorAction(): void {
  const info = errorInfo.value
  if (!info || busy.value) return
  if (info.action === 'redetect') {
    void loadStatus()
    return
  }
  const target = retryTarget.value
  if (!target || target.kind === 'status') {
    void loadStatus()
    return
  }
  if (target.kind === 'screenshot') {
    void takeScreenshot()
    return
  }
  if (target.kind === 'pick') {
    void pickAndRecognize()
    return
  }
  if (target.kind === 'clipboard') {
    void takeClipboard()
    return
  }
  void recognizeFromPath(target.path, target.source, language.value)
}

async function copyResult(): Promise<void> {
  const text = current.value?.text ?? ''
  if (!text.trim()) {
    toast.info(APP.footer.copyEmpty)
    return
  }
  let copied = false
  try {
    await clipboard.writeText(text, { timeoutMs: 3000 })
    copied = true
  } catch {
    copied = await copyText(text)
  }
  if (copied) toast.ok(APP.footer.copied)
  else toast.err(APP.footer.copyFailed)
}

function clearCurrent(): void {
  if (busy.value) return
  current.value = null
  clearFailure()
}

/* ------------------------------------------------------------- 宿主集成 */

function syncFooter(): void {
  if (!inHost) return
  void hostUi
    .setFooter([
      {
        type: 'button',
        id: 'screenshot',
        label: APP.toolbar.screenshot,
        icon: 'camera',
        keys: [`${modLabel}+Shift+S`],
        onClick: () => {
          void takeScreenshot()
        },
      },
      {
        type: 'button',
        id: 'copy',
        label: APP.pane.copyAll,
        icon: 'copy',
        keys: [`${modLabel}+Shift+C`],
        onClick: () => {
          void copyResult()
        },
      },
      {
        type: 'button',
        id: 'history',
        label: APP.toolbar.history,
        icon: 'history',
        onClick: openHistory,
      },
    ])
    .catch(() => undefined)
}

function onGlobalKeydown(event: KeyboardEvent): void {
  if (!inHost || historyOpen.value || settingsOpen.value) return
  if (matchKey(event, 'Mod+Shift+S')) {
    event.preventDefault()
    void takeScreenshot()
    return
  }
  if (matchKey(event, 'Mod+Shift+C')) {
    event.preventDefault()
    void copyResult()
    return
  }
  if (matchKey(event, 'Mod+Enter')) {
    event.preventDefault()
    if (current.value?.sourcePath) rerunCurrent()
  }
}

/* ------------------------------------------------------------- 生命周期 */

watch(
  () => current.value?.text ?? '',
  (text) => {
    if (statsTimer) window.clearTimeout(statsTimer)
    if (!text) {
      stats.value = computeStats('')
      return
    }
    statsTimer = window.setTimeout(() => {
      statsRunner.compute(text, (next) => {
        if (alive) stats.value = next
      })
    }, STATS_DEBOUNCE_MS)
  },
  { immediate: true },
)

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeydown)
  if (inHost) {
    void initHost()
  }
})

onUnmounted(() => {
  alive = false
  window.removeEventListener('keydown', onGlobalKeydown)
  if (statsTimer) window.clearTimeout(statsTimer)
  statsRunner.dispose()
  if (inHost) {
    void hostUi.setFooter([]).catch(() => undefined)
  }
})
</script>

<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="image" :size="16" variant="duotone" class="text-accentink" />
      <span class="truncate text-body font-semibold text-fg">{{ APP.title }}</span>
      <span class="launcher-chip">{{ APP.offlineChip }}</span>
      <span class="flex-1" />
      <template v-if="inHost">
        <button class="launcher-btn ghost" :title="APP.toolbar.history" @click="openHistory">
          <UiIcon name="history" :size="14" />
          <span>{{ APP.toolbar.history }}</span>
          <span v-if="history.length" class="tabular-nums">{{ history.length }}</span>
        </button>
        <button class="launcher-btn ghost" :title="APP.toolbar.settings" :aria-label="APP.toolbar.settings" @click="openSettings">
          <UiIcon name="settings" :size="14" />
        </button>
      </template>
    </PageHeader>

    <div v-if="!inHost" class="flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto p-6">
      <EmptyState icon="image" :title="APP.nonHostTitle" :hint="APP.nonHostHint" />
    </div>

    <template v-else>
      <div class="ocr-toolbar">
        <button
          class="launcher-btn primary"
          :disabled="!canAct || Boolean(screenNotice)"
          :title="screenNotice || APP.toolbar.screenshot"
          @click="takeScreenshot"
        >
          <UiIcon name="camera" :size="14" />
          {{ busy === 'screenshot' ? APP.toolbar.screenshotBusy : APP.toolbar.screenshot }}
        </button>
        <button v-if="waitShot" class="launcher-btn ghost" @click="cancelScreenshotWait">
          {{ APP.toolbar.cancelWait }}
        </button>
        <button class="launcher-btn" :disabled="!canAct" @click="pickAndRecognize">
          <UiIcon name="image" :size="14" />
          {{ busy === 'pick' ? APP.toolbar.pickBusy : APP.toolbar.pick }}
        </button>
        <button class="launcher-btn" :disabled="!canAct" @click="takeClipboard">
          <UiIcon name="clipboard" :size="14" />
          {{ busy === 'clipboard' ? APP.toolbar.clipboardBusy : APP.toolbar.clipboard }}
        </button>
        <span class="flex-1" />
        <div class="ocr-language">
          <span class="shrink-0 text-caption text-muted">{{ APP.toolbar.languageLabel }}</span>
          <UiSelect
            :model-value="language"
            :options="languageOptions"
            :disabled="!available || busyAny || statusLoading"
            :placeholder="APP.toolbar.languageAuto"
            @update:model-value="onLanguageChange"
          />
        </div>
      </div>

      <div v-if="statusWarning || screenNotice" class="ocr-notices">
        <div v-if="statusWarning" class="ocr-banner ocr-banner-warn">
          <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
          <span class="min-w-0 flex-1 text-caption leading-4">{{ statusWarning }}</span>
        </div>
        <div v-if="screenNotice" class="ocr-banner ocr-banner-warn">
          <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
          <span class="min-w-0 flex-1 text-caption leading-4">{{ screenNotice }}</span>
          <button class="launcher-btn ghost" :disabled="busyAny" @click="loadStatus">{{ APP.statusRedetect }}</button>
        </div>
      </div>

      <div v-if="!current" class="flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto p-4">
        <EmptyState v-if="statusLoading" icon="image" :title="APP.loadingStatus" />
        <div v-else-if="failure && errorInfo" class="ocr-error-card">
          <EmptyState icon="alert" :title="errorInfo.title" :hint="errorInfo.hint">
            <template #actions>
              <button class="launcher-btn primary" :disabled="busyAny" @click="handleErrorAction">
                {{ errorInfo.actionLabel }}
              </button>
            </template>
          </EmptyState>
          <p class="ocr-error-detail text-ui text-muted">{{ errorInfo.message }}</p>
        </div>
        <EmptyState v-else icon="image" :title="APP.empty.title" :hint="APP.empty.hint">
          <template #actions>
            <button
              class="launcher-btn primary"
              :disabled="!canAct || Boolean(screenNotice)"
              :title="screenNotice || APP.empty.primary"
              @click="takeScreenshot"
            >
              <UiIcon name="camera" :size="14" />
              {{ APP.empty.primary }}
            </button>
          </template>
        </EmptyState>
      </div>

      <div v-else class="ocr-workspace">
        <section class="ocr-pane">
          <div class="ocr-pane-head">
            <UiIcon name="image" :size="14" class="text-muted" />
            <span class="text-ui font-medium text-fg">{{ APP.pane.previewTitle }}</span>
            <span class="flex-1" />
            <span class="launcher-chip">{{ sourceLabel(current.sourceKind) }}</span>
            <span v-if="isEdited" class="launcher-chip">{{ APP.pane.edited }}</span>
          </div>
          <div class="ocr-pane-body">
            <div class="ocr-preview-stage">
              <img v-if="current.preview" class="ocr-preview-img" :src="current.preview" :alt="APP.pane.previewTitle" />
              <span v-else class="text-caption text-faint">{{ current.fromHistory ? APP.pane.fromHistory : APP.pane.noPreview }}</span>
            </div>
            <div class="flex flex-wrap items-center gap-2 text-caption text-muted">
              <span v-if="imageMetaText" class="tabular-nums">{{ imageMetaText }}</span>
              <span v-if="current.fromHistory" class="launcher-chip">{{ APP.history.title }}</span>
            </div>
          </div>
        </section>

        <section class="ocr-pane">
          <div class="ocr-pane-head">
            <UiIcon name="file-text" :size="14" class="text-muted" />
            <span class="text-ui font-medium text-fg">{{ APP.pane.resultTitle }}</span>
            <span class="flex-1" />
            <span v-if="busy === 'recognize'" class="text-caption text-accentink">{{ APP.result.busyRecognizing }}</span>
            <span class="text-caption text-muted tabular-nums">{{ summaryText }}</span>
          </div>
          <div class="ocr-pane-body">
            <div class="ocr-meta-row">
              <span class="launcher-chip">{{ APP.pane.engineChip }} {{ engineLabel(current.engine) }}</span>
              <span v-if="current.language" class="launcher-chip">{{ APP.pane.langChip }} {{ languageLabel(current.language) }}</span>
              <span class="launcher-chip tabular-nums">
                {{ APP.pane.elapsedChip }} {{ formatElapsed(current.metadata.elapsedMs ?? null) }}
              </span>
              <span v-if="current.metadata.confidence != null" class="launcher-chip tabular-nums">
                {{ APP.pane.confidenceChip }} {{ formatConfidence(current.metadata.confidence) }}
              </span>
            </div>

            <div v-if="failure && errorInfo" class="ocr-banner ocr-banner-danger" role="alert">
              <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
              <div class="min-w-0 flex-1">
                <div class="text-ui font-medium">{{ errorInfo.title }}</div>
                <div class="mt-1 text-caption leading-4">{{ errorInfo.message }}</div>
                <div class="mt-1 text-caption leading-4">{{ errorInfo.hint }}</div>
              </div>
              <button class="launcher-btn ghost" :disabled="busyAny" @click="handleErrorAction">
                {{ errorInfo.actionLabel }}
              </button>
            </div>
            <div v-if="fallbackWarning" class="ocr-banner ocr-banner-warn">
              <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
              <span class="min-w-0 flex-1 text-caption leading-4">{{ fallbackWarning }}</span>
            </div>
            <div v-if="current.metadata.truncated" class="ocr-banner ocr-banner-warn">
              <UiIcon name="info" :size="14" class="mt-1 shrink-0" />
              <span class="min-w-0 flex-1 text-caption leading-4">{{ APP.result.truncated }}</span>
            </div>

            <textarea
              v-model="current.text"
              class="ocr-editor launcher-scroll"
              :placeholder="APP.result.placeholder"
              :aria-label="APP.pane.resultTitle"
              spellcheck="false"
            />
            <div v-if="!current.text.trim()" class="text-caption text-muted">{{ APP.result.emptyText }}</div>

            <div class="ocr-result-actions">
              <button class="launcher-btn primary" :disabled="busyAny || !current.text.trim()" @click="copyResult">
                <UiIcon name="copy" :size="14" />
                {{ APP.pane.copyAll }}
              </button>
              <button
                class="launcher-btn"
                :disabled="busyAny || !current.sourcePath"
                :title="current.sourcePath ? APP.pane.retry : APP.result.historyNoSource"
                @click="rerunCurrent"
              >
                <UiIcon name="refresh" :size="14" />
                {{ APP.pane.retry }}
              </button>
              <button class="launcher-btn ghost" :disabled="busyAny" @click="clearCurrent">
                <UiIcon name="trash" :size="14" />
                {{ APP.pane.clear }}
              </button>
              <span class="flex-1" />
              <span v-if="current.fromHistory" class="text-caption text-faint">{{ APP.result.historyNoSource }}</span>
            </div>
          </div>
        </section>
      </div>

      <PageFooter>
        <span><span class="launcher-kbd">{{ modLabel }}+Enter</span> {{ APP.pane.retry }}</span>
        <span><span class="launcher-kbd">{{ modLabel }}+Shift+S</span> {{ APP.footer.screenshot }}</span>
        <span><span class="launcher-kbd">{{ modLabel }}+Shift+C</span> {{ APP.pane.copyAll }}</span>
        <span class="ml-auto">{{ footerStatus }}</span>
      </PageFooter>
    </template>

    <HistoryDialog
      v-if="inHost && historyOpen"
      :entries="history"
      :save-history="saveHistory"
      @close="historyOpen = false"
      @select="onHistorySelect"
      @remove="removeHistory"
      @clear="clearHistory"
      @update:save-history="onToggleHistory"
    />

    <SettingsDialog
      v-if="inHost && settingsOpen"
      :save-history="saveHistory"
      :has-history="history.length > 0"
      :engine-text="engineText"
      :language-text="currentLanguageText"
      @close="settingsOpen = false"
      @update:save-history="onToggleHistory"
      @clear-history="clearHistory"
      @clean-temp="cleanTemp"
    />
  </AppShell>
</template>
