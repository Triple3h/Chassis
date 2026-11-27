<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'

const props = withDefaults(
  defineProps<{
    title: string
    label: string
    value?: string
    placeholder?: string
    confirmLabel?: string
  }>(),
  { value: '', placeholder: '', confirmLabel: '确定' },
)

const emit = defineEmits<{ (e: 'confirm', value: string): void; (e: 'close'): void }>()

const draft = ref(props.value)
const inputEl = ref<HTMLInputElement | null>(null)

onMounted(() => {
  void nextTick(() => {
    inputEl.value?.focus()
    inputEl.value?.select()
  })
})

function submit(): void {
  const text = draft.value.trim()
  if (!text) return
  emit('confirm', text)
}
</script>

<template>
  <UiDialog :title="title" size="sm" @close="emit('close')">
    <form class="flex flex-col gap-1.5" @submit.prevent="submit">
      <label class="text-[11.5px] text-muted">{{ label }}</label>
      <input ref="inputEl" v-model="draft" class="launcher-input" :placeholder="placeholder" spellcheck="false" />
    </form>
    <template #footer>
      <button class="launcher-btn ghost ml-auto" @click="emit('close')">取消</button>
      <button class="launcher-btn primary" :disabled="!draft.trim()" @click="submit">{{ confirmLabel }}</button>
    </template>
  </UiDialog>
</template>
