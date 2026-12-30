import { computed, onUnmounted, ref, watch, type Ref } from 'vue'
import { clipboard, dialog } from '@launcher/api'
import { APP } from '../locales/zh-CN'
import {
  cleanupSessionTemp,
  fetchStatus,
  isScriptFailure,
  recognizeClipboard,
  recognizeFile,
} from '../core/api'
import { errorView, failureFromHostError, makeFailure, type ErrorView } from '../core/errors'
import { retryTargetForSource } from '../core/retry'
import {
  engineLabel,
  formatBytes,
  isChineseLanguage,
  languageLabel,
} from '../core/format'
import { StatsRunner } from '../core/statsRunner'
import { computeStats, type TextStats } from '../core/textStats'
import type {
  BusyKind,
  CurrentResult,
  OcrMetadata,
  OcrResult,
  RetryTarget,
  ScriptFailure,
  SourceKind,
  StatusResult,
} from '../core/types'
import type { ToastLike } from './types'

const IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'bmp', 'webp', 'gif']
const STATS_DEBOUNCE_MS = 120

interface UseOcrOptions {
  toast: ToastLike
  language: Ref<string>
  session: string
  onRecognized?: (result: CurrentResult) => void | Promise<void>
  onLanguageInvalid?: () => void
}

/** OCR 识别逻辑：状态查询、文件/剪贴板识别、结果编辑与复制、错误重试与任务代次管理。 */
export function useOcr(options: UseOcrOptions) {
  const { toast, language, session } = options
  const status = ref<StatusResult | null>(null)
  const statusLoading = ref(false)
  const busy = ref<BusyKind>('')
  const current = ref<CurrentResult | null>(null)
  const failure = ref<ScriptFailure | null>(null)
  const retryTarget = ref<RetryTarget | null>(null)
  const stats = ref<TextStats>({ chars: 0, lines: 0, nonEmptyLines: 0 })

  const statsRunner = new StatsRunner()
  let alive = true
  let taskSeq = 0
  let activeTask = 0
  let statsTimer = 0

  const busyAny = computed(() => busy.value !== '')
  const available = computed(() => status.value?.available === true)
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
  const engineText = computed(() => engineLabel(status.value?.engine))
  const fallbackWarning = computed(() => {
    const cur = current.value
    if (!cur || cur.metadata.fallback !== true) return ''
    const lang = cur.language ?? ''
    if (isChineseLanguage(lang)) return ''
    return APP.result.fallback.replace('{lang}', languageLabel(lang) || lang || 'OCR')
  })

  function clearFailure(): void {
    failure.value = null
    retryTarget.value = null
  }

  function setFailure(error: ScriptFailure, target: RetryTarget): void {
    failure.value = error
    retryTarget.value = target
  }

  function tempBasename(path: string): string {
    const parts = path.split(/[\\/]/)
    return parts[parts.length - 1] ?? ''
  }

  /** 清理当前会话临时图：传 keep 时保留该图（只取纯文件名，后端按会话校验）。 */
  function cleanupOwnTemp(keepPath?: string): void {
    const keep = keepPath ? tempBasename(keepPath) : undefined
    void cleanupSessionTemp(session, keep)
  }

  function resetLanguageIfMissing(next: StatusResult): void {
    if (!next.languages.length || !language.value) return
    const exists = next.languages.some((item) => item.tag.toLowerCase() === language.value.toLowerCase())
    if (!exists) {
      language.value = ''
      options.onLanguageInvalid?.()
    }
  }

  function setStatus(next: StatusResult): void {
    status.value = next
    resetLanguageIfMissing(next)
    if (!next.available || next.error) {
      setFailure(next.error ?? makeFailure('ENGINE_MISSING'), { kind: 'status' })
    } else if (retryTarget.value?.kind === 'status') {
      clearFailure()
    }
  }

  function beginInit(): void {
    busy.value = 'status'
    statusLoading.value = true
    clearFailure()
  }

  function endInit(): void {
    if (!alive) return
    statusLoading.value = false
    if (busy.value === 'status') busy.value = ''
  }

  async function loadStatus(): Promise<void> {
    if (busy.value && busy.value !== 'status') return
    busy.value = 'status'
    statusLoading.value = true
    clearFailure()
    try {
      const next = await fetchStatus()
      if (!alive) return
      setStatus(next)
    } finally {
      if (alive) {
        statusLoading.value = false
        if (busy.value === 'status') busy.value = ''
      }
    }
  }

  function toCurrentResult(result: OcrResult, sourceKind: SourceKind, chosenPath: string, now: number): CurrentResult {
    const metadata: OcrMetadata = result.metadata ?? {}
    const tempPath = typeof metadata.tempPath === 'string' ? metadata.tempPath : ''
    const preview = typeof metadata.preview === 'string' ? metadata.preview : ''
    const state: CurrentResult = {
      text: result.text,
      originalText: result.text,
      engine: result.engine,
      lines: result.lines ?? [],
      metadata,
      sourceKind,
      sourcePath: tempPath || chosenPath,
      preview,
      fromHistory: false,
      recognizedAt: now,
    }
    if (result.language) state.language = result.language
    return state
  }

  function applyResult(result: OcrResult, sourceKind: SourceKind, chosenPath: string, automatic = false): void {
    const metadata: OcrMetadata = result.metadata ?? {}
    const tempPath = typeof metadata.tempPath === 'string' ? metadata.tempPath : ''
    const previousTemp = current.value?.metadata.tempPath
    const state = toCurrentResult(result, sourceKind, chosenPath, Date.now())
    current.value = state
    clearFailure()
    // 新结果成功：释放旧临时图/失败残留，只保留当前会话正在使用的那一张
    if (tempPath || previousTemp) cleanupOwnTemp(tempPath || undefined)
    if (!automatic && options.onRecognized) void Promise.resolve(options.onRecognized(state)).catch(() => undefined)
  }

  function applyHistoryEntry(entry: CurrentResult): void {
    const previousTemp = current.value?.metadata.tempPath
    current.value = entry
    clearFailure()
    if (previousTemp) cleanupOwnTemp(undefined)
  }

  async function recognizeFromPath(path: string, sourceKind: SourceKind, selectedLanguage: string): Promise<void> {
    if (!path) return
    if (busy.value && busy.value !== 'screenshot') return
    const taskId = ++taskSeq
    activeTask = taskId
    clearFailure()
    busy.value = 'recognize'
    const previousTemp = current.value?.metadata.tempPath
    try {
      const result = await recognizeFile(path, selectedLanguage, session)
      if (!alive || taskId !== activeTask) return
      if (isScriptFailure(result)) {
        // 截图尝试失败：本次落盘的临时图无用，清理它但保留上一张结果的原图
        if (sourceKind === 'screenshot') cleanupOwnTemp(previousTemp)
        // 重试目标按来源决定：绝不引用可能已被清理的截图/剪贴板临时图路径
        setFailure(result, retryTargetForSource(sourceKind, path))
        return
      }
      applyResult(result, sourceKind, path)
    } finally {
      if (alive && taskId === activeTask && busy.value === 'recognize') busy.value = ''
    }
  }

  async function pickAndRecognize(): Promise<void> {
    if (busy.value || !available.value) return
    const taskId = ++taskSeq
    activeTask = taskId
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
        if (alive && taskId === activeTask) {
          setFailure(failureFromHostError(error, 'DIALOG_FAILED'), { kind: 'pick' })
        }
        return
      }
      if (!alive || taskId !== activeTask || !path) return
      busy.value = ''
      await recognizeFromPath(path, 'file', language.value)
    } finally {
      if (alive && busy.value === 'pick') busy.value = ''
    }
  }

  async function takeClipboard(mode: 'auto' | 'manual' = 'manual'): Promise<void> {
    if (busy.value || !available.value) return
    if (!status.value?.clipboardRead) {
      if (mode === 'manual') setFailure(makeFailure('CAPABILITY_DENIED', APP.clipboardDenied), { kind: 'status' })
      return
    }
    const taskId = ++taskSeq
    activeTask = taskId
    clearFailure()
    busy.value = 'clipboard'
    try {
      const result = await recognizeClipboard(language.value, session)
      if (!alive || taskId !== activeTask) return
      if (isScriptFailure(result)) {
        if (mode === 'auto' && result.code === 'CLIPBOARD_NO_IMAGE') return
        setFailure(result, { kind: 'clipboard' })
        return
      }
      applyResult(result, 'clipboard', '', mode === 'auto')
    } finally {
      if (alive && taskId === activeTask && busy.value === 'clipboard') busy.value = ''
    }
  }

  function rerunCurrent(): void {
    const cur = current.value
    if (!cur || !cur.sourcePath || busy.value) return
    void recognizeFromPath(cur.sourcePath, cur.sourceKind, language.value)
  }

  function handleErrorAction(screenshotRetry?: () => void): void {
    if (!errorInfo.value || busy.value) return
    if (errorInfo.value.action === 'redetect') {
      void loadStatus()
      return
    }
    const target = retryTarget.value
    if (!target || target.kind === 'status') {
      void loadStatus()
      return
    }
    if (target.kind === 'screenshot') {
      screenshotRetry?.()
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
    if (target.kind === 'file') {
      void recognizeFromPath(target.path, 'file', language.value)
    }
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
      // 宿主未授权或写入失败时，不绕过权限改用浏览器剪贴板。
      copied = false
    }
    if (copied) toast.ok(APP.footer.copied)
    else toast.err(APP.footer.copyFailed)
  }

  function clearCurrent(): void {
    if (busy.value) return
    const hadTemp = Boolean(current.value?.metadata.tempPath)
    current.value = null
    clearFailure()
    if (hadTemp) cleanupOwnTemp(undefined)
  }

  function invalidateTasks(): void {
    taskSeq += 1
    activeTask = 0
  }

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

  onUnmounted(() => {
    alive = false
    invalidateTasks()
    if (statsTimer) window.clearTimeout(statsTimer)
    statsRunner.dispose()
  })

  return {
    status,
    statusLoading,
    busy,
    busyAny,
    available,
    current,
    failure,
    retryTarget,
    errorInfo,
    stats,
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
    handleErrorAction,
    copyResult,
    clearCurrent,
    applyHistoryEntry,
  }
}
