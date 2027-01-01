<script setup lang="ts">
import { t } from '../lib/locale'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import IconGlyph from './IconGlyph.vue'
import { createInPlaceConfirm } from '../lib/inPlaceConfirm'
import type { ActionDecl } from '@launcher/plugin-manifest'

interface MenuItem {
  id: string
  label: string
  armedLabel?: string
  icon: string
  run: () => void
  danger?: boolean
}

const props = defineProps<{
  x: number
  y: number
  pinned: boolean
  canPin: boolean
  fromHistory: boolean
  canReveal: boolean
  canDisable: boolean
  pluginId: string
  pluginTitle: string
  extra: Array<{ label: string; action: ActionDecl; icon?: string }>
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'togglePin'): void
  (e: 'copyTitle'): void
  (e: 'removeHistory'): void
  (e: 'reveal'): void
  (e: 'disable'): void
  (e: 'uninstall'): void
  (e: 'runExtra', action: ActionDecl): void
}>()

const CONFIRM_GUARD_MS = 300
const CONFIRM_TIMEOUT_MS = 4000

const el = ref<HTMLElement | null>(null)
const pos = ref({ left: props.x, top: props.y })
/** 缩放原点：从锚点那一侧长出来（--motion-origin 由 .motion-menu-* 消费） */
const origin = ref('top left')

const confirm = createInPlaceConfirm({ guardMs: CONFIRM_GUARD_MS, timeoutMs: CONFIRM_TIMEOUT_MS })
const armedId = ref<string | null>(null)
let disarmTimer = 0

function clearArm(): void {
  if (disarmTimer) {
    window.clearTimeout(disarmTimer)
    disarmTimer = 0
  }
  confirm.disarm()
  armedId.value = null
}

function getButtons(): HTMLButtonElement[] {
  return Array.from(el.value?.querySelectorAll<HTMLButtonElement>('.menu-item') ?? [])
}

onMounted(() => {
  const rect = el.value?.getBoundingClientRect()
  if (rect) {
    const maxX = window.innerWidth - rect.width - 8
    const maxY = window.innerHeight - rect.height - 8
    const left = Math.max(8, Math.min(props.x, maxX))
    const top = Math.max(8, Math.min(props.y, maxY))
    pos.value = { left, top }
    // 锚点换算成菜单内的相对坐标，再夹进菜单盒子 —— 贴边被推回来时原点也不会跑到菜单外
    const ox = Math.max(0, Math.min(props.x - left, rect.width))
    const oy = Math.max(0, Math.min(props.y - top, rect.height))
    origin.value = `${Math.round(ox)}px ${Math.round(oy)}px`
  }
  window.addEventListener('mousedown', onOutside, true)
  window.addEventListener('keydown', onKey, true)
  void nextTick(() => {
    const buttons = getButtons()
    ;(buttons[0] ?? el.value)?.focus()
  })
})

onUnmounted(() => {
  clearArm()
  window.removeEventListener('mousedown', onOutside, true)
  window.removeEventListener('keydown', onKey, true)
})

function onOutside(event: MouseEvent): void {
  if (el.value && !el.value.contains(event.target as Node)) emit('close')
}

function onKey(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault()
    // 菜单吃掉这次 Esc：先解除原位确认，再次按才关闭菜单，避免 App 全局 Esc 误关窗口
    event.stopImmediatePropagation()
    if (armedId.value) {
      clearArm()
      return
    }
    emit('close')
    return
  }

  const buttons = getButtons()
  if (buttons.length === 0) return
  const active = document.activeElement
  const current = buttons.findIndex((btn) => btn === active)

  if (event.key === 'ArrowDown') {
    event.preventDefault()
    event.stopImmediatePropagation()
    const next = current < 0 ? 0 : (current + 1) % buttons.length
    buttons[next]?.focus()
    return
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault()
    event.stopImmediatePropagation()
    const prev = current <= 0 ? buttons.length - 1 : current - 1
    buttons[prev]?.focus()
    return
  }
  if (event.key === 'Home') {
    event.preventDefault()
    event.stopImmediatePropagation()
    buttons[0]?.focus()
    return
  }
  if (event.key === 'End') {
    event.preventDefault()
    event.stopImmediatePropagation()
    buttons[buttons.length - 1]?.focus()
  }
}

function onItemHoverOrFocus(id: string): void {
  if (armedId.value && armedId.value !== id) clearArm()
}

function onItemClick(item: MenuItem): void {
  if (!item.danger) {
    clearArm()
    item.run()
    emit('close')
    return
  }
  const result = confirm.trigger(item.id, performance.now())
  if (result === 'armed') {
    armedId.value = item.id
    if (disarmTimer) window.clearTimeout(disarmTimer)
    disarmTimer = window.setTimeout(() => {
      clearArm()
    }, CONFIRM_TIMEOUT_MS)
    return
  }
  if (result === 'confirmed') {
    clearArm()
    item.run()
    emit('close')
  }
}

const primaryItems = computed<MenuItem[]>(() => {
  const list: MenuItem[] = []
  if (props.canPin) list.push({
    id: 'pin',
    label: props.pinned ? t('取消固定', 'Unpin') : t('固定', 'Pin'),
    icon: props.pinned ? 'pin-off' : 'pin',
    run: () => emit('togglePin'),
  })
  list.push({ id: 'copy', label: t('复制标题', 'Copy title'), icon: 'copy', run: () => emit('copyTitle') })
  if (props.fromHistory) {
    list.push({ id: 'remove', label: t('移出最近使用', 'Remove from recent'), icon: 'trash', run: () => emit('removeHistory') })
  }
  for (const [index, item] of props.extra.entries()) {
    list.push({
      id: `extra-${index}`,
      label: item.label,
      icon: item.icon ?? 'chevron-right',
      run: () => emit('runExtra', item.action),
    })
  }
  return list
})

const pluginItems = computed<MenuItem[]>(() => {
  const list: MenuItem[] = []
  if (props.canReveal) {
    list.push({ id: 'reveal', label: t('打开插件所在目录', 'Show plugin folder'), icon: 'folder', run: () => emit('reveal') })
  }
  if (props.canDisable) {
    list.push({ id: 'disable', label: t(`禁用插件「${props.pluginTitle}」`, `Disable “${props.pluginTitle}”`), icon: 'puzzle', run: () => emit('disable') })
    list.push({
      id: 'uninstall',
      label: t(`卸载插件「${props.pluginTitle}」`, `Uninstall “${props.pluginTitle}”`),
      armedLabel: t(`确认卸载「${props.pluginTitle}」`, `Confirm uninstall “${props.pluginTitle}”`),
      icon: 'trash',
      run: () => emit('uninstall'),
      danger: true,
    })
  }
  return list
})
</script>

<template>
  <div
    ref="el"
    role="menu"
    tabindex="-1"
    :aria-label="t('结果操作', 'Actions')"
    class="menu fixed z-50 min-w-60 max-w-80 max-h-80 overflow-y-auto"
    :style="{ left: `${pos.left}px`, top: `${pos.top}px`, '--motion-origin': origin }"
  >
    <div class="menu-heading px-2 pb-1 pt-2">
      {{ pluginTitle }}
    </div>
    <template v-for="item in primaryItems" :key="item.id">
      <button
        type="button"
        role="menuitem"
        class="menu-item flex h-7 w-full items-center gap-2 px-2 text-left text-body"
        @mouseenter="onItemHoverOrFocus(item.id)"
        @focus="onItemHoverOrFocus(item.id)"
        @click="onItemClick(item)"
      >
        <IconGlyph :name="item.icon" :size="16" class="menu-icon" />
        <span class="truncate">{{ item.label }}</span>
      </button>
    </template>

    <div v-if="primaryItems.length > 0 && pluginItems.length > 0" class="menu-divider" role="separator" />

    <template v-for="item in pluginItems" :key="item.id">
      <button
        type="button"
        role="menuitem"
        class="menu-item flex h-7 w-full items-center gap-2 px-2 text-left text-body"
        :class="{ 'is-danger': item.danger, 'is-armed': armedId === item.id }"
        @mouseenter="onItemHoverOrFocus(item.id)"
        @focus="onItemHoverOrFocus(item.id)"
        @click="onItemClick(item)"
      >
        <IconGlyph :name="item.icon" :size="16" class="menu-icon" />
        <span class="truncate">{{ armedId === item.id ? (item.armedLabel ?? item.label) : item.label }}</span>
      </button>
      <div
        v-if="item.danger"
        class="menu-confirm-wrap"
        :class="{ 'is-open': armedId === item.id }"
        aria-live="polite"
      >
        <div class="menu-confirm-inner">
          <div class="menu-confirm-hint">{{ t('再次点击确认，4 秒后取消', 'Click again to confirm. Cancels in 4 seconds.') }}</div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
/* 同心圆角：外圆角 14px - 内边距 6px = 项圆角 8px（DESIGN §7.7） */
.menu {
  padding: 6px;
  border-radius: var(--cx-radius-menu);
  border: 1px solid var(--cx-border);
  background: var(--cx-menu);
  box-shadow: var(--cx-shadow-menu);
  -webkit-backdrop-filter: blur(20px) saturate(180%);
  backdrop-filter: blur(20px) saturate(180%);
  color: var(--cx-text-primary);
  outline: none;
}

.menu-heading {
  font-size: var(--cx-text-micro);
  font-weight: 600;
  color: var(--cx-text-tertiary);
}

.menu-divider {
  height: 1px;
  margin: 4px 6px;
  background: var(--cx-border-soft);
}

.menu-icon {
  flex: none;
  color: var(--cx-text-secondary);
}

.menu-item {
  border-radius: var(--radius-sm);
  color: var(--cx-text-primary);
  transition:
    background-color var(--motion-hover-out) var(--cx-ease-standard),
    color var(--motion-hover-out) var(--cx-ease-standard),
    transform var(--motion-hover-out) var(--cx-ease-emphasized);
}

.menu-item:hover {
  background: var(--cx-control-hover);
  transition-duration: var(--motion-hover-in);
}

.menu-item:focus-visible {
  background: var(--cx-control-hover);
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: -2px;
}

.menu-item:active {
  transform: scale(0.985);
  transition-duration: var(--motion-press);
}

.menu-item.is-danger {
  color: var(--cx-danger);
}

.menu-item.is-danger .menu-icon {
  color: var(--cx-danger);
}

.menu-item.is-danger:hover,
.menu-item.is-danger:focus-visible {
  background: var(--cx-danger-bg);
}

.menu-item.is-danger.is-armed,
.menu-item.is-danger.is-armed:hover,
.menu-item.is-danger.is-armed:focus-visible {
  background: var(--cx-danger);
  color: var(--cx-danger-fg);
}

.menu-item.is-danger.is-armed .menu-icon {
  color: var(--cx-danger-fg);
}

.menu-confirm-wrap {
  display: grid;
  grid-template-rows: 0fr;
  opacity: 0;
  transition:
    grid-template-rows var(--cx-dur-base) var(--cx-ease-emphasized),
    opacity var(--cx-dur-fast) var(--cx-ease-standard);
}

.menu-confirm-wrap.is-open {
  grid-template-rows: 1fr;
  opacity: 1;
}

.menu-confirm-inner {
  overflow: hidden;
}

.menu-confirm-hint {
  padding: 3px 8px 4px;
  font-size: var(--cx-text-micro);
  color: var(--cx-text-tertiary);
  line-height: 1.3;
}

@media (prefers-reduced-motion: reduce) {
  .menu-item:active {
    transform: none;
  }
}
</style>
