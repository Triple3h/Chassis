<script setup lang="ts">
import { computed, onUnmounted, ref } from 'vue'
import IconGlyph from './IconGlyph.vue'
import type { GridMetrics } from '../lib/grid'
import type { RankedResult } from '../lib/types'
import { resultName, t } from '../lib/locale'

const props = defineProps<{
  result: RankedResult
  selected: boolean
  index: number
  metrics: GridMetrics
  /** 非固定分区里标出「已固定」的命中项（固定分区自身不标） */
  showPin?: boolean
  /** 固定区分区里可拖拽重排 */
  draggable?: boolean
  /** 固定区内的序号（拖拽命中用） */
  pinIndex?: number
  dragging?: boolean
  dropTarget?: boolean
  /** hover 简介的标题与正文（插件入口用清单 description） */
  introTitle?: string
  introText?: string
}>()

interface IntroPayload {
  title: string
  text: string
  left: number
  top: number
  bottom: number
  width: number
}

const emit = defineEmits<{
  (e: 'hover', index: number, event: MouseEvent): void
  (e: 'activate', index: number): void
  (e: 'context', index: number, event: MouseEvent): void
  (e: 'grab', event: MouseEvent): void
  (e: 'intro', payload: IntroPayload): void
  (e: 'introLeave'): void
}>()

const itemEl = ref<HTMLElement | null>(null)
const pointerActive = ref(false)
let pointerRaf = 0
let pendingPoint: { x: number; y: number } | null = null

function onPointerMove(event: PointerEvent): void {
  const el = itemEl.value
  if (!el) return
  const rect = el.getBoundingClientRect()
  pendingPoint = { x: event.clientX - rect.left, y: event.clientY - rect.top }
  if (pointerRaf) return
  pointerRaf = window.requestAnimationFrame(() => {
    pointerRaf = 0
    const target = itemEl.value
    const point = pendingPoint
    if (!target || !point) return
    target.style.setProperty('--px', `${Math.round(point.x)}px`)
    target.style.setProperty('--py', `${Math.round(point.y)}px`)
    pointerActive.value = true
  })
}

function onPointerLeave(): void {
  if (pointerRaf) {
    window.cancelAnimationFrame(pointerRaf)
    pointerRaf = 0
  }
  pendingPoint = null
  pointerActive.value = false
}

onUnmounted(() => {
  if (pointerRaf) window.cancelAnimationFrame(pointerRaf)
})

function onEnter(event: MouseEvent): void {
  emit('hover', props.index, event)
  const text = props.introText?.trim()
  if (!text) return
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  emit('intro', {
    title: props.introTitle || props.result.item.title,
    text,
    left: rect.left,
    top: rect.top,
    bottom: rect.bottom,
    width: rect.width,
  })
}

interface Segment {
  text: string
  hit: boolean
}

/** 标题命中高亮（内核已算好 span） */
const segments = computed<Segment[]>(() => {
  const title = resultName(props.result)
  const span = title === props.result.item.title ? props.result.titleMatch : undefined
  if (!span || span.length <= 0 || span.start < 0 || span.start + span.length > title.length) {
    return [{ text: title, hit: false }]
  }
  return [
    { text: title.slice(0, span.start), hit: false },
    { text: title.slice(span.start, span.start + span.length), hit: true },
    { text: title.slice(span.start + span.length), hit: false },
  ].filter((s) => s.text.length > 0)
})

/** 图标外框：与 metrics.icon 同尺寸，右侧的角标以它为定位基准 */
const boxStyle = computed(() => ({
  width: `${props.metrics.icon}px`,
  height: `${props.metrics.icon}px`,
}))

const nameStyle = computed(() => {
  const lineHeight = Math.round(props.metrics.name * 1.25)
  return {
    fontSize: `${props.metrics.name}px`,
    lineHeight: `${lineHeight}px`,
    maxHeight: `${lineHeight * 2}px`,
  }
})
</script>

<template>
  <div
    ref="itemEl"
    class="grid-item group"
    :class="[
      selected ? 'is-selected' : '',
      result.stale ? 'opacity-40' : '',
      dragging ? 'is-dragging' : '',
      dropTarget ? 'is-drop-target' : '',
      pointerActive ? 'is-pointer-active' : '',
    ]"
    :style="{ height: `${metrics.itemHeight}px` }"
    :data-pin-index="draggable ? pinIndex : undefined"
    :data-selected="selected ? 'true' : undefined"
    @mouseenter="onEnter"
    @mouseleave="emit('introLeave')"
    @pointermove="onPointerMove"
    @pointerleave="onPointerLeave"
    @click="emit('activate', index)"
    @contextmenu.prevent="emit('context', index, $event)"
    @mousedown="draggable && emit('grab', $event)"
  >
    <span class="grid-icon" :style="boxStyle">
      <IconGlyph :name="result.item.icon ?? 'app-window'" :size="metrics.icon" tile />
      <span v-if="showPin && result.pinned" class="grid-badge pin" :title="t('已固定', 'Pinned')">
        <IconGlyph name="pin" :size="10" variant="fill" />
      </span>
      <span v-else-if="result.stale" class="grid-badge warn" :title="t('插件不可用', 'Plugin unavailable')">!</span>
    </span>
    <span class="grid-name" :style="nameStyle">
      <template v-for="(seg, i) in segments" :key="i">
        <mark v-if="seg.hit" class="bg-transparent font-semibold">{{ seg.text }}</mark>
        <span v-else>{{ seg.text }}</span>
      </template>
    </span>
  </div>
</template>

<style scoped>
.grid-item {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-start;
  gap: 6px;
  width: 100%;
  padding: 8px 3px 4px;
  border-radius: var(--cx-radius-control);
  cursor: default;
  user-select: none;
  overflow: hidden;
  transition:
    background-color var(--motion-hover-out) var(--cx-ease-standard),
    box-shadow var(--motion-hover-out) var(--cx-ease-standard),
    opacity var(--motion-hover-out) var(--cx-ease-standard),
    transform var(--motion-hover-out) var(--cx-ease-emphasized);
}

/* 单元内极淡中性指针柔光（位于图标与文字下方，不压文字对比度） */
.grid-item::before {
  content: '';
  position: absolute;
  inset: 0;
  z-index: 0;
  border-radius: inherit;
  pointer-events: none;
  opacity: 0;
  background: radial-gradient(
    84px circle at var(--px, 50%) var(--py, 35%),
    var(--cx-tile-sheen) 0%,
    transparent 74%
  );
  transition: opacity var(--motion-hover-out) var(--cx-ease-standard);
}

.grid-item.is-pointer-active::before {
  opacity: 1;
  transition-duration: var(--motion-hover-in);
}

.grid-item:hover {
  transition-duration: var(--motion-hover-in);
}

.grid-item:hover:not(.is-selected) {
  background: var(--cx-hover);
}

/* 选中 = 8% 覆盖 + 1px 内描边（DESIGN §7.4），不整块蓝、不改文字色 */
.grid-item.is-selected {
  background: var(--cx-selection);
  box-shadow: inset 0 0 0 1px var(--cx-selection-strong);
}

/* 按下去「陷」一下：结果项点下去就执行，80ms 快速反馈 */
.grid-item:active:not(.is-dragging) {
  transform: scale(0.98);
  transition-duration: var(--motion-press);
}

.grid-item.is-dragging {
  opacity: 0.4;
  transform: scale(0.94);
}

.grid-item.is-drop-target {
  background: color-mix(in srgb, var(--cx-accent) 14%, transparent);
  box-shadow: inset 0 0 0 1.5px var(--cx-accent);
}

.grid-icon {
  position: relative;
  z-index: 1;
  flex-shrink: 0;
  display: block;
  transition: transform var(--motion-hover-out) var(--cx-ease-emphasized);
}

/* 悬停 / 选中仅微抬图标，标题文字保持静止避免发虚跳动 */
.grid-item:hover .grid-icon,
.grid-item.is-selected .grid-icon {
  transform: translateY(-1.5px) scale(1.05);
  transition-duration: var(--motion-hover-in);
}

.grid-item:active:not(.is-dragging) .grid-icon {
  transform: scale(0.95);
  transition-duration: var(--motion-press);
}

/* 固定角标：中性 raised 面 + 发丝边 + 8px 图钉，不使用 accent（§7.4） */
.grid-badge {
  position: absolute;
  top: -4px;
  right: -4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  height: 14px;
  border-radius: 999px;
  border: 1px solid var(--cx-border);
  background: var(--cx-panel-raised);
  color: var(--cx-text-tertiary);
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
}

.grid-badge.warn {
  background: var(--cx-panel-raised);
  color: var(--cx-warn);
}

/* 最多两行，保持图标水平齐平，绝不把第二行裁掉 */
.grid-name {
  position: relative;
  z-index: 1;
  flex-shrink: 0;
  width: 100%;
  font-weight: 400;
  color: var(--cx-text-primary);
  text-align: center;
  word-break: break-word;
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  overflow: hidden;
}

@media (prefers-reduced-motion: reduce) {
  .grid-item::before {
    display: none;
  }

  .grid-item:active:not(.is-dragging),
  .grid-item:hover .grid-icon,
  .grid-item.is-selected .grid-icon,
  .grid-item:active:not(.is-dragging) .grid-icon {
    transform: none;
  }
}
</style>
