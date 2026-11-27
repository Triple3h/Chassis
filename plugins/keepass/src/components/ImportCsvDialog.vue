<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { dialog as dialogApi } from '@launcher/api'
import {
  CSV_COLUMNS,
  csvRowsToDrafts,
  detectColumns,
  parseCsv,
  type ColumnMap,
  type CsvColumn,
  type CsvDraft,
} from '../core/csv'
import { describeVaultError } from '../core/kdbx'
import { readAnyFile } from '../core/vaultFile'
import type { GroupOption } from '../core/model'

const props = defineProps<{ groups: GroupOption[]; defaultGroupId: string }>()
const emit = defineEmits<{
  (e: 'apply', payload: { drafts: CsvDraft[]; targetGroupId: string; keepGroups: boolean }): void
  (e: 'close'): void
}>()

const fileName = ref('')
const header = ref<string[]>([])
const rows = ref<string[][]>([])
const mapping = ref<ColumnMap>({})
const selected = ref<Set<number>>(new Set())
const targetGroupId = ref(props.defaultGroupId)
const keepGroups = ref(true)
const error = ref('')
const busy = ref(false)

const columnChoices = computed(() => [
  { value: '-1', label: '不导入' },
  ...header.value.map((name, index) => ({ value: String(index), label: name || '第 ' + (index + 1) + ' 列' })),
])

const drafts = computed<CsvDraft[]>(() => {
  const map = { ...mapping.value }
  for (const column of CSV_COLUMNS) {
    const index = Number((mapping.value as Record<string, unknown>)[column] ?? -1)
    if (Number.isFinite(index) && index >= 0) map[column] = index
    else delete map[column]
  }
  return csvRowsToDrafts(rows.value, map)
})

const preview = computed(() => drafts.value.slice(0, 200))
const selectedDrafts = computed(() => drafts.value.filter((_, index) => selected.value.has(index)))
const hasGroupColumn = computed(() => mapping.value.Group !== undefined)

async function pickFile(): Promise<void> {
  if (busy.value) return
  error.value = ''
  try {
    const path = await dialogApi.pickFile({ title: '选择 CSV 文件', extensions: ['csv', 'txt'] })
    if (!path) return
    busy.value = true
    const { bytes } = await readAnyFile(path, 8 * 1024 * 1024)
    const text = new TextDecoder('utf-8').decode(bytes)
    const table = parseCsv(text)
    if (table.length < 2) {
      error.value = '这个 CSV 至少要有表头和一行数据'
      return
    }
    fileName.value = path.split(/[\\/]/).pop() || path
    header.value = table[0] ?? []
    rows.value = table.slice(1)
    mapping.value = detectColumns(header.value)
    selected.value = new Set(drafts.value.map((_, index) => index))
  } catch (err) {
    error.value = describeVaultError(err)
  } finally {
    busy.value = false
  }
}

function setColumn(column: CsvColumn, value: string): void {
  const index = Number(value)
  const next: ColumnMap = { ...mapping.value }
  if (index >= 0) next[column] = index
  else delete next[column]
  mapping.value = next
}

function columnValue(column: CsvColumn): string {
  const index = mapping.value[column]
  return index === undefined ? '-1' : String(index)
}

function toggle(index: number): void {
  const next = new Set(selected.value)
  if (next.has(index)) next.delete(index)
  else next.add(index)
  selected.value = next
}

function toggleAll(): void {
  selected.value = selected.value.size === drafts.value.length ? new Set() : new Set(drafts.value.map((_, index) => index))
}

function apply(): void {
  if (!selectedDrafts.value.length) {
    error.value = '至少选择一条要导入的条目'
    return
  }
  emit('apply', {
    drafts: selectedDrafts.value,
    targetGroupId: targetGroupId.value,
    keepGroups: keepGroups.value && hasGroupColumn.value,
  })
}
</script>

<template>
  <UiDialog title="导入 CSV" size="wide" subtitle="支持 KeePassXC / 浏览器导出的通用列；导入后仍会自动保存并备份" @close="emit('close')">
    <div class="flex flex-wrap items-center gap-1.5">
      <button class="launcher-btn" :disabled="busy" @click="pickFile">
        <UiIcon name="upload" :size="13" />
        {{ fileName || '选择 CSV 文件…' }}
      </button>
      <span v-if="rows.length" class="text-[11px] text-muted">{{ rows.length }} 行 · 已选 {{ selected.size }} 条</span>
    </div>

    <div v-if="rows.length" class="mt-3 grid grid-cols-[64px_minmax(0,1fr)] items-center gap-x-2 gap-y-1.5">
      <label class="text-[11.5px] text-muted">列映射</label>
      <div class="grid grid-cols-2 gap-1.5">
        <div v-for="column in CSV_COLUMNS" :key="column" class="flex items-center gap-1.5">
          <span class="w-[64px] shrink-0 text-[11px] text-muted">{{ column }}</span>
          <UiSelect
            :model-value="columnValue(column)"
            :options="columnChoices"
            class="min-w-0 flex-1"
            @update:model-value="setColumn(column, String($event))"
          />
        </div>
      </div>

      <label class="text-[11.5px] text-muted">导入到</label>
      <div class="flex flex-wrap items-center gap-2">
        <UiSelect v-model="targetGroupId" :options="groups.map((g) => ({ value: g.id, label: g.label }))" class="w-[220px]" />
        <label v-if="hasGroupColumn" class="flex items-center gap-1 text-[11.5px] text-muted">
          <input v-model="keepGroups" type="checkbox" />
          按 Group 列创建分组
        </label>
      </div>
    </div>

    <div v-if="rows.length" class="mt-3 border-t border-line">
      <div class="flex items-center gap-2 border-b border-line py-1.5 text-[11px] text-muted">
        <button class="launcher-btn ghost" @click="toggleAll">
          <UiIcon :name="selected.size === drafts.length ? 'check' : 'minus'" :size="12" />
          {{ selected.size === drafts.length ? '取消全选' : '全选' }}
        </button>
        <span class="ml-auto">预览前 {{ preview.length }} 条</span>
      </div>
      <div class="max-h-[240px] overflow-y-auto launcher-scroll">
        <label
          v-for="(draft, index) in preview"
          :key="index"
          class="flex items-center gap-2 border-b border-line/60 px-1 py-1.5 text-[12.5px]"
        >
          <input type="checkbox" :checked="selected.has(index)" @change="toggle(index)" />
          <span class="min-w-0 flex-1 truncate">{{ draft.title }}</span>
          <span class="w-[130px] shrink-0 truncate text-[11px] text-muted">{{ draft.username || '—' }}</span>
          <span class="w-[110px] shrink-0 truncate text-[11px] text-muted">{{ draft.groupPath || '（根）' }}</span>
        </label>
      </div>
    </div>

    <p v-if="error" class="mt-2 text-[11.5px] text-danger">{{ error }}</p>

    <template #footer>
      <button class="launcher-btn ghost" @click="emit('close')">取消</button>
      <button class="launcher-btn primary ml-auto" :disabled="!selectedDrafts.length" @click="apply">
        导入 {{ selectedDrafts.length }} 条
      </button>
    </template>
  </UiDialog>
</template>
