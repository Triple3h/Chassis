<script setup lang="ts">
import { ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { APP } from '../locales/zh-CN'
import { engineLabel, formatConfidence, formatElapsed, languageLabel } from '../core/format'
import type { ErrorView } from '../core/errors'
import type { CurrentResult } from '../core/types'

const props = defineProps<{
  current: CurrentResult
  busyAny: boolean
  isRecognizing: boolean
  summaryText: string
  errorInfo: ErrorView | null
  fallbackWarning: string
}>()

const emit = defineEmits<{
  (e: 'update:text', value: string): void
  (e: 'copy'): void
  (e: 'rerun'): void
  (e: 'clear'): void
  (e: 'error-action'): void
}>()

const comparing = ref(false)

function onInput(event: Event): void {
  const target = event.target as HTMLTextAreaElement | null
  if (target) emit('update:text', target.value)
}
</script>

<template>
  <section class="ocr-pane">
    <div class="ocr-pane-head">
      <UiIcon name="file-text" :size="14" class="text-muted" />
      <span class="text-ui font-medium text-fg">{{ APP.pane.resultTitle }}</span>
      <span class="flex-1" />
      <span v-if="props.isRecognizing" class="text-caption text-accentink">{{ APP.result.busyRecognizing }}</span>
      <span class="text-caption text-muted tabular-nums">{{ props.summaryText }}</span>
    </div>
    <div class="ocr-pane-body">
      <div class="ocr-meta-row">
        <span class="launcher-chip">{{ APP.pane.engineChip }} {{ engineLabel(props.current.engine) }}</span>
        <span v-if="props.current.language" class="launcher-chip">
          {{ APP.pane.langChip }} {{ languageLabel(props.current.language) }}
        </span>
        <span class="launcher-chip tabular-nums">
          {{ APP.pane.elapsedChip }} {{ formatElapsed(props.current.metadata.elapsedMs ?? null) }}
        </span>
        <span v-if="props.current.metadata.confidence != null" class="launcher-chip tabular-nums">
          {{ APP.pane.confidenceChip }} {{ formatConfidence(props.current.metadata.confidence) }}
        </span>
      </div>

      <div v-if="props.errorInfo" class="ocr-banner ocr-banner-danger" role="alert">
        <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium">{{ props.errorInfo.title }}</div>
          <div class="mt-1 text-caption leading-4">{{ props.errorInfo.message }}</div>
          <div class="mt-1 text-caption leading-4">{{ props.errorInfo.hint }}</div>
        </div>
        <button class="launcher-btn ghost" :disabled="props.busyAny" @click="emit('error-action')">
          {{ props.errorInfo.actionLabel }}
        </button>
      </div>
      <div v-if="props.fallbackWarning" class="ocr-banner ocr-banner-warn">
        <UiIcon name="alert" :size="14" class="mt-1 shrink-0" />
        <span class="min-w-0 flex-1 text-caption leading-4">{{ props.fallbackWarning }}</span>
      </div>
      <div v-if="props.current.metadata.truncated" class="ocr-banner ocr-banner-warn">
        <UiIcon name="info" :size="14" class="mt-1 shrink-0" />
        <span class="min-w-0 flex-1 text-caption leading-4">{{ APP.result.truncated }}</span>
      </div>

      <textarea
        :value="props.current.text"
        class="ocr-editor launcher-scroll"
        :placeholder="APP.result.placeholder"
        :aria-label="APP.pane.resultTitle"
        spellcheck="false"
        @input="onInput"
      />
      <div v-if="!props.current.text.trim()" class="text-caption text-muted">{{ APP.result.emptyText }}</div>

      <div class="ocr-result-actions">
        <button class="launcher-btn primary" :disabled="props.busyAny || !props.current.text.trim()" @click="emit('copy')">
          <UiIcon name="copy" :size="14" />
          {{ APP.pane.copyAll }}
        </button>
        <button
          class="launcher-btn"
          :disabled="props.busyAny || !props.current.sourcePath"
          :title="props.current.sourcePath ? APP.pane.retry : APP.result.historyNoSource"
          @click="emit('rerun')"
        >
          <UiIcon name="refresh" :size="14" />
          {{ APP.pane.retry }}
        </button>
        <button class="launcher-btn ghost" :disabled="props.busyAny" @click="emit('clear')">
          <UiIcon name="trash" :size="14" />
          {{ APP.pane.clear }}
        </button>
        <button
          v-if="props.current.metadata.rawText && props.current.metadata.rawText !== props.current.text"
          class="launcher-btn ghost"
          :disabled="props.busyAny"
          @click="comparing = true"
        >{{ APP.result.compare }}</button>
        <span class="flex-1" />
        <span v-if="props.current.fromHistory" class="text-caption text-faint">{{ APP.result.historyNoSource }}</span>
      </div>
    </div>
  </section>
  <UiDialog v-if="comparing" size="wide" :title="APP.result.rawTitle" :subtitle="APP.result.rawHint" @close="comparing = false">
    <pre class="select-text whitespace-pre-wrap break-all text-body">{{ props.current.metadata.rawText }}</pre>
  </UiDialog>
</template>
