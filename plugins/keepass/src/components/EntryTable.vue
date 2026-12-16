<script lang="ts">
import type { EntrySortKey } from '../core/usage'
export type SortKey = EntrySortKey
</script>

<script setup lang="ts">
import { onUnmounted, ref } from 'vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import type { GroupColorMap } from '../core/groupColor'
import { displayHost, formatShortDate, type EntryView } from '../core/model'
import { iconNameById } from '../core/icons'

const props = defineProps<{
  entries: EntryView[]
  selectedId: string | null
  queryActive: boolean
  /** 解析出的筛选条件（搜索语法 chip） */
  filters: string[]
  scopeLabel: string
  scopeGroupTone: number | null
  showGroupBadge: boolean
  rootUuid: string
  groupColors: GroupColorMap
  isRecycle: boolean
  sortKey: SortKey
  sortDir: 1 | -1
  now: number
}>()

const emit = defineEmits<{
  (e: 'select', uuid: string): void
  (e: 'edit', uuid: string): void
  (e: 'sort', key: SortKey): void
  (e: 'clear-query'): void
  (e: 'remove-filter', index: number): void
  (e: 'new-entry'): void
  (e: 'empty-recycle'): void
  (e: 'copy-user', entry: EntryView): void
  (e: 'copy-pass', entry: EntryView): void
}>()

let draggingAt = 0
const copiedRowKey = ref('')
let copiedTimer = 0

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

function quickCopy(entry: EntryView, kind: 'user' | 'pass'): void {
  if (kind === 'user') emit('copy-user', entry)
  else emit('copy-pass', entry)
  copiedRowKey.value = `${entry.uuid}:${kind}`
  window.clearTimeout(copiedTimer)
  copiedTimer = window.setTimeout(() => {
    copiedRowKey.value = ''
  }, 1500)
}

onUnmounted(() => {
  window.clearTimeout(copiedTimer)
})

const columns: Array<{ key: SortKey; label: string; cls: string }> = [
  { key: 'title', label: '标题', cls: 'kdbx-col-title' },
  { key: 'username', label: '用户名', cls: 'kdbx-col-user' },
  { key: 'url', label: '网址', cls: 'kdbx-col-url' },
  { key: 'updatedAt', label: '修改', cls: 'kdbx-col-date justify-end text-right' },
]

function sortIcon(key: SortKey): string | null {
  return props.sortKey === key ? 'sort-asc' : null
}

function initial(title: string): string {
  return title.trim().slice(0, 1).toUpperCase() || '·'
}

function isExpired(entry: EntryView): boolean {
  return entry.expires && entry.expiryTime > 0 && entry.expiryTime < props.now
}
</script>

<template>
  <section class="flex min-w-0 flex-1 flex-col">
    <div class="flex h-9 shrink-0 items-center gap-2 border-b border-line px-3">
      <span
        v-if="scopeGroupTone !== null"
        class="kdbx-group-dot"
        :class="'kdbx-group-tone-' + scopeGroupTone"
        aria-hidden="true"
      />
      <span class="truncate text-ui font-semibold">{{ scopeLabel }}</span>
      <span class="launcher-chip">{{ entries.length }}</span>
      <button
        v-for="(chip, idx) in filters"
        :key="chip + ':' + idx"
        type="button"
        class="launcher-chip max-w-36 hover:text-fg"
        :title="'点击移除筛选：' + chip"
        @click="emit('remove-filter', idx)"
      >
        <span class="truncate text-accentink">{{ chip }}</span>
        <UiIcon name="x" :size="10" class="shrink-0 text-muted" />
      </button>
      <div class="ml-auto flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          class="kdbx-sort-pill"
          :class="sortKey === 'usage' ? 'is-active' : ''"
          title="按使用频率与最近使用排序"
          @click="emit('sort', 'usage')"
        >
          <span>按常用</span>
          <UiIcon
            v-if="sortKey === 'usage'"
            name="sort-asc"
            :size="10"
            class="shrink-0"
            :class="sortDir === -1 ? 'rotate-180' : ''"
          />
        </button>
        <button v-if="queryActive" type="button" class="launcher-btn ghost" @click="emit('clear-query')">
          清除搜索
        </button>
        <button
          v-else-if="isRecycle && entries.length"
          type="button"
          class="launcher-btn ghost danger"
          @click="emit('empty-recycle')"
        >
          清空回收站
        </button>
      </div>
    </div>

    <div class="kdbx-grid h-8 shrink-0 items-center gap-3 border-b border-line px-3 text-caption font-medium text-muted">
      <button
        v-for="col in columns"
        :key="col.key"
        type="button"
        class="flex min-w-0 items-center gap-1 text-left hover:text-fg"
        :class="col.cls"
        @click="emit('sort', col.key)"
      >
        <span class="truncate">{{ col.label }}</span>
        <UiIcon
          v-if="sortIcon(col.key)"
          :name="sortIcon(col.key)!"
          :size="10"
          class="shrink-0 text-fg"
          :class="sortDir === -1 ? 'rotate-180' : ''"
        />
      </button>
    </div>

    <div class="kdbx-pane" role="listbox" aria-label="条目列表">
      <EmptyState
        v-if="!entries.length"
        :icon="isRecycle ? 'trash' : 'key'"
        :title="queryActive ? '没有匹配的条目' : isRecycle ? '回收站是空的' : '这个分组还没有条目'"
        :hint="queryActive ? '换个关键词，或清除搜索查看全部条目' : isRecycle ? '删除的条目会暂存在这里，随时可恢复' : '按 ⌘N 新建第一条凭据'"
      >
        <template v-if="queryActive" #actions>
          <button type="button" class="launcher-btn" @click="emit('clear-query')">清除搜索</button>
        </template>
        <template v-else-if="!isRecycle" #actions>
          <button type="button" class="launcher-btn primary" @click="emit('new-entry')">新建条目</button>
        </template>
      </EmptyState>

      <div
        v-for="entry in entries"
        v-else
        :key="entry.uuid"
        class="kdbx-row kdbx-grid group min-h-11 cursor-pointer items-center gap-3 border-b border-line/60 px-3 py-1.5 text-ui hover:bg-hover"
        :class="selectedId === entry.uuid ? 'is-selected bg-active' : ''"
        :data-entry="entry.uuid"
        role="option"
        :aria-selected="selectedId === entry.uuid"
        draggable="true"
        @dragstart="startDrag($event, entry)"
        @click="select(entry)"
        @dblclick="!isRecycle && emit('edit', entry.uuid)"
      >
        <div class="kdbx-col-title flex min-w-0 items-center gap-2">
          <span
            class="grid h-7 w-7 shrink-0 place-items-center rounded-sm border border-line bg-panel2 text-caption font-medium text-muted"
          >
            <UiIcon v-if="entry.icon > 0 && iconNameById(entry.icon)" :name="iconNameById(entry.icon)!" :size="13" />
            <template v-else>{{ initial(entry.title) }}</template>
          </span>
          <span class="min-w-0 flex-1">
            <span class="block truncate text-fg" :class="selectedId === entry.uuid ? 'font-medium' : ''">
              {{ entry.title }}
            </span>
            <span
              v-if="queryActive || (showGroupBadge && entry.groupUuid !== rootUuid)"
              class="inline-flex max-w-full items-center gap-1 text-caption text-muted"
            >
              <span
                v-if="groupColors[entry.groupUuid] !== undefined"
                class="kdbx-group-dot"
                :class="'kdbx-group-tone-' + groupColors[entry.groupUuid]"
                aria-hidden="true"
              />
              <span class="truncate">{{ entry.groupPath }}</span>
            </span>
          </span>
          <UiIcon
            v-if="entry.otp"
            name="timer"
            :size="11"
            class="shrink-0 text-accentink"
            title="已配置两步验证"
          />
          <UiIcon
            v-if="isExpired(entry)"
            name="alert"
            :size="11"
            class="shrink-0 text-danger"
            title="已过期"
          />
          <UiIcon
            v-else-if="entry.expires"
            name="timer"
            :size="11"
            class="shrink-0 text-warn"
            title="已设置过期时间"
          />
        </div>

        <span class="kdbx-col-user min-w-0 truncate text-muted">{{ entry.username || '—' }}</span>

        <span class="kdbx-col-url min-w-0 truncate text-muted" :title="entry.url">
          {{ displayHost(entry.url) || '—' }}
        </span>

        <div class="flex items-center justify-end">
          <span class="kdbx-row-date font-mono text-caption tabular-nums text-muted">
            {{ formatShortDate(entry.updatedAt, now) }}
          </span>
          <div class="kdbx-row-actions items-center gap-0.5">
            <button
              type="button"
              class="kdbx-icon-btn kdbx-icon-btn-sm"
              :class="copiedRowKey === entry.uuid + ':user' ? 'is-success' : ''"
              :disabled="!entry.username"
              title="复制用户名"
              aria-label="复制用户名"
              @click.stop="quickCopy(entry, 'user')"
            >
              <UiIcon :name="copiedRowKey === entry.uuid + ':user' ? 'check' : 'clipboard'" :size="12" />
            </button>
            <button
              type="button"
              class="kdbx-icon-btn kdbx-icon-btn-sm"
              :class="copiedRowKey === entry.uuid + ':pass' ? 'is-success' : ''"
              :disabled="!entry.password"
              title="复制密码"
              aria-label="复制密码"
              @click.stop="quickCopy(entry, 'pass')"
            >
              <UiIcon :name="copiedRowKey === entry.uuid + ':pass' ? 'check' : 'key'" :size="12" />
            </button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
