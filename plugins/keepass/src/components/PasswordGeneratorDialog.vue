<script setup lang="ts">
import { ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import type { GeneratorPrefs } from '../core/prefs'
import PasswordGeneratorPanel from './PasswordGeneratorPanel.vue'

defineProps<{
  modelValue: GeneratorPrefs
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: GeneratorPrefs): void
  (e: 'copy', value: string): void
  (e: 'close'): void
}>()

const panelRef = ref<InstanceType<typeof PasswordGeneratorPanel> | null>(null)

function copyCurrent(): void {
  const value = panelRef.value?.currentValue() ?? ''
  if (value) emit('copy', value)
}
</script>

<template>
  <UiDialog
    title="随机密码生成器"
    size="md"
    subtitle="本机加密随机源生成，不会记录到磁盘"
    @close="emit('close')"
  >
    <PasswordGeneratorPanel
      ref="panelRef"
      :model-value="modelValue"
      mode="standalone"
      @update:model-value="emit('update:modelValue', $event)"
      @copy="emit('copy', $event)"
    />

    <template #footer>
      <button type="button" class="launcher-btn" @click="panelRef?.regenerate()">
        <UiIcon name="refresh" :size="13" />
        重新生成
      </button>
      <button type="button" class="launcher-btn primary ml-auto" @click="copyCurrent">
        <UiIcon name="copy" :size="13" />
        复制密码
      </button>
    </template>
  </UiDialog>
</template>
