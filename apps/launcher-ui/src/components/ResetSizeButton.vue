<script setup lang="ts">
import { t } from '../lib/locale'
import IconGlyph from './IconGlyph.vue'

/**
 * 「恢复」（requirements §3.1）：删掉用户保存的尺寸覆盖、回到清单声明的默认值。
 * 插件页 footer 常驻；宿主搜索态在搜索栏右侧（`label=false`，那一行空间紧，靠 title 说明），
 * 插件页在宿主 footer 右侧（`label=true`）。
 */
withDefaults(defineProps<{ label?: boolean; disabled?: boolean }>(), { label: false, disabled: false })

const emit = defineEmits<{ (e: 'reset'): void }>()
</script>

<template>
  <button
    type="button"
    class="reset-size"
    :class="{ 'reset-size-labeled': label }"
    :disabled="disabled"
    :title="disabled ? t('已经是插件默认尺寸', 'Already at default size') : t('恢复默认大小（清掉保存的尺寸，回到插件声明的尺寸）', 'Clear saved size and restore the default')"
    @click="emit('reset')"
  >
    <IconGlyph name="maximize" :size="13" />
    <span v-if="label">{{ t('恢复', 'Reset') }}</span>
  </button>
</template>

<style scoped>
.reset-size {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 24px;
  padding: 0 8px;
  border-radius: var(--cx-radius-control);
  border: none;
  color: var(--cx-text-secondary);
  background: transparent;
  font-size: 11.5px;
  transition:
    color var(--motion-instant) var(--motion-ease-move),
    background-color var(--motion-instant) var(--motion-ease-move);
}

.reset-size-labeled {
  padding: 0 10px;
}

.reset-size:hover:not(:disabled) {
  color: var(--cx-text-primary);
  background: var(--cx-control-hover);
}

.reset-size:focus-visible {
  outline: var(--cx-focus-width) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset);
}

.reset-size:active:not(:disabled) {
  background: var(--sel);
}

.reset-size:disabled {
  opacity: 0.45;
  cursor: default;
}
</style>
