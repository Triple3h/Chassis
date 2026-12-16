<script setup lang="ts">
import { computed, ref } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { groupTreeRows, type GroupView } from '../core/model'
import type { GroupColorMap } from '../core/groupColor'
import { iconNameById } from '../core/icons'

const props = defineProps<{
  groups: GroupView[]
  groupColors: GroupColorMap
  /** 回收站（存在才画底部那行） */
  recycle: GroupView | null
  collapsed: Set<string>
  /** 当前选中组 / 智能视图 id */
  selectedId: string
  rootUuid: string
  rootTotal: number
  totpCount: number
  expiredCount: number
  queryActive: boolean
}>()

const emit = defineEmits<{
  (e: 'select', groupId: string): void
  (e: 'toggle', uuid: string): void
  (e: 'drop-entry', entryUuid: string, groupId: string): void
  (e: 'new-group'): void
  (e: 'rename-group', groupId: string): void
  (e: 'delete-group', groupId: string): void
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
  <aside class="kdbx-sidebar flex min-h-0 flex-col border-r border-line">
    <div class="kdbx-pane p-2" role="tree" aria-label="密码库分组">
      <!-- 智能视图 -->
      <div class="flex flex-col gap-0.5">
        <div
          class="kdbx-row flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 hover:bg-hover"
          :class="[
            selectedId === rootUuid && !queryActive ? 'is-selected bg-active font-medium text-fg' : 'text-muted',
            dragOver === rootUuid ? 'kdbx-drop-target' : '',
          ]"
          :data-group="rootUuid"
          role="treeitem"
          :aria-selected="selectedId === rootUuid && !queryActive"
          @click="emit('select', rootUuid)"
          @dragover="onDragOver($event, rootUuid)"
          @dragleave="dragOver = ''"
          @drop="onDrop($event, rootUuid)"
        >
          <UiIcon name="list" :size="14" class="shrink-0" />
          <span class="min-w-0 flex-1 truncate text-ui">全部条目</span>
          <span class="shrink-0 text-caption tabular-nums text-muted">{{ rootTotal }}</span>
        </div>

        <div
          v-if="totpCount > 0"
          class="kdbx-row flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 hover:bg-hover"
          :class="selectedId === '__totp__' && !queryActive ? 'is-selected bg-active font-medium text-fg' : 'text-muted'"
          data-group="__totp__"
          role="treeitem"
          :aria-selected="selectedId === '__totp__' && !queryActive"
          @click="emit('select', '__totp__')"
        >
          <UiIcon name="timer" :size="14" class="shrink-0" />
          <span class="min-w-0 flex-1 truncate text-ui">两步验证</span>
          <span class="shrink-0 text-caption tabular-nums text-muted">{{ totpCount }}</span>
        </div>

        <div
          v-if="expiredCount > 0"
          class="kdbx-row flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 hover:bg-hover"
          :class="selectedId === '__expired__' && !queryActive ? 'is-selected bg-active font-medium text-fg' : 'text-muted'"
          data-group="__expired__"
          role="treeitem"
          :aria-selected="selectedId === '__expired__' && !queryActive"
          @click="emit('select', '__expired__')"
        >
          <UiIcon name="alert" :size="14" class="shrink-0 text-danger" />
          <span class="min-w-0 flex-1 truncate text-ui">已过期</span>
          <span class="shrink-0 text-caption font-medium tabular-nums text-danger">{{ expiredCount }}</span>
        </div>
      </div>

      <!-- 文件夹分组区 -->
      <div class="mt-2 border-t border-line pt-2">
        <div class="mb-1 flex items-center gap-1 px-2">
          <span class="text-micro font-semibold text-muted">分组</span>
          <button
            type="button"
            class="kdbx-icon-btn kdbx-icon-btn-sm ml-auto"
            title="新建分组 (⌘⇧N)"
            aria-label="新建分组"
            @click="emit('new-group')"
          >
            <UiIcon name="plus" :size="12" />
          </button>
        </div>

        <div class="flex flex-col gap-1">
          <div
            v-for="row in rows"
            :key="row.group.uuid"
            class="kdbx-row kdbx-tree-row flex h-8 cursor-pointer items-center gap-1 rounded-md pr-1.5"
            :class="[
              groupColors[row.group.uuid] !== undefined
                ? 'kdbx-group-tinted kdbx-group-tone-' + groupColors[row.group.uuid]
                : 'hover:bg-hover',
              selectedId === row.group.uuid && !queryActive
                ? groupColors[row.group.uuid] !== undefined
                  ? 'is-selected font-medium text-fg'
                  : 'is-selected bg-active font-medium text-fg'
                : groupColors[row.group.uuid] !== undefined
                  ? 'text-fg'
                  : 'text-muted',
              dragOver === row.group.uuid ? 'kdbx-drop-target' : '',
            ]"
            :style="{ paddingLeft: 6 + row.group.depth * 14 + 'px' }"
            :data-group="row.group.uuid"
            role="treeitem"
            :aria-selected="selectedId === row.group.uuid && !queryActive"
            @click="emit('select', row.group.uuid)"
            @dragover="onDragOver($event, row.group.uuid)"
            @dragleave="dragOver = ''"
            @drop="onDrop($event, row.group.uuid)"
          >
            <button
              v-if="row.group.children.length"
              type="button"
              class="grid h-4 w-4 shrink-0 place-items-center text-faint hover:text-fg"
              :title="row.expanded ? '折叠' : '展开'"
              @click.stop="emit('toggle', row.group.uuid)"
            >
              <UiIcon :name="row.expanded ? 'chevron-down' : 'chevron-right'" :size="12" />
            </button>
            <span v-else class="w-4 shrink-0" />

            <UiIcon
              :name="iconNameById(row.group.icon) ?? 'folder'"
              :size="14"
              class="kdbx-group-icon shrink-0"
            />
            <span class="min-w-0 flex-1 truncate text-ui">{{ row.group.name }}</span>
            <span class="kdbx-tree-count shrink-0 px-1 text-caption tabular-nums text-muted">{{ row.group.total }}</span>
            <span class="kdbx-tree-actions shrink-0 items-center gap-0.5">
              <button
                type="button"
                class="kdbx-icon-btn kdbx-icon-btn-sm"
                title="重命名分组"
                aria-label="重命名分组"
                @click.stop="emit('rename-group', row.group.uuid)"
              >
                <UiIcon name="pencil" :size="11" />
              </button>
              <button
                type="button"
                class="kdbx-icon-btn kdbx-icon-btn-sm is-danger"
                title="删除分组"
                aria-label="删除分组"
                @click.stop="emit('delete-group', row.group.uuid)"
              >
                <UiIcon name="trash" :size="11" />
              </button>
            </span>
          </div>
          <p v-if="!rows.length" class="px-2 py-2 text-caption text-faint">还没有子分组</p>
        </div>
      </div>

      <!-- 回收站 -->
      <div v-if="recycle" class="mt-2 border-t border-line pt-2">
        <div
          class="kdbx-row flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 hover:bg-hover"
          :class="[
            selectedId === recycle.uuid && !queryActive ? 'is-selected bg-active font-medium text-fg' : 'text-muted',
            dragOver === recycle.uuid ? 'kdbx-drop-target' : '',
          ]"
          :data-group="recycle.uuid"
          role="treeitem"
          :aria-selected="selectedId === recycle.uuid && !queryActive"
          @click="emit('select', recycle.uuid)"
          @dragover="onDragOver($event, recycle.uuid)"
          @dragleave="dragOver = ''"
          @drop="onDrop($event, recycle.uuid)"
        >
          <UiIcon name="trash" :size="14" class="shrink-0" />
          <span class="min-w-0 flex-1 truncate text-ui">回收站</span>
          <span class="shrink-0 text-caption tabular-nums text-muted">{{ recycle.total }}</span>
        </div>
      </div>
    </div>
  </aside>
</template>
