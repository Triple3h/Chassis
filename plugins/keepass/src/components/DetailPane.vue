<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { formatRelative, type EntryView, type GroupView } from '../core/model'
import { iconNameById } from '../core/icons'

interface TotpView {
  code: string
  secondsLeft: number
  period: number
}

const props = defineProps<{
  entry: EntryView | null
  group: GroupView | null
  /** 分组摘要里显示的名字（根组显示「全部条目」） */
  groupTitle: string
  isRootGroup: boolean
  /** 回收站里不许新建 */
  readonlyGroup?: boolean
  totp: TotpView | null
  now: number
}>()

const emit = defineEmits<{
  (e: 'copy', value: string, label: string, secret: boolean): void
  (e: 'edit'): void
  (e: 'remove'): void
  (e: 'open', url: string): void
  (e: 'new-entry'): void
  (e: 'rename-group'): void
  (e: 'delete-group'): void
  (e: 'history'): void
  (e: 'export-attachment', name: string): void
  (e: 'filter-tag', tag: string): void
}>()

const revealed = ref<Set<string>>(new Set())

watch(
  () => props.entry?.uuid,
  () => {
    revealed.value = new Set()
  },
)

interface Row {
  key: string
  label: string
  value: string
  secret: boolean
  url: boolean
}

const rows = computed<Row[]>(() => {
  const entry = props.entry
  if (!entry) return []
  const out: Row[] = []
  if (entry.username) out.push({ key: 'UserName', label: '用户名', value: entry.username, secret: false, url: false })
  if (entry.password) out.push({ key: 'Password', label: '密码', value: entry.password, secret: true, url: false })
  if (entry.url) out.push({ key: 'URL', label: '网址', value: entry.url, secret: false, url: true })
  for (const field of entry.custom) {
    out.push({ key: 'custom:' + field.key, label: field.key, value: field.value, secret: field.secret, url: false })
  }
  return out
})

/** 面包屑最多显示尾段两层，前面用省略号收掉 */
const breadcrumb = computed<string[]>(() => {
  const path = props.entry?.groupPath ?? ''
  const parts = path.split(' / ').filter(Boolean)
  return parts.length > 2 ? ['…', ...parts.slice(-2)] : parts
})

const initial = computed(() => (props.entry ? props.entry.title.trim().slice(0, 1).toUpperCase() || '·' : ''))

const formattedTotp = computed(() => {
  const code = props.totp?.code ?? ''
  if (code.length === 6) return code.slice(0, 3) + ' ' + code.slice(3)
  if (code.length === 8) return code.slice(0, 4) + ' ' + code.slice(4)
  return code
})

const totpPercent = computed(() => {
  const totp = props.totp
  if (!totp || !totp.period) return 0
  return Math.max(0, Math.min(100, (totp.secondsLeft / totp.period) * 100))
})

const updatedText = computed(() => (props.entry ? formatRelative(props.entry.updatedAt, props.now) : ''))
const createdText = computed(() => (props.entry ? formatRelative(props.entry.createdAt, props.now) : ''))
const expired = computed(
  () => props.entry?.expires === true && props.entry.expiryTime > 0 && props.entry.expiryTime < props.now,
)
const expiryText = computed(() => {
  if (!props.entry?.expires || !props.entry.expiryTime) return ''
  return new Date(props.entry.expiryTime).toLocaleDateString('zh-CN')
})

function formatBytes(size: number): string {
  if (size < 1024) return size + ' B'
  if (size < 1024 * 1024) return (size / 1024).toFixed(0) + ' KB'
  return (size / 1024 / 1024).toFixed(1) + ' MB'
}

function isRevealed(key: string): boolean {
  return revealed.value.has(key)
}

function toggle(key: string): void {
  const next = new Set(revealed.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  revealed.value = next
}

function masked(value: string): string {
  return '•'.repeat(Math.min(16, Math.max(8, value.length)))
}
</script>

<template>
  <aside class="flex min-w-0 flex-col border-l border-line">
    <header class="flex shrink-0 items-start gap-2 border-b border-line px-3 py-2">
      <span
        class="grid h-8 w-8 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-[13px] font-semibold text-accentink"
      >
        <UiIcon v-if="!entry" name="folder" :size="14" />
        <UiIcon v-else-if="entry.icon > 0 && iconNameById(entry.icon)" :name="iconNameById(entry.icon)!" :size="15" />
        <template v-else>{{ initial }}</template>
      </span>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1">
          <h2 class="min-w-0 flex-1 truncate text-[13px] font-semibold">{{ entry ? entry.title : groupTitle }}</h2>
          <template v-if="entry">
            <button
              v-if="entry.historyCount > 0"
              class="launcher-btn ghost"
              :title="'历史版本（' + entry.historyCount + '）'"
              @click="emit('history')"
            >
              <UiIcon name="history" :size="12" />
            </button>
            <button class="launcher-btn ghost" title="编辑（⌘E）" @click="emit('edit')">
              <UiIcon name="pencil" :size="12" />
            </button>
            <button class="launcher-btn ghost danger" title="删除（移入回收站）" @click="emit('remove')">
              <UiIcon name="trash" :size="12" />
            </button>
          </template>
        </div>
        <div class="mt-0.5 flex min-w-0 items-center gap-0.5 text-[11.5px] text-muted">
          <template v-if="entry">
            <template v-for="(part, index) in breadcrumb" :key="index">
              <UiIcon v-if="index" name="chevron-right" :size="10" class="shrink-0 text-faint" />
              <span class="truncate">{{ part }}</span>
            </template>
          </template>
          <span v-else class="truncate">{{ group?.path ?? '' }}</span>
        </div>
      </div>
    </header>

    <div v-if="entry" class="kdbx-pane px-3 py-2">
      <div v-if="totp" class="mb-2 rounded-lg border border-line bg-panel2 px-2.5 py-1.5">
        <div class="flex items-center gap-2">
          <UiIcon name="timer" :size="14" class="shrink-0 text-accentink" />
          <button
            class="kdbx-code text-[19px] font-semibold leading-6"
            title="点击复制"
            @click="emit('copy', totp.code, '验证码', true)"
          >
            {{ formattedTotp }}
          </button>
          <span class="ml-auto text-[11px] tabular-nums text-muted">{{ totp.secondsLeft }} 秒</span>
        </div>
        <div class="mt-1 h-[3px] overflow-hidden rounded-full bg-line">
          <div class="h-full rounded-full bg-accent" :style="{ width: totpPercent + '%' }" />
        </div>
      </div>

      <div v-if="entry.tags.length" class="mb-1 flex flex-wrap gap-1">
        <button
          v-for="tag in entry.tags"
          :key="tag"
          class="launcher-chip hover:text-fg"
          :title="'筛选标签：' + tag"
          @click="emit('filter-tag', tag)"
        >
          {{ tag }}
        </button>
      </div>

      <div class="border-t border-line">
        <div v-for="row in rows" :key="row.key" class="group/field flex items-center gap-1 border-b border-line py-1.5">
          <span class="w-[52px] shrink-0 truncate text-[11px] text-muted">{{ row.label }}</span>
          <span
            class="min-w-0 flex-1 truncate text-[12.5px]"
            :class="row.secret && !isRevealed(row.key) ? 'kdbx-mask text-muted' : ''"
          >
            {{ row.secret && !isRevealed(row.key) ? masked(row.value) : row.value }}
          </span>
          <span class="flex shrink-0 items-center opacity-0 transition-opacity group-hover/field:opacity-100 group-focus-within/field:opacity-100">
            <button v-if="row.url" class="launcher-btn ghost" title="打开网址" @click="emit('open', row.value)">
              <UiIcon name="external" :size="12" />
            </button>
            <button
              v-if="row.secret"
              class="launcher-btn ghost"
              :title="isRevealed(row.key) ? '隐藏' : '显示'"
              @click="toggle(row.key)"
            >
              <UiIcon :name="isRevealed(row.key) ? 'eye-off' : 'eye'" :size="12" />
            </button>
            <button class="launcher-btn ghost" title="复制" @click="emit('copy', row.value, row.label, row.secret)">
              <UiIcon name="copy" :size="12" />
            </button>
          </span>
        </div>
      </div>

      <div v-if="entry.attachments.length" class="mt-2">
        <div class="text-[11px] text-muted">附件</div>
        <div class="mt-1 border-t border-line">
          <div
            v-for="item in entry.attachments"
            :key="item.name"
            class="flex items-center gap-1.5 border-b border-line py-1.5 text-[12.5px]"
          >
            <UiIcon name="file" :size="12" class="shrink-0 text-muted" />
            <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
            <span class="shrink-0 text-[11px] text-faint">{{ formatBytes(item.size) }}</span>
            <button class="launcher-btn ghost" title="导出附件" @click="emit('export-attachment', item.name)">
              <UiIcon name="download" :size="12" />
            </button>
          </div>
        </div>
      </div>

      <div v-if="entry.expires && entry.expiryTime" class="mt-3 flex items-center gap-1.5 text-[11px]">
        <UiIcon name="timer" :size="12" :class="expired ? 'text-danger' : 'text-muted'" />
        <span :class="expired ? 'text-danger' : 'text-muted'">
          {{ expired ? '已过期' : '过期时间' }} · {{ expiryText }}
        </span>
      </div>

      <div v-if="entry.notes" class="mt-3">
        <div class="text-[11px] text-muted">备注</div>
        <p class="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-5">{{ entry.notes }}</p>
      </div>

      <div class="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-muted">
        <span class="whitespace-nowrap">修改于 {{ updatedText }}</span>
        <span class="whitespace-nowrap">创建于 {{ createdText }}</span>
        <button
          class="launcher-btn ghost ml-auto"
          title="复制全部字段"
          @click="
            emit(
              'copy',
              [entry.title, entry.username, entry.password, entry.url, entry.notes].filter(Boolean).join('\n'),
              '条目内容',
              true,
            )
          "
        >
          <UiIcon name="copy" :size="12" />
          复制全部
        </button>
      </div>
    </div>

    <div v-else class="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-4 text-center">
      <UiIcon name="folder" :size="24" class="text-faint" />
      <div class="text-[13px] font-medium">{{ groupTitle }}</div>
      <div class="max-w-full truncate text-[11.5px] text-muted">{{ group?.path ?? '' }}</div>
      <div class="text-[11px] text-muted">{{ group?.total ?? 0 }} 个条目</div>
      <div class="mt-1 flex items-center gap-1.5">
        <button v-if="!readonlyGroup" class="launcher-btn primary" @click="emit('new-entry')">在此新建条目</button>
        <template v-if="!isRootGroup && !readonlyGroup">
          <button class="launcher-btn" @click="emit('rename-group')">重命名</button>
          <button class="launcher-btn ghost danger" @click="emit('delete-group')">删除</button>
        </template>
      </div>
    </div>
  </aside>
</template>
