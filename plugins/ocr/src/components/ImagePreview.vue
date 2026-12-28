<script setup lang="ts">
import UiIcon from '@launcher/ui/UiIcon.vue'
import { APP } from '../locales/zh-CN'
import { sourceLabel } from '../core/format'
import type { CurrentResult } from '../core/types'

const props = defineProps<{
  current: CurrentResult
  isEdited: boolean
  imageMetaText: string
}>()
</script>

<template>
  <section class="ocr-pane">
    <div class="ocr-pane-head">
      <UiIcon name="image" :size="14" class="text-muted" />
      <span class="text-ui font-medium text-fg">{{ APP.pane.previewTitle }}</span>
      <span class="flex-1" />
      <span class="launcher-chip">{{ sourceLabel(props.current.sourceKind) }}</span>
      <span v-if="props.isEdited" class="launcher-chip">{{ APP.pane.edited }}</span>
    </div>
    <div class="ocr-pane-body">
      <div class="ocr-preview-stage">
        <img
          v-if="props.current.preview"
          class="ocr-preview-img"
          :src="props.current.preview"
          :alt="APP.pane.previewTitle"
        />
        <span v-else class="text-caption text-faint">
          {{ props.current.fromHistory ? APP.pane.fromHistory : APP.pane.noPreview }}
        </span>
      </div>
      <div class="flex flex-wrap items-center gap-2 text-caption text-muted">
        <span v-if="props.imageMetaText" class="tabular-nums">{{ props.imageMetaText }}</span>
        <span v-if="props.current.fromHistory" class="launcher-chip">{{ APP.history.title }}</span>
      </div>
    </div>
  </section>
</template>
