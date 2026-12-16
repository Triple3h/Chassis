<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import IconGlyph from './IconGlyph.vue'
import type { ActionDecl } from '@launcher/plugin-manifest'

const props = defineProps<{
  x: number
  y: number
  pinned: boolean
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

const el = ref<HTMLElement | null>(null)
const pos = ref({ left: props.x, top: props.y })
/** 缩放原点：从锚点那一侧长出来（--motion-origin 由 .motion-menu-* 消费） */
const origin = ref('top left')

onMounted(() => {
  const rect = el.value?.getBoundingClientRect()
  if (!rect) return
  const maxX = window.innerWidth - rect.width - 8
  const maxY = window.innerHeight - rect.height - 8
  const left = Math.max(8, Math.min(props.x, maxX))
  const top = Math.max(8, Math.min(props.y, maxY))
  pos.value = { left, top }
  // 锚点换算成菜单内的相对坐标，再夹进菜单盒子 —— 贴边被推回来时原点也不会跑到菜单外
  const ox = Math.max(0, Math.min(props.x - left, rect.width))
  const oy = Math.max(0, Math.min(props.y - top, rect.height))
  origin.value = `${Math.round(ox)}px ${Math.round(oy)}px`
  window.addEventListener('mousedown', onOutside, true)
  window.addEventListener('keydown', onKey, true)
})

onUnmounted(() => {
  window.removeEventListener('mousedown', onOutside, true)
  window.removeEventListener('keydown', onKey, true)
})

function onOutside(event: MouseEvent): void {
  if (el.value && !el.value.contains(event.target as Node)) emit('close')
}

function onKey(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    // 菜单吃掉这次 Esc：否则 App 的全局 Esc 会顺手清空输入 / 隐藏窗口
    event.stopImmediatePropagation()
    emit('close')
  }
}

const items = computed(() => {
  const list: Array<{ id: string; label: string; icon: string; run: () => void; danger?: boolean }> = []
  list.push({
    id: 'pin',
    label: props.pinned ? '取消固定' : '固定',
    icon: props.pinned ? 'pin-off' : 'pin',
    run: () => emit('togglePin'),
  })
  list.push({ id: 'copy', label: '复制标题', icon: 'copy', run: () => emit('copyTitle') })
  if (props.fromHistory) {
    list.push({ id: 'remove', label: '移出最近使用', icon: 'trash', run: () => emit('removeHistory') })
  }
  for (const [index, item] of props.extra.entries()) {
    list.push({
      id: `extra-${index}`,
      label: item.label,
      icon: item.icon ?? 'chevron-right',
      run: () => emit('runExtra', item.action),
    })
  }
  if (props.canReveal) {
    list.push({ id: 'reveal', label: '打开插件所在目录', icon: 'folder', run: () => emit('reveal') })
  }
  if (props.canDisable) {
    list.push({ id: 'disable', label: `禁用插件「${props.pluginTitle}」`, icon: 'puzzle', run: () => emit('disable') })
    list.push({ id: 'uninstall', label: `卸载插件「${props.pluginTitle}」`, icon: 'trash', run: () => emit('uninstall'), danger: true })
  }
  return list
})
</script>

<template>
  <div
    ref="el"
    role="menu"
    aria-label="结果操作"
    class="menu fixed z-50 min-w-60 max-w-80 max-h-80 overflow-y-auto p-2"
    :style="{ left: `${pos.left}px`, top: `${pos.top}px`, '--motion-origin': origin }"
  >
    <div class="menu-heading px-2 pb-1 pt-2">
      {{ pluginTitle }}
    </div>
    <button
      v-for="item in items"
      :key="item.id"
      type="button"
      role="menuitem"
      class="menu-item flex h-7 w-full items-center gap-2 rounded-sm px-2 text-left text-body"
      :class="item.danger ? 'is-danger' : ''"
      @click="
        () => {
          item.run()
          emit('close')
        }
      "
    >
      <IconGlyph :name="item.icon" :size="16" class="menu-icon" />
      <span class="truncate">{{ item.label }}</span>
    </button>
  </div>
</template>

<style scoped>
.menu {
  border-radius: var(--cx-radius-menu);
  border: 1px solid var(--cx-border);
  background: var(--cx-menu);
  box-shadow: var(--cx-shadow-menu);
  -webkit-backdrop-filter: blur(20px) saturate(180%);
  backdrop-filter: blur(20px) saturate(180%);
  color: var(--cx-text-primary);
}

.menu-heading {
  font-size: var(--cx-text-micro);
  font-weight: 600;
  color: var(--cx-text-tertiary);
}

.menu-icon {
  color: var(--cx-text-secondary);
}

.menu-item {
  color: var(--cx-text-primary);
  transition: background-color var(--cx-dur-fast) var(--cx-ease-standard);
}

.menu-item:hover,
.menu-item:focus-visible {
  background: var(--cx-control-hover);
  outline: none;
}

.menu-item.is-danger {
  color: var(--cx-danger);
}

.menu-item.is-danger .menu-icon {
  color: var(--cx-danger);
}

.menu-item.is-danger:hover {
  background: var(--cx-danger-bg);
}
</style>
