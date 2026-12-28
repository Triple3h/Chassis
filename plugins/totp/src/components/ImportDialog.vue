<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { fileFromDataTransfer, readClipboardImage, textFromDataTransfer } from '@launcher/ui/clipboard'
import { isMac } from '@launcher/ui/keys'
import { exec, host, screenshot } from '@launcher/api'
import { accountInitial, accountTone } from '../core/avatar'
import { decryptBackup, parseBackupText } from '../core/backup'
import { pickImportFile, readLocalImportFile } from '../core/hostFile'
import { describeScreenshotStartError } from '../core/screenshot'
import { parseMigrationUri } from '../core/migration'
import { isMigrationUri, isOtpAuthUri, parseOtpAuthUri } from '../core/otpauth'
import { decodeQrFromBlob, decodeQrFromVideo, warmupQr } from '../core/qr'
import { normalizeAccount, type Account } from '../core/types'
import type { VaultBlob } from '../core/vault'

const props = defineProps<{
  existing: Account[]
  /** 从宿主搜索框带进来的 otpauth 链接 / 迁移链接 / 密钥 */
  seed?: string
}>()
const emit = defineEmits<{ (e: 'close'): void; (e: 'import', accounts: Account[]): void }>()

const pasteKey = isMac ? '⌘V' : 'Ctrl+V'
const pathPlaceholder = isMac
  ? '输入绝对路径，如 /Users/你/Desktop/截图.png'
  : '输入绝对路径，如 C:\\Users\\你\\Pictures\\Screenshots\\截图.png'

const stage = ref<'idle' | 'decoding' | 'done' | 'error'>('idle')
const hint = ref('')
const rawText = ref('')
const previewUrl = ref('')
const drafts = ref<Account[]>([])
const checked = ref<Set<number>>(new Set())
const manual = ref('')
const elapsed = ref(0)
const dragOver = ref(false)

/** Google Authenticator 多张迁移二维码的批次进度 */
const batchSize = ref(0)
const batchId = ref(0)
const scannedBatches = ref<Set<number>>(new Set())

/** 加密 JSON 备份待解密态 */
const pendingVault = ref<VaultBlob | null>(null)
const pendingVaultNote = ref('')
const vaultPassword = ref('')
const vaultUnlockBusy = ref(false)
const vaultUnlockError = ref('')

/* ── 摄像头状态 ──────────────────────────────────────────────── */
const cameraOn = ref(false)
const cameraBusy = ref(false)
const videoEl = ref<HTMLVideoElement | null>(null)
const cameras = ref<Array<{ deviceId: string; label: string }>>([])
const activeCameraId = ref('')

let stream: MediaStream | null = null
let cameraSession = 0
let cameraLoopTimer = 0
let scanTimer = 0
let waitingScreenshotFocus = false

const checkedCount = computed(() => checked.value.size)
const bannerTone = computed(() => {
  if (stage.value === 'error') return 'is-danger'
  if (stage.value === 'done') return 'is-ok'
  return ''
})
const bannerIcon = computed(() => {
  if (stage.value === 'error') return 'alert-circle'
  if (stage.value === 'done') return 'check-circle'
  return 'info'
})

/** 已存在的账户（按密钥+服务+账号判重） */
function isDuplicate(d: Pick<Account, 'secret' | 'issuer' | 'name'>) {
  return props.existing.some(
    (a) => a.secret === d.secret && (a.issuer || '') === (d.issuer || '') && (a.name || '') === (d.name || ''),
  )
}

function addDrafts(list: Partial<Account>[]): { added: number; duplicateExisting: number } {
  const merged = [...drafts.value]
  const nextChecked = new Set(checked.value)
  let added = 0
  let duplicateExisting = 0
  for (const item of list) {
    const account = normalizeAccount(item)
    if (!account.secret) continue
    const dupInDraft = merged.some(
      (d) => d.secret === account.secret && d.issuer === account.issuer && d.name === account.name,
    )
    if (dupInDraft) continue
    const idx = merged.length
    merged.push(account)
    if (isDuplicate(account)) {
      duplicateExisting++
    } else {
      nextChecked.add(idx)
    }
    added++
  }
  drafts.value = merged
  checked.value = nextChecked
  return { added, duplicateExisting }
}

function toggleDraft(index: number) {
  const next = new Set(checked.value)
  if (next.has(index)) next.delete(index)
  else next.add(index)
  checked.value = next
}

function ingestText(text: string): boolean {
  const trimmed = text.trim()
  if (!trimmed) return false
  try {
    if (isMigrationUri(trimmed)) {
      const res = parseMigrationUri(trimmed)
      if (res.batchId && res.batchId !== batchId.value) {
        batchId.value = res.batchId
        scannedBatches.value = new Set()
      }
      batchSize.value = res.batchSize
      if (res.batchSize > 1) {
        scannedBatches.value = new Set(scannedBatches.value).add(res.batchIndex)
      }
      const { added, duplicateExisting } = addDrafts(res.accounts)
      const skipNote = res.skipped ? `（跳过 ${res.skipped} 个不支持的旧格式账户）` : ''
      if (res.batchSize > 1) {
        const doneCount = scannedBatches.value.size
        const remain = Math.max(0, res.batchSize - doneCount)
        hint.value = remain
          ? `已扫第 ${res.batchIndex + 1}/${res.batchSize} 张（共完成 ${doneCount}/${res.batchSize} 张），请继续扫描其余 ${remain} 张${skipNote}`
          : `全部 ${res.batchSize} 张迁移二维码已扫完${skipNote}`
      } else if (added) {
        hint.value =
          duplicateExisting === added
            ? `识别到 ${added} 个账户（均已在现有列表中，默认未勾选）${skipNote}`
            : `识别成功，共 ${added} 个账户${duplicateExisting ? `（其中 ${duplicateExisting} 个已存在）` : ''}${skipNote}`
      } else {
        hint.value = `这些账户已在待导入列表里${skipNote}`
      }
      return true
    }

    if (isOtpAuthUri(trimmed)) {
      const { added, duplicateExisting } = addDrafts([parseOtpAuthUri(trimmed)])
      if (!added) hint.value = '该账户已在待导入列表里'
      else if (duplicateExisting) hint.value = '识别成功（该账户已存在于列表中，默认未勾选）'
      else hint.value = '识别成功'
      return true
    }

    if (/^https?:\/\//i.test(trimmed)) {
      hint.value = '这是一个普通网址二维码，不含验证码配置'
      return false
    }

    const backup = parseBackupText(trimmed)
    if (backup.kind === 'encrypted') {
      pendingVault.value = backup.vault
      pendingVaultNote.value = backup.count ? `包含 ${backup.count} 个加密账户` : '已识别到加密备份'
      vaultUnlockError.value = ''
      hint.value = '检测到加密备份，请输入导出时设置的口令以解密'
      return true
    }
    if (backup.kind === 'accounts') {
      const { added, duplicateExisting } = addDrafts(backup.accounts)
      const skipNote = backup.skipped ? `（跳过 ${backup.skipped} 条无效记录）` : ''
      hint.value = added
        ? `解析成功，共 ${added} 个账户${duplicateExisting ? `（其中 ${duplicateExisting} 个已存在）` : ''}${skipNote}`
        : `这些账户已在待导入列表里${skipNote}`
      return true
    }

    hint.value = '二维码内容不是 otpauth 配置'
    return false
  } catch (err) {
    hint.value = `解析失败：${err instanceof Error ? err.message : String(err)}`
    return false
  }
}

async function handleBackupBlob(blob: Blob, filename: string) {
  stage.value = 'decoding'
  hint.value = `正在读取备份 ${filename}…`
  try {
    const text = await blob.text()
    const parsed = parseBackupText(text)
    if (parsed.kind === 'encrypted') {
      pendingVault.value = parsed.vault
      pendingVaultNote.value = parsed.count
        ? `${filename} · 包含 ${parsed.count} 个加密账户`
        : `${filename} · 加密备份`
      vaultPassword.value = ''
      vaultUnlockError.value = ''
      stage.value = 'done'
      hint.value = '已读取加密备份，请输入导出时的口令解密'
      return
    }
    if (parsed.kind === 'accounts') {
      pendingVault.value = null
      const { added, duplicateExisting } = addDrafts(parsed.accounts)
      stage.value = 'done'
      hint.value = added
        ? `从 ${filename} 解析出 ${added} 个账户${duplicateExisting ? `（${duplicateExisting} 个已存在）` : ''}`
        : `${filename} 中的账户均已在待导入列表里`
      return
    }
    stage.value = 'error'
    hint.value = parsed.error
  } catch (err) {
    stage.value = 'error'
    hint.value = `备份读取失败：${err instanceof Error ? err.message : String(err)}`
  }
}

async function unlockPendingBackup() {
  if (!pendingVault.value || !vaultPassword.value || vaultUnlockBusy.value) return
  vaultUnlockBusy.value = true
  vaultUnlockError.value = ''
  try {
    const list = await decryptBackup(pendingVault.value, vaultPassword.value)
    const { added, duplicateExisting } = addDrafts(list)
    pendingVault.value = null
    vaultPassword.value = ''
    stage.value = 'done'
    hint.value = added
      ? `解密成功，共 ${added} 个账户${duplicateExisting ? `（${duplicateExisting} 个已存在）` : ''}`
      : '解密成功，但这些账户已在待导入列表里'
  } catch {
    vaultUnlockError.value = '口令不正确，请重试'
  } finally {
    vaultUnlockBusy.value = false
  }
}

async function handleBlob(blob: Blob) {
  if (cameraOn.value) stopCamera()
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
  previewUrl.value = URL.createObjectURL(blob)
  stage.value = 'decoding'
  hint.value = '正在识别二维码…'
  rawText.value = ''
  const t0 = performance.now()
  try {
    const outcome = await decodeQrFromBlob(blob)
    elapsed.value = Math.round(performance.now() - t0)
    if (!outcome.hits.length) {
      stage.value = 'error'
      hint.value = '没找到二维码。可以试试：放大二维码后重新截图、确保四周留有白边、或改用下方「手动粘贴」'
      return
    }
    let ok = false
    for (const hit of outcome.hits) {
      if (ingestText(hit.text)) ok = true
      else rawText.value = hit.text
    }
    stage.value = ok ? 'done' : 'error'
  } catch (err) {
    stage.value = 'error'
    hint.value = err instanceof Error ? err.message : '识别失败'
  }
}

/* ── 宿主截图 / 剪贴板 / 选择文件 / 拖拽 ──────────────────────── */

async function hostScreenshot() {
  if (!host.isLauncher()) {
    hint.value = `浏览器调试模式无法唤起系统截图，请直接用系统截图后按 ${pasteKey} 粘贴`
    return
  }
  stage.value = 'idle'
  hint.value = '正在唤起系统截图…'
  const startedAt = performance.now()
  try {
    const ok = await screenshot.start({ timeoutMs: 180_000 })
    if (!ok) {
      hint.value = '已取消截图'
      return
    }
  } catch (err) {
    stage.value = 'error'
    hint.value = describeScreenshotStartError(err)
    return
  }

  const elapsedMs = performance.now() - startedAt
  if (!isMac && elapsedMs < 500) {
    waitingScreenshotFocus = true
    hint.value = `系统截图已唤起：框选完成后回到此窗口，按 ${pasteKey} 或点「粘贴剪贴板」即可识别`
    return
  }

  await new Promise((r) => setTimeout(r, 250))
  const blob = await readClipboardImage()
  if (blob) {
    await handleBlob(blob)
    return
  }
  hint.value = `截图已就绪：按 ${pasteKey} 把截图粘贴进来（或点「粘贴剪贴板」）`
}

function onWindowFocus() {
  if (!waitingScreenshotFocus) return
  waitingScreenshotFocus = false
  if (stage.value === 'idle') {
    hint.value = `截图好了吗？直接按 ${pasteKey} 粘贴，或点「粘贴剪贴板」识别`
  }
}

async function fromClipboard() {
  waitingScreenshotFocus = false
  stage.value = 'decoding'
  hint.value = '正在读取剪贴板…'
  const blob = await readClipboardImage()
  if (blob) {
    await handleBlob(blob)
    return
  }
  stage.value = 'idle'
  hint.value = `剪贴板里没有图片（或未授权读取）。可以直接按 ${pasteKey} 粘贴截图，或点「选择图片 / 备份」`
}

async function fromFile() {
  try {
    const loaded = await pickImportFile()
    if (!loaded) return
    if (loaded.kind === 'backup') {
      await handleBackupBlob(loaded.blob, loaded.name)
    } else {
      await handleBlob(loaded.blob)
    }
  } catch (err) {
    stage.value = 'error'
    hint.value = `读取文件失败：${err instanceof Error ? err.message : String(err)}`
  }
}

function isBackupFileName(name?: string): boolean {
  return Boolean(name && /\.(?:json|txt)$/i.test(name))
}

function onPaste(e: ClipboardEvent) {
  const target = e.target as HTMLElement | null
  const inTextInput = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA'

  const image = fileFromDataTransfer(e.clipboardData, true)
  if (image) {
    e.preventDefault()
    waitingScreenshotFocus = false
    void handleBlob(image)
    return
  }
  if (inTextInput) return
  const text = textFromDataTransfer(e.clipboardData).trim()
  if (text && (isMigrationUri(text) || isOtpAuthUri(text) || text.startsWith('{'))) {
    e.preventDefault()
    stage.value = ingestText(text) ? 'done' : 'error'
  }
}

function onDrop(e: DragEvent) {
  dragOver.value = false
  const anyFile = fileFromDataTransfer(e.dataTransfer, false)
  if (anyFile && 'name' in anyFile && isBackupFileName(anyFile.name)) {
    e.preventDefault()
    void handleBackupBlob(anyFile, anyFile.name)
    return
  }
  const image = fileFromDataTransfer(e.dataTransfer, true)
  if (!image) return
  e.preventDefault()
  void handleBlob(image)
}

/* ------------------------------------------------------- 本地图片（Rust 脚本） */

interface LocalImageInfo {
  path: string
  name: string
  size: number
  mtime: number
  mime: string
}

interface ListImageResult {
  ok: boolean
  files: LocalImageInfo[]
  dirs: string[]
  error?: string
}

const showLocal = ref(false)
const localBusy = ref(false)
const localFiles = ref<LocalImageInfo[]>([])
const localNote = ref('')
const localPath = ref('')
const localDirs = ref<string[]>([])

function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`
  return `${(bytes / 1048576).toFixed(1)} MB`
}

function fmtTime(ms: number): string {
  const diff = Date.now() - ms
  if (diff < 60_000) return '刚刚'
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`
  return new Date(ms).toLocaleDateString()
}

const SCRIPT_HINT = `浏览器调试模式读不了本地路径（需要启动台宿主）；请改用「选择图片 / 备份」或 ${pasteKey} 粘贴`

async function toggleLocalImages() {
  if (showLocal.value) {
    showLocal.value = false
    return
  }
  await listLocalImages()
}

async function listLocalImages() {
  showLocal.value = true
  if (!host.isLauncher()) {
    localNote.value = SCRIPT_HINT
    return
  }
  localBusy.value = true
  localNote.value = '正在扫描截图 / 桌面 / 图片 / 下载目录…'
  const res = (await exec
    .run({ command: 'read-image', args: { listOnly: true, withinMinutes: 120, limit: 10 }, timeoutMs: 12_000 })
    .catch(() => null)) as ListImageResult | null
  localBusy.value = false
  if (!res) {
    localNote.value = SCRIPT_HINT
    return
  }
  localFiles.value = res.files ?? []
  localDirs.value = res.dirs ?? []
  localNote.value = localFiles.value.length
    ? `最近两小时找到 ${localFiles.value.length} 张图片，点一条即可识别`
    : `最近两小时没在这些目录找到图片：${localDirs.value.join('、') || '（无）'}`
}

async function readLocalPath(filePath: string) {
  const target = filePath.trim()
  if (!target || localBusy.value) return
  if (!host.isLauncher()) {
    localNote.value = SCRIPT_HINT
    return
  }
  localBusy.value = true
  localNote.value = `正在分块读取 ${target} …`
  try {
    const loaded = await readLocalImportFile(target)
    localNote.value = `已读取 ${loaded.name}（${fmtSize(loaded.size)}）`
    if (loaded.kind === 'backup') {
      await handleBackupBlob(loaded.blob, loaded.name)
    } else {
      await handleBlob(loaded.blob)
    }
  } catch (err) {
    localNote.value = `读取失败：${err instanceof Error ? err.message : String(err)}`
    stage.value = 'error'
  } finally {
    localBusy.value = false
  }
}

/* --------------------------------------------------------------- 摄像头 */

function describeCameraError(err: unknown): string {
  const name = err instanceof Error ? err.name : ''
  switch (name) {
    case 'NotAllowedError':
    case 'PermissionDeniedError':
      return isMac
        ? '未授予摄像头权限：请在「系统设置 → 隐私与安全性 → 摄像头」中允许 Chassis'
        : '未授予摄像头权限：请在 Windows「设置 → 隐私和安全性 → 相机」中允许桌面应用访问相机'
    case 'NotFoundError':
    case 'DevicesNotFoundError':
      return '未检测到可用的摄像头设备，请确认摄像头已连接'
    case 'NotReadableError':
    case 'TrackStartError':
      return '摄像头正被其他程序占用（如会议软件 / 浏览器），关闭后再试'
    case 'OverconstrainedError':
      return '当前摄像头不支持请求的画面参数，请重试或切换摄像头'
    case 'SecurityError':
      return '当前环境限制访问摄像头，请改用截图或选择图片导入'
    default:
      return `无法开启摄像头：${err instanceof Error && err.message ? err.message : '宿主或系统未授权'}`
  }
}

async function openCameraStream(deviceId?: string): Promise<MediaStream> {
  const devices = navigator.mediaDevices
  if (!devices?.getUserMedia) {
    throw Object.assign(new Error('当前环境不支持摄像头接口'), { name: 'SecurityError' })
  }
  const primary: MediaStreamConstraints = deviceId
    ? { video: { deviceId: { exact: deviceId }, width: { ideal: 1280 }, height: { ideal: 720 } }, audio: false }
    : { video: { facingMode: { ideal: 'environment' }, width: { ideal: 1280 }, height: { ideal: 720 } }, audio: false }
  try {
    return await devices.getUserMedia(primary)
  } catch (err) {
    const name = err instanceof Error ? err.name : ''
    if (name === 'OverconstrainedError' || name === 'NotFoundError' || name === 'AbortError') {
      return await devices.getUserMedia({ video: true, audio: false })
    }
    throw err
  }
}

async function refreshCameraList() {
  try {
    const all = await navigator.mediaDevices.enumerateDevices()
    cameras.value = all
      .filter((d) => d.kind === 'videoinput')
      .map((d, idx) => ({ deviceId: d.deviceId, label: d.label || `摄像头 ${idx + 1}` }))
    const currentTrack = stream?.getVideoTracks()[0]
    const currentId = currentTrack?.getSettings?.().deviceId ?? ''
    if (currentId) activeCameraId.value = currentId
  } catch {
    /* 枚举失败不影响扫码 */
  }
}

async function startCamera(deviceId?: string) {
  if (cameraBusy.value) return
  stopCamera()
  const session = ++cameraSession
  cameraBusy.value = true
  stage.value = 'idle'
  hint.value = '正在开启摄像头…'

  try {
    const media = await openCameraStream(deviceId)
    if (session !== cameraSession) {
      media.getTracks().forEach((t) => t.stop())
      return
    }
    stream = media
    cameraOn.value = true
    hint.value = '把二维码对准取景框中央，保持画面清晰与光线充足…'

    await Promise.all([warmupQr().catch(() => undefined), refreshCameraList(), nextTick()])
    if (session !== cameraSession) return

    const video = videoEl.value
    if (video) {
      video.srcObject = stream
      await video.play().catch(() => undefined)
    }
    scheduleCameraFrame(session)
  } catch (err) {
    if (session !== cameraSession) return
    stopCamera()
    stage.value = 'error'
    hint.value = describeCameraError(err)
  } finally {
    if (session === cameraSession) cameraBusy.value = false
  }
}

function scheduleCameraFrame(session: number) {
  if (session !== cameraSession || !cameraOn.value) return
  cameraLoopTimer = window.setTimeout(async () => {
    if (session !== cameraSession || !cameraOn.value) return
    const video = videoEl.value
    if (video && video.readyState >= 2 && video.videoWidth > 0) {
      const hits = await decodeQrFromVideo(video).catch(() => [])
      if (session !== cameraSession || !cameraOn.value) return
      if (hits.length) {
        stopCamera()
        let ok = false
        for (const hit of hits) {
          if (ingestText(hit.text)) ok = true
          else rawText.value = hit.text
        }
        stage.value = ok ? 'done' : 'error'
        return
      }
    }
    scheduleCameraFrame(session)
  }, 300)
}

function toggleCamera() {
  if (cameraOn.value) stopCamera()
  else void startCamera(activeCameraId.value || undefined)
}

function switchCamera() {
  if (cameras.value.length < 2) return
  const idx = cameras.value.findIndex((c) => c.deviceId === activeCameraId.value)
  const next = cameras.value[(idx + 1) % cameras.value.length]
  activeCameraId.value = next.deviceId
  void startCamera(next.deviceId)
}

function stopCamera() {
  cameraSession++
  cameraOn.value = false
  cameraBusy.value = false
  clearTimeout(cameraLoopTimer)
  cameraLoopTimer = 0
  if (videoEl.value) {
    videoEl.value.pause()
    videoEl.value.srcObject = null
  }
  stream?.getTracks().forEach((t) => t.stop())
  stream = null
}

/* --------------------------------------------------------------- 手动解析 */

function ingestManual() {
  const text = manual.value.trim()
  if (!text) return
  const parsed = parseBackupText(text)
  if (parsed.kind === 'encrypted') {
    pendingVault.value = parsed.vault
    pendingVaultNote.value = parsed.count ? `包含 ${parsed.count} 个加密账户` : '加密 JSON 备份'
    vaultPassword.value = ''
    vaultUnlockError.value = ''
    stage.value = 'done'
    hint.value = '检测到加密备份，请输入导出时的口令解密'
    return
  }
  if (parsed.kind === 'accounts') {
    const { added, duplicateExisting } = addDrafts(parsed.accounts)
    const skipNote = parsed.skipped ? `（跳过 ${parsed.skipped} 条无效内容）` : ''
    stage.value = 'done'
    hint.value = added
      ? `解析出 ${added} 条配置${duplicateExisting ? `（其中 ${duplicateExisting} 个已存在）` : ''}${skipNote}`
      : `这些配置已在待导入列表里${skipNote}`
    return
  }
  stage.value = 'error'
  hint.value = parsed.error
}

function confirmImport() {
  const list = drafts.value.filter((_, i) => checked.value.has(i))
  if (!list.length) return
  emit('import', list.map((d) => normalizeAccount(d)))
}

function toggleAll() {
  if (checked.value.size === drafts.value.length) checked.value = new Set()
  else checked.value = new Set(drafts.value.map((_, i) => i))
}

function mask(secret?: string) {
  if (!secret) return ''
  return secret.length <= 8 ? '····' : `${secret.slice(0, 4)}···${secret.slice(-4)}`
}

onMounted(() => {
  window.addEventListener('paste', onPaste)
  window.addEventListener('focus', onWindowFocus)
  void warmupQr().catch(() => undefined)
  if (props.seed) {
    manual.value = props.seed
    stage.value = ingestText(props.seed) ? 'done' : 'error'
  }
  scanTimer = window.setTimeout(() => {
    if (stage.value === 'idle' && !hint.value) {
      hint.value = `点「选择图片 / 备份」，或截图后按 ${pasteKey} 直接粘贴识别`
    }
  }, 1200)
})

onUnmounted(() => {
  window.removeEventListener('paste', onPaste)
  window.removeEventListener('focus', onWindowFocus)
  clearTimeout(scanTimer)
  stopCamera()
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
})
</script>

<template>
  <UiDialog
    title="导入账户"
    subtitle="支持 Google 迁移二维码、标准 otpauth 链接、纯密钥与 JSON/TXT 备份"
    size="wide"
    @close="emit('close')"
  >
    <div
      class="space-y-4"
      @dragenter.prevent="dragOver = true"
      @dragover.prevent="dragOver = true"
      @dragleave.self="dragOver = false"
      @drop="onDrop"
    >
      <!-- ── 1. 顶部快捷工具栏 ────────────────────────────────── -->
      <div class="flex flex-wrap items-center gap-2">
        <button type="button" class="launcher-btn primary totp-toolbar-btn" @click="fromFile">
          <UiIcon name="folder-open" :size="14" />选择图片 / 备份
        </button>
        <button type="button" class="launcher-btn totp-toolbar-btn" @click="fromClipboard">
          <UiIcon name="clipboard" :size="14" />粘贴剪贴板
        </button>
        <button type="button" class="launcher-btn totp-toolbar-btn" @click="hostScreenshot">
          <UiIcon name="camera" :size="14" />宿主截图
        </button>
        <span class="launcher-vsep" />
        <button
          type="button"
          class="launcher-btn totp-toolbar-btn"
          :class="{ 'is-active': showLocal }"
          @click="toggleLocalImages"
        >
          <UiIcon name="image" :size="14" />最近截图
        </button>
        <button
          type="button"
          class="launcher-btn totp-toolbar-btn"
          :class="{ 'is-active': cameraOn }"
          :disabled="cameraBusy"
          @click="toggleCamera"
        >
          <UiIcon name="qr-code" :size="14" />
          {{ cameraBusy ? '开启中…' : cameraOn ? '停止摄像头' : '摄像头扫码' }}
        </button>
      </div>

      <!-- ── 2. 主交互舞台：摄像头取景框 / 图片预览 / 拖拽区 ────── -->
      <div v-if="cameraOn" class="totp-camera-stage">
        <video
          ref="videoEl"
          class="h-full w-full object-cover"
          playsinline
          autoplay
          muted
        />
        <div class="pointer-events-none absolute inset-0 grid place-items-center">
          <div class="totp-reticle">
            <span class="totp-reticle-corner totp-reticle-tl" />
            <span class="totp-reticle-corner totp-reticle-tr" />
            <span class="totp-reticle-corner totp-reticle-bl" />
            <span class="totp-reticle-corner totp-reticle-br" />
          </div>
        </div>
        <div class="absolute inset-x-3 top-3 flex items-center justify-between gap-2">
          <span class="totp-camera-hud inline-flex items-center gap-2 rounded-full px-3 py-1 text-caption">
            <UiIcon name="qr-code" :size="12" />正在扫描二维码…
          </span>
          <div class="flex items-center gap-1">
            <button
              v-if="cameras.length > 1"
              type="button"
              class="totp-camera-hud inline-flex cursor-pointer items-center gap-1 rounded-full px-3 py-1 text-caption"
              @click="switchCamera"
            >
              <UiIcon name="refresh" :size="12" />切换镜头
            </button>
            <button
              type="button"
              class="totp-camera-hud inline-flex cursor-pointer items-center gap-1 rounded-full px-3 py-1 text-caption"
              @click="stopCamera"
            >
              <UiIcon name="x" :size="12" />关闭
            </button>
          </div>
        </div>
      </div>

      <div
        v-else-if="previewUrl"
        class="totp-dropstage flex items-center justify-center p-4"
        :class="{ 'is-dragover': dragOver }"
      >
        <img :src="previewUrl" alt="待识别图片" class="totp-preview-img" />
        <span v-if="elapsed && stage === 'done'" class="launcher-chip absolute right-3 top-3 tabular-nums">
          {{ elapsed }} ms
        </span>
      </div>

      <div
        v-else
        class="totp-dropstage flex flex-col items-center justify-center gap-2 px-6 py-6 text-center"
        :class="{ 'is-dragover': dragOver }"
      >
        <span class="totp-brand-tile launcher-tile" :data-tone="dragOver ? 'blue' : 'slate'">
          <UiIcon name="qr-code" :size="16" variant="duotone" />
        </span>
        <p class="text-ui font-medium text-fg">
          {{ dragOver ? '松开鼠标立即识别' : '拖入二维码截图或 JSON/TXT 备份文件' }}
        </p>
        <p class="text-caption text-muted">
          也可随时按 <span class="launcher-kbd">{{ pasteKey }}</span> 直接粘贴剪贴板中的图片或链接
        </p>
      </div>

      <!-- ── 3. 状态提示横幅 ──────────────────────────────────── -->
      <div v-if="hint" class="totp-banner" :class="bannerTone">
        <UiIcon :name="bannerIcon" :size="14" class="shrink-0" />
        <span class="min-w-0 flex-1">
          {{ hint }}
          <span v-if="elapsed && stage === 'done'" class="ml-1 tabular-nums">· {{ elapsed }}ms</span>
        </span>
      </div>

      <!-- ── 4. 本地最近截图抽屉（Rust 脚本分块读取） ────────────── -->
      <section v-if="showLocal" class="totp-group-card">
        <div class="flex items-center gap-2 border-b border-line px-3 py-2">
          <UiIcon name="image" :size="14" class="text-muted" />
          <span class="text-ui font-semibold text-fg">本地最近截图</span>
          <button
            type="button"
            class="totp-pill ml-auto"
            :disabled="localBusy"
            @click="listLocalImages"
          >
            <UiIcon name="refresh" :size="12" />重新扫描
          </button>
        </div>

        <div v-if="localNote" class="px-3 py-2 text-caption" :class="stage === 'error' ? 'text-danger' : 'text-muted'">
          {{ localNote }}
        </div>

        <div v-if="localFiles.length" class="launcher-scroll totp-list-box border-t border-line">
          <button
            v-for="f in localFiles"
            :key="f.path"
            type="button"
            class="launcher-row flex w-full cursor-pointer items-center gap-2 border-b border-line px-3 py-2 text-left text-ui last:border-0 hover:bg-hover disabled:opacity-50"
            :disabled="localBusy"
            @click="readLocalPath(f.path)"
          >
            <UiIcon name="image" :size="14" class="shrink-0 text-faint" />
            <span class="min-w-0 flex-1 truncate text-fg">{{ f.name }}</span>
            <span class="text-caption tabular-nums text-muted">{{ fmtTime(f.mtime) }}</span>
            <span class="launcher-chip tabular-nums">{{ fmtSize(f.size) }}</span>
          </button>
        </div>

        <div class="flex items-center gap-2 border-t border-line px-3 py-2">
          <input
            v-model="localPath"
            class="launcher-input flex-1 font-mono !text-caption"
            :placeholder="pathPlaceholder"
            spellcheck="false"
            @keydown.enter="readLocalPath(localPath)"
          />
          <button
            type="button"
            class="launcher-btn"
            :disabled="localBusy || !localPath.trim()"
            @click="readLocalPath(localPath)"
          >
            <UiIcon name="download" :size="13" />读取
          </button>
        </div>
      </section>

      <!-- ── 5. 加密 JSON 备份解密卡片 ────────────────────────── -->
      <section v-if="pendingVault" class="totp-group-card">
        <div class="flex items-center gap-2 border-b border-line px-4 py-3">
          <UiIcon name="lock" :size="14" class="text-accentink" />
          <span class="text-ui font-semibold text-fg">解密备份文件</span>
          <span v-if="pendingVaultNote" class="launcher-chip ml-auto">{{ pendingVaultNote }}</span>
        </div>
        <div class="space-y-2 p-4">
          <div class="flex items-center gap-2">
            <input
              v-model="vaultPassword"
              class="launcher-input flex-1"
              type="password"
              placeholder="输入导出此备份时设置的口令"
              autocomplete="current-password"
              @keydown.enter="unlockPendingBackup"
            />
            <button
              type="button"
              class="launcher-btn primary"
              :disabled="!vaultPassword || vaultUnlockBusy"
              @click="unlockPendingBackup"
            >
              <UiIcon name="unlock" :size="14" />{{ vaultUnlockBusy ? '解密中…' : '解密' }}
            </button>
          </div>
          <p v-if="vaultUnlockError" class="text-caption text-danger">{{ vaultUnlockError }}</p>
        </div>
      </section>

      <!-- ── 6. 待导入账户确认清单 ────────────────────────────── -->
      <section v-if="drafts.length" class="totp-group-card">
        <div class="flex items-center gap-2 border-b border-line px-3 py-2">
          <span class="text-ui font-semibold tabular-nums text-fg">待导入 {{ drafts.length }} 个账户</span>
          <span v-if="batchSize > 1" class="launcher-chip totp-badge-accent tabular-nums">
            迁移二维码 {{ scannedBatches.size }} / {{ batchSize }} 张
          </span>
          <button type="button" class="totp-pill ml-auto" @click="toggleAll">
            {{ checked.size === drafts.length ? '全不选' : '全选' }}
          </button>
        </div>
        <div class="launcher-scroll totp-list-box-tall">
          <label
            v-for="(d, i) in drafts"
            :key="`${d.secret}-${d.issuer}-${d.name}-${i}`"
            class="launcher-row flex cursor-pointer items-center gap-3 border-b border-line px-3 py-2 last:border-0 hover:bg-hover"
            :class="{ 'is-checked': checked.has(i) }"
          >
            <input type="checkbox" :checked="checked.has(i)" @change="toggleDraft(i)" />
            <span class="totp-avatar-sm launcher-tile" :data-tone="accountTone(d)">
              {{ accountInitial(d) }}
            </span>
            <span class="min-w-0 flex-1 truncate">
              <span class="text-body font-medium text-fg">{{ d.issuer || '未命名服务' }}</span>
              <span v-if="d.name" class="ml-2 text-caption text-muted">{{ d.name }}</span>
            </span>
            <span class="shrink-0 text-caption tabular-nums text-muted">
              {{ d.type === 'hotp' ? 'HOTP' : 'TOTP' }} · {{ d.digits !== 8 ? 6 : 8 }} 位
            </span>
            <span class="launcher-code shrink-0 text-caption text-muted">{{ mask(d.secret) }}</span>
            <span v-if="isDuplicate(d)" class="launcher-chip totp-badge-warn shrink-0">已存在</span>
          </label>
        </div>
      </section>

      <!-- ── 7. 兜底：手动粘贴链接 / 密钥 / JSON ───────────────── -->
      <details class="totp-group-card">
        <summary class="totp-details-summary flex cursor-pointer select-none items-center gap-2 px-4 py-3 text-ui font-medium text-muted hover:bg-hover hover:text-fg">
          <UiIcon name="code" :size="14" />
          <span class="flex-1">识别不到？手动粘贴链接、密钥或 JSON 备份</span>
          <UiIcon name="chevron-down" :size="14" class="totp-details-caret text-faint" />
        </summary>
        <div class="space-y-2 border-t border-line px-4 py-3">
          <textarea
            v-model="manual"
            class="launcher-input launcher-scroll h-20 resize-none font-mono !text-caption"
            spellcheck="false"
            placeholder="otpauth://totp/... 或 otpauth-migration://offline?data=... 或 JBSWY3DPEHPK3PXP（可多行）或 JSON 备份"
          />
          <div class="flex items-center gap-2">
            <button type="button" class="launcher-btn" :disabled="!manual.trim()" @click="ingestManual">
              <UiIcon name="wand" :size="13" />解析文本
            </button>
            <span v-if="rawText" class="min-w-0 flex-1 truncate font-mono text-caption text-muted">
              上次识别：{{ rawText }}
            </span>
          </div>
        </div>
      </details>
    </div>

    <template #footer>
      <span class="launcher-hint text-caption text-muted">
        <UiIcon name="lock" :size="12" />密钥仅存本机，不会上传云端
      </span>
      <div class="ml-auto flex items-center gap-2">
        <button type="button" class="launcher-btn" @click="emit('close')">取消</button>
        <button type="button" class="launcher-btn primary" :disabled="!checkedCount" @click="confirmImport">
          <UiIcon name="check" :size="14" />导入 {{ checkedCount }} 个账户
        </button>
      </div>
    </template>
  </UiDialog>
</template>
