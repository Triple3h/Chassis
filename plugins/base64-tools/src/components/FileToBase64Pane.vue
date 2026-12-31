<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { fileFromDataTransfer, readClipboardImage } from '@launcher/ui/clipboard'
import { useToast } from '@launcher/ui/toast'
import { host } from '@launcher/api'
import { formatByteSize, formatHexDump } from '../core/base64'
import {
  copyTextSmart,
  MAX_FILE_BYTES,
  pickAndLoadFile,
  readLocalFileByPath,
  saveTextToDisk,
  type LoadedFile,
} from '../core/hostFile'
import { runEncodeBytes } from '../core/runner'
import { buildSnippet, detectFileType, type DetectedFileInfo, type OutputFormat } from '../core/sniff'

const PREVIEW_CHAR_LIMIT = 120_000

const emit = defineEmits<{
  sendToDecode: [payload: string]
}>()

const toast = useToast()
const inLauncher = host.isLauncher()

const fileInfo = shallowRef<LoadedFile | null>(null)
const detected = shallowRef<DetectedFileInfo | null>(null)
const rawBase64 = ref('')
const stdBase64 = ref('')
const busy = ref(false)
const dragOver = ref(false)
const pathInput = ref('')
const loadError = ref('')

const outputFormat = ref<OutputFormat>('data-uri')
const urlSafe = ref(false)
const padding = ref(true)
const lineWrap = ref(false)

const previewUrl = ref('')
const imgDims = ref<{ width: number; height: number } | null>(null)

const formatTabs: Array<{ id: OutputFormat; label: string }> = [
  { id: 'raw', label: '纯 Base64' },
  { id: 'data-uri', label: 'Data URI' },
  { id: 'html', label: 'HTML' },
  { id: 'css', label: 'CSS' },
  { id: 'markdown', label: 'Markdown' },
  { id: 'json', label: 'JSON' },
]

let encodeJob = 0

function revokePreview(): void {
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  imgDims.value = null
}

onUnmounted(revokePreview)

async function applyLoadedFile(loaded: LoadedFile): Promise<void> {
  loadError.value = ''
  fileInfo.value = loaded
  const info = detectFileType(loaded.bytes, loaded.mime, loaded.name)
  detected.value = info

  revokePreview()
  if (info.previewableImage) {
    const blob = new Blob([loaded.bytes.slice()], { type: info.mime })
    previewUrl.value = URL.createObjectURL(blob)
  }

  await recomputeBase64()
}

async function recomputeBase64(): Promise<void> {
  const loaded = fileInfo.value
  if (!loaded) {
    rawBase64.value = ''
    stdBase64.value = ''
    return
  }
  const job = ++encodeJob
  busy.value = true
  try {
    const std = await runEncodeBytes(loaded.bytes, {
      urlSafe: false,
      padding: true,
      lineWrap: false,
    })
    if (job !== encodeJob) return
    stdBase64.value = std

    if (!urlSafe.value && padding.value && !lineWrap.value) {
      rawBase64.value = std
    } else {
      const custom = await runEncodeBytes(loaded.bytes, {
        urlSafe: urlSafe.value,
        padding: padding.value,
        lineWrap: lineWrap.value,
      })
      if (job !== encodeJob) return
      rawBase64.value = custom
    }
  } catch {
    if (job === encodeJob) toast.err('编码过程出错，请重试')
  } finally {
    if (job === encodeJob) busy.value = false
  }
}

watch([urlSafe, padding, lineWrap], () => {
  if (fileInfo.value) void recomputeBase64()
})

const fullOutput = computed(() => {
  if (!fileInfo.value || !detected.value) return ''
  const b64 = outputFormat.value === 'raw' ? rawBase64.value : stdBase64.value
  return buildSnippet(outputFormat.value, b64, detected.value.mime, {
    name: fileInfo.value.name,
    width: imgDims.value?.width,
    height: imgDims.value?.height,
  })
})

const isPreviewTruncated = computed(() => fullOutput.value.length > PREVIEW_CHAR_LIMIT)
const previewOutput = computed(() => {
  if (!isPreviewTruncated.value) return fullOutput.value
  return `${fullOutput.value.slice(0, PREVIEW_CHAR_LIMIT)}\n\n… 预览已截断（共 ${fullOutput.value.length.toLocaleString()} 字符），点击「复制结果」或「保存 .txt」获取完整无损内容`
})

const expansionRatio = computed(() => {
  const size = fileInfo.value?.size ?? 0
  const b64Len = stdBase64.value.length
  if (!size || !b64Len) return ''
  const pct = ((b64Len - size) / size) * 100
  return `+${pct.toFixed(1)}%`
})

const headHex = computed(() => {
  if (!fileInfo.value) return ''
  return formatHexDump(fileInfo.value.bytes, 64)
})

function onImageLoad(e: Event): void {
  const el = e.target as HTMLImageElement | null
  if (el && el.naturalWidth && el.naturalHeight) {
    imgDims.value = { width: el.naturalWidth, height: el.naturalHeight }
  }
}

async function handlePickFile(): Promise<void> {
  try {
    const loaded = await pickAndLoadFile('*/*')
    if (!loaded) return
    await applyLoadedFile(loaded)
    toast.ok(`已载入 ${loaded.name}`)
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '读取文件失败'
    toast.err(loadError.value)
  }
}

async function handleBlob(blob: Blob, fallbackName = 'clipboard-image'): Promise<void> {
  if (blob.size === 0) {
    toast.err('文件内容为空')
    return
  }
  if (blob.size > MAX_FILE_BYTES) {
    toast.err(`文件超过上限（${MAX_FILE_BYTES / 1024 / 1024} MB）`)
    return
  }
  const bytes = new Uint8Array(await blob.arrayBuffer())
  const info = detectFileType(bytes, blob.type || null, (blob as File).name || null)
  const name = (blob as File).name || `${fallbackName}.${info.ext}`
  await applyLoadedFile({
    name,
    mime: blob.type || info.mime,
    size: bytes.length,
    bytes,
  })
  toast.ok(`已载入 ${name}`)
}

async function handlePasteClipboardImage(): Promise<void> {
  const blob = await readClipboardImage()
  if (!blob) {
    toast.info('剪贴板中未检测到图片，可直接按 ⌘V / Ctrl+V 粘贴或拖入文件')
    return
  }
  await handleBlob(blob, 'clipboard')
}

async function handleLoadPath(rawPath?: string): Promise<void> {
  const target = (rawPath ?? pathInput.value).trim()
  if (!target) return
  busy.value = true
  loadError.value = ''
  try {
    const loaded = await readLocalFileByPath(target)
    pathInput.value = loaded.path ?? target
    await applyLoadedFile(loaded)
    toast.ok(`已读取 ${loaded.name}`)
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '读取本地路径失败'
    toast.err(loadError.value)
  } finally {
    busy.value = false
  }
}

function onDrop(e: DragEvent): void {
  dragOver.value = false
  const file = fileFromDataTransfer(e.dataTransfer, false)
  if (!file) return
  e.preventDefault()
  void handleBlob(file)
}

async function copyOutput(): Promise<void> {
  if (!fullOutput.value) return
  if (await copyTextSmart(fullOutput.value)) {
    toast.ok(`已复制（${fullOutput.value.length.toLocaleString()} 字符）`)
  } else {
    toast.err('复制失败，请尝试保存为 .txt 文件')
  }
}

async function saveOutputTxt(): Promise<void> {
  if (!fullOutput.value || !fileInfo.value) return
  try {
    const base = fileInfo.value.name.replace(/\.[^.]+$/, '') || 'base64'
    const res = await saveTextToDisk(fullOutput.value, `${base}-base64.txt`)
    if (res.canceled) return
    toast.ok(res.path ? `已保存到 ${res.path}` : '已导出 Base64 文本文件')
  } catch (err) {
    toast.err(err instanceof Error ? err.message : '保存失败')
  }
}

function sendToDecode(): void {
  if (!stdBase64.value || !detected.value) return
  emit('sendToDecode', `data:${detected.value.mime};base64,${stdBase64.value}`)
}

function clearFile(): void {
  fileInfo.value = null
  detected.value = null
  rawBase64.value = ''
  stdBase64.value = ''
  loadError.value = ''
  revokePreview()
}

defineExpose({
  loadFromPath: handleLoadPath,
  loadFromBlob: handleBlob,
})
</script>

<template>
  <div
    class="b64-split-flex flex flex-1 min-h-0 gap-3 p-3 overflow-hidden"
    @dragover.prevent="dragOver = true"
    @dragleave.self="dragOver = false"
    @drop="onDrop"
  >
    <!-- 左栏：文件选择 / 拖拽区 + 预览与元信息 -->
    <section class="b64-split-side flex w-80 shrink-0 flex-col gap-3 min-h-0">
      <div
        v-if="!fileInfo"
        class="b64-dropzone flex flex-1 flex-col items-center justify-center gap-3 rounded-lg p-4 text-center"
        :class="{ 'is-over': dragOver }"
      >
        <div class="launcher-tile flex h-12 w-12 items-center justify-center rounded-xl" data-tone="cyan">
          <UiIcon name="upload" :size="22" variant="duotone" />
        </div>
        <div class="space-y-1">
          <div class="text-body font-semibold text-fg">拖入任意图片或文件</div>
          <p class="text-caption text-muted">
            支持 PNG / JPG / WebP / SVG / PDF / ZIP / 字体等，上限 25 MB，纯本地离线处理
          </p>
        </div>
        <div class="flex flex-wrap items-center justify-center gap-2">
          <button type="button" class="launcher-btn primary" :disabled="busy" @click="handlePickFile">
            <UiIcon name="folder-open" :size="14" />
            <span>选择文件…</span>
          </button>
          <button type="button" class="launcher-btn" :disabled="busy" @click="handlePasteClipboardImage">
            <UiIcon name="image" :size="14" />
            <span>剪贴板读图</span>
          </button>
        </div>
        <p v-if="loadError" class="text-caption text-danger">{{ loadError }}</p>
      </div>

      <div v-else class="b64-card flex flex-1 flex-col rounded-lg overflow-hidden min-h-0">
        <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
          <div class="flex items-center gap-2 min-w-0">
            <UiIcon :name="detected?.previewableImage ? 'image' : 'file'" :size="15" class="shrink-0 text-muted" />
            <span class="truncate text-ui font-medium text-fg" :title="fileInfo.name">{{ fileInfo.name }}</span>
          </div>
          <button type="button" class="launcher-btn ghost px-2 py-1" title="清空" @click="clearFile">
            <UiIcon name="x" :size="13" />
          </button>
        </div>

        <div class="launcher-scroll flex-1 p-3 space-y-3">
          <!-- 图片预览或二进制文件头预览 -->
          <div
            v-if="detected?.previewableImage && previewUrl"
            class="b64-checker b64-preview-stage flex items-center justify-center rounded-md border border-line p-2 overflow-hidden"
          >
            <img
              :src="previewUrl"
              :alt="fileInfo.name"
              class="b64-preview-img-fit rounded-xs"
              @load="onImageLoad"
            />
          </div>
          <div v-else class="rounded-md border border-line bg-panel2 p-3 space-y-2">
            <div class="flex items-center gap-2 text-ui font-medium text-fg">
              <UiIcon name="file-code" :size="16" class="text-muted" />
              <span>{{ detected?.label || '文件' }}</span>
            </div>
            <pre class="b64-hexdump text-muted overflow-x-auto">{{ headHex }}</pre>
          </div>

          <!-- 文件元信息表格 -->
          <div class="space-y-2 text-caption">
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">MIME 类型</span>
              <span class="launcher-mono truncate text-fg" :title="detected?.mime">{{ detected?.mime }}</span>
            </div>
            <div v-if="imgDims" class="flex items-center justify-between gap-2">
              <span class="text-muted">图片尺寸</span>
              <span class="launcher-mono text-fg">{{ imgDims.width }} × {{ imgDims.height }} px</span>
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">原始大小</span>
              <span class="launcher-mono text-fg">{{ formatByteSize(fileInfo.size) }}</span>
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">Base64 长度</span>
              <span class="launcher-mono text-fg">
                {{ stdBase64.length.toLocaleString() }} 字符
                <span v-if="expansionRatio" class="text-muted">({{ expansionRatio }})</span>
              </span>
            </div>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 border-t border-line p-3">
          <button type="button" class="launcher-btn" :disabled="busy" @click="handlePickFile">
            <UiIcon name="folder-open" :size="13" />
            <span>更换文件</span>
          </button>
          <button type="button" class="launcher-btn" :disabled="busy || !stdBase64" @click="sendToDecode">
            <UiIcon name="arrow-right" :size="13" />
            <span>反向校验</span>
          </button>
        </div>
      </div>

      <!-- 本地路径直读（macOS / Windows 启动台内可用） -->
      <form v-if="inLauncher" class="flex items-center gap-2" @submit.prevent="handleLoadPath()">
        <input
          v-model="pathInput"
          type="text"
          class="launcher-input flex-1 py-1 text-caption"
          placeholder="或粘贴本地文件路径后回车读取…"
        />
        <button type="submit" class="launcher-btn shrink-0" :disabled="busy || !pathInput.trim()">读取</button>
      </form>
    </section>

    <!-- 右栏：格式切换 + 选项 + Base64 输出 -->
    <section class="b64-card flex flex-1 flex-col rounded-lg min-w-0 min-h-0 overflow-hidden">
      <div class="flex flex-wrap items-center justify-between gap-2 border-b border-line px-3 py-2">
        <div class="b64-seg" role="tablist" aria-label="输出格式">
          <button
            v-for="tab in formatTabs"
            :key="tab.id"
            type="button"
            role="tab"
            class="b64-seg-btn"
            :class="{ 'is-active': outputFormat === tab.id }"
            :aria-selected="outputFormat === tab.id"
            @click="outputFormat = tab.id"
          >
            {{ tab.label }}
          </button>
        </div>

        <div class="flex items-center gap-2">
          <button
            type="button"
            class="launcher-btn primary"
            :disabled="!fullOutput || busy"
            @click="copyOutput"
          >
            <UiIcon name="copy" :size="13" />
            <span>{{ busy ? '编码中…' : '复制结果' }}</span>
          </button>
          <button
            type="button"
            class="launcher-btn"
            :disabled="!fullOutput || busy"
            @click="saveOutputTxt"
          >
            <UiIcon name="save" :size="13" />
            <span>保存 .txt</span>
          </button>
        </div>
      </div>

      <!-- 编码选项条（仅纯 Base64 模式启用变体与折行；Data URI / HTML / CSS 固定标准 RFC 4648） -->
      <div class="flex flex-wrap items-center gap-4 border-b border-line bg-panel2 px-3 py-2">
        <label class="b64-toggle">
          <input v-model="urlSafe" type="checkbox" :disabled="outputFormat !== 'raw'" />
          <span>URL-Safe (- / _)</span>
        </label>
        <label class="b64-toggle">
          <input v-model="padding" type="checkbox" :disabled="outputFormat !== 'raw'" />
          <span>保留 = 填充</span>
        </label>
        <label class="b64-toggle">
          <input v-model="lineWrap" type="checkbox" :disabled="outputFormat !== 'raw'" />
          <span>MIME 76 字符折行</span>
        </label>
        <span v-if="outputFormat !== 'raw'" class="ml-auto text-caption text-muted">
          网页片段格式自动使用标准无折行 Base64，确保浏览器正常渲染
        </span>
        <span v-else-if="fullOutput" class="ml-auto launcher-mono text-caption text-muted">
          {{ fullOutput.length.toLocaleString() }} 字符
        </span>
      </div>

      <div class="flex-1 min-h-0 overflow-hidden relative">
        <textarea
          v-if="fullOutput"
          :value="previewOutput"
          readonly
          spellcheck="false"
          class="b64-textarea launcher-scroll"
          aria-label="Base64 编码结果"
        />
        <div v-else class="flex h-full flex-col items-center justify-center gap-2 p-4 text-center">
          <UiIcon name="file-code" :size="24" class="text-faint" variant="duotone" />
          <div class="text-ui text-muted">在左侧选择、拖入或粘贴图片 / 文件，即可生成 Base64</div>
          <div class="text-caption text-muted">支持一键输出 Data URI、HTML img、CSS url() 与 Markdown 片段</div>
        </div>
      </div>
    </section>
  </div>
</template>
