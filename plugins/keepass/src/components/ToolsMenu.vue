<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'

export interface ToolItem {
  id: string
  label: string
  icon?: string
  shortcut?: string
  badge?: number
  separator?: boolean
  danger?: boolean
}

const props = withDefaults(
  defineProps<{
    label: string
    items: ToolItem[]
    icon?: string
  }>(),
  { icon: 'sliders' },
)
const emit = defineEmits<{ (e: 'pick', id: string): void }>()

const open = ref(false)
const trigger = ref<HTMLElement | null>(null)
const menuEl = ref<HTMLElement | null>(null)
const pos = ref({ top: 0, left: 0 })

const menuWidth = ref(208)

const totalBadge = computed(() =>
  props.items.reduce((sum, item) => sum + (item.badge && item.badge > 0 ? item.badge : 0), 0),
)

function place(): void {
  const rect = trigger.value?.getBoundingClientRect()
  const menu = menuEl.value
  if (!rect || !menu) return
  const width = menu.offsetWidth || 208
  const height = menu.offsetHeight || 220
  menuWidth.value = width
  const left = Math.min(window.innerWidth - width - 8, Math.max(8, rect.right - width))
  const upward = rect.bottom + height + 10 > window.innerHeight && rect.top - height - 10 > 0
  const top = upward ? Math.max(8, rect.top - height - 4) : Math.min(window.innerHeight - height - 8, rect.bottom + 4)
  pos.value = { top, left }
}

async function toggle(): Promise<void> {
  open.value = !open.value
  if (!open.value) return
  await nextTick()
  place()
  menuEl.value?.querySelector<HTMLElement>('.kdbx-menu-item')?.focus()
}

function pick(id: string): void {
  open.value = false
  emit('pick', id)
}

function moveFocus(delta: number): void {
  const items = [...(menuEl.value?.querySelectorAll<HTMLElement>('.kdbx-menu-item') ?? [])]
  if (!items.length) return
  const index = items.findIndex((el) => el === document.activeElement)
  const next = index < 0 ? (delta > 0 ? 0 : items.length - 1) : (index + delta + items.length) % items.length
  items[next]?.focus()
}

function onDocPointer(event: PointerEvent): void {
  if (!open.value) return
  const target = event.target as Node | null
  if (trigger.value?.contains(target)) return
  if (menuEl.value?.contains(target)) return
  open.value = false
}

function onKey(event: KeyboardEvent): void {
  if (!open.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    open.value = false
    trigger.value?.querySelector<HTMLElement>('button')?.focus()
    return
  }
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    moveFocus(1)
    return
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault()
    moveFocus(-1)
  }
}

function onViewportChange(): void {
  if (open.value) open.value = false
}

onMounted(() => {
  window.addEventListener('pointerdown', onDocPointer, true)
  window.addEventListener('keydown', onKey, true)
  window.addEventListener('resize', onViewportChange)
  window.addEventListener('scroll', onViewportChange, true)
})
onUnmounted(() => {
  window.removeEventListener('pointerdown', onDocPointer, true)
  window.removeEventListener('keydown', onKey, true)
  window.removeEventListener('resize', onViewportChange)
  window.removeEventListener('scroll', onViewportChange, true)
})
</script>

<template>
  <div ref="trigger" class="relative inline-flex">
    <button
      type="button"
      class="launcher-btn"
      :class="open ? 'bg-active' : ''"
      aria-haspopup="menu"
      :aria-expanded="open"
      :title="label"
      @click="toggle"
    >
      <UiIcon :name="icon" :size="13" />
      <span class="hidden min-[820px]:inline">{{ label }}</span>
      <span v-if="totalBadge > 0" class="rounded-full bg-delbg px-1.5 text-micro font-semibold tabular-nums text-delfg">
        {{ totalBadge }}
      </span>
      <UiIcon name="chevron-down" :size="11" class="text-muted transition-transform duration-150" :class="open ? 'rotate-180' : ''" />
    </button>
    <Teleport to="body">
      <Transition name="kdbx-popover" :duration="{ enter: 140, leave: 100 }">
        <div
          v-if="open"
          ref="menuEl"
          role="menu"
          class="kdbx-menu w-54"
          :style="{ top: pos.top + 'px', left: pos.left + 'px' }"
        >
          <template v-for="item in props.items" :key="item.id">
            <div v-if="item.separator" class="kdbx-menu-sep" role="separator" />
            <button
              type="button"
              role="menuitem"
              class="kdbx-menu-item"
              :class="item.danger ? 'is-danger' : ''"
              @click="pick(item.id)"
            >
              <UiIcon v-if="item.icon" :name="item.icon" :size="13" class="kdbx-menu-item-icon shrink-0" />
              <span class="min-w-0 flex-1 truncate">{{ item.label }}</span>
              <span
                v-if="item.badge && item.badge > 0"
                class="rounded-full bg-delbg px-1.5 text-micro font-semibold tabular-nums text-delfg"
              >
                {{ item.badge }}
              </span>
              <span v-else-if="item.shortcut" class="font-mono text-micro text-faint">
                {{ item.shortcut }}
              </span>
            </button>
          </template>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>
