<script setup lang="ts">
import { t } from '../lib/locale'
import IconGlyph from './IconGlyph.vue'

/**
 * 「保存」（requirements §3.1）：把当前窗口尺寸显式写进配置，覆盖插件清单声明的默认值。
 * 拖动本身不记忆 —— 只有点了这个按钮，下次打开（含独立窗口）才沿用。
 */
withDefaults(defineProps<{ label?: boolean; disabled?: boolean }>(), { label: false, disabled: false })

const emit = defineEmits<{ (e: 'save'): void }>()
</script>

<template>
  <button
    type="button"
    class="save-size"
    :class="{ 'save-size-labeled': label }"
    :disabled="disabled"
    :title="disabled ? t('大小没有变化（保存只记宽高，不记位置）', 'Window size unchanged') : t('保存当前大小（只记宽高、覆盖插件默认值，下次沿用）', 'Use this width and height next time')"
    @click="emit('save')"
  >
    <IconGlyph name="save" :size="13" />
    <span v-if="label">{{ t('保存', 'Save') }}</span>
  </button>
</template>

<style scoped>
.save-size {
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

.save-size-labeled {
  padding: 0 10px;
}

.save-size:hover:not(:disabled) {
  color: var(--cx-text-primary);
  background: var(--cx-control-hover);
}

.save-size:focus-visible {
  outline: var(--cx-focus-width) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset);
}

.save-size:active:not(:disabled) {
  background: var(--sel);
}

.save-size:disabled {
  opacity: 0.45;
  cursor: default;
}
</style>
