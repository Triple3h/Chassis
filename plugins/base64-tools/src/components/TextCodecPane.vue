<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { copyTextSmart, readClipboardTextSmart } from '../core/hostFile'
import {
  countUtf8Bytes,
  decodeText,
  encodeText,
  formatByteSize,
  type TextSourceMode,
} from '../core/base64'

const emit = defineEmits<{
  openAsFile: [base64: string]
}>()

const toast = useToast()

const plainText = ref('')
const encodedText = ref('')
const sourceMode = ref<TextSourceMode>('utf8')
const urlSafe = ref(false)
const padding = ref(true)
const lineWrap = ref(false)
const lineByLine = ref(false)

/** 记录最后编辑的一侧，改选项时按该方向重算 */
const lastEdited = ref<'plain' | 'encoded'>('plain')
const encodeError = ref('')
const decodeError = ref('')
const decodeIsBinary = ref(false)
const decodedBytes = ref(0)

function syncFromPlain(): void {
  lastEdited.value = 'plain'
  decodeError.value = ''
  decodeIsBinary.value = false
  if (!plainText.value) {
    encodedText.value = ''
    encodeError.value = ''
    decodedBytes.value = 0
    return
  }
  const res = encodeText(plainText.value, {
    sourceMode: sourceMode.value,
    urlSafe: urlSafe.value,
    padding: padding.value,
    lineWrap: lineWrap.value,
    lineByLine: lineByLine.value,
  })
  if (res.ok) {
    encodeError.value = ''
    encodedText.value = res.output
    decodedBytes.value = res.byteLength
  } else {
    encodeError.value = res.error
  }
}

function syncFromEncoded(): void {
  lastEdited.value = 'encoded'
  encodeError.value = ''
  if (!encodedText.value.trim()) {
    plainText.value = ''
    decodeError.value = ''
    decodeIsBinary.value = false
    decodedBytes.value = 0
    return
  }
  const res = decodeText(encodedText.value, {
    sourceMode: sourceMode.value,
    lineByLine: lineByLine.value,
  })
  decodedBytes.value = res.byteLength
  if (res.ok) {
    decodeError.value = ''
    decodeIsBinary.value = false
    plainText.value = res.output
  } else {
    decodeError.value = res.error || '解码失败'
    decodeIsBinary.value = Boolean(res.isBinary)
  }
}

watch([sourceMode, urlSafe, padding, lineWrap, lineByLine], () => {
  if (lastEdited.value === 'plain') syncFromPlain()
  else syncFromEncoded()
})

const plainByteSize = computed(() => {
  if (!plainText.value) return 0
  return sourceMode.value === 'utf8' ? countUtf8Bytes(plainText.value) : decodedBytes.value
})

const lineCount = computed(() => {
  if (!plainText.value) return 0
  return plainText.value.split(/\r?\n/).length
})

function swapSides(): void {
  const prevEncoded = encodedText.value
  plainText.value = prevEncoded
  syncFromPlain()
  toast.info('已将右侧内容移至左侧并重新编码')
}

async function pasteTo(side: 'plain' | 'encoded'): Promise<void> {
  const text = await readClipboardTextSmart()
  if (text == null) {
    toast.err('读取剪贴板失败，请直接按 ⌘V / Ctrl+V 粘贴')
    return
  }
  if (side === 'plain') {
    plainText.value = text
    syncFromPlain()
  } else {
    encodedText.value = text
    syncFromEncoded()
  }
  toast.ok('已粘贴')
}

async function copySide(side: 'plain' | 'encoded'): Promise<void> {
  const value = side === 'plain' ? plainText.value : encodedText.value
  if (!value) return
  if (await copyTextSmart(value)) toast.ok('已复制')
  else toast.err('复制失败')
}

function loadSample(): void {
  if (sourceMode.value === 'hex') {
    plainText.value = '89 50 4e 47 0d 0a 1a 0a'
  } else if (lineByLine.value) {
    plainText.value = 'Chassis 启动台\nhello@example.com\ntoken=chassis_demo_2026'
  } else {
    plainText.value = '你好，Chassis Base64 工具箱！\n支持 UTF-8、URL-Safe、MIME 折行与按行批处理。'
  }
  syncFromPlain()
}

function clearAll(): void {
  plainText.value = ''
  encodedText.value = ''
  encodeError.value = ''
  decodeError.value = ''
  decodeIsBinary.value = false
  decodedBytes.value = 0
}

function seed(direction: 'encode' | 'decode', payload: string): void {
  sourceMode.value = 'utf8'
  lineByLine.value = false
  if (direction === 'encode') {
    plainText.value = payload
    syncFromPlain()
  } else {
    encodedText.value = payload
    syncFromEncoded()
  }
}

defineExpose({ seed })
</script>

<template>
  <div class="flex flex-1 flex-col min-h-0 gap-3 p-3 overflow-hidden">
    <!-- 顶部选项工具栏 -->
    <div class="b64-card flex flex-wrap items-center gap-3 rounded-lg px-3 py-2 shrink-0">
      <div class="b64-seg" role="tablist" aria-label="原文格式">
        <button
          type="button"
          role="tab"
          class="b64-seg-btn"
          :class="{ 'is-active': sourceMode === 'utf8' }"
          :aria-selected="sourceMode === 'utf8'"
          @click="sourceMode = 'utf8'"
        >
          UTF-8 文本
        </button>
        <button
          type="button"
          role="tab"
          class="b64-seg-btn"
          :class="{ 'is-active': sourceMode === 'hex' }"
          :aria-selected="sourceMode === 'hex'"
          @click="sourceMode = 'hex'"
        >
          Hex 十六进制
        </button>
      </div>

      <span class="launcher-vsep" />

      <label class="b64-toggle">
        <input v-model="urlSafe" type="checkbox" />
        <span>URL-Safe</span>
      </label>
      <label class="b64-toggle">
        <input v-model="padding" type="checkbox" />
        <span>保留 = 填充</span>
      </label>
      <label class="b64-toggle">
        <input v-model="lineWrap" type="checkbox" :disabled="lineByLine" />
        <span>76 字符折行</span>
      </label>
      <label class="b64-toggle">
        <input v-model="lineByLine" type="checkbox" />
        <span>按行批处理</span>
      </label>

      <div class="ml-auto flex items-center gap-1">
        <button type="button" class="launcher-btn ghost px-2 py-1" :disabled="!encodedText" @click="swapSides">
          <UiIcon name="refresh" :size="13" />
          <span>右侧转左侧</span>
        </button>
        <button type="button" class="launcher-btn ghost px-2 py-1" @click="loadSample">
          <UiIcon name="wand" :size="13" />
          <span>示例</span>
        </button>
        <button
          v-if="plainText || encodedText"
          type="button"
          class="launcher-btn ghost px-2 py-1"
          @click="clearAll"
        >
          <UiIcon name="trash" :size="13" />
          <span>清空</span>
        </button>
      </div>
    </div>

    <!-- 双栏实时双向编辑器 -->
    <div class="b64-split-grid grid flex-1 min-h-0 grid-cols-2 gap-3 overflow-hidden">
      <!-- 左栏：原文 / Hex -->
      <section class="b64-card flex flex-col rounded-lg min-w-0 min-h-0 overflow-hidden">
        <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
          <span class="text-ui font-medium text-fg">
            {{ sourceMode === 'utf8' ? '原文（UTF-8）' : '原始字节（Hex）' }}
          </span>
          <div class="flex items-center gap-1">
            <button type="button" class="launcher-btn ghost px-2 py-1" @click="pasteTo('plain')">
              <UiIcon name="clipboard" :size="13" />
              <span>粘贴</span>
            </button>
            <button
              type="button"
              class="launcher-btn ghost px-2 py-1"
              :disabled="!plainText"
              @click="copySide('plain')"
            >
              <UiIcon name="copy" :size="13" />
              <span>复制</span>
            </button>
          </div>
        </div>

        <div class="flex-1 min-h-0 overflow-hidden">
          <textarea
            v-model="plainText"
            spellcheck="false"
            class="b64-textarea b64-textarea-wrap launcher-scroll"
            :placeholder="
              sourceMode === 'utf8'
                ? '输入或粘贴要编码的文本，右侧实时生成 Base64…'
                : '输入十六进制字节，例如 89 50 4e 47 或 0xdeadbeef…'
            "
            aria-label="原文输入框"
            @input="syncFromPlain"
          />
        </div>

        <div class="flex items-center gap-3 border-t border-line bg-panel2 px-3 py-2 text-caption">
          <template v-if="encodeError">
            <UiIcon name="alert-circle" :size="14" class="shrink-0 text-danger" />
            <span class="truncate text-danger">{{ encodeError }}</span>
          </template>
          <template v-else>
            <span class="launcher-mono text-muted">{{ plainText.length.toLocaleString() }} 字符</span>
            <span class="launcher-mono text-muted">{{ formatByteSize(plainByteSize) }}</span>
            <span v-if="lineByLine && lineCount" class="launcher-mono text-muted">{{ lineCount }} 行</span>
          </template>
        </div>
      </section>

      <!-- 右栏：Base64 -->
      <section class="b64-card flex flex-col rounded-lg min-w-0 min-h-0 overflow-hidden">
        <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
          <span class="text-ui font-medium text-fg">Base64</span>
          <div class="flex items-center gap-1">
            <button type="button" class="launcher-btn ghost px-2 py-1" @click="pasteTo('encoded')">
              <UiIcon name="clipboard" :size="13" />
              <span>粘贴</span>
            </button>
            <button
              type="button"
              class="launcher-btn primary px-3 py-1"
              :disabled="!encodedText"
              @click="copySide('encoded')"
            >
              <UiIcon name="copy" :size="13" />
              <span>复制</span>
            </button>
          </div>
        </div>

        <div class="flex-1 min-h-0 overflow-hidden">
          <textarea
            v-model="encodedText"
            spellcheck="false"
            class="b64-textarea launcher-scroll"
            placeholder="输入或粘贴 Base64（自动兼容 URL-Safe、缺省填充与 Data URI），左侧实时解码…"
            aria-label="Base64 输出与解码输入框"
            @input="syncFromEncoded"
          />
        </div>

        <div class="flex flex-wrap items-center gap-2 border-t border-line bg-panel2 px-3 py-2 text-caption">
          <template v-if="decodeError">
            <UiIcon name="alert-circle" :size="14" class="shrink-0 text-danger" />
            <span class="min-w-0 flex-1 truncate text-danger" :title="decodeError">{{ decodeError }}</span>
            <button
              v-if="decodeIsBinary"
              type="button"
              class="launcher-btn primary py-1 px-3 shrink-0"
              @click="emit('openAsFile', encodedText)"
            >
              <span>前往文件预览</span>
              <UiIcon name="arrow-right" :size="12" />
            </button>
          </template>
          <template v-else>
            <span class="launcher-mono text-muted">{{ encodedText.length.toLocaleString() }} 字符</span>
            <span v-if="decodedBytes" class="launcher-mono text-muted">
              解码 {{ formatByteSize(decodedBytes) }}
            </span>
          </template>
        </div>
      </section>
    </div>
  </div>
</template>
