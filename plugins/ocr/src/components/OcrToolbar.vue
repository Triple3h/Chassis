<script setup lang="ts">
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { APP } from '../locales/zh-CN'
import type { BusyKind } from '../core/types'

const props = defineProps<{
  busy: BusyKind
  canAct: boolean
  clipboardRead: boolean
  waitShot: boolean
  screenshotBlocked: boolean
  screenshotHint: string
  language: string
  languageOptions: Array<{ value: string; label: string }>
  languageDisabled: boolean
}>()

const emit = defineEmits<{
  (e: 'screenshot'): void
  (e: 'cancel-shot'): void
  (e: 'pick'): void
  (e: 'clipboard'): void
  (e: 'update:language', value: string): void
}>()

function onLanguage(value: string | number): void {
  emit('update:language', String(value))
}
</script>

<template>
  <div class="ocr-toolbar">
    <button
      class="launcher-btn primary"
      :disabled="props.screenshotBlocked"
      :title="props.screenshotHint || APP.toolbar.screenshot"
      @click="emit('screenshot')"
    >
      <UiIcon name="camera" :size="14" />
      {{ props.busy === 'screenshot' ? APP.toolbar.screenshotBusy : APP.toolbar.screenshot }}
    </button>
    <button v-if="props.waitShot" class="launcher-btn ghost" @click="emit('cancel-shot')">
      {{ APP.toolbar.cancelWait }}
    </button>
    <button class="launcher-btn" :disabled="!props.canAct" @click="emit('pick')">
      <UiIcon name="image" :size="14" />
      {{ props.busy === 'pick' ? APP.toolbar.pickBusy : APP.toolbar.pick }}
    </button>
    <button class="launcher-btn" :disabled="!props.canAct || !clipboardRead" :title="clipboardRead ? undefined : APP.clipboardDenied" @click="emit('clipboard')">
      <UiIcon name="clipboard" :size="14" />
      {{ props.busy === 'clipboard' ? APP.toolbar.clipboardBusy : APP.toolbar.clipboard }}
    </button>
    <span class="flex-1" />
    <div class="ocr-language">
      <span class="shrink-0 text-caption text-muted">{{ APP.toolbar.languageLabel }}</span>
      <UiSelect
        :model-value="props.language"
        :options="props.languageOptions"
        :disabled="props.languageDisabled"
        :placeholder="APP.toolbar.languageAuto"
        @update:model-value="onLanguage"
      />
    </div>
  </div>
</template>
