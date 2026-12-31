<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { clipboard, dialog, exec, host, shell, storage } from '@launcher/api'
import AppShell from '@launcher/ui/AppShell.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { useVirtualList } from '@launcher/ui/virtual'
import { modLabel } from '@launcher/ui/keys'

interface Hit {
  name: string
  path: string
  folder: boolean
  size: number | null
  modified: number
  icon: string
}
interface Scope { roots: string[]; excluded: string[] }
interface Result { items: Hit[]; backend: string; indexed?: number; limited: boolean }

const toast = useToast()
const query = ref('')
const field = ref<HTMLInputElement | null>(null)
const list = ref<HTMLElement | null>(null)
const tabs = { all: '全部', file: '文件', folder: '文件夹', document: '文档', image: '图片', video: '视频', archive: '压缩包' }
const tab = ref<keyof typeof tabs>('all')
const rows = ref<Hit[]>([])
const ready = ref(false)
const busy = ref(false)
const error = ref('')
const status = ref('')
const selected = ref(0)
const sort = ref<'name' | 'size' | 'modified' | ''>('')
const ascending = ref(true)
const scope = ref<Scope>({ roots: [], excluded: [] })
const draft = ref<Scope>()
const volumes = ref<string[]>([])
const saving = ref(false)
const custom = computed(() => scope.value.roots.length + scope.value.excluded.length > 0)
const enough = computed(() => query.value.trim().length > 0)
const visible = computed(() => {
  const hits = rows.value.slice()
  const key = sort.value
  if (key) hits.sort((a, b) => (ascending.value ? 1 : -1) *
    (key === 'name' ? a.name.localeCompare(b.name, 'zh-CN', { numeric: true }) : (a[key] ?? -1) - (b[key] ?? -1)))
  return hits
})
const { startIndex, endIndex, offsetY, totalHeight } = useVirtualList(list, {
  count: computed(() => visible.value.length), rowHeight: 60,
})
const page = computed(() => visible.value.slice(startIndex.value, endIndex.value))
const time = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false,
})
function size(n: number | null) {
  if (n == null) return '—'
  const i = n > 0 ? Math.min(4, Math.floor(Math.log(n) / Math.log(1024))) : 0
  return (n / 1024 ** i).toFixed(i ? 1 : 0) + ' ' + ['B', 'KB', 'MB', 'GB', 'TB'][i]
}
function order(key: typeof sort.value) {
  ascending.value = key === sort.value ? !ascending.value : key === 'name'
  sort.value = key
}
async function settings() {
  draft.value = { roots: [...scope.value.roots], excluded: [...scope.value.excluded] }
  try {
    const result = await exec.run({ command: 'files', args: { operation: 'volumes' } }) as { volumes: string[] }
    volumes.value = result.volumes
  } catch {
    volumes.value = []
  }
}
async function add(kind: keyof Scope) {
  try {
    const path = await dialog.pickFile({ mode: 'folder', title: kind === 'roots' ? '选择搜索目录' : '选择排除目录' })
    if (path && draft.value && !draft.value[kind].includes(path)) draft.value[kind].push(path)
  } catch { toast.err('无法选择目录，请检查目录选择权限') }
}
async function save() {
  if (!draft.value || saving.value) return
  saving.value = true
  try {
    const next = draft.value
    await storage.set('scope', next)
    scope.value = next
    draft.value = undefined
    ready.value = true
    schedule(custom.value || enough.value)
  } catch { toast.err('无法保存搜索范围') }
  finally { saving.value = false }
}
let timer = 0
let version = 0
let running = false
let queued = false
let refreshNext = false
let closed = false
function schedule(refresh = false, delay = 240) {
  window.clearTimeout(timer)
  version++
  queued = false
  refreshNext ||= refresh
  rows.value = []
  status.value = ''
  error.value = ''
  busy.value = ready.value && (enough.value || refresh)
  if (busy.value) timer = window.setTimeout(() => void search(), refresh ? 0 : delay)
}
async function search() {
  if (running) { queued = true; return }
  running = true
  const id = version
  const start = performance.now()
  const refresh = refreshNext
  refreshNext = false
  try {
    const result = await exec.run({
      command: 'files', timeoutMs: 120000,
      args: { query: query.value.trim(), kind: tab.value, ...scope.value, refresh },
    }) as Result
    if (id !== version) return
    rows.value = result.items
    const count = result.indexed == null ? '' : ' · ' + result.indexed.toLocaleString() + ' 项' + (result.limited ? '（已达上限）' : '')
    const range = result.indexed == null ? '' : scope.value.roots.length
      ? ' · 指定目录' : scope.value.excluded.length ? ' · 用户目录' : ' · 默认范围'
    status.value = result.backend + range + count + ' · ' + Math.round(performance.now() - start) + ' ms'
  } catch (e) {
    if (id === version) error.value = e instanceof Error ? e.message : '查询失败，请检查目录或脚本权限'
  } finally {
    running = false
    if (id === version) busy.value = false
    if (!closed && queued) { queued = false; void search() }
  }
}
async function action(hit: Hit, type: 'open' | 'reveal' | 'copy') {
  try {
    if (type === 'copy') {
      await clipboard.writeText(hit.path)
      toast.ok('已复制完整路径')
    } else if (type === 'reveal') {
      await shell.reveal(hit.path)
    } else await shell.openPath(hit.path)
  } catch { toast.err(type === 'copy' ? '无法写入剪贴板' : '无法打开，请检查路径或刷新索引') }
}
function onKey(event: KeyboardEvent) {
  if (draft.value || event.isComposing) return
  const mod = event.metaKey || event.ctrlKey
  if (mod && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    field.value?.select()
    return
  }
  if (!visible.value.length || event.target instanceof HTMLButtonElement) return
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    selected.value = Math.max(0, Math.min(visible.value.length - 1, selected.value + (event.key === 'ArrowDown' ? 1 : -1)))
    const el = list.value
    const top = selected.value * 60
    if (el && top < el.scrollTop) el.scrollTop = top
    else if (el && top + 60 > el.scrollTop + el.clientHeight) el.scrollTop = top + 60 - el.clientHeight
    return
  }
  const hit = visible.value[selected.value]
  if (!hit) return
  if (event.key === 'Enter') {
    event.preventDefault()
    void action(hit, mod ? 'reveal' : 'open')
  } else if (mod && event.shiftKey && event.key.toLowerCase() === 'c') {
    event.preventDefault()
    void action(hit, 'copy')
  }
}
watch(query, () => schedule())
watch(tab, () => schedule(false, 0))
watch(visible, () => { selected.value = 0; if (list.value) list.value.scrollTop = 0 })
onMounted(async () => {
  window.addEventListener('keydown', onKey)
  if (!host.isLauncher()) { error.value = '请在 Chassis 内使用文件搜索'; return }
  try {
    const saved = await storage.get<Scope>('scope')
    if (saved) scope.value = saved
    ready.value = true
    const args = new URLSearchParams(location.search).get('args')
    if (args) {
      try {
        const text = JSON.parse(args)?.text
        if (typeof text === 'string') query.value = text
      } catch { /* 参数异常时仍允许手动搜索 */ }
    }
    await nextTick()
    field.value?.focus()
  } catch { error.value = '读取搜索范围失败，请重新设置范围' }
})
onUnmounted(() => { closed = true; version++; window.clearTimeout(timer); window.removeEventListener('keydown', onKey) })
</script>
<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="file-search" :size="18" />
      <h1 class="text-body font-semibold">文件搜索</h1>
      <button class="launcher-btn ghost ml-auto" @click="settings">
        <UiIcon name="sliders-horizontal" :size="15" />{{ custom ? '自定义范围' : '搜索范围' }}
      </button>
      <button class="launcher-btn ghost" :disabled="busy || !ready || (!custom && !enough)" @click="schedule(true)">
        <UiIcon name="refresh" :size="15" />{{ busy ? '查询中…' : '刷新' }}
      </button>
    </PageHeader>
    <div class="px-4 pt-4">
      <div class="relative">
        <UiIcon name="search" :size="17" class="absolute top-3 left-3 text-muted" />
        <input ref="field" v-model="query" :disabled="!ready" type="search" maxlength="180"
          class="launcher-input py-3 pl-10" aria-label="文件名或文件夹名" placeholder="输入文件名、文件夹名或扩展名…" />
      </div>
      <div class="launcher-tabbar mt-2 overflow-x-auto">
        <button v-for="(name, i) in tabs" :key="name" class="launcher-tab shrink-0"
          :class="{ 'is-active': tab === i }" :aria-pressed="tab === i"
          @click="tab = i; field?.focus()">{{ name }}</button>
      </div>
    </div>
    <div v-if="visible.length" class="files-grid bg-panel2 border-y border-line px-4 py-2 text-caption text-muted">
      <button class="text-left" @click="order('name')">名称 / 位置 {{ sort === 'name' ? ascending ? '↑' : '↓' : '' }}</button>
      <button class="info text-right" @click="order('size')">大小 {{ sort === 'size' ? ascending ? '↑' : '↓' : '' }}</button>
      <button class="info text-right" @click="order('modified')">修改时间 {{ sort === 'modified' ? ascending ? '↑' : '↓' : '' }}</button>
      <span class="text-right">操作</span>
    </div>
    <div ref="list" class="launcher-scroll min-h-0 flex-1">
      <div v-if="visible.length" :style="{ height: totalHeight + 'px' }">
        <div :style="{ transform: 'translateY(' + offsetY + 'px)' }">
          <div v-for="(hit, i) in page" :key="hit.path" class="files-grid file-row border-b border-line px-4 hover:bg-hover"
            :class="{ selected: selected === startIndex + i }" @click="selected = startIndex + i; field?.focus()"
            @dblclick="action(hit, 'open')">
            <div class="flex min-w-0 items-center gap-3">
              <UiIcon :name="hit.icon" :size="23" class="shrink-0" :class="hit.folder ? 'text-accentink' : 'text-muted'" />
              <div class="min-w-0">
                <div class="truncate text-body font-medium" :title="hit.name">{{ hit.name }}</div>
                <div class="mt-1 truncate text-caption text-muted" :title="hit.path">{{ hit.path }}</div>
              </div>
            </div>
            <span class="info text-right text-caption tabular-nums text-muted">{{ size(hit.size) }}</span>
            <span class="info text-right text-caption tabular-nums text-muted">{{ time.format(hit.modified) }}</span>
            <div class="flex justify-end" @click.stop @dblclick.stop>
              <button class="launcher-btn ghost px-2" title="打开" aria-label="打开" @click="action(hit,'open')"><UiIcon name="external-link" :size="15" /></button>
              <button class="launcher-btn ghost px-2" title="打开所在目录" aria-label="打开所在目录" @click="action(hit,'reveal')"><UiIcon name="folder" :size="15" /></button>
              <button class="launcher-btn ghost px-2" title="复制路径" aria-label="复制路径" @click="action(hit,'copy')"><UiIcon name="copy" :size="15" /></button>
            </div>
          </div>
        </div>
      </div>
      <div v-else class="grid h-full place-items-center">
        <EmptyState :icon="busy ? 'refresh' : 'file-search'"
          :title="error || (busy ? '正在查找文件和文件夹…' : enough ? '没有符合条件的结果' : '按名称查找文件和文件夹')"
          :hint="busy ? '首次建立本地索引可能需要一些时间' : enough ? '试试更短的名称，或更换搜索范围' : '输入关键词，文件结果只在本页显示。'">
          <template #actions>
            <button v-if="!busy" class="launcher-btn" @click="settings">设置搜索范围</button>
          </template>
        </EmptyState>
      </div>
    </div>
    <PageFooter>
      <span class="truncate tabular-nums">{{ visible.length }} 条{{ rows.length >= 200 ? ' · 仅展示前 200 条' : '' }} {{ status }}</span>
      <span class="ml-auto shrink-0"><kbd class="launcher-kbd">Enter</kbd> 打开</span>
      <span class="shrink-0"><kbd class="launcher-kbd">{{ modLabel }} + Enter</kbd> 定位</span>
    </PageFooter>
    <UiDialog v-if="draft" title="搜索范围" subtitle="指定磁盘或目录后，仅在选中范围内建立本地索引。" @close="draft = undefined">
      <div v-if="volumes.length" class="mb-4 flex flex-wrap items-center gap-2 text-ui">
        <span class="text-muted">本机磁盘</span>
        <button v-for="volume in volumes" :key="volume" class="launcher-btn"
          :disabled="draft.roots.includes(volume)" @click="draft.roots.push(volume)">
          <UiIcon name="plus" :size="14" />{{ volume }}
        </button>
      </div>
      <div v-for="key in (['roots', 'excluded'] as const)" :key="key" class="mb-4 text-ui">
        <div class="flex items-center justify-between">
          <h2 class="font-medium">{{ key === 'roots' ? '搜索目录' : '排除目录' }}</h2>
          <button class="launcher-btn ghost" @click="add(key)"><UiIcon name="plus" :size="14" />添加目录</button>
        </div>
        <div v-for="(dir, index) in draft[key]" :key="dir" class="flex items-center gap-2 border-b border-line py-2">
          <span class="flex-1 break-all">{{ dir }}</span>
          <button class="launcher-btn ghost" @click="draft[key].splice(index,1)">移除</button>
        </div>
        <p v-if="!draft[key].length" class="text-caption text-muted">{{ key === 'excluded' ? '未添加排除目录' :
          draft.excluded.length ? '仅设置排除目录时，搜索范围为用户目录。' :
          volumes.length ? '优先使用 Everything，未运行时索引用户目录和本机固定盘。' : '默认使用系统索引或本地索引。' }}</p>
      </div>
      <p class="text-caption text-muted">本地索引最长缓存 10 分钟，最多 50 万项。修改范围或点击刷新会重新扫描。</p>
      <template #footer>
        <button class="launcher-btn ghost ml-auto" @click="draft = undefined">取消</button>
        <button class="launcher-btn primary" :disabled="saving" @click="save">保存并刷新</button>
      </template>
    </UiDialog>
  </AppShell>
</template>
