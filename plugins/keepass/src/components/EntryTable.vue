<script lang="ts">
export type SortKey = 'title' | 'username' | 'url'
</script>

<script setup lang="ts">
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import type { EntryView } from '../core/model'
import { iconNameById } from '../core/icons'

const props = defineProps<{
  entries: EntryView[]
  selectedId: string | null
  queryActive: boolean
  /** 解析出的筛选条件（搜索语法 chip） */
  filters: string[]
  scopeLabel: string
  sortKey: SortKey
  sortDir: 1 | -1
}>()

const emit = defineEmits<{
  (e: 'select', uuid: string): void
  (e: 'sort', key: SortKey): void
  (e: 'clear-query'): void
}>()

let draggingAt = 0

function startDrag(event: DragEvent, entry: EntryView): void {
  if (!event.dataTransfer) return
  draggingAt = Date.now()
  event.dataTransfer.effectAllowed = 'move'
  event.dataTransfer.setData('application/x-chassis-entry', entry.uuid)
}

function select(entry: EntryView): void {
  // 拖拽结束浏览器还会补一个 click：短窗口内吞掉，避免误把「拖」当「选」
  if (Date.now() - draggingAt < 300) return
  emit('select', entry.uuid)
}

const columns: Array<{ key: SortKey; label: string; cls: string }> = [
  { key: 'title', label: '标题', cls: 'kdbx-col-title' },
  { key: 'username', label: '用户名', cls: 'kdbx-col-user' },
  { key: 'url', label: '网址', cls: 'kdbx-col-url' },
]

function sortIcon(key: SortKey): string | null {
  return props.sortKey === key ? 'sort-asc' : null
}

function initial(title: string): string {
  return title.trim().slice(0, 1).toUpperCase() || '·'
}
</script>

<template>
  <section class="flex min-w-0 flex-1 flex-col">
    <div class="flex h-9 shrink-0 items-center gap-1.5 border-b border-line px-2.5">
      <span class="truncate text-[12.5px] font-semibold">{{ scopeLabel }}</span>
      <span class="launcher-chip">{{ entries.length }}</span>
      <span
        v-for="chip in filters"
        :key="chip"
        class="launcher-chip max-w-[140px] truncate text-accentink"
        :title="chip"
      >
        {{ chip }}
      </span>
      <button v-if="queryActive" class="launcher-btn ghost" title="清除搜索" @click="emit('clear-query')">
        <UiIcon name="x" :size="12" />
      </button>
    </div>

    <div class="kdbx-grid shrink-0 items-center gap-2 border-b border-line px-3 py-1.5 text-[11px] text-muted">
      <button
        v-for="col in columns"
        :key="col.key"
        class="flex min-w-0 items-center gap-0.5 text-left hover:text-fg"
        :class="col.cls"
        @click="emit('sort', col.key)"
      >
        <span class="truncate">{{ col.label }}</span>
        <UiIcon
          v-if="sortIcon(col.key)"
          :name="sortIcon(col.key)!"
          :size="10"
          class="shrink-0"
          :class="sortDir === -1 ? 'rotate-180' : ''"
        />
      </button>
    </div>

    <div class="kdbx-pane">
      <EmptyState
        v-if="!entries.length"
        icon="key"
        :title="queryActive ? '没有匹配的条目' : '这个分组还没有条目'"
        :hint="queryActive ? '换个关键词试试' : '按 ⌘N 新建第一条'"
      />
      <div
        v-for="(entry, index) in entries"
        v-else
        :key="entry.uuid"
        class="kdbx-row kdbx-grid group cursor-pointer items-center gap-2 border-b border-line/60 px-3 text-[12.5px] hover:bg-hover"
        :class="[
          selectedId === entry.uuid ? 'is-selected bg-active' : index % 2 ? 'bg-panel2' : '',
          queryActive ? 'min-h-10' : 'min-h-[32px]',
        ]"
        :data-entry="entry.uuid"
        role="option"
        :aria-selected="selectedId === entry.uuid"
        draggable="true"
        @dragstart="startDrag($event, entry)"
        @click="select(entry)"
      >
        <div class="kdbx-col-title flex min-w-0 items-center gap-2 py-1">
          <span
            class="grid h-5 w-5 shrink-0 place-items-center rounded-sm border border-line bg-panel2 text-[11px] font-medium text-muted"
          >
            <UiIcon v-if="entry.icon > 0 && iconNameById(entry.icon)" :name="iconNameById(entry.icon)!" :size="12" />
            <template v-else>{{ initial(entry.title) }}</template>
          </span>
          <span class="min-w-0">
            <span class="block truncate text-fg">{{ entry.title }}</span>
            <span v-if="queryActive" class="block truncate text-[11px] text-muted">{{ entry.groupPath }}</span>
          </span>
          <UiIcon
            v-if="entry.expires"
            name="timer"
            :size="11"
            class="shrink-0 text-[color:var(--launcher-warn)]"
            title="已设置过期时间"
          />
        </div>
        <span class="kdbx-col-user min-w-0 truncate text-muted">{{ entry.username || '—' }}</span>
        <span class="kdbx-col-url min-w-0 truncate text-muted">{{ entry.url || '—' }}</span>
      </div>
    </div>
  </section>
</template>
