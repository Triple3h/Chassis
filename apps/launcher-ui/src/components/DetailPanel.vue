<script setup lang="ts">
import { t } from '../lib/locale'
import IconGlyph from './IconGlyph.vue'

/** 二级面板（DESIGN §7.8）：覆盖在网格右侧，不挤压列数。 */
defineProps<{ title: string; text: string }>()
defineEmits<{ (e: 'close'): void }>()
</script>

<template>
  <div class="detail-panel absolute bottom-2 right-2 top-2 z-20 flex w-80 flex-col overflow-hidden">
    <div class="flex h-11 shrink-0 items-center gap-2 px-4">
      <span class="detail-title truncate">{{ title }}</span>
      <button type="button" class="detail-close ml-auto" :title="t('关闭详情', 'Close details')" :aria-label="t('关闭详情', 'Close details')" @click="$emit('close')">
        <IconGlyph name="x" :size="16" />
      </button>
    </div>
    <pre class="detail-body flex-1 overflow-auto px-4 pb-4 pt-1 font-sans">{{ text }}</pre>
  </div>
</template>

<style scoped>
/* 进出场由 App.vue 的 <Transition name="motion-slide-right"> 负责 */
.detail-panel {
  border-radius: var(--cx-radius-panel);
  border: 1px solid var(--cx-border);
  background: var(--cx-panel);
  box-shadow: var(--cx-shadow-overlay);
}

.detail-title {
  font-size: var(--cx-text-subhead);
  font-weight: 600;
  color: var(--cx-text-primary);
}

.detail-close {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  flex: none;
  border-radius: 999px;
  color: var(--cx-text-tertiary);
  transition:
    background-color var(--cx-dur-fast) var(--cx-ease-standard),
    color var(--cx-dur-fast) var(--cx-ease-standard);
}

.detail-close:hover {
  background: var(--cx-control-hover);
  color: var(--cx-text-primary);
}

.detail-close:focus-visible {
  outline: var(--cx-focus-width) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset);
}

.detail-body {
  font-size: var(--cx-text-body);
  line-height: 1.5;
  color: var(--cx-text-secondary);
  white-space: pre-wrap;
  overflow-wrap: break-word;
}
</style>
