<script setup lang="ts">
import { computed, ref } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { groupTreeRows, type GroupView } from '../core/model'
import { iconNameById } from '../core/icons'

const props = defineProps<{
  groups: GroupView[]
  /** 回收站（存在才画底部那行） */
  recycle: GroupView | null
  collapsed: Set<string>
  /** 当前选中组（'' = 未选） */
  selectedId: string
  rootUuid: string
  rootTotal: number
  queryActive: boolean
}>()

const emit = defineEmits<{
  (e: 'select', groupId: string): void
  (e: 'toggle', uuid: string): void
  (e: 'drop-entry', entryUuid: string, groupId: string): void
}>()

const dragOver = ref('')

function onDragOver(event: DragEvent, groupId: string): void {
  if (!event.dataTransfer?.types.includes('application/x-chassis-entry')) return
  event.preventDefault()
  event.dataTransfer.dropEffect = 'move'
  dragOver.value = groupId
}

function onDrop(event: DragEvent, groupId: string): void {
  dragOver.value = ''
  const uuid = event.dataTransfer?.getData('application/x-chassis-entry') ?? ''
  if (!uuid) return
  event.preventDefault()
  emit('drop-entry', uuid, groupId)
}

const rows = computed(() => groupTreeRows(props.groups, props.collapsed))
</script>

<template>
  <aside class="flex min-h-0 flex-col border-r border-line">
    <div class="flex h-9 shrink-0 items-center gap-1 border-b border-line px-2">
      <span class="text-[11px] text-muted">分组</span>
      <span class="ml-auto text-[11px] tabular-nums text-muted">{{ rootTotal }}</span>
    </div>

    <div class="kdbx-pane" role="tree">
      <div
        class="kdbx-row flex h-[26px] cursor-pointer items-center gap-1 pr-2 hover:bg-hover"
        :class="[selectedId === rootUuid ? 'is-selected bg-active' : '', queryActive ? 'text-muted' : '']"
        :data-group="rootUuid"
        role="treeitem"
        :aria-selected="selectedId === rootUuid"
        @click="emit('select', rootUuid)"
        @dragover="onDragOver($event, rootUuid)"
        @dragleave="dragOver = ''"
        @drop="onDrop($event, rootUuid)"
      >
        <UiIcon name="list" :size="13" class="ml-1.5 shrink-0 text-muted" />
        <span class="truncate text-[12.5px]">全部条目</span>
        <span class="ml-auto shrink-0 text-[11px] tabular-nums text-muted">{{ rootTotal }}</span>
      </div>

      <div
        v-for="row in rows"
        :key="row.group.uuid"
        class="kdbx-row flex h-[26px] cursor-pointer items-center gap-0.5 pr-2 hover:bg-hover"
        :class="[
          selectedId === row.group.uuid ? 'is-selected bg-active' : '',
          queryActive ? 'text-muted' : '',
          dragOver === row.group.uuid ? 'bg-active ring-1 ring-inset ring-[color:var(--launcher-accent)]' : '',
        ]"
        :style="{ paddingLeft: 4 + row.group.depth * 12 + 'px' }"
        :data-group="row.group.uuid"
        role="treeitem"
        :aria-selected="selectedId === row.group.uuid"
        @click="emit('select', row.group.uuid)"
        @dragover="onDragOver($event, row.group.uuid)"
        @dragleave="dragOver = ''"
        @drop="onDrop($event, row.group.uuid)"
      >
        <button
          class="grid h-4 w-4 shrink-0 place-items-center text-faint hover:text-fg"
          :title="row.expanded ? '折叠' : '展开'"
          @click.stop="emit('toggle', row.group.uuid)"
        >
          <UiIcon :name="row.expanded ? 'chevron-down' : 'chevron-right'" :size="12" />
        </button>
        <UiIcon
          :name="iconNameById(row.group.icon) ?? 'folder'"
          :size="13"
          class="shrink-0 text-muted"
        />
        <span class="truncate text-[12.5px]">{{ row.group.name }}</span>
        <span class="ml-auto shrink-0 text-[11px] tabular-nums text-muted">{{ row.group.total }}</span>
      </div>

      <div v-if="recycle" class="mt-1 border-t border-line pt-1">
        <div
          class="kdbx-row flex h-[26px] cursor-pointer items-center gap-1 pr-2 hover:bg-hover"
          :class="selectedId === recycle.uuid ? 'is-selected bg-active' : ''"
          :data-group="recycle.uuid"
          role="treeitem"
          :aria-selected="selectedId === recycle.uuid"
          @click="emit('select', recycle.uuid)"
          @dragover="onDragOver($event, recycle.uuid)"
          @dragleave="dragOver = ''"
          @drop="onDrop($event, recycle.uuid)"
        >
          <UiIcon name="trash" :size="13" class="ml-1.5 shrink-0 text-muted" />
          <span class="truncate text-[12.5px]">回收站</span>
          <span class="ml-auto shrink-0 text-[11px] tabular-nums text-muted">{{ recycle.total }}</span>
        </div>
      </div>

      <p v-if="!rows.length" class="px-2 py-3 text-[11px] text-muted">还没有分组</p>
    </div>
  </aside>
</template>
