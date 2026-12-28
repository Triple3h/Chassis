<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import { useVirtualList } from '@launcher/ui/virtual'
import { APP } from '../locales/zh-CN'
import { excerpt, formatClock, languageLabel, sourceLabel } from '../core/format'
import type { HistoryEntry } from '../core/types'

const ROW_HEIGHT = 72

const props = defineProps<{
  entries: HistoryEntry[]
  saveHistory: boolean
  busy?: boolean
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'select', entry: HistoryEntry): void
  (e: 'remove', id: string): void
  (e: 'clear'): void
  (e: 'update:saveHistory', value: boolean): void
}>()

const listEl = ref<HTMLElement | null>(null)
const armed = ref(false)
let armTimer = 0

const { startIndex, endIndex, offsetY, totalHeight } = useVirtualList(listEl, {
  count: computed(() => props.entries.length),
  rowHeight: ROW_HEIGHT,
})

const rows = computed(() => props.entries.slice(startIndex.value, endIndex.value))
const canClear = computed(() => props.entries.length > 0)

watch(
  () => props.entries.length,
  () => {
    armed.value = false
  },
)

onUnmounted(() => {
  if (armTimer) window.clearTimeout(armTimer)
})

function toggleHistory(): void {
  emit('update:saveHistory', !props.saveHistory)
}

function onClear(): void {
  if (!canClear.value) return
  if (!armed.value) {
    armed.value = true
    armTimer = window.setTimeout(() => {
      armed.value = false
    }, 3000)
    return
  }
  armed.value = false
  if (armTimer) window.clearTimeout(armTimer)
  emit('clear')
}

function onSelect(entry: HistoryEntry): void {
  emit('select', entry)
}
</script>

<template>
  <UiDialog :title="APP.history.title" :subtitle="APP.history.subtitle" size="wide" @close="emit('close')">
    <div class="ocr-dialog-stack">
      <div class="ocr-setting-row">
        <div class="min-w-0 flex-1">
          <div class="text-ui font-medium text-fg">{{ APP.history.toggleLabel }}</div>
          <div class="mt-1 text-caption leading-4 text-muted">{{ APP.history.toggleHint }}</div>
        </div>
        <button
          class="ocr-switch"
          :class="{ 'is-on': saveHistory }"
          role="switch"
          :aria-checked="props.saveHistory"
          :aria-label="APP.history.toggleLabel"
          :disabled="props.busy"
          @click="toggleHistory"
        >
          <span class="ocr-switch-thumb" />
        </button>
      </div>

      <template v-if="!saveHistory">
        <EmptyState icon="history" :title="APP.history.disabledTitle" :hint="APP.history.disabledHint" />
      </template>
      <template v-else-if="entries.length === 0">
        <EmptyState icon="history" :title="APP.history.emptyTitle" :hint="APP.history.emptyHint" />
      </template>
      <template v-else>
        <div ref="listEl" class="ocr-history-list launcher-scroll" role="list" :aria-label="APP.history.title">
          <div class="relative w-full" :style="{ height: totalHeight + 'px' }">
            <div
              v-for="(entry, i) in rows"
              :key="entry.id"
              class="ocr-history-row"
              role="listitem"
              :style="{ transform: `translateY(${offsetY + i * ROW_HEIGHT}px)`, height: ROW_HEIGHT + 'px' }"
            >
              <button class="ocr-history-main" :title="APP.history.useEntry" @click="onSelect(entry)">
                <span class="ocr-history-text text-ui text-fg">{{ excerpt(entry.text, 108) }}</span>
                <span class="ocr-history-meta text-caption text-muted">
                  <span class="tabular-nums">{{ formatClock(entry.createdAt) }}</span>
                  <span>{{ sourceLabel(entry.source) }}</span>
                  <span v-if="entry.language">{{ languageLabel(entry.language) }}</span>
                </span>
              </button>
              <button
        class="launcher-btn ghost"
        :title="APP.history.deleteOne"
        :aria-label="APP.history.deleteOne"
        :disabled="props.busy"
        @click="emit('remove', entry.id)"
              >
                <UiIcon name="trash" :size="14" />
              </button>
            </div>
          </div>
        </div>
      </template>
    </div>

    <template #footer>
      <span class="text-caption text-muted tabular-nums">{{ APP.history.total.replace('{n}', String(entries.length)) }}</span>
      <span class="flex-1" />
      <button
        v-if="entries.length > 0"
        class="launcher-btn ghost danger"
        :disabled="!canClear || props.busy"
        @click="onClear"
      >
        <UiIcon name="trash" :size="14" />
        {{ armed ? APP.history.clearArmed : APP.history.clear }}
      </button>
      <button class="launcher-btn" @click="emit('close')">{{ APP.actions.cancel }}</button>
    </template>
  </UiDialog>
</template>
