<script setup lang="ts">
import IconGlyph from './IconGlyph.vue'
import { t } from '../lib/locale'

const labels = new Map([
  ['用插件处理', 'Use with'],
  ['常用', 'Pinned'],
  ['最佳匹配', 'Best matches'],
  ['最近使用', 'Recent'],
  ['已安装插件', 'Installed plugins'],
])

/** 分区头（DESIGN §7.5）：标题 + 计数 + 一个 12px 箭头；整行可点。 */
const props = defineProps<{ label: string; total: number; expanded: boolean; collapsible: boolean; height: number }>()
const emit = defineEmits<{ (e: 'toggle'): void }>()

function toggle(): void {
  if (props.collapsible) emit('toggle')
}
</script>

<template>
  <button
    type="button"
    class="section-header"
    :class="collapsible ? 'is-collapsible' : ''"
    :style="{ height: `${height}px` }"
    :aria-expanded="collapsible ? expanded : undefined"
    :disabled="!collapsible"
    @click="toggle"
  >
    <span class="section-title">{{ t(label, labels.get(label) ?? label) }}</span>
    <span v-if="collapsible" class="section-count">{{ total }}</span>
    <IconGlyph
      v-if="collapsible"
      name="chevron-down"
      :size="12"
      class="section-chevron"
      :class="expanded ? '' : 'is-collapsed'"
    />
  </button>
</template>

<style scoped>
.section-header {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 0 4px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  text-align: left;
  user-select: none;
  transition: background-color var(--cx-dur-fast) var(--cx-ease-standard);
}

.section-header:disabled {
  cursor: default;
}

.section-header.is-collapsible {
  cursor: pointer;
}

.section-header.is-collapsible:hover {
  background: var(--cx-hover);
}

.section-header:focus-visible {
  outline: var(--cx-focus-width) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset);
}

.section-title {
  flex: none;
  font-size: var(--cx-text-section);
  font-weight: 600;
  letter-spacing: 0;
  color: var(--cx-text-secondary);
}

.section-count {
  flex: none;
  margin-left: auto;
  font-family: var(--cx-font-mono);
  font-size: var(--cx-text-micro);
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  color: var(--cx-text-tertiary);
}

.section-chevron {
  flex: none;
  color: var(--cx-text-tertiary);
  transition: transform var(--cx-dur-fast) var(--cx-ease-standard);
}

.section-chevron.is-collapsed {
  transform: rotate(-90deg);
}
</style>
