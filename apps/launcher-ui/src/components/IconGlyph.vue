<script setup lang="ts">
import { computed } from 'vue'
import { ICON_VIEWBOX, iconMarkup, iconTone, type IconVariant } from '../lib/icons'

const props = withDefaults(
  defineProps<{
    name?: string
    size?: number
    tile?: boolean
    variant?: IconVariant
  }>(),
  {
    size: 20,
    tile: false,
  },
)

const isRemote = computed(() => Boolean(props.name && /^(https?:|data:)/.test(props.name)))
const resolvedVariant = computed<IconVariant>(() => props.variant ?? (props.tile ? 'duotone' : 'regular'))
/** 字典里存的是 Phosphor svg 子元素（v-html 渲染），未命中就退回首字母占位 */
const markup = computed(() => iconMarkup(props.name, resolvedVariant.value))
const tone = computed(() => (props.tile ? iconTone(props.name) : undefined))
const radius = computed(() => `${Math.round(props.size * 0.225 * 10) / 10}px`)
const initials = computed(() => {
  const raw = props.name ?? ''
  return raw.replace(/[^a-zA-Z0-9\u4e00-\u9fa5]/g, '').slice(0, 1).toUpperCase() || '·'
})
/** 磁贴模式下字形占外框的 56%（Phosphor 256 网格光学比例） */
const glyphSize = computed(() => (props.tile ? Math.round(props.size * 0.56) : props.size))
const box = computed(() => ({ width: `${props.size}px`, height: `${props.size}px` }))
</script>

<template>
  <img
    v-if="isRemote"
    :src="name"
    :width="size"
    :height="size"
    class="icon-remote shrink-0 object-contain"
    :style="{ borderRadius: radius }"
    alt=""
    draggable="false"
  />
  <span
    v-else-if="markup"
    class="shrink-0 flex items-center justify-center"
    :class="tile ? 'icon-tile' : 'text-current'"
    :data-tone="tone"
    :style="tile ? { ...box, borderRadius: radius } : undefined"
  >
    <svg
      :width="glyphSize"
      :height="glyphSize"
      :viewBox="ICON_VIEWBOX"
      fill="currentColor"
      aria-hidden="true"
      v-html="markup"
    />
  </span>
  <span
    v-else
    class="icon-tile shrink-0 flex items-center justify-center font-semibold"
    data-tone="slate"
    :style="{ ...box, borderRadius: radius, fontSize: `${Math.round(size * 0.42)}px` }"
    >{{ initials }}</span
  >
</template>

<style scoped>
/* 精密陶瓷磁贴：明暗主题 + 13 档低饱和语义色相令牌定义在 app.css，保持克制且层次分明 */
.icon-tile {
  background: var(--cx-tile-bg, var(--cx-control));
  border: 1px solid var(--cx-tile-border, var(--cx-border-soft));
  box-shadow: var(--cx-tile-shadow, none);
  color: var(--cx-tile-fg, var(--cx-text-secondary));
}

.icon-remote {
  filter: none;
}
</style>
