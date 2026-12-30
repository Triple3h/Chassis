<script setup lang="ts">
import { onUnmounted, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { APP } from '../locales/zh-CN'

const props = defineProps<{
  autoClipboard: boolean
  clipboardRead: boolean
  saveHistory: boolean
  hasHistory: boolean
  engineText: string
  languageText: string
  busy?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:autoClipboard', value: boolean): void
  (e: 'close'): void
  (e: 'update:saveHistory', value: boolean): void
  (e: 'clearHistory'): void
  (e: 'cleanTemp'): void
}>()

const armed = ref(false)
let armTimer = 0

onUnmounted(() => {
  if (armTimer) window.clearTimeout(armTimer)
})

function toggleHistory(): void {
  emit('update:saveHistory', !props.saveHistory)
}

function onClearHistory(): void {
  if (!armed.value) {
    armed.value = true
    armTimer = window.setTimeout(() => {
      armed.value = false
    }, 3000)
    return
  }
  armed.value = false
  if (armTimer) window.clearTimeout(armTimer)
  emit('clearHistory')
}
</script>

<template>
  <UiDialog :title="APP.settings.title" :subtitle="APP.settings.subtitle" size="md" @close="emit('close')">
    <div class="ocr-dialog-stack">
      <div class="ocr-setting-row">
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium text-fg">{{ APP.settings.autoClipboard }}</div>
          <div class="mt-1 text-caption leading-4 text-muted">{{ clipboardRead ? APP.settings.autoClipboardHint : APP.clipboardDenied }}</div>
        </div>
        <button
          class="ocr-switch"
          :class="{ 'is-on': clipboardRead && autoClipboard }"
          role="switch"
          :aria-checked="clipboardRead && autoClipboard"
          :aria-label="APP.settings.autoClipboard"
          :disabled="busy || !clipboardRead"
          @click="emit('update:autoClipboard', !autoClipboard)"
        >
          <span class="ocr-switch-thumb" />
        </button>
      </div>
      <div class="ocr-setting-row">
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium text-fg">{{ APP.settings.saveHistory }}</div>
          <div class="mt-1 text-caption leading-4 text-muted">{{ APP.settings.saveHistoryHint }}</div>
        </div>
        <button
          class="ocr-switch"
          :class="{ 'is-on': saveHistory }"
          role="switch"
          :aria-checked="props.saveHistory"
          :aria-label="APP.settings.saveHistory"
          :disabled="props.busy"
          @click="toggleHistory"
        >
          <span class="ocr-switch-thumb" />
        </button>
      </div>

      <div class="ocr-info-card">
        <div class="text-ui font-medium text-fg">{{ APP.settings.privacyTitle }}</div>
        <ul class="ocr-info-list text-caption text-muted">
          <li v-for="line in APP.settings.privacyLines" :key="line">{{ line }}</li>
        </ul>
      </div>

      <div class="ocr-setting-row">
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium text-fg">{{ APP.pane.engineChip }} / {{ APP.pane.langChip }}</div>
          <div class="mt-1 text-caption text-muted">{{ engineText }} · {{ languageText }}</div>
        </div>
      </div>

      <div class="ocr-setting-row">
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium text-fg">{{ APP.settings.cleanTemp }}</div>
          <div class="mt-1 text-caption leading-4 text-muted">{{ APP.settings.cleanTempHint }}</div>
        </div>
        <button class="launcher-btn" :disabled="props.busy" @click="emit('cleanTemp')">
          <UiIcon name="trash" :size="14" />
          {{ APP.settings.cleanTemp }}
        </button>
      </div>
    </div>

    <template #footer>
      <button class="launcher-btn ghost danger" :disabled="!props.hasHistory || props.busy" @click="onClearHistory">
        <UiIcon name="trash" :size="14" />
        {{ armed ? APP.history.clearArmed : APP.settings.clearHistory }}
      </button>
      <span class="flex-1" />
      <button class="launcher-btn" @click="emit('close')">{{ APP.settings.close }}</button>
    </template>
  </UiDialog>
</template>
