<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'

export interface ToolItem {
  id: string
  label: string
  icon?: string
  danger?: boolean
}

const props = defineProps<{ label: string; items: ToolItem[] }>()
const emit = defineEmits<{ (e: 'pick', id: string): void }>()

const open = ref(false)
const trigger = ref<HTMLElement | null>(null)
const pos = ref({ top: 0, left: 0 })

function place(): void {
  const rect = trigger.value?.getBoundingClientRect()
  if (!rect) return
  pos.value = { top: rect.bottom + 4, left: Math.max(8, rect.right - 200) }
}

function toggle(): void {
  open.value = !open.value
  if (open.value) place()
}

function pick(id: string): void {
  open.value = false
  emit('pick', id)
}

function onDocPointer(event: PointerEvent): void {
  if (!open.value) return
  const target = event.target as Node | null
  if (trigger.value?.contains(target)) return
  if ((target as HTMLElement | null)?.closest('.launcher-menu')) return
  open.value = false
}

function onKey(event: KeyboardEvent): void {
  if (open.value && event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    open.value = false
  }
}

onMounted(() => {
  window.addEventListener('pointerdown', onDocPointer, true)
  window.addEventListener('keydown', onKey, true)
})
onUnmounted(() => {
  window.removeEventListener('pointerdown', onDocPointer, true)
  window.removeEventListener('keydown', onKey, true)
})
</script>

<template>
  <div ref="trigger" class="contents">
    <button class="launcher-btn ghost" :title="label" @click="toggle">
      <UiIcon name="file-text" :size="13" />
      <span class="hidden min-[820px]:inline">{{ label }}</span>
    </button>
    <Teleport to="body">
      <div
        v-if="open"
        class="launcher-menu fixed z-50 min-w-[190px] py-1"
        :style="{ top: pos.top + 'px', left: pos.left + 'px' }"
      >
        <button
          v-for="item in props.items"
          :key="item.id"
          class="launcher-menu-item flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[12.5px]"
          :class="item.danger ? 'text-danger' : ''"
          @click="pick(item.id)"
        >
          <UiIcon v-if="item.icon" :name="item.icon" :size="13" class="shrink-0" />
          <span class="truncate">{{ item.label }}</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>
