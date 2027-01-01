<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { modLabel } from '@launcher/ui/keys'
import { useTheme } from '@launcher/ui/theme'
import { host, hostUi, storage } from '@launcher/api'
import { APP } from './locales/zh-CN'
import { fetchStatus, isScriptFailure } from './core/api'
import { HISTORY_KEY, PREFS_KEY, parsePrefs } from './core/history'
import { hasChineseLanguage, languageLabel } from './core/format'
import { createSessionId } from './core/ids'
import type { HistoryEntry } from './core/types'
import ImagePreview from './components/ImagePreview.vue'
import ResultEditor from './components/ResultEditor.vue'
import OcrToolbar from './components/OcrToolbar.vue'
import HistoryDialog from './components/HistoryDialog.vue'
import SettingsDialog from './components/SettingsDialog.vue'
import { usePreferences } from './composables/usePreferences'
import { useHistory } from './composables/useHistory'
import { useOcr } from './composables/useOcr'
import { useScreenshot } from './composables/useScreenshot'
import { useShortcuts } from './composables/useShortcuts'
import { useTempSession } from './composables/useTempSession'

const inHost = host.isLauncher()
useTheme()
const toast = useToast()
const session = createSessionId()

const prefs = usePreferences(toast)
const { language, saveHistory, autoClipboard, saving: prefsSaving, applyLoaded, updateLanguage, updateSaveHistory } = prefs
const historyState = useHistory(toast, saveHistory)
const { entries: historyEntries, busy: historyBusy, load: loadHistory, append: appendHistory, remove: removeHistory, clear: clearHistory } = historyState

const ocr = useOcr({
  toast,
  language,
  session,
  onRecognized: (result) => {
    void appendHistory({
      text: result.text,
      language: result.language,
      engine: result.engine,
      source: result.sourceKind,
      elapsedMs: typeof result.metadata.elapsedMs === 'number' ? result.metadata.elapsedMs : undefined,
    })
  },
  onLanguageInvalid: () => {
    void updateLanguage('')
  },
})
const {
  status,
  statusLoading,
  busy,
  busyAny,
  available,
  current,
  failure,
  errorInfo,
  summaryText,
  isEdited,
  imageMetaText,
  engineText,
  fallbackWarning,
  setStatus,
  beginInit,
  endInit,
  loadStatus,
  clearFailure,
  setFailure,
  recognizeFromPath,
  pickAndRecognize,
  takeClipboard,
  rerunCurrent,
  copyResult,
  clearCurrent,
  applyHistoryEntry,
} = ocr

const screenshot = useScreenshot({
  toast,
  inHost,
  language,
  session,
  status,
  available,
  busy,
  clearFailure,
  setFailure,
  recognizeFromPath,
})
const { waitShot, screenNotice, screenshotBlocked, takeScreenshot, cancelScreenshotWait } = screenshot

const tempSession = useTempSession({ inHost, session })
const historyOpen = ref(false)
const settingsOpen = ref(false)
const tempBusy = ref(false)
let alive = true

const languageOptions = computed(() => [
  { value: '', label: status.value?.engine === 'winrt' && hasChineseLanguage(status.value.languages)
    && status.value.languages.some(item => item.canonical === 'en') ? APP.toolbar.mixed : APP.toolbar.languageAuto },
  ...(status.value?.languages ?? []).map((item) => ({ value: item.tag, label: `${item.name}（${item.canonical}）` })),
])
const currentLanguageText = computed(() => {
  if (!language.value) return languageOptions.value[0]?.label ?? APP.toolbar.languageAuto
  return languageLabel(status.value?.languages.find((item) => item.tag === language.value)?.canonical ?? language.value)
})
const canAct = computed(() => inHost && available.value && !busyAny.value && !statusLoading.value)
const languageDisabled = computed(() => !available.value || busyAny.value || statusLoading.value || prefsSaving.value)
const dialogBusy = computed(() => historyBusy.value || prefsSaving.value || tempBusy.value || busyAny.value)
const statusWarning = computed(() => {
  const value = status.value
  if (!value || !value.available || value.languages.length === 0) return ''
  if (language.value || hasChineseLanguage(value.languages)) return ''
  return APP.fallbackLanguageHint.replace('{langs}', value.languages.map((item) => item.canonical).join(' / '))
})
const footerStatus = computed(() => {
  if (!status.value?.available) return APP.title
  return `${APP.footer.offline} · ${APP.footer.engineReady}`
})

const storageUnavailable = Symbol('storageUnavailable')
async function safeStorageGet(key: string): Promise<unknown> {
  try {
    return await storage.get(key)
  } catch {
    return storageUnavailable
  }
}

async function initHost(): Promise<void> {
  beginInit()
  const [prefsRaw, historyRaw, statusResult] = await Promise.all([
    safeStorageGet(PREFS_KEY),
    safeStorageGet(HISTORY_KEY),
    fetchStatus(),
  ])
  if (!alive) return
  applyLoaded(parsePrefs(prefsRaw))
  loadHistory(historyRaw)
  setStatus(statusResult)
  endInit()
  syncFooter()
  let manual = false
  try {
    manual = JSON.parse(new URLSearchParams(location.search).get('args') ?? '{}')?.source === 'clipboard'
  } catch { /* 普通打开按用户偏好处理 */ }
  if (statusResult.clipboardRead && (manual || (prefsRaw !== storageUnavailable && autoClipboard.value)) && !failure.value &&
      !current.value && !historyOpen.value && !settingsOpen.value) {
    await takeClipboard(manual ? 'manual' : 'auto')
  }
}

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

function onLanguageChange(value: string | number): void {
  void updateLanguage(String(value))
}

function onToggleHistory(value: boolean): void {
  void updateSaveHistory(value)
}

function onTextUpdate(value: string): void {
  const cur = current.value
  if (cur) cur.text = value
}

function onHistorySelect(entry: HistoryEntry): void {
  historyOpen.value = false
  applyHistoryEntry({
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
  })
}

function onHistoryRemove(id: string): void {
  void removeHistory(id)
}

async function onClearHistory(): Promise<void> {
  const outcome = await clearHistory()
  if (outcome === 'cleared') toast.ok(APP.history.clearedToast)
  else if (outcome === 'empty') toast.info(APP.settings.noHistoryToast)
}

async function onCleanTemp(): Promise<void> {
  if (tempBusy.value) return
  tempBusy.value = true
  try {
    const report = await tempSession.clean()
    if (!alive) return
    if (isScriptFailure(report)) {
      toast.err(report.message || APP.settings.cleanTempFailedToast)
      return
    }
    const cur = current.value
    if (cur?.metadata.tempPath && cur.sourcePath === cur.metadata.tempPath) {
      cur.sourcePath = ''
      delete cur.metadata.tempPath
    }
    if (report.failed > 0) {
      toast.err(
        APP.settings.cleanTempPartialToast
          .replace('{removed}', String(report.removed))
          .replace('{failed}', String(report.failed)),
      )
    } else {
      toast.ok(APP.settings.cleanedTempToast.replace('{n}', String(report.removed)))
    }
  } finally {
    tempBusy.value = false
  }
}

function onErrorAction(): void {
  ocr.handleErrorAction(() => {
    void takeScreenshot()
  })
}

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

function cleanupOnExit(): void {
  if (!inHost) return
  // 关闭/离开页面时尽力清理当前会话临时图；异常退出的残留由下次启动 sweep 兜底
  tempSession.cleanup()
}

useShortcuts({
  blocked: () => !inHost || historyOpen.value || settingsOpen.value,
  onScreenshot: () => {
    void takeScreenshot()
  },
  onCopy: () => {
    void copyResult()
  },
  onRerun: () => {
    if (current.value?.sourcePath) rerunCurrent()
  },
})

onMounted(() => {
  window.addEventListener('pagehide', cleanupOnExit)
  if (inHost) {
    tempSession.start()
    void initHost()
  }
})

onUnmounted(() => {
  alive = false
  window.removeEventListener('pagehide', cleanupOnExit)
  if (inHost) {
    tempSession.stop()
    cleanupOnExit()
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
          <span v-if="historyEntries.length" class="tabular-nums">{{ historyEntries.length }}</span>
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
      <OcrToolbar
        :busy="busy"
        :can-act="canAct"
        :clipboard-read="status?.clipboardRead === true"
        :wait-shot="waitShot"
        :screenshot-blocked="screenshotBlocked"
        :screenshot-hint="screenNotice"
        :language="language"
        :language-options="languageOptions"
        :language-disabled="languageDisabled"
        @screenshot="() => void takeScreenshot()"
        @cancel-shot="cancelScreenshotWait"
        @pick="() => void pickAndRecognize()"
        @clipboard="() => void takeClipboard()"
        @update:language="onLanguageChange"
      />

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
              <button class="launcher-btn primary" :disabled="busyAny" @click="onErrorAction">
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
              :disabled="screenshotBlocked"
              :title="screenNotice || APP.empty.primary"
              @click="() => void takeScreenshot()"
            >
              <UiIcon name="camera" :size="14" />
              {{ APP.empty.primary }}
            </button>
          </template>
        </EmptyState>
      </div>

      <div v-else class="ocr-workspace">
        <ImagePreview :current="current" :is-edited="isEdited" :image-meta-text="imageMetaText" />
        <ResultEditor
          :current="current"
          :busy-any="busyAny"
          :is-recognizing="busy === 'recognize'"
          :summary-text="summaryText"
          :error-info="errorInfo"
          :fallback-warning="fallbackWarning"
          @update:text="onTextUpdate"
          @copy="() => void copyResult()"
          @rerun="rerunCurrent"
          @clear="clearCurrent"
          @error-action="onErrorAction"
        />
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
      :entries="historyEntries"
      :save-history="saveHistory"
      :busy="dialogBusy"
      @close="historyOpen = false"
      @select="onHistorySelect"
      @remove="onHistoryRemove"
      @clear="() => void onClearHistory()"
      @update:save-history="onToggleHistory"
    />

    <SettingsDialog
      v-if="inHost && settingsOpen"
      :auto-clipboard="autoClipboard"
      :clipboard-read="status?.clipboardRead === true"
      @update:auto-clipboard="prefs.updateAutoClipboard"
      :save-history="saveHistory"
      :has-history="historyEntries.length > 0"
      :engine-text="engineText"
      :language-text="currentLanguageText"
      :busy="dialogBusy"
      @close="settingsOpen = false"
      @update:save-history="onToggleHistory"
      @clear-history="() => void onClearHistory()"
      @clean-temp="() => void onCleanTemp()"
    />
  </AppShell>
</template>
