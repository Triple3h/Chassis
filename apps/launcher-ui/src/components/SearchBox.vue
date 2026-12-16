<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import IconGlyph from './IconGlyph.vue'
import { SHORTCUT_BTN_GAP, SHORTCUT_BTN_SIZE, SHORTCUT_CLUSTER_GAP } from '../lib/grid'
import type { ShortcutView } from '../lib/types'

const props = defineProps<{
  modelValue: string
  placeholder?: string
  busy?: boolean
  /** 展开态（下方面板可见）；折叠态只有这一行胶囊与液态玻璃圆钮 */
  expanded?: boolean
  /** 揭示组（固定快捷圆钮 + 设置）是否已浮出 */
  revealed?: boolean
  /** 焦点来自 Tab 键盘导航：才画搜索胶囊的外环 */
  keyboardNav?: boolean
  shortcuts?: ShortcutView[]
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'settings'): void
  (e: 'open-shortcut', shortcut: ShortcutView): void
}>()

const input = ref<HTMLInputElement | null>(null)
/** 输入框本身是否持有焦点：Tab 到胶囊里的按钮时，环该落在按钮上，不是整条胶囊 */
const inputFocused = ref(false)
/** 结果面板展开时快捷圆钮退场，只保留右上角设置钮 */
const shortcuts = computed(() => (props.expanded ? [] : (props.shortcuts ?? [])))
const clusterOpen = computed(() => Boolean(props.expanded) || Boolean(props.revealed))
const placeholderText = computed(() => props.placeholder || '聚焦搜索')
const showClear = computed(() => props.modelValue.length > 0 && !props.busy)

/** 展开态设置钮用 40px 平面圆钮；折叠态全组圆钮用 52px 等量级大圆钮（对标 Spotlight 比例） */
const buttonSize = computed(() => (props.expanded ? 40 : SHORTCUT_BTN_SIZE))

/** 揭示组内部按钮总宽度（不含与搜索胶囊之间的间距） */
const clusterWidth = computed(() => {
  const total = shortcuts.value.length + 1
  return total * buttonSize.value + Math.max(0, total - 1) * SHORTCUT_BTN_GAP
})

watch(
  () => props.modelValue,
  (value) => {
    const el = input.value
    if (el && el.value !== value) el.value = value
  },
)

function onInput(event: Event): void {
  emit('update:modelValue', (event.target as HTMLInputElement).value)
}

function clear(): void {
  emit('update:modelValue', '')
  input.value?.focus()
}

function focus(): void {
  input.value?.focus()
  input.value?.select()
}

defineExpose({ focus, input })
</script>

<template>
  <!-- 宿主固定在屏幕中间：这一行只负责显示与点击（窗口拖动仅限插件页，见 App.vue） -->
  <div class="search-row" :class="{ 'is-expanded': expanded }">
    <div
      class="search"
      :class="{ 'is-collapsed': !expanded, 'is-tabbing': keyboardNav && inputFocused }"
      role="search"
    >
      <span class="search-glyph" aria-hidden="true"><IconGlyph name="search" :size="20" /></span>
      <input
        ref="input"
        :value="modelValue"
        :placeholder="placeholderText"
        class="search-input"
        aria-label="搜索"
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        @input="onInput"
        @focus="inputFocused = true"
        @blur="inputFocused = false"
      />
      <button v-if="showClear" type="button" class="search-clear" aria-label="清空搜索" @click="clear">
        <IconGlyph name="x" :size="14" />
      </button>
      <span v-if="busy" class="search-busy" aria-hidden="true"><IconGlyph name="loader" :size="16" /></span>
    </div>

    <!-- 空闲揭示组：固定快捷圆钮 + 设置圆钮，折叠态全组 52px 等大（DESIGN §15 / §16.8） -->
    <div
      class="pin-cluster"
      :class="{ 'is-revealed': clusterOpen }"
      :style="{
        '--cluster-width': `${clusterWidth}px`,
        '--cluster-gap': `${SHORTCUT_CLUSTER_GAP}px`,
        '--pin-size': `${buttonSize}px`,
      }"
      role="group"
      :aria-label="expanded ? '设置' : '固定快捷入口'"
    >
      <div class="pin-cluster-inner">
        <button
          v-for="(shortcut, idx) in shortcuts"
          :key="shortcut.id"
          type="button"
          class="pin-btn"
          :class="{ 'is-unavailable': shortcut.unavailable }"
          :style="{ '--pin-index': String(idx) }"
          :aria-label="shortcut.title"
          :title="shortcut.unavailable ? `${shortcut.title}（${shortcut.reason ?? '不可用'}）` : shortcut.title"
          data-shortcut
          @pointerdown.stop
          @click="emit('open-shortcut', shortcut)"
        >
          <IconGlyph :name="shortcut.icon ?? 'app-window'" :size="shortcut.result ? 26 : 22" />
          <span v-if="shortcut.unavailable" class="pin-slash" aria-hidden="true" />
        </button>
        <button
          type="button"
          class="pin-btn settings-btn"
          :style="{ '--pin-index': String(shortcuts.length) }"
          aria-label="设置"
          title="设置 (⌘,)"
          @pointerdown.stop
          @click="emit('settings')"
        >
          <IconGlyph name="settings" :size="expanded ? 18 : 21" />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.search-row {
  flex: none;
  display: flex;
  align-items: center;
  width: 100%;
  height: var(--cx-search-height, 56px);
  padding: 0 var(--cx-space-4, 16px);
  /* 顶边固定 16px，展开态与折叠态搜索胶囊 Y 坐标像素级重合，绝不上下跳动 */
  margin: 16px 0 8px;
}

/* ── 搜索胶囊 · 56px（DESIGN §7.1）────────────────────────── */
.search {
  flex: 1 1 auto;
  min-width: 300px;
  height: var(--cx-search-height, 56px);
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 0 16px 0 20px;
  border-radius: var(--cx-radius-capsule, 999px);
  border: 1px solid var(--cx-border);
  background: var(--cx-control);
  transition:
    border-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    box-shadow var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.search:hover {
  border-color: var(--cx-border-strong);
}

.search:focus-within {
  border-color: var(--cx-border-strong);
}

/* 只有键盘导航才画外环：程序化聚焦（唤醒）/ 鼠标点击只保留光标 */
.search.is-tabbing {
  border-color: var(--cx-accent);
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

/* ── 折叠态无壳（降级 CSS 液态玻璃质感：Windows / 浏览器开发态）── */
.search.is-collapsed {
  --sb-sheet-bg: linear-gradient(180deg, rgba(48, 48, 54, 0.9), rgba(30, 30, 35, 0.88));
  --sb-sheet-line: rgba(255, 255, 255, 0.2);
  --sb-sheet-line-hover: rgba(255, 255, 255, 0.3);
  --sb-sheet-shadow: 0 14px 32px rgba(0, 0, 0, 0.42), 0 2px 8px rgba(0, 0, 0, 0.24), inset 0 1px 0 rgba(255, 255, 255, 0.2);
  background: var(--sb-sheet-bg);
  border-color: var(--sb-sheet-line);
  box-shadow: var(--sb-sheet-shadow);
}

.search.is-collapsed:hover {
  border-color: var(--sb-sheet-line-hover);
}

/* 亮色降级态：温润高光玻璃胶囊 + 轻柔投影 */
:global([data-theme='light'] .search.is-collapsed) {
  --sb-sheet-bg: linear-gradient(180deg, rgba(255, 255, 255, 0.94), rgba(244, 245, 250, 0.9));
  --sb-sheet-line: rgba(0, 0, 0, 0.11);
  --sb-sheet-line-hover: rgba(0, 0, 0, 0.18);
  --sb-sheet-shadow: 0 12px 28px rgba(0, 0, 0, 0.12), 0 2px 6px rgba(0, 0, 0, 0.06), inset 0 1px 0 rgba(255, 255, 255, 0.95);
  background: var(--sb-sheet-bg);
  border-color: var(--sb-sheet-line);
  box-shadow: var(--sb-sheet-shadow);
}

/* ── macOS 原生 Liquid Glass / Vibrancy 模式 ──────────────────
   下方已有壳层绘制的原生 NSGlassEffectView 实时折射桌面：
   WebView 侧完全让出底色，只留克制的光学边缘高光与 hover 提亮。 */
:global([data-native-surface='liquid-glass'] .search.is-collapsed),
:global([data-native-surface='vibrancy'] .search.is-collapsed) {
  --sb-native-bg: rgba(255, 255, 255, 0.04);
  --sb-native-line: rgba(255, 255, 255, 0.22);
  --sb-native-line-hover: rgba(255, 255, 255, 0.34);
  --sb-native-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.22);
  background: var(--sb-native-bg);
  border-color: var(--sb-native-line);
  box-shadow: var(--sb-native-shadow);
}

:global([data-theme='light'][data-native-surface='liquid-glass'] .search.is-collapsed),
:global([data-theme='light'][data-native-surface='vibrancy'] .search.is-collapsed) {
  --sb-native-bg: rgba(255, 255, 255, 0.14);
  --sb-native-line: rgba(255, 255, 255, 0.65);
  --sb-native-line-hover: rgba(255, 255, 255, 0.85);
  --sb-native-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.85), 0 0 0 0.5px rgba(0, 0, 0, 0.08);
  background: var(--sb-native-bg);
  border-color: var(--sb-native-line);
  box-shadow: var(--sb-native-shadow);
}

:global([data-native-surface='liquid-glass'] .search.is-collapsed:hover),
:global([data-native-surface='vibrancy'] .search.is-collapsed:hover) {
  border-color: var(--sb-native-line-hover);
}

.search-glyph {
  flex: none;
  display: inline-flex;
  color: var(--cx-text-secondary);
}

.search.is-collapsed .search-glyph {
  color: var(--cx-text-primary);
  opacity: 0.78;
}

.search-input {
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--cx-text-primary);
  caret-color: var(--cx-accent);
  font-family: var(--cx-font-ui);
  font-size: var(--cx-text-search, 19px);
  font-weight: 400;
  letter-spacing: -0.01em;
}

.search-input::placeholder {
  color: var(--cx-text-tertiary);
  opacity: 0.9;
}

.search-clear {
  flex: none;
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: var(--cx-text-tertiary);
  transition:
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    color var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.search-clear:hover {
  background: var(--cx-control-hover);
  color: var(--cx-text-primary);
}

.search-clear:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

.search-busy {
  flex: none;
  display: inline-flex;
  width: 16px;
  height: 16px;
  align-items: center;
  justify-content: center;
  color: var(--cx-text-secondary);
  animation: search-spin 0.9s linear infinite;
}

@keyframes search-spin {
  to {
    transform: rotate(360deg);
  }
}

/* ── 揭示组：为圆钮四周阴影留出 18px 透明缓冲，彻底避免阴影被硬裁切 ── */
.pin-cluster {
  flex: none;
  width: 0;
  height: 92px;
  margin: -18px -16px -18px 0;
  padding: 18px 16px 18px 0;
  overflow: hidden;
  visibility: hidden;
  pointer-events: none;
  transition:
    width 140ms var(--cx-ease-exit),
    visibility 0s 140ms;
}

.pin-cluster.is-revealed {
  width: calc(var(--cluster-width) + var(--cluster-gap, 10px) + 16px);
  visibility: visible;
  pointer-events: none;
  transition:
    width 240ms var(--cx-ease-emphasized),
    visibility 0s;
}

/* 展开态设置钮是平面控件，无需 18px 阴影缓冲，避免透明外扩区域压住网格顶部 */
.search-row.is-expanded .pin-cluster {
  height: var(--cx-search-height, 56px);
  margin: 0;
  padding: 0;
}

.search-row.is-expanded .pin-cluster.is-revealed {
  width: calc(var(--cluster-width) + var(--cluster-gap, 10px));
}

.pin-cluster-inner {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 100%;
  margin-left: var(--cluster-gap, 10px);
}

/* ── 圆钮：折叠态 52px 等量级大圆钮；展开态 40px 平面设置钮 ──── */
.pin-btn {
  position: relative;
  flex: none;
  width: var(--pin-size, 52px);
  height: var(--pin-size, 52px);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border-radius: 50%;
  border: 1px solid var(--cx-border);
  background: var(--cx-control);
  color: var(--cx-text-secondary);
  opacity: 0;
  transform: scale(0.92);
  transition:
    width 180ms var(--cx-ease-emphasized),
    height 180ms var(--cx-ease-emphasized),
    opacity 120ms var(--cx-ease-exit),
    transform 140ms var(--cx-ease-emphasized),
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    border-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    color var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.pin-cluster.is-revealed .pin-btn {
  opacity: 1;
  transform: none;
  pointer-events: auto;
  transition-duration: 240ms;
}

.search-row:not(.is-expanded) .pin-cluster.is-revealed .pin-btn {
  animation: pin-reveal 260ms var(--cx-ease-emphasized) calc(var(--pin-index, 0) * 22ms) both;
}

@keyframes pin-reveal {
  from {
    opacity: 0;
    transform: translateX(-12px) scale(0.84);
  }
  to {
    opacity: 1;
    transform: none;
  }
}

.pin-btn:hover {
  background: var(--cx-control-hover);
  border-color: var(--cx-border-strong);
  color: var(--cx-text-primary);
}

.pin-btn:active {
  background: var(--cx-control-active);
  transform: scale(0.95);
}

.pin-btn:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

.pin-btn.is-unavailable,
.pin-cluster.is-revealed .pin-btn.is-unavailable {
  opacity: 0.4;
}

.pin-slash {
  position: absolute;
  inset: 10px;
  border-radius: 50%;
  background: linear-gradient(
    to top right,
    transparent calc(50% - 0.75px),
    currentColor calc(50% - 0.75px),
    currentColor calc(50% + 0.75px),
    transparent calc(50% + 0.75px)
  );
  pointer-events: none;
}

.settings-btn {
  color: var(--cx-text-tertiary);
}

/* ── 折叠态圆钮：降级 CSS 液态玻璃风格（暗色）────────────────── */
:global(.shell.is-collapsed .pin-btn) {
  --sb-pin-bg: linear-gradient(180deg, rgba(54, 54, 62, 0.9), rgba(34, 34, 40, 0.88));
  --sb-pin-line: rgba(255, 255, 255, 0.2);
  --sb-pin-ink: rgba(255, 255, 255, 0.84);
  --sb-pin-shadow: 0 10px 24px rgba(0, 0, 0, 0.36), 0 2px 6px rgba(0, 0, 0, 0.2), inset 0 1px 0 rgba(255, 255, 255, 0.22);
  --sb-pin-bg-hover: linear-gradient(180deg, rgba(68, 68, 78, 0.94), rgba(46, 46, 54, 0.92));
  --sb-pin-line-hover: rgba(255, 255, 255, 0.32);
  --sb-pin-ink-hover: rgba(255, 255, 255, 0.98);
  --sb-pin-bg-active: rgba(74, 74, 84, 0.95);
  background: var(--sb-pin-bg);
  border-color: var(--sb-pin-line);
  color: var(--sb-pin-ink);
  box-shadow: var(--sb-pin-shadow);
}

:global(.shell.is-collapsed .pin-btn:hover) {
  background: var(--sb-pin-bg-hover);
  border-color: var(--sb-pin-line-hover);
  color: var(--sb-pin-ink-hover);
}

:global(.shell.is-collapsed .pin-btn:active) {
  background: var(--sb-pin-bg-active);
}

:global(.shell.is-collapsed .settings-btn) {
  --sb-settings-ink: rgba(255, 255, 255, 0.7);
  color: var(--sb-settings-ink);
}

/* ── 折叠态圆钮：降级 CSS 液态玻璃风格（亮色）────────────────── */
:global([data-theme='light'] .shell.is-collapsed .pin-btn) {
  --sb-pin-bg: linear-gradient(180deg, rgba(255, 255, 255, 0.95), rgba(244, 245, 250, 0.9));
  --sb-pin-line: rgba(0, 0, 0, 0.11);
  --sb-pin-ink: var(--cx-text-secondary);
  --sb-pin-shadow: 0 8px 20px rgba(0, 0, 0, 0.1), 0 2px 5px rgba(0, 0, 0, 0.06), inset 0 1px 0 rgba(255, 255, 255, 0.96);
  --sb-pin-bg-hover: linear-gradient(180deg, rgba(255, 255, 255, 0.98), rgba(238, 240, 246, 0.96));
  --sb-pin-line-hover: rgba(0, 0, 0, 0.18);
  --sb-pin-ink-hover: var(--cx-text-primary);
  --sb-pin-bg-active: rgba(232, 234, 240, 0.96);
  background: var(--sb-pin-bg);
  border-color: var(--sb-pin-line);
  color: var(--sb-pin-ink);
  box-shadow: var(--sb-pin-shadow);
}

:global([data-theme='light'] .shell.is-collapsed .settings-btn) {
  --sb-settings-ink: var(--cx-text-tertiary);
  color: var(--sb-settings-ink);
}

/* ── macOS 原生 Liquid Glass / Vibrancy 模式下的折叠态圆钮 ────── */
:global([data-native-surface='liquid-glass'] .shell.is-collapsed .pin-btn),
:global([data-native-surface='vibrancy'] .shell.is-collapsed .pin-btn) {
  --sb-pin-bg: rgba(255, 255, 255, 0.05);
  --sb-pin-line: rgba(255, 255, 255, 0.24);
  --sb-pin-ink: rgba(255, 255, 255, 0.86);
  --sb-pin-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.24);
  --sb-pin-bg-hover: rgba(255, 255, 255, 0.14);
  --sb-pin-line-hover: rgba(255, 255, 255, 0.36);
  --sb-pin-ink-hover: rgba(255, 255, 255, 1);
  --sb-pin-bg-active: rgba(255, 255, 255, 0.2);
  background: var(--sb-pin-bg);
  border-color: var(--sb-pin-line);
  color: var(--sb-pin-ink);
  box-shadow: var(--sb-pin-shadow);
}

:global([data-theme='light'][data-native-surface='liquid-glass'] .shell.is-collapsed .pin-btn),
:global([data-theme='light'][data-native-surface='vibrancy'] .shell.is-collapsed .pin-btn) {
  --sb-pin-bg: rgba(255, 255, 255, 0.16);
  --sb-pin-line: rgba(255, 255, 255, 0.7);
  --sb-pin-ink: rgba(29, 29, 31, 0.72);
  --sb-pin-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.88), 0 0 0 0.5px rgba(0, 0, 0, 0.08);
  --sb-pin-bg-hover: rgba(255, 255, 255, 0.34);
  --sb-pin-line-hover: rgba(255, 255, 255, 0.9);
  --sb-pin-ink-hover: rgba(29, 29, 31, 0.96);
  --sb-pin-bg-active: rgba(255, 255, 255, 0.48);
  background: var(--sb-pin-bg);
  border-color: var(--sb-pin-line);
  color: var(--sb-pin-ink);
  box-shadow: var(--sb-pin-shadow);
}

@media (prefers-reduced-motion: reduce) {
  .pin-cluster,
  .pin-cluster.is-revealed,
  .pin-btn,
  .pin-cluster.is-revealed .pin-btn {
    transition-duration: 120ms;
    animation: none;
  }

  .pin-btn {
    transform: none;
  }
}
</style>
