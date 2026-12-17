<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { useToast } from '@launcher/ui/toast'
import { matchKey, modLabel } from '@launcher/ui/keys'
import { exec, host, hostUi, shell, storage } from '@launcher/api'
import type {
  EnvResult,
  ExportResult,
  Features,
  Issue,
  ListResult,
  PauseResult,
  ProbeResult,
  RecentFile,
  RecordFormat,
  RecordMode,
  ShotMode,
  ShotResult,
  StartResult,
  StatusResult,
  StopResult,
} from './core/recorder'
import {
  FALLBACK_FEATURES,
  SHOT_MODES,
  backendLabel,
  canTrimOrGif,
  formatBytes,
  formatClock,
  formatTrimSec,
  formatWhen,
  issueFromStart,
  issueFromStatusEnd,
  modeLabel,
  nextPollDelay,
  phaseLabel,
  recordModes,
  shotArgs,
  startArgs,
} from './core/recorder'

const SETTINGS_KEY = 'screen-recorder:settings'
/** rec-start 会探活后端 + 区域选择框可能需等用户拖选，给足超时 */
const START_TIMEOUT = 60_000
const STOP_TIMEOUT = 45_000
const SHOT_TIMEOUT = 120_000
const EXPORT_TIMEOUT = 180_000

const mode = ref<RecordMode>('region')
const format = ref<RecordFormat>('mp4')
const fps = ref(60)
const delaySec = ref(0)
const maxMinutes = ref(0)
const audio = ref(false)
const systemAudio = ref(false)
const clicks = ref(false)
const cursor = ref(true)
const hud = ref(true)
const copyShotToClipboard = ref(true)
const dirText = ref('')
const recentKind = ref<'video' | 'image'>('video')

const env = ref<EnvResult | null>(null)
const recording = ref<StatusResult | null>(null)
const lastShot = ref<ShotResult | null>(null)
const recent = ref<RecentFile[]>([])
const recentDir = ref('')
const busy = ref(false)
const now = ref(Date.now())
const sampledAt = ref(Date.now())
const issue = ref<Issue | null>(null)
const toast = useToast()

/* ------------------------------------------------------------- 轻量裁剪 / 转 GIF 弹窗 */
const editorFile = ref<RecentFile | null>(null)
const editorLoading = ref(false)
const editorExporting = ref<'trim' | 'gif' | null>(null)
const editorProbe = ref<ProbeResult | null>(null)
const trimStartSec = ref(0)
const trimEndSec = ref(0)
const activePreviewUrl = ref('')
const gifFps = ref(12)
const gifMaxWidth = ref(960)

const gifFpsOptions = [10, 12, 15, 24].map((value) => ({ value, label: `${value} fps` }))
const gifWidthOptions = [
  { value: 720, label: '720 px（轻巧）' },
  { value: 960, label: '960 px（推荐）' },
  { value: 1280, label: '1280 px（高清）' },
]

const totalEditorSec = computed(() => Math.max(0.1, (editorProbe.value?.durationMs ?? 0) / 1000))
const trimSpanSec = computed(() => Math.max(0.1, trimEndSec.value - trimStartSec.value))

/* ------------------------------------------------------------- 能力矩阵与选项 */

const features = computed<Features>(() => env.value?.features ?? FALLBACK_FEATURES)
const modes = computed(() => recordModes(features.value))
const fpsOptions = computed(() => {
  const list = features.value.fpsOptions.length ? features.value.fpsOptions : [30, 60]
  return list.map((value) => ({ value, label: `${value} fps` }))
})
const formatOptions = computed(() => {
  const list: Array<{ value: RecordFormat; label: string }> = [{ value: 'mp4', label: 'MP4 视频' }]
  if (features.value.gifExport && env.value?.backend === 'screencapturekit') {
    list.push({ value: 'gif', label: 'GIF 动图' })
  }
  return list
})
const delayOptions = [0, 3, 5, 10].map((value) => ({ value, label: value === 0 ? '不延迟' : `${value} 秒倒计时` }))
const limitOptions = [0, 1, 5, 10, 30].map((value) => ({ value, label: value === 0 ? '不限时' : `最长 ${value} 分钟` }))
const recentKinds = [
  { value: 'video' as const, label: '录制' },
  { value: 'image' as const, label: '截图' },
]

const isRecording = computed(() => recording.value?.recording === true)
const isPreCapture = computed(() => {
  const phase = recording.value?.phase
  if (phase === 'picking' || phase === 'countdown') return true
  return isRecording.value && recording.value?.interactive === true && !recording.value?.size && !phase
})
const grantedCaps = ref<string[] | null>(null)
const hasExec = computed(() => grantedCaps.value === null || grantedCaps.value.includes('exec.spawn'))
const ready = computed(() => env.value?.ready !== false)
const isInteractive = computed(() => mode.value !== 'full')
const delayUsable = computed(() => !isRecording.value && (!isInteractive.value || features.value.delayInInteractive))
const maxSeconds = computed(() => (maxMinutes.value > 0 ? maxMinutes.value * 60_000 : 0))

const elapsed = computed(() => {
  const state = recording.value
  if (!state?.startedAt || isPreCapture.value) return 0
  if (state.paused || state.phase === 'paused') return state.activeMs ?? 0
  if (state.activeMs === undefined) return Math.max(0, now.value - state.startedAt)
  return state.activeMs + Math.max(0, now.value - sampledAt.value)
})
const remaining = computed(() => (maxSeconds.value > 0 ? Math.max(0, maxSeconds.value - elapsed.value) : 0))
const currentMode = computed(() => modes.value.find((item) => item.value === mode.value))
const canOpenEditor = computed(() => features.value.trimExport || features.value.gifExport)

const backendLine = computed(() => {
  const tail = `${currentMode.value?.hint ?? ''}。停止时自动收尾写盘，产物保存在目标目录中。`
  return env.value?.backend ? `当前引擎：${backendLabel(env.value.backend)}。${tail}` : tail
})

function openEnvSettings(): void {
  const url = env.value?.settingsUrl
  if (!url) return
  void shell.openUrl(url).catch(() => toast.err('打不开系统设置'))
}

function openMicSettings(): void {
  const url = env.value?.micSettingsUrl
  if (!url) {
    toast.info('到系统设置的隐私页里给 Chassis 麦克风权限')
    return
  }
  void shell.openUrl(url).catch(() => toast.err('打不开系统设置'))
}

/* ------------------------------------------------------------- 脚本调用 */

async function run<T>(command: string, args: Record<string, unknown>, timeoutMs: number): Promise<T | null> {
  if (!host.isLauncher()) {
    toast.err('当前不在启动台中运行，脚本命令不可用')
    return null
  }
  return (await exec.run({ command, args, timeoutMs }).catch((err: unknown) => {
    const message = err instanceof Error ? err.message : String(err)
    toast.err(`脚本调用失败：${message}`)
    return null
  })) as T | null
}

async function refreshEnv(request = false): Promise<void> {
  const result = await run<EnvResult>('rec-permission', { request }, 20_000)
  if (!result) return
  env.value = result
  if (result.features?.fpsOptions.length && !result.features.fpsOptions.includes(fps.value)) {
    fps.value = result.features.fpsOptions.includes(60) ? 60 : result.features.fpsOptions[0]
  }
  if (!result.features?.gifExport && format.value === 'gif') {
    format.value = 'mp4'
  }
  if (request) {
    toast[result.granted ? 'ok' : 'info'](
      result.granted ? '屏幕录制权限已就绪' : '系统会弹一次提示；之前拒过的话需要到系统设置里手动勾选',
    )
  }
}

async function refreshRecent(): Promise<void> {
  const result = await run<ListResult>(
    'rec-list',
    { kind: recentKind.value, limit: 10, dir: dirText.value.trim() || undefined },
    15_000,
  )
  if (!result) return
  recent.value = result.files ?? []
  recentDir.value = result.dir ?? ''
}

/* ------------------------------------------------------------- 录制 */

async function startRecording(overrides: Partial<Parameters<typeof startArgs>[0]> = {}): Promise<void> {
  if (busy.value || isRecording.value) return
  if (!ready.value) {
    issue.value = { tone: 'error', message: env.value?.readyHint ?? '录制依赖没就绪', actions: [{ id: 'open-dep', label: '怎么办' }] }
    return
  }
  const targetMode = overrides.mode ?? mode.value
  const targetFormat = overrides.format ?? format.value
  const shouldHideHost = host.isLauncher() && (targetMode !== 'full' || delaySec.value > 0 || features.value.floatingHud)

  busy.value = true
  issue.value = null
  if (shouldHideHost) {
    // 选区 / 倒计时 / 悬浮条启动前先收起启动台，避免遮住屏幕
    await hostUi.hide().catch(() => undefined)
  }

  const result = await run<StartResult>(
    'rec-start',
    startArgs({
      mode: targetMode,
      delaySec: delaySec.value,
      maxMinutes: maxMinutes.value,
      audio: audio.value,
      systemAudio: features.value.systemAudio ? systemAudio.value : false,
      clicks: clicks.value,
      cursor: cursor.value,
      fps: fps.value,
      format: targetFormat,
      hud: features.value.floatingHud ? hud.value : false,
      dir: dirText.value,
      ...overrides,
    }),
    START_TIMEOUT,
  )
  busy.value = false
  if (!result?.ok) {
    issue.value = issueFromStart(result, env.value?.platform === 'macos')
    if (result?.needsPermission) await refreshEnv()
    return
  }
  recording.value = {
    recording: true,
    path: result.path,
    startedAt: result.startedAt,
    interactive: result.interactive,
    mode: targetMode,
    seconds: result.seconds ?? null,
    backend: result.backend,
    audio: result.audio,
    systemAudio: result.systemAudio,
    fps: result.fps,
    format: result.format,
    phase: result.phase ?? (result.interactive ? 'picking' : 'recording'),
    paused: false,
  }
  sampledAt.value = Date.now()
  toast.ok(result.interactive ? '请框选区域或窗口，选完后自动开录' : '开始录制')
  schedulePoll()
}

async function togglePause(): Promise<void> {
  const state = recording.value
  if (busy.value || !isRecording.value || !state) return
  busy.value = true
  const result = await run<PauseResult>('rec-pause', { action: state.paused ? 'resume' : 'pause' }, STOP_TIMEOUT)
  busy.value = false
  if (!result?.ok) {
    toast.err(result?.error ?? '暂停切换失败')
    await pollStatus()
    return
  }
  state.paused = result.paused === true
  state.phase = state.paused ? 'paused' : 'recording'
  state.activeMs = result.activeMs
  sampledAt.value = Date.now()
  now.value = Date.now()
  const detail = features.value.truePause ? '暂停段不会进入成片' : '画面冻在最后一帧'
  toast[state.paused ? 'info' : 'ok'](state.paused ? `已暂停（${detail}）` : '继续录制')
}

async function stopRecording(): Promise<void> {
  if (busy.value) return
  busy.value = true
  const result = await run<StopResult>('rec-stop', {}, STOP_TIMEOUT)
  busy.value = false
  recording.value = null
  if (!result?.ok) {
    issue.value = {
      tone: 'info',
      message: result?.error ?? '停止失败',
      detail: result?.detail ?? undefined,
    }
    return
  }
  issue.value = null
  toast.ok(`已保存：${formatBytes(result.size)} · ${formatClock(result.durationMs ?? 0)}`)
  recentKind.value = 'video'
  await refreshRecent()
}

/* ------------------------------------------------------------- 截图 */

async function takeShot(shot: ShotMode): Promise<void> {
  if (busy.value) return
  busy.value = true
  if (host.isLauncher() && (shot === 'region' || shot === 'window' || delaySec.value > 0)) {
    await hostUi.hide().catch(() => undefined)
  }
  const result = await run<ShotResult>(
    'rec-shot',
    shotArgs({
      mode: shot,
      delaySec: delaySec.value,
      cursor: cursor.value,
      copyToClipboard: copyShotToClipboard.value,
      dir: dirText.value,
    }),
    SHOT_TIMEOUT,
  )
  busy.value = false
  if (!result?.ok) {
    if (result?.cancelled) {
      toast.info('截图已取消')
      return
    }
    issue.value = {
      tone: 'error',
      message: result?.error ?? '截图失败',
      detail: result?.detail?.trim() ? result.detail.trim() : undefined,
      actions: result?.code === 'PERMISSION' ? [{ id: 'settings', label: '打开系统设置' }] : undefined,
    }
    return
  }
  issue.value = null
  lastShot.value = result
  if (result.delegated) {
    toast.ok(result.note ?? '已交给系统截图工具')
    window.setTimeout(() => void refreshRecent(), 1500)
    return
  }
  if (result.clipboard && !result.path) {
    toast.ok('截图已进剪贴板')
    return
  }
  const suffix = result.clipboard ? '（已同步复制到剪贴板）' : ''
  toast.ok(`截图已保存：${formatBytes(result.size)}${suffix}`)
  recentKind.value = 'image'
  await refreshRecent()
}

/* ------------------------------------------------------------- 轻量预览 / 裁剪 / 转 GIF */

async function openEditor(file: RecentFile): Promise<void> {
  editorFile.value = file
  editorProbe.value = null
  editorLoading.value = true
  editorExporting.value = null
  activePreviewUrl.value = ''
  trimStartSec.value = 0
  trimEndSec.value = 0

  const res = await run<ProbeResult>('rec-export', { action: 'probe', inputPath: file.path }, 30_000)
  editorLoading.value = false
  if (!res?.ok) {
    toast.err(res?.error ?? '读取视频信息失败')
    editorFile.value = null
    return
  }
  editorProbe.value = res
  const totalSec = Math.max(0.1, (res.durationMs ?? 0) / 1000)
  trimStartSec.value = 0
  trimEndSec.value = Number(totalSec.toFixed(1))
  activePreviewUrl.value = res.previewDataUrl ?? res.thumbnails?.[0]?.dataUrl ?? ''
}

function closeEditor(): void {
  if (editorExporting.value) return
  editorFile.value = null
}

function onTrimStartInput(event: Event): void {
  const val = Number((event.target as HTMLInputElement).value)
  trimStartSec.value = Math.min(val, Math.max(0, Number((trimEndSec.value - 0.1).toFixed(1))))
  syncPreviewToSec(trimStartSec.value)
}

function onTrimEndInput(event: Event): void {
  const val = Number((event.target as HTMLInputElement).value)
  trimEndSec.value = Math.max(val, Math.min(totalEditorSec.value, Number((trimStartSec.value + 0.1).toFixed(1))))
  syncPreviewToSec(trimEndSec.value)
}

function syncPreviewToSec(targetSec: number): void {
  const thumbs = editorProbe.value?.thumbnails ?? []
  if (!thumbs.length) return
  let nearest = thumbs[0]
  let best = Math.abs(thumbs[0].timeSec - targetSec)
  for (const item of thumbs) {
    const diff = Math.abs(item.timeSec - targetSec)
    if (diff < best) {
      best = diff
      nearest = item
    }
  }
  activePreviewUrl.value = nearest.dataUrl
}

function selectThumb(timeSec: number, dataUrl: string): void {
  activePreviewUrl.value = dataUrl
  // 点击缩略图快速对齐距离更近的那一端手柄
  const distStart = Math.abs(timeSec - trimStartSec.value)
  const distEnd = Math.abs(timeSec - trimEndSec.value)
  if (distStart <= distEnd) {
    trimStartSec.value = Math.min(Number(timeSec.toFixed(1)), Math.max(0, Number((trimEndSec.value - 0.1).toFixed(1))))
  } else {
    trimEndSec.value = Math.max(Number(timeSec.toFixed(1)), Number((trimStartSec.value + 0.1).toFixed(1)))
  }
}

async function runExport(kind: 'trim' | 'gif'): Promise<void> {
  const file = editorFile.value
  if (!file || editorExporting.value) return
  editorExporting.value = kind
  const args: Record<string, unknown> = {
    action: kind,
    inputPath: file.path,
    startSec: trimStartSec.value,
    endSec: trimEndSec.value,
  }
  if (kind === 'gif') {
    args.fps = gifFps.value
    args.maxWidth = gifMaxWidth.value
  }
  const res = await run<ExportResult>('rec-export', args, EXPORT_TIMEOUT)
  editorExporting.value = null
  if (!res?.ok) {
    toast.err(res?.error ?? (kind === 'gif' ? '导出 GIF 失败' : '裁剪失败'))
    return
  }
  toast.ok(
    kind === 'gif'
      ? `GIF 已导出：${formatBytes(res.size)}`
      : `裁剪完成：${formatBytes(res.size)}`,
  )
  recentKind.value = 'video'
  await refreshRecent()
  editorFile.value = null
  if (res.path) {
    void reveal(res.path)
  }
}

/* ------------------------------------------------------------- 问题横幅的动作 */

function runIssueAction(id: NonNullable<Issue['actions']>[number]['id']): void {
  switch (id) {
    case 'settings':
      openEnvSettings()
      break
    case 'mic-settings':
      openMicSettings()
      break
    case 'retry-silent':
      audio.value = false
      void startRecording({ audio: false })
      break
    case 'stop':
      issue.value = null
      void stopRecording()
      break
    case 'open-dep':
      void shell
        .openUrl('https://www.gyan.dev/ffmpeg/builds/')
        .catch(() => toast.info('装 ffmpeg：winget install Gyan.FFmpeg，然后重启启动台'))
      break
    case 'reveal':
      issue.value = null
      break
  }
}

/* ------------------------------------------------------------- 文件操作 */

async function reveal(path: string): Promise<void> {
  await shell.reveal(path).catch(() => toast.err('在文件管理器中显示失败'))
}

async function openPath(path: string): Promise<void> {
  await shell.openPath(path).catch(() => toast.err('打开失败'))
}

/* ------------------------------------------------------------- 轮询与持久化 */

let pollTimer = 0
let clockTimer = 0

function schedulePoll(): void {
  window.clearTimeout(pollTimer)
  if (!isRecording.value) return
  const delay = nextPollDelay(recording.value?.startedAt ? Date.now() - recording.value.startedAt : 0)
  pollTimer = window.setTimeout(() => void pollStatus(), delay)
}

async function pollStatus(): Promise<void> {
  const wasRecording = isRecording.value
  const result = await run<StatusResult>('rec-status', {}, 10_000)
  if (!result) {
    schedulePoll()
    return
  }
  now.value = Date.now()
  if (result.recording) {
    recording.value = result
    sampledAt.value = now.value
    schedulePoll()
    return
  }
  recording.value = null
  if (result.orphan) {
    issue.value = {
      tone: 'error',
      message: '系统里还有一段录制在跑，但插件的记录丢了',
      actions: [{ id: 'stop', label: '把它停掉' }],
    }
    return
  }
  if (wasRecording) {
    const problem = issueFromStatusEnd(result)
    if (problem) {
      issue.value = problem
    } else if (result.last) {
      toast.ok('录制结束，文件已保存')
      recentKind.value = 'video'
      void refreshRecent()
    }
  } else if (result.last) {
    recentKind.value = 'video'
    void refreshRecent()
  }
}

let settingsTimer = 0

function saveSettings(): void {
  window.clearTimeout(settingsTimer)
  settingsTimer = window.setTimeout(() => {
    void storage
      .set(SETTINGS_KEY, {
        mode: mode.value,
        format: format.value,
        fps: fps.value,
        delaySec: delaySec.value,
        maxMinutes: maxMinutes.value,
        audio: audio.value,
        systemAudio: systemAudio.value,
        clicks: clicks.value,
        cursor: cursor.value,
        hud: hud.value,
        copyShotToClipboard: copyShotToClipboard.value,
        dirText: dirText.value,
      })
      .catch(() => undefined)
  }, 300)
}

watch(
  [mode, format, fps, delaySec, maxMinutes, audio, systemAudio, clicks, cursor, hud, copyShotToClipboard, dirText],
  saveSettings,
)
watch(recentKind, () => void refreshRecent())
watch(modes, (list) => {
  if (!list.some((item) => item.value === mode.value)) mode.value = 'full'
})

/* ------------------------------------------------------------- 快捷键 */

function onKeydown(event: KeyboardEvent): void {
  if (editorFile.value) return
  if (matchKey(event, 'Mod+Enter')) {
    event.preventDefault()
    if (isRecording.value) void stopRecording()
    else void startRecording()
    return
  }
  if (matchKey(event, 'Mod+Shift+S')) {
    event.preventDefault()
    void takeShot('region')
  }
}

/* ------------------------------------------------------------- 宿主 footer */

async function syncFooter(): Promise<void> {
  await hostUi
    .setFooter([
      {
        type: 'button',
        id: 'toggle',
        label: isRecording.value ? '停止并保存' : '开始录制',
        icon: isRecording.value ? 'Save' : 'Power',
        keys: [`${modLabel}+Enter`],
        onClick: () => (isRecording.value ? void stopRecording() : void startRecording()),
      },
      { type: 'button', id: 'shot', label: '框选截图', icon: 'Maximize', keys: [`${modLabel}+Shift+S`], onClick: () => void takeShot('region') },
      {
        type: 'action-panel',
        id: 'more',
        label: '更多',
        icon: 'SlidersHorizontal',
        keys: [`${modLabel}+K`],
        title: '录屏助手',
        items: [
          { id: 'video-dir', name: '打开保存文件夹', icon: 'Folder', onSelect: () => recentDir.value && void openPath(recentDir.value) },
          { id: 'permission', name: '申请屏幕录制权限', icon: 'ShieldCheck', onSelect: () => void refreshEnv(true) },
          ...(env.value?.settingsUrl
            ? [{ id: 'settings', name: '打开系统设置（屏幕录制）', icon: 'Settings', onSelect: () => openEnvSettings() }]
            : []),
          { id: 'refresh', name: '刷新最近产物', icon: 'Refresh', onSelect: () => void refreshRecent() },
        ],
      },
    ])
    .catch(() => undefined)
}

watch(isRecording, () => void syncFooter())

/* ------------------------------------------------------------- 生命周期 */

onMounted(async () => {
  window.addEventListener('keydown', onKeydown)
  grantedCaps.value = (await host.info().catch(() => null))?.capabilities ?? null
  const saved = await storage.get<Record<string, unknown>>(SETTINGS_KEY).catch(() => undefined)
  if (saved) {
    if (typeof saved.mode === 'string') mode.value = saved.mode as RecordMode
    if (saved.format === 'mp4' || saved.format === 'gif') format.value = saved.format
    if (typeof saved.fps === 'number' && [30, 60, 120].includes(saved.fps)) fps.value = saved.fps
    if (typeof saved.delaySec === 'number') delaySec.value = saved.delaySec
    if (typeof saved.maxMinutes === 'number') maxMinutes.value = saved.maxMinutes
    audio.value = saved.audio === true
    systemAudio.value = saved.systemAudio === true
    clicks.value = saved.clicks === true
    cursor.value = saved.cursor !== false
    hud.value = saved.hud !== false
    copyShotToClipboard.value = saved.copyShotToClipboard !== false
    if (typeof saved.dirText === 'string') dirText.value = saved.dirText
  }
  await refreshEnv()
  if (!modes.value.some((item) => item.value === mode.value)) mode.value = 'full'
  await refreshRecent()
  await pollStatus()
  clockTimer = window.setInterval(() => {
    if (isRecording.value) now.value = Date.now()
  }, 500)
  void syncFooter()
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  window.clearTimeout(pollTimer)
  window.clearInterval(clockTimer)
  window.clearTimeout(settingsTimer)
})
</script>

<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="video" :size="16" class="text-accentink" />
      <span class="text-body font-semibold">录屏助手</span>
      <button
        v-if="env?.supported"
        class="launcher-chip"
        :class="env?.granted ? 'text-success' : 'text-danger'"
        :title="env?.hint || '点击申请 / 检查屏幕录制权限'"
        @click="refreshEnv(true)"
      >
        <UiIcon name="shield" :size="11" />
        {{ env === null ? '检查环境…' : env.granted ? '已授权' : '缺屏幕录制权限' }}
      </button>
      <span v-if="env?.backend" class="launcher-chip text-muted" :title="'当前引擎：' + backendLabel(env.backend)">
        {{ backendLabel(env.backend) }}
      </span>
      <div class="ml-auto flex items-center gap-2">
        <button v-if="env && !env.granted && env.supported" class="launcher-btn ghost" @click="openEnvSettings">
          <UiIcon name="external" :size="13" />
          打开系统设置
        </button>
        <button class="launcher-btn ghost" @click="refreshRecent">
          <UiIcon name="refresh" :size="13" />
          刷新
        </button>
      </div>
    </PageHeader>

    <div v-if="!hasExec" class="rec-danger-surface border-b border-line px-3 py-2 text-caption">
      没有拿到 <span class="launcher-kbd">exec.spawn</span> 能力，录屏 / 截图都跑不起来 —— 到设置页的插件管理里重新授权（或重装本插件）。
    </div>

    <div v-else class="launcher-scroll min-h-0 flex-1 px-4 py-3">
      <!-- 需要处理的事：权限 / 依赖 / 孤儿进程 / 失败原因 -->
      <section
        v-if="issue"
        class="mb-3 rounded-lg border px-3 py-2"
        :class="issue.tone === 'error' ? 'rec-danger-surface border-danger/60' : 'border-line bg-panel'"
      >
        <div class="flex items-start gap-2">
          <UiIcon :name="issue.tone === 'error' ? 'alert' : 'info'" :size="14" class="mt-1 shrink-0" />
          <div class="min-w-0 flex-1">
            <p class="text-ui">{{ issue.message }}</p>
            <pre v-if="issue.detail" class="mt-1 max-h-24 overflow-auto whitespace-pre-wrap text-caption leading-4 text-muted">{{ issue.detail }}</pre>
            <div v-if="issue.actions?.length" class="mt-2 flex flex-wrap items-center gap-2">
              <button v-for="action in issue.actions" :key="action.id" class="launcher-btn ghost" @click="runIssueAction(action.id)">
                {{ action.label }}
              </button>
              <button class="launcher-btn ghost ml-auto" @click="issue = null">知道了</button>
            </div>
          </div>
        </div>
      </section>

      <div v-if="!ready" class="mb-3 rounded-lg border border-line bg-panel px-3 py-2 text-caption text-muted">
        {{ env?.readyHint }}（截图不受影响）
      </div>

      <!-- 录制中会话卡 -->
      <section v-if="isRecording" class="mb-3 rounded-lg border border-line bg-panel px-4 py-3">
        <div class="flex items-center gap-2">
          <span class="rec-dot h-2 w-2 rounded-full bg-danger" />
          <span class="text-ui font-semibold text-danger">
            {{ phaseLabel(recording?.phase, recording?.paused) }} · {{ modeLabel(recording?.mode ?? mode) }}
          </span>
          <span v-if="recording?.fps" class="launcher-chip tabular-nums text-muted">{{ recording.fps }} fps</span>
          <span v-if="recording?.format" class="launcher-chip uppercase text-muted">{{ recording.format }}</span>
          <span v-if="!isPreCapture" class="rec-clock ml-auto">{{ formatClock(elapsed) }}</span>
        </div>
        <div class="mt-2 flex flex-wrap items-center gap-2 text-caption text-muted">
          <span class="min-w-0 flex-1 truncate" :title="recording?.path ?? ''">{{ recording?.path }}</span>
          <span v-if="recording?.systemAudio" class="launcher-chip">系统声音</span>
          <span v-if="recording?.audio" class="launcher-chip">{{ recording?.micMuted ? '麦克风已静音' : '麦克风' }}</span>
          <span v-if="recording?.size" class="tabular-nums">{{ formatBytes(recording?.size) }}</span>
          <span v-if="maxSeconds && !isPreCapture" class="tabular-nums">{{ '剩余 ' + formatClock(remaining) }}</span>
        </div>
        <div class="mt-3 flex flex-wrap items-center gap-2">
          <button class="launcher-btn primary" :disabled="busy" @click="stopRecording">
            <UiIcon name="stop" :size="12" />
            停止并保存
          </button>
          <button v-if="!isPreCapture" class="launcher-btn ghost" :disabled="busy" @click="togglePause">
            <UiIcon :name="recording?.paused ? 'play' : 'pause'" :size="12" />
            {{ recording?.paused ? '继续录制' : '暂停录制' }}
          </button>
          <button class="launcher-btn ghost" @click="recording?.path && reveal(recording.path)">
            <UiIcon name="folder" :size="12" />
            定位文件
          </button>
          <span v-if="features.floatingHud" class="ml-auto text-caption text-muted">屏幕上的悬浮控制条与托盘菜单已实时同步</span>
        </div>
      </section>

      <!-- 录制模式 -->
      <section class="mb-3">
        <h2 class="mb-2 text-caption font-semibold text-muted">录制方式</h2>
        <div class="rec-mode-grid" :class="modes.length > 2 ? 'rec-mode-grid-3' : 'rec-mode-grid-2'">
          <button
            v-for="item in modes"
            :key="item.value"
            class="flex flex-col items-start gap-1 rounded-lg border px-3 py-2 text-left"
            :class="mode === item.value ? 'border-accent bg-active' : 'border-line bg-panel hover:bg-hover'"
            :disabled="isRecording"
            @click="mode = item.value"
          >
            <span class="flex items-center gap-2 text-ui font-medium" :class="mode === item.value ? 'text-accentink' : ''">
              <UiIcon :name="item.icon" :size="14" />
              {{ item.label }}
            </span>
            <span class="text-caption leading-4 text-muted">{{ item.hint }}</span>
          </button>
        </div>
      </section>

      <!-- 录制参数与音频/视觉选项 -->
      <section class="mb-3 rounded-lg border border-line bg-panel px-4 py-3">
        <div class="flex flex-wrap items-center gap-2 text-caption text-muted">
          <div class="w-28">
            <UiSelect
              :model-value="format"
              :options="formatOptions"
              :disabled="isRecording || formatOptions.length <= 1"
              @update:model-value="(value) => (format = String(value) as RecordFormat)"
            />
          </div>
          <div v-if="fpsOptions.length" class="w-24">
            <UiSelect
              :model-value="fps"
              :options="fpsOptions"
              :disabled="isRecording"
              @update:model-value="(value) => (fps = Number(value))"
            />
          </div>
          <div class="w-28" :title="delayUsable ? '' : '当前后端在交互模式下不支持延迟'">
            <UiSelect
              :model-value="delaySec"
              :options="delayOptions"
              :disabled="!delayUsable"
              @update:model-value="(value) => (delaySec = Number(value))"
            />
          </div>
          <div class="w-32">
            <UiSelect
              :model-value="maxMinutes"
              :options="limitOptions"
              :disabled="isRecording"
              @update:model-value="(value) => (maxMinutes = Number(value))"
            />
          </div>
          <input v-model="dirText" class="launcher-input ml-auto w-48" :disabled="isRecording" placeholder="保存目录（留空=默认目录）" />
        </div>

        <div class="mt-3 flex flex-wrap items-center gap-2">
          <button
            v-if="features.systemAudio"
            class="launcher-btn ghost"
            :class="systemAudio ? 'bg-active text-accentink' : ''"
            :disabled="isRecording"
            title="内录 macOS 系统音频（可与麦克风实时混音）"
            @click="systemAudio = !systemAudio"
          >
            <UiIcon name="volume" :size="12" />
            系统声音
          </button>
          <button
            v-if="features.audio"
            class="launcher-btn ghost"
            :class="audio ? 'bg-active text-accentink' : ''"
            :disabled="isRecording"
            title="采集默认麦克风（首次会弹系统授权）"
            @click="audio = !audio"
          >
            <UiIcon name="mic" :size="12" />
            麦克风
          </button>
          <button
            v-if="features.cursor"
            class="launcher-btn ghost"
            :class="cursor ? 'bg-active text-accentink' : ''"
            :disabled="isRecording"
            title="截图与录制都带上鼠标指针"
            @click="cursor = !cursor"
          >
            <UiIcon name="arrow-right" :size="12" />
            显示指针
          </button>
          <button
            v-if="features.clicks"
            class="launcher-btn ghost"
            :class="clicks ? 'bg-active text-accentink' : ''"
            :disabled="isRecording"
            title="录制时在鼠标点击处渲染涟漪高亮"
            @click="clicks = !clicks"
          >
            <UiIcon name="zap" :size="12" />
            点击高亮
          </button>
          <button
            v-if="features.floatingHud"
            class="launcher-btn ghost"
            :class="hud ? 'bg-active text-accentink' : ''"
            :disabled="isRecording"
            title="录制时在屏幕显示不入画面的悬浮控制条与选区外框"
            @click="hud = !hud"
          >
            <UiIcon name="app-window" :size="12" />
            悬浮控制条
          </button>

          <button class="launcher-btn primary ml-auto" :disabled="busy || isRecording || !ready" @click="startRecording()">
            <UiIcon name="record" :size="13" />
            {{ busy ? '启动中…' : isPreCapture ? '选区中…' : format === 'gif' ? '录制 GIF' : '开始录制' }}
          </button>
        </div>
      </section>

      <!-- 顺手截图 -->
      <section class="mb-3">
        <div class="mb-2 flex items-center gap-2">
          <h2 class="text-caption font-semibold text-muted">顺手截图</h2>
          <button
            class="launcher-btn ghost ml-auto"
            :class="copyShotToClipboard ? 'text-accentink' : 'text-muted'"
            title="保存截图文件时同时把图片写入剪贴板"
            @click="copyShotToClipboard = !copyShotToClipboard"
          >
            <UiIcon name="clipboard" :size="12" />
            {{ copyShotToClipboard ? '存盘并复制' : '仅保存文件' }}
          </button>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <button v-for="shot in SHOT_MODES" :key="shot.value" class="launcher-btn ghost" :disabled="busy" @click="takeShot(shot.value)">
            <UiIcon :name="shot.icon" :size="12" />
            {{ shot.label }}
          </button>
          <button v-if="lastShot?.path" class="launcher-btn ghost text-accentink" @click="reveal(lastShot.path ?? '')">
            <UiIcon name="folder" :size="12" />
            显示刚存的那张
          </button>
          <span v-else-if="lastShot?.clipboard" class="text-caption text-muted">上一张已进剪贴板</span>
        </div>
      </section>

      <!-- 最近产物 -->
      <section>
        <div class="mb-2 flex items-center gap-2">
          <h2 class="text-caption font-semibold text-muted">最近产物</h2>
          <button
            v-for="kind in recentKinds"
            :key="kind.value"
            class="launcher-btn ghost"
            :class="recentKind === kind.value ? 'bg-active text-accentink' : ''"
            @click="recentKind = kind.value"
          >
            {{ kind.label }}
          </button>
          <span class="ml-auto truncate text-caption text-muted" :title="recentDir">{{ recentDir }}</span>
        </div>
        <div v-if="recent.length" class="flex flex-col">
          <div v-for="file in recent" :key="file.path" class="group flex items-center gap-2 border-b border-line py-2">
            <UiIcon :name="recentKind === 'video' ? 'video' : 'image'" :size="14" class="shrink-0 text-faint" />
            <div class="min-w-0 flex-1">
              <div class="truncate text-ui">{{ file.name }}</div>
              <div class="tabular-nums text-caption text-muted">{{ formatWhen(file.mtimeMs, now) }} · {{ formatBytes(file.size) }}</div>
            </div>
            <button
              v-if="recentKind === 'video' && canOpenEditor && canTrimOrGif(file.name)"
              class="launcher-btn ghost shrink-0"
              title="预览时间轴、无损裁剪或导出 GIF"
              @click="openEditor(file)"
            >
              <UiIcon name="scissors" :size="12" />
              裁剪 / GIF
            </button>
            <button class="launcher-btn ghost shrink-0 opacity-0 group-hover:opacity-100" @click="openPath(file.path)">
              <UiIcon name="external" :size="12" />
              打开
            </button>
            <button class="launcher-btn ghost shrink-0 opacity-0 group-hover:opacity-100" @click="reveal(file.path)">
              <UiIcon name="folder" :size="12" />
              定位
            </button>
          </div>
        </div>
        <p v-else class="py-3 text-caption text-muted">
          还没有{{ recentKind === 'video' ? '录制' : '截图' }}记录。{{ env?.granted ? '' : '（先解决屏幕录制权限）' }}
        </p>
      </section>

      <p class="mt-3 text-caption leading-4 text-muted">{{ backendLine }}</p>
      <ul v-if="features.notes.length" class="mt-2 flex flex-col gap-1 text-caption leading-4 text-muted">
        <li v-for="note in features.notes" :key="note">· {{ note }}</li>
      </ul>
    </div>

    <PageFooter>
      <span><span class="launcher-kbd">{{ modLabel }}Enter</span> 开始 / 停止</span>
      <span><span class="launcher-kbd">{{ modLabel }}⇧S</span> 框选截图</span>
      <span class="ml-auto">
        {{ !ready ? '录制依赖未就绪（截图可用）' : env?.granted === false && env?.supported ? '缺屏幕录制权限' : '就绪' }}
      </span>
    </PageFooter>

    <!-- 轻量预览 / 无损裁剪 / 转 GIF 弹窗 -->
    <UiDialog
      v-if="editorFile"
      :title="editorFile.name"
      :subtitle="editorProbe ? `${editorProbe.width || '—'}×${editorProbe.height || '—'} · 总时长 ${formatTrimSec(totalEditorSec)} · ${formatBytes(editorProbe.size)}` : '正在读取视频时间轴…'"
      size="wide"
      @close="closeEditor"
    >
      <div v-if="editorLoading" class="py-8 text-center text-ui text-muted">
        正在抽取时间轴缩略图…
      </div>

      <div v-else-if="editorProbe" class="space-y-3">
        <div class="rec-preview-stage">
          <img v-if="activePreviewUrl" :src="activePreviewUrl" alt="视频帧预览" class="rec-preview-img" />
          <span v-else class="text-caption text-muted">当前平台仅展示区间滑块，可点击「系统播放」预览画面</span>
        </div>

        <div v-if="editorProbe.thumbnails?.length" class="rec-filmstrip">
          <button
            v-for="(thumb, idx) in editorProbe.thumbnails"
            :key="idx"
            type="button"
            class="rec-filmstrip-cell"
            :class="thumb.timeSec >= trimStartSec - 0.2 && thumb.timeSec <= trimEndSec + 0.2 ? 'is-in-range' : 'is-out-range'"
            :title="`跳到 ${formatTrimSec(thumb.timeSec)}`"
            @click="selectThumb(thumb.timeSec, thumb.dataUrl)"
          >
            <img :src="thumb.dataUrl" :alt="`第 ${idx + 1} 帧`" class="rec-filmstrip-img" />
          </button>
        </div>

        <div class="rounded-lg border border-line bg-panel px-3 py-3 space-y-2">
          <div class="flex items-center justify-between text-caption text-muted">
            <span>保留区间（原文件不会覆盖，导出另存到同目录）</span>
            <span class="tabular-nums font-medium text-fg">
              {{ formatTrimSec(trimStartSec) }} → {{ formatTrimSec(trimEndSec) }}（共 {{ formatTrimSec(trimSpanSec) }}）
            </span>
          </div>
          <div class="flex items-center gap-3">
            <span class="w-12 shrink-0 text-caption text-muted">起点</span>
            <input
              type="range"
              class="rec-range"
              :min="0"
              :max="totalEditorSec"
              :step="0.1"
              :value="trimStartSec"
              @input="onTrimStartInput"
            />
            <span class="w-14 shrink-0 text-right tabular-nums text-caption text-muted">{{ formatTrimSec(trimStartSec) }}</span>
          </div>
          <div class="flex items-center gap-3">
            <span class="w-12 shrink-0 text-caption text-muted">终点</span>
            <input
              type="range"
              class="rec-range"
              :min="0"
              :max="totalEditorSec"
              :step="0.1"
              :value="trimEndSec"
              @input="onTrimEndInput"
            />
            <span class="w-14 shrink-0 text-right tabular-nums text-caption text-muted">{{ formatTrimSec(trimEndSec) }}</span>
          </div>
        </div>

        <div v-if="features.gifExport" class="flex flex-wrap items-center gap-2 text-caption text-muted">
          <span>GIF 导出参数</span>
          <div class="w-24">
            <UiSelect
              :model-value="gifFps"
              :options="gifFpsOptions"
              :disabled="!!editorExporting"
              @update:model-value="(value) => (gifFps = Number(value))"
            />
          </div>
          <div class="w-36">
            <UiSelect
              :model-value="gifMaxWidth"
              :options="gifWidthOptions"
              :disabled="!!editorExporting"
              @update:model-value="(value) => (gifMaxWidth = Number(value))"
            />
          </div>
          <button class="launcher-btn ghost ml-auto" @click="editorFile && openPath(editorFile.path)">
            <UiIcon name="play" :size="12" />
            系统播放
          </button>
        </div>
      </div>

      <template #footer>
        <button class="launcher-btn ghost" :disabled="!!editorExporting" @click="closeEditor">取消</button>
        <div class="ml-auto flex items-center gap-2">
          <button
            v-if="features.gifExport"
            class="launcher-btn ghost"
            :disabled="editorLoading || !!editorExporting"
            @click="runExport('gif')"
          >
            <UiIcon name="sparkles" :size="12" />
            {{ editorExporting === 'gif' ? '正在生成 GIF…' : '导出 GIF' }}
          </button>
          <button
            v-if="features.trimExport"
            class="launcher-btn primary"
            :disabled="editorLoading || !!editorExporting"
            @click="runExport('trim')"
          >
            <UiIcon name="scissors" :size="12" />
            {{ editorExporting === 'trim' ? '正在裁剪…' : '裁剪并保存 MP4' }}
          </button>
        </div>
      </template>
    </UiDialog>
  </AppShell>
</template>
