<script setup lang="ts">
import UiDialog from '@launcher/ui/UiDialog.vue'

withDefaults(
  defineProps<{
    title: string
    message: string
    confirmLabel?: string
  }>(),
  { confirmLabel: '删除' },
)

const emit = defineEmits<{ (e: 'confirm'): void; (e: 'close'): void }>()
</script>

<template>
  <UiDialog :title="title" size="sm" @close="emit('close')">
    <p class="text-[12px] leading-5 text-muted">{{ message }}</p>
    <template #footer>
      <button class="launcher-btn ghost ml-auto" @click="emit('close')">取消</button>
      <button class="launcher-btn danger" @click="emit('confirm')">{{ confirmLabel }}</button>
    </template>
  </UiDialog>
</template>
