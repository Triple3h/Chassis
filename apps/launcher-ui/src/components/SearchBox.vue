<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import IconGlyph from './IconGlyph.vue'
import type { ShortcutView } from '../lib/types'

const props = defineProps<{
  modelValue: string
  placeholder?: string
  busy?: boolean
  /** 展开态（下方面板可见）；折叠态只有这一行胶囊 */
  expanded?: boolean
  /** 揭示组（固定插件圆钮 + 设置）是否已浮出 */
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
/** 结果面板展开时圆钮退场，只保留右上角设置钮 */
const shortcuts = computed(() => (props.expanded ? [] : (props.shortcuts ?? [])))
const clusterOpen = computed(() => Boolean(props.expanded) || Boolean(props.revealed))
const placeholderText = computed(() => props.placeholder || '要打开什么？')
const showClear = computed(() => props.modelValue.length > 0 && !props.busy)

/** 揭示组宽度：圆钮 40 × n + 间距 8 × (n-1)，插件组与设置之间再留 8（0 个插件时不插） */
const clusterWidth = computed(() => {
  const count = shortcuts.value.length
  const pins = count * 40 + Math.max(0, count - 1) * 8
  const gap = count > 0 ? 8 : 0
  return pins + gap + 40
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
  <div class="search-row">
    <div
      class="search"
      :class="{ 'is-collapsed': !expanded, 'is-tabbing': keyboardNav && inputFocused }"
      role="search"
    >
      <span class="search-glyph" aria-hidden="true"><IconGlyph name="search" :size="18" /></span>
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
        <IconGlyph name="x" :size="13" />
      </button>
      <span v-if="busy" class="search-busy" aria-hidden="true"><IconGlyph name="loader" :size="16" /></span>
    </div>

    <!-- 空闲揭示组：固定插件圆钮 + 设置圆钮，全部 40px 等大（DESIGN §15 / §16.8） -->
    <div
      class="pin-cluster"
      :class="{ 'is-revealed': clusterOpen }"
      :style="{ '--cluster-width': clusterWidth + 'px' }"
      role="group"
      :aria-label="expanded ? '设置' : '固定快捷入口'"
    >
      <div class="pin-cluster-inner">
        <button
          v-for="shortcut in shortcuts"
          :key="shortcut.id"
          type="button"
          class="pin-btn"
          :class="{ 'is-unavailable': shortcut.unavailable }"
          :aria-label="shortcut.title"
          :title="shortcut.unavailable ? `${shortcut.title}（${shortcut.reason ?? '不可用'}）` : shortcut.title"
          data-shortcut
          @pointerdown.stop
          @click="emit('open-shortcut', shortcut)"
        >
          <IconGlyph :name="shortcut.icon ?? 'app-window'" :size="shortcut.result ? 24 : 20" />
          <span v-if="shortcut.unavailable" class="pin-slash" aria-hidden="true" />
        </button>
        <button
          type="button"
          class="pin-btn settings-btn"
          aria-label="设置"
          title="设置 (⌘,)"
          @pointerdown.stop
          @click="emit('settings')"
        >
          <IconGlyph name="settings" :size="18" />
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
  padding: 0 var(--cx-space-3, 12px);
  /* 顶部 12px 与左右同宽：焦点环外沿离卡片顶边 8px，不贴边、不被圆角裁 */
  margin: 12px 0 4px;
}

/* ── 搜索胶囊 · 56px（DESIGN §7.1）────────────────────────── */
.search {
  flex: 1 1 auto;
  min-width: 320px;
  height: var(--cx-search-height, 56px);
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 var(--cx-space-3, 12px) 0 18px;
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

/* 只有键盘导航才画外环：程序化聚焦（唤醒）/ 鼠标点击只保留光标。
   2px + offset 2px 与 DESIGN §13 一致，键盘用户的可见焦点不受影响。 */
.search.is-tabbing {
  border-color: var(--cx-accent);
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

/* 折叠态无壳：组件级实心表面 + 组件级投影（DESIGN §16.9）。
   不用 backdrop-filter：透明窗口里 WKWebView 要等一次重绘才开始采样，
   唤出后会「先实底、后变玻璃」闪一下；实心表面第一帧就是最终样子。 */
.search.is-collapsed {
  --sb-sheet-bg: #1c1c1e;
  --sb-sheet-line: rgba(255, 255, 255, 0.14);
  --sb-sheet-line-hover: rgba(255, 255, 255, 0.2);
  --sb-sheet-shadow: 0 12px 32px rgba(0, 0, 0, 0.32), 0 2px 6px rgba(0, 0, 0, 0.2);
  background: var(--sb-sheet-bg);
  border-color: var(--sb-sheet-line);
  box-shadow: var(--sb-sheet-shadow);
}

.search.is-collapsed:hover {
  border-color: var(--sb-sheet-line-hover);
}

/* 亮色：纯白胶囊 + 发丝描边，靠轻投影定形 */
:global([data-theme='light'] .search.is-collapsed) {
  --sb-sheet-bg: #ffffff;
  --sb-sheet-line: rgba(0, 0, 0, 0.1);
  --sb-sheet-line-hover: rgba(0, 0, 0, 0.16);
  --sb-sheet-shadow: 0 10px 26px rgba(0, 0, 0, 0.12), 0 1px 4px rgba(0, 0, 0, 0.06);
  background: var(--sb-sheet-bg);
  border-color: var(--sb-sheet-line);
  box-shadow: var(--sb-sheet-shadow);
}

.search-glyph {
  flex: none;
  display: inline-flex;
  color: var(--cx-text-tertiary);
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
  font-size: var(--cx-text-subhead);
  font-weight: 500;
  letter-spacing: -0.008em;
}

.search-input::placeholder {
  color: var(--cx-text-tertiary);
  opacity: 1;
}

.search-clear {
  flex: none;
  width: 20px;
  height: 20px;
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

/* ── 揭示组：宽度 0 → 实际宽度，溢出裁切，不换行 ───────────── */
.pin-cluster {
  flex: none;
  width: 0;
  height: var(--cx-search-height, 56px);
  overflow: hidden;
  visibility: hidden;
  pointer-events: none;
  transition:
    width 120ms var(--cx-ease-exit),
    visibility 0s 120ms;
}

.pin-cluster.is-revealed {
  width: calc(var(--cluster-width) + 12px);
  visibility: visible;
  pointer-events: auto;
  transition:
    width 240ms var(--cx-ease-emphasized),
    visibility 0s;
}

.pin-cluster-inner {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 100%;
  margin-left: var(--cx-space-3, 12px);
}

/* ── 40px 圆钮：展开态平面底；折叠态实心 chip（DESIGN §15.2 / §16.9）── */
.pin-btn {
  position: relative;
  flex: none;
  width: 40px;
  height: 40px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border-radius: 50%;
  border: 1px solid var(--cx-border);
  background: var(--cx-control);
  color: var(--cx-text-secondary);
  opacity: 0;
  transform: scale(0.96);
  transition:
    opacity 120ms var(--cx-ease-exit),
    transform 120ms var(--cx-ease-exit),
    background-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    border-color var(--cx-dur-fast, 140ms) var(--cx-ease-standard),
    color var(--cx-dur-fast, 140ms) var(--cx-ease-standard);
}

.pin-cluster.is-revealed .pin-btn {
  opacity: 1;
  transform: none;
  transition-duration: 240ms;
  animation: pin-reveal 240ms var(--cx-ease-emphasized);
}

@keyframes pin-reveal {
  from {
    opacity: 0;
    transform: translateX(-8px) scale(0.86);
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
  transform: scale(0.96);
}

.pin-btn:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

.pin-btn.is-unavailable {
  opacity: 0.4;
}

.pin-cluster.is-revealed .pin-btn.is-unavailable {
  opacity: 0.4;
}

.pin-slash {
  position: absolute;
  inset: 8px;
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

/* 折叠态无壳：圆钮与胶囊同为实心表面（暗色下圆钮比胶囊抬升一级）。
   选择器跟随 .search 的状态没有父子关系，所以用 :has 不可靠 ——
   由 App 在根节点挂 .shell.is-collapsed，统一从这里覆盖。 */
:global(.shell.is-collapsed .pin-btn) {
  --sb-pin-bg: #2c2c2e;
  --sb-pin-line: rgba(255, 255, 255, 0.16);
  --sb-pin-ink: rgba(255, 255, 255, 0.78);
  --sb-pin-shadow: 0 8px 20px rgba(0, 0, 0, 0.24);
  --sb-pin-bg-hover: #3a3a3c;
  --sb-pin-line-hover: rgba(255, 255, 255, 0.24);
  --sb-pin-ink-hover: rgba(255, 255, 255, 0.96);
  --sb-pin-bg-active: #464648;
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
  --sb-settings-ink: rgba(255, 255, 255, 0.62);
  color: var(--sb-settings-ink);
}

/* 亮色折叠态圆钮：实白 chip + 发丝描边 + 1px 落影（实心底不用宽投影） */
:global([data-theme='light'] .shell.is-collapsed .pin-btn) {
  --sb-pin-bg: #ffffff;
  --sb-pin-line: rgba(0, 0, 0, 0.1);
  --sb-pin-ink: var(--cx-text-secondary);
  --sb-pin-shadow: 0 1px 2px rgba(0, 0, 0, 0.06);
  --sb-pin-bg-hover: #f2f2f5;
  --sb-pin-line-hover: rgba(0, 0, 0, 0.16);
  --sb-pin-ink-hover: var(--cx-text-primary);
  --sb-pin-bg-active: #e8e8ec;
  background: var(--sb-pin-bg);
  border-color: var(--sb-pin-line);
  color: var(--sb-pin-ink);
  box-shadow: var(--sb-pin-shadow);
}

:global([data-theme='light'] .shell.is-collapsed .settings-btn) {
  --sb-settings-ink: var(--cx-text-tertiary);
  color: var(--sb-settings-ink);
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
}</style>
