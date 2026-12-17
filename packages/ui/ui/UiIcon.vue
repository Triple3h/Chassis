<script setup lang="ts">
/**
 * 插件页图标：**与宿主共用同一份 Phosphor 字典**（`packages/ui/lib/icons.ts`）。
 * 统一 256×256 viewBox、fill="currentColor"，支持 regular / duotone / fill / bold 四档层次。
 */
import { computed } from 'vue'
import { ICON_VIEWBOX, iconMarkup, type IconVariant } from '../lib/icons'

const props = withDefaults(
  defineProps<{
    name: string
    size?: number | string
    /** 风格层次：默认 regular；传 duotone 可获得双色光学层次 */
    variant?: IconVariant
    /** 兼容旧调用方传描边数字（>= 2.1 自动映射为 bold） */
    weight?: number
  }>(),
  { size: 16 },
)

const resolvedVariant = computed<IconVariant>(() => {
  if (props.variant) return props.variant
  if (typeof props.weight === 'number' && props.weight >= 2.1) return 'bold'
  return 'regular'
})

const markup = computed(
  () => iconMarkup(props.name, resolvedVariant.value) ?? iconMarkup('info', resolvedVariant.value) ?? '',
)
</script>

<template>
  <svg
    :width="props.size"
    :height="props.size"
    :viewBox="ICON_VIEWBOX"
    fill="currentColor"
    aria-hidden="true"
    class="shrink-0"
    v-html="markup"
  />
</template>
