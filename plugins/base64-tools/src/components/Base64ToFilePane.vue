<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { fileFromDataTransfer, pickFile } from '@launcher/ui/clipboard'
import { useToast } from '@launcher/ui/toast'
import { formatByteSize, formatHexDump, type DecodeOk } from '../core/base64'
import { copyTextSmart, readClipboardTextSmart, saveBytesToDisk } from '../core/hostFile'
import { runDecodeToBytes } from '../core/runner'
import { detectFileType, suggestFilename, type DetectedFileInfo } from '../core/sniff'

// 1x1 透明蓝色 PNG 示例（离线内嵌）
const SAMPLE_PNG_DATA_URI =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAASUlEQVR4nO3PQQ0AIADAQMC/54EGA3kT0n0g2+2e2QAAAABJRU5ErkJggg=='

const toast = useToast()

const sourceInput = ref('')
const busy = ref(false)
const decoded = shallowRef<DecodeOk | null>(null)
const detected = shallowRef<DetectedFileInfo | null>(null)
const decodeError = ref('')
const fileName = ref('')
const previewUrl = ref('')
const imgDims = ref<{ width: number; height: number } | null>(null)
const imgZoomActual = ref(false)
const svgViewMode = ref<'render' | 'source'>('render')
const saving = ref(false)

let decodeTimer = 0
let decodeJob = 0

function revokePreview(): void {
  if (previewUrl.value) {
    URL.revokeObjectURL(previewUrl.value)
    previewUrl.value = ''
  }
  imgDims.value = null
}

onUnmounted(() => {
  clearTimeout(decodeTimer)
  revokePreview()
})

async function runDecode(): Promise<void> {
  const raw = sourceInput.value
  if (!raw.trim()) {
    decoded.value = null
    detected.value = null
    decodeError.value = ''
    revokePreview()
    return
  }

  const job = ++decodeJob
  busy.value = true
  try {
    const res = await runDecodeToBytes(raw)
    if (job !== decodeJob) return
    if (!res.ok) {
      decoded.value = null
      detected.value = null
      decodeError.value = res.error
      revokePreview()
      return
    }
    decodeError.value = ''
    decoded.value = res
    const info = detectFileType(res.bytes, res.declaredMime)
    detected.value = info
    fileName.value = suggestFilename(info, info.previewableImage ? 'decoded-image' : 'decoded-file')

    revokePreview()
    if (info.previewableImage) {
      const blob = new Blob([res.bytes.slice()], { type: info.mime })
      previewUrl.value = URL.createObjectURL(blob)
    }
  } finally {
    if (job === decodeJob) busy.value = false
  }
}

watch(sourceInput, () => {
  clearTimeout(decodeTimer)
  decodeTimer = window.setTimeout(() => void runDecode(), 160)
})

const decodedTextPreview = computed(() => {
  if (!decoded.value || !detected.value?.previewableText) return ''
  try {
    const text = new TextDecoder('utf-8', { fatal: false }).decode(decoded.value.bytes)
    if (text.length > 100_000) {
      return `${text.slice(0, 100_000)}\n\n… 预览已截断，请点击「保存文件」导出完整内容`
    }
    return text
  } catch {
    return ''
  }
})

const hexPreview = computed(() => {
  if (!decoded.value) return ''
  return formatHexDump(decoded.value.bytes, 512)
})

const isSvg = computed(() => detected.value?.mime === 'image/svg+xml')

function onImageLoad(e: Event): void {
  const el = e.target as HTMLImageElement | null
  if (el && el.naturalWidth && el.naturalHeight) {
    imgDims.value = { width: el.naturalWidth, height: el.naturalHeight }
  }
}

async function pasteInput(): Promise<void> {
  const text = await readClipboardTextSmart()
  if (text == null) {
    toast.err('无法读取剪贴板，请直接在输入框按 ⌘V / Ctrl+V 粘贴')
    return
  }
  sourceInput.value = text
  void runDecode()
  toast.ok('已粘贴剪贴板内容')
}

async function loadTxtFile(): Promise<void> {
  const file = await pickFile('.txt,.b64,.base64,.pem,.uri,text/plain')
  if (!file) return
  sourceInput.value = await file.text()
  void runDecode()
  toast.ok(`已载入 ${file.name}`)
}

function onDropText(e: DragEvent): void {
  const file = fileFromDataTransfer(e.dataTransfer, false)
  if (!file) return
  e.preventDefault()
  void (file as File).text().then((txt) => {
    sourceInput.value = txt
    void runDecode()
    toast.ok(`已载入 ${(file as File).name || '文本文件'}`)
  })
}

async function saveDecodedFile(): Promise<void> {
  if (!decoded.value || !detected.value) return
  saving.value = true
  try {
    const targetName = fileName.value.trim() || suggestFilename(detected.value)
    const res = await saveBytesToDisk(
      decoded.value.bytes,
      targetName,
      detected.value.mime,
      detected.value.ext,
    )
    if (res.canceled) return
    toast.ok(res.path ? `已保存到 ${res.path}` : `已导出 ${targetName}`)
  } catch (err) {
    toast.err(err instanceof Error ? err.message : '保存文件失败')
  } finally {
    saving.value = false
  }
}

/** 将预览图片复制为 PNG 到系统剪贴板（通过 canvas 转 PNG 确保跨平台 ClipboardItem 兼容） */
async function copyDecodedImage(): Promise<void> {
  if (!previewUrl.value) return
  try {
    if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) {
      toast.info('当前 WebView 不支持直接复制图片，请点击「保存文件」导出')
      return
    }
    const img = new Image()
    img.src = previewUrl.value
    await img.decode()
    const canvas = document.createElement('canvas')
    canvas.width = img.naturalWidth || 1
    canvas.height = img.naturalHeight || 1
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('无法初始化画布')
    ctx.drawImage(img, 0, 0)
    const pngBlob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'))
    if (!pngBlob) throw new Error('生成 PNG 失败')
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngBlob })])
    toast.ok('已复制图片到剪贴板')
  } catch {
    toast.err('复制图片失败（宿主可能未授权写入图片），请点击「保存文件」导出')
  }
}

async function copyCleanBase64(): Promise<void> {
  if (!decoded.value) return
  if (await copyTextSmart(decoded.value.cleanBase64)) toast.ok('已复制标准纯 Base64')
  else toast.err('复制失败')
}

function loadSample(): void {
  sourceInput.value = SAMPLE_PNG_DATA_URI
  void runDecode()
}

function clearAll(): void {
  sourceInput.value = ''
  decoded.value = null
  detected.value = null
  decodeError.value = ''
  fileName.value = ''
  revokePreview()
}

function setSource(payload: string): void {
  sourceInput.value = payload
  void runDecode()
}

defineExpose({ setSource })
</script>

<template>
  <div class="b64-split-grid grid flex-1 min-h-0 grid-cols-2 gap-3 p-3 overflow-hidden">
    <!-- 左栏：Base64 / Data URI 输入 -->
    <section
      class="b64-card flex flex-col rounded-lg min-w-0 min-h-0 overflow-hidden"
      @dragover.prevent
      @drop="onDropText"
    >
      <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
        <span class="text-ui font-medium text-fg">输入 Base64 / Data URI</span>
        <div class="flex items-center gap-1">
          <button type="button" class="launcher-btn ghost px-2 py-1" @click="pasteInput">
            <UiIcon name="clipboard" :size="13" />
            <span>粘贴</span>
          </button>
          <button type="button" class="launcher-btn ghost px-2 py-1" @click="loadTxtFile">
            <UiIcon name="folder-open" :size="13" />
            <span>打开 .txt</span>
          </button>
          <button type="button" class="launcher-btn ghost px-2 py-1" @click="loadSample">
            <UiIcon name="wand" :size="13" />
            <span>示例</span>
          </button>
          <button
            v-if="sourceInput"
            type="button"
            class="launcher-btn ghost px-2 py-1"
            title="清空"
            @click="clearAll"
          >
            <UiIcon name="trash" :size="13" />
          </button>
        </div>
      </div>

      <div class="flex-1 min-h-0 overflow-hidden">
        <textarea
          v-model="sourceInput"
          spellcheck="false"
          class="b64-textarea launcher-scroll"
          placeholder="粘贴纯 Base64、data:image/...;base64,...、HTML <img>、CSS url()、Markdown 图片或 PEM 块；也可直接拖入 .txt / .b64 文件"
          aria-label="Base64 输入框"
        />
      </div>

      <div class="flex flex-wrap items-center gap-2 border-t border-line bg-panel2 px-3 py-2 text-caption">
        <template v-if="busy">
          <span class="text-muted">解码中…</span>
        </template>
        <template v-else-if="decodeError">
          <UiIcon name="alert-circle" :size="14" class="shrink-0 text-danger" />
          <span class="text-danger truncate" :title="decodeError">{{ decodeError }}</span>
        </template>
        <template v-else-if="decoded">
          <span class="launcher-chip b64-badge-ok">解析成功</span>
          <span v-if="decoded.strippedWrapper" class="launcher-chip">已剥离 {{ decoded.strippedWrapper }}</span>
          <span class="launcher-chip">{{ decoded.variant === 'url-safe' ? 'URL-Safe' : '标准 Base64' }}</span>
          <span class="ml-auto launcher-mono text-muted">{{ formatByteSize(decoded.bytes.length) }}</span>
        </template>
        <template v-else>
          <span class="text-muted">自动识别图片与 25+ 种常见文件头魔数，无需手动填写扩展名</span>
        </template>
      </div>
    </section>

    <!-- 右栏：解码预览与原样导出 -->
    <section class="b64-card flex flex-col rounded-lg min-w-0 min-h-0 overflow-hidden">
      <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
        <div class="flex items-center gap-2 min-w-0">
          <span class="text-ui font-medium text-fg">解码预览与保存</span>
          <span v-if="detected" class="launcher-chip">{{ detected.label }}</span>
          <span v-if="detected?.fromMagic" class="launcher-chip" title="按二进制文件头魔数识别">文件头识别</span>
        </div>

        <div v-if="decoded" class="flex items-center gap-1">
          <button
            v-if="isSvg"
            type="button"
            class="launcher-btn ghost px-2 py-1"
            @click="svgViewMode = svgViewMode === 'render' ? 'source' : 'render'"
          >
            {{ svgViewMode === 'render' ? '看源码' : '看图形' }}
          </button>
          <button
            v-else-if="detected?.previewableImage"
            type="button"
            class="launcher-btn ghost px-2 py-1"
            @click="imgZoomActual = !imgZoomActual"
          >
            {{ imgZoomActual ? '适应窗口' : '原尺寸' }}
          </button>
          <button type="button" class="launcher-btn ghost px-2 py-1" @click="copyCleanBase64">
            <UiIcon name="copy" :size="13" />
            <span>纯 Base64</span>
          </button>
        </div>
      </div>

      <div class="launcher-scroll flex-1 p-3 min-h-0">
        <template v-if="decoded && detected">
          <!-- 图片渲染（含 SVG 渲染模式） -->
          <div
            v-if="detected.previewableImage && previewUrl && (!isSvg || svgViewMode === 'render')"
            class="b64-checker b64-preview-stage flex items-center justify-center rounded-md border border-line p-3 overflow-auto"
          >
            <img
              :src="previewUrl"
              :alt="fileName"
              :class="imgZoomActual ? '' : 'b64-preview-img-large'"
              class="rounded-xs"
              @load="onImageLoad"
            />
          </div>

          <!-- 文本 / JSON / SVG 源码预览 -->
          <div
            v-else-if="detected.previewableText"
            class="rounded-md border border-line bg-panel2 p-3 overflow-auto"
          >
            <pre class="b64-code-pre text-fg">{{ decodedTextPreview }}</pre>
          </div>

          <!-- 二进制文件 Hex Dump 预览 -->
          <div v-else class="rounded-md border border-line bg-panel2 p-3 space-y-2 overflow-auto">
            <div class="flex items-center gap-2 text-ui font-medium text-fg">
              <UiIcon name="file" :size="15" class="text-muted" />
              <span>二进制文件头预览（Hex Dump）</span>
            </div>
            <pre class="b64-hexdump text-muted">{{ hexPreview }}</pre>
          </div>

          <!-- 详情摘要 -->
          <div class="mt-3 grid grid-cols-2 gap-2 rounded-md border border-line bg-panel2 p-3 text-caption">
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">MIME</span>
              <span class="launcher-mono truncate text-fg" :title="detected.mime">{{ detected.mime }}</span>
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">文件大小</span>
              <span class="launcher-mono text-fg">{{ formatByteSize(decoded.bytes.length) }}</span>
            </div>
            <div v-if="imgDims" class="flex items-center justify-between gap-2">
              <span class="text-muted">图片尺寸</span>
              <span class="launcher-mono text-fg">{{ imgDims.width }} × {{ imgDims.height }} px</span>
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-muted">建议扩展名</span>
              <span class="launcher-mono text-fg">.{{ detected.ext }}</span>
            </div>
          </div>
        </template>

        <div v-else class="flex h-full flex-col items-center justify-center gap-3 p-4 text-center">
          <UiIcon name="image" :size="26" class="text-faint" variant="duotone" />
          <div class="text-ui text-muted">
            {{ decodeError ? '当前 Base64 格式有误，请修正后预览' : '在左侧粘贴 Base64 或 Data URI，这里实时预览并保存为文件' }}
          </div>
          <button type="button" class="launcher-btn" @click="loadSample">
            <UiIcon name="wand" :size="13" />
            <span>载入示例图片</span>
          </button>
        </div>
      </div>

      <!-- 底部保存条 -->
      <div class="flex items-center gap-2 border-t border-line p-3">
        <input
          v-model="fileName"
          type="text"
          class="launcher-input flex-1 py-1 text-ui launcher-mono"
          placeholder="保存文件名（如 decoded-image.png）"
          :disabled="!decoded"
        />
        <button
          v-if="detected?.previewableImage && previewUrl"
          type="button"
          class="launcher-btn shrink-0"
          :disabled="saving"
          @click="copyDecodedImage"
        >
          <UiIcon name="copy" :size="13" />
          <span>复制图片</span>
        </button>
        <button
          type="button"
          class="launcher-btn primary shrink-0"
          :disabled="!decoded || saving"
          @click="saveDecodedFile"
        >
          <UiIcon name="download" :size="13" />
          <span>{{ saving ? '保存中…' : '保存文件' }}</span>
        </button>
      </div>
    </section>
  </div>
</template>
