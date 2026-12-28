<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { dialog, exec, host, shell, storage } from '@launcher/api'
import AppShell from '@launcher/ui/AppShell.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import EmptyState from '@launcher/ui/EmptyState.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { useVirtualList } from '@launcher/ui/virtual'
import { cleanPath, defaultConfig, draft, key, removeItems, upsert } from './local'
import type { Config, Detail, Item } from './local'

const STORE = 'local-launch-v1'
const toast = useToast()
const config = ref(defaultConfig())
const ready = ref(false)
const busy = ref(false)
const failure = ref('')
const filter = ref('')
const selected = ref(new Set<string>())
const details = reactive(new Map<string, Detail>())
const list = ref<HTMLElement | null>(null)
const editing = ref<Item>()
const original = ref<Item>()
const mode = ref<'file' | 'folder' | 'scan'>('file')
const aliases = ref('')
const args = ref('')
const confirm = ref('')
const rootsOpen = ref(false)
const notice = ref('')
const visible = computed(() => {
  const q = filter.value.trim().toLowerCase()
  return config.value.items.filter(item => [item.name, item.path, ...item.aliases].some(s => s.toLowerCase().includes(q)))
})
const { startIndex, endIndex, offsetY, totalHeight, scrollToIndex } = useVirtualList(list, {
  count: computed(() => visible.value.length), rowHeight: 60,
})
const rows = computed(() => visible.value.slice(startIndex.value, endIndex.value))
const exe = computed(() => /\.exe$/i.test(editing.value?.path ?? ''))
watch(filter, () => scrollToIndex(0, 'start'))

async function run(action: () => Promise<void>) {
  if (busy.value) return
  failure.value = ''
  busy.value = true
  try {
    await action()
  } catch (err) {
    failure.value = err instanceof Error ? err.message : '操作失败，请检查应用启动器权限后重试'
  } finally {
    busy.value = false
  }
}

function manage<T>(op: string, data: Record<string, unknown> = {}): Promise<T> {
  return exec.run({ command: 'local-manage', args: { op, ...data }, timeoutMs: 30000 }) as Promise<T>
}

async function inspect(paths: string[]) {
  const results: Detail[] = []
  // 控制 Windows 命令行和图标响应的大小。
  for (let i = 0; i < paths.length; i += 8) {
    const batch = await manage<Detail[]>('inspect', { paths: paths.slice(i, i + 8) })
    for (const row of batch) details.set(row.path, row)
    results.push(...batch)
  }
  return results
}

watch(rows, async (items, _, onCleanup) => {
  let cancelled = false
  onCleanup(() => { cancelled = true })
  await new Promise(resolve => setTimeout(resolve, 100))
  if (cancelled) return
  const missing = items.filter(item => !details.has(item.path)).map(item => item.path)
  try { await inspect(missing) } catch { toast.err('无法检查路径，请确认脚本权限已开启') }
})

async function save(next: Config) {
  if (JSON.stringify(next).length > 220000) throw new Error('配置过大，请减少启动项或缩短路径')
  await storage.set(STORE, next)
  config.value = next
}

async function scan() {
  details.clear()
  notice.value = ''
  if (config.value.roots.length) {
    const result = await manage<{ config: Config; report: { limited: boolean; unavailable: string[]; skipped: number } }>('scan')
    const { report } = result
    await save(result.config)
    if (report.limited) notice.value = '已达到扫描上限，请选择更小的目录'
    else if (report.unavailable.length || report.skipped) notice.value = '部分目录不可用，请检查路径与访问权限'
  }
  config.value = { ...config.value }
  scrollToIndex(0, 'start')
}

async function load() {
  if (!host.isLauncher()) throw new Error('请在 Chassis 中打开本地启动')
  config.value = await storage.get<Config>(STORE) ?? defaultConfig()
  ready.value = true
  await scan()
}

function edit(kind: typeof mode.value, item?: Item) {
  mode.value = kind
  original.value = item
  editing.value = item ? { ...item } : draft()
  aliases.value = item?.aliases.join('，') ?? ''
  args.value = item?.arguments.join('\n') ?? ''
  failure.value = ''
}

async function browse() {
  const item = editing.value
  if (!item) return
  const folder = mode.value !== 'file'
  const path = await dialog.pickFile({ title: folder ? '选择文件夹' : '选择程序或文件', mode: folder ? 'folder' : 'file' })
  if (!path) return
  if (!item.name || item.name === draft(item.path).name) item.name = draft(path).name
  item.path = path
}

async function submit() {
  const item = editing.value
  if (!item) return
  const path = cleanPath(item.path)
  if (!path) throw new Error('请填写绝对路径')
  const cwd = exe.value ? cleanPath(item.workingDirectory) : ''
  const [info, work] = await inspect(cwd ? [path, cwd] : [path])
  if (!info?.valid) throw new Error('路径不存在，请检查后重试')
  if (mode.value !== 'file' && !info.directory) throw new Error('请选择文件夹')
  if (cwd && (!work?.valid || !work.directory)) throw new Error('工作目录不可用')
  const current = config.value
  if (mode.value === 'scan') {
    if (/^(?:[a-z]:[\\/]|\/)$/i.test(path)) throw new Error('请选择具体目录，避免扫描整个磁盘')
    if (current.roots.some(root => key(root) === key(path))) throw new Error('此目录已添加')
    await save({ ...current, roots: [...current.roots, path] })
    editing.value = undefined
    await scan()
    toast.ok('已扫描目录')
    return
  }
  const next = upsert(current, {
    ...item, path, name: item.name.trim() || draft(path).name,
    aliases: [...new Set(aliases.value.split(/[,，\n]/).map(v => v.trim()).filter(Boolean))],
    arguments: exe.value ? args.value.split('\n').filter(Boolean) : [],
    workingDirectory: cwd,
  }, original.value)
  await save(next)
  editing.value = undefined
  selected.value.clear()
  filter.value = ''
  scrollToIndex(0, 'start')
  toast.ok('已保存，返回启动台即可搜索')
}

async function open(item: Item) {
  if (details.get(item.path)?.exe) await manage('launch', { path: item.path })
  else await shell.openPath(item.path)
}

async function removeRoot(root: string) {
  const { roots, items } = config.value
  await save({ ...config.value, roots: roots.filter(path => path !== root), items: items.filter(item => item.source !== root) })
  selected.value.clear()
  await scan()
}

async function remove() {
  await save(removeItems(config.value, selected.value))
  selected.value.clear()
  confirm.value = ''
  scrollToIndex(0, 'start')
}

function closeEditor() {
  if (busy.value) return
  editing.value = undefined
  failure.value = ''
}

function removeCurrent() {
  if (!original.value) return
  selected.value = new Set([original.value.path])
  confirm.value = '移除「' + original.value.name + '」？'
  closeEditor()
}

function onDrop(event: MessageEvent) {
  if (event.source !== window.parent || event.data?.__launcher !== 1 || event.data.event !== 'dialog/drop') return
  const paths: string[] = event.data.payload?.paths
  if (!ready.value || busy.value || editing.value || confirm.value || rootsOpen.value || !Array.isArray(paths)) return
  void run(async () => {
    if (paths.length > 100) throw new Error('每次最多拖入 100 项')
    let next = config.value
    const seen = new Set(next.items.map(item => key(item.path)))
    const before = next.items.length
    for (const info of await inspect(paths)) {
      if (!info.valid || seen.has(key(info.path))) continue
      next = upsert(next, draft(info.path))
      seen.add(key(info.path))
    }
    if (before === next.items.length) throw new Error('路径已存在或不可用')
    await save(next)
    filter.value = ''
    scrollToIndex(0, 'start')
    toast.ok('已添加 ' + (next.items.length - before) + ' 项')
  })
}

onMounted(() => {
  window.addEventListener('message', onDrop)
  void run(load)
})
onUnmounted(() => window.removeEventListener('message', onDrop))
</script>

<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="app-window" :size="18" />
      <h1 class="text-body font-semibold">本地启动</h1>
      <span class="ml-auto text-caption text-muted">{{ config.enabled ? '参与搜索' : '已暂停自定义启动项' }}</span>
      <button class="switch" :class="{ active: config.enabled }" role="switch" :aria-checked="config.enabled"
        aria-label="自定义启动项参与搜索" :disabled="!ready || busy"
        @click="run(() => save({ ...config, enabled: !config.enabled }))"><span /></button>
    </PageHeader>
    <section class="flex min-h-0 flex-1 flex-col gap-3 p-4 text-ui">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="mr-auto font-medium">自定义启动项 <span class="ml-1 tabular-nums text-muted">{{ config.items.length }}</span></h2>
        <button class="launcher-btn primary" :disabled="busy || !ready" @click="edit('file')">
          <UiIcon name="plus" :size="15" />添加程序或文件
        </button>
        <button class="launcher-btn" :disabled="busy || !ready" @click="edit('folder')">
          <UiIcon name="folder" :size="15" />添加文件夹
        </button>
        <button class="launcher-btn" :disabled="busy || !ready" @click="edit('scan')">
          <UiIcon name="search" :size="15" />扫描目录
        </button>
      </div>
      <div v-if="ready" class="flex items-center gap-2">
        <input v-model="filter" type="search" class="launcher-input min-w-0 flex-1" placeholder="筛选名称、别名或路径" aria-label="筛选启动项" />
        <button v-if="selected.size" class="launcher-btn danger" :disabled="busy" @click="confirm = '移除所选 ' + selected.size + ' 项？'">移除 ({{ selected.size }})</button>
        <button v-if="config.roots.length" class="launcher-btn ghost" :disabled="busy" @click="rootsOpen = true">管理目录 ({{ config.roots.length }})</button>
        <button class="launcher-btn ghost" :disabled="busy" title="重新扫描并检查路径" aria-label="刷新" @click="run(scan)">
          <UiIcon name="refresh" :size="16" />
        </button>
      </div>
      <p v-if="(!editing && !rootsOpen && !confirm && failure) || notice" role="alert" class="text-danger">{{ failure || notice }}</p>
      <div ref="list" class="launcher-scroll min-h-0 flex-1 rounded-lg border border-line bg-panel">
        <div :style="{ height: totalHeight + 'px' }">
          <div :style="{ transform: 'translateY(' + offsetY + 'px)' }">
            <div v-for="item in rows" :key="item.path" class="entry flex items-center gap-3 border-b border-line px-3 hover:bg-hover">
              <input v-model="selected" type="checkbox" :value="item.path" :aria-label="'选择 ' + item.name" />
              <div class="grid size-8 shrink-0 place-items-center" :class="{ 'opacity-50': !item.enabled }">
                <img v-if="details.get(item.path)?.icon" :src="details.get(item.path)?.icon" class="size-7" alt="" />
                <UiIcon v-else :name="details.get(item.path)?.directory ? 'folder' : 'app-window'" :size="23" class="text-muted" />
              </div>
              <button class="min-w-0 flex-1 text-left" :title="item.path" :disabled="busy"
                @click="edit(details.get(item.path)?.directory ? 'folder' : 'file', item)">
                <span class="block truncate font-medium" :class="{ 'text-muted': !item.enabled }">{{ item.name }}
                  <span v-if="item.aliases.length" class="ml-2 text-caption font-normal text-muted">{{ item.aliases.join(' · ') }}</span>
                </span>
                <span class="mt-1 block truncate text-caption text-muted">{{ item.path }}</span>
              </button>
              <span v-if="details.get(item.path)?.valid === false" class="text-caption text-danger">路径失效</span>
              <span v-else-if="item.source" class="text-caption text-muted" :title="item.source">扫描</span>
              <button class="launcher-btn ghost" :disabled="busy || !details.get(item.path)?.valid || !item.enabled"
                :aria-label="'打开 ' + item.name" title="打开" @click="run(() => open(item))"><UiIcon name="external-link" :size="15" /></button>
              <button class="launcher-btn ghost" :disabled="busy" @click="edit(details.get(item.path)?.directory ? 'folder' : 'file', item)">
                {{ details.get(item.path)?.valid === false ? '修复' : '编辑' }}
              </button>
              <button role="switch" class="switch" :class="{ active: item.enabled }" :aria-checked="item.enabled"
                :aria-label="'启用 ' + item.name" :disabled="busy"
                @click="run(() => save(upsert(config, { ...item, enabled: !item.enabled }, item)))"><span /></button>
            </div>
          </div>
        </div>
        <div v-if="!visible.length" class="grid h-full place-items-center">
          <EmptyState icon="folder" :title="busy ? '正在检查启动项…' : !ready ? '无法读取本地启动配置' : filter ? '没有匹配的启动项' : '添加一个免安装程序'"
            :hint="ready && !filter ? '将解压后的程序拖到这里，或选择文件和文件夹。' : undefined">
            <template #actions>
              <button v-if="!busy" class="launcher-btn" @click="!ready ? run(load) : filter ? filter = '' : edit('file')">{{ !ready ? '重试' : filter ? '清除筛选' : '添加程序或文件' }}</button>
            </template>
          </EmptyState>
        </div>
      </div>
    </section>
    <PageFooter>
      <span>{{ busy ? '处理中…' : '拖入程序、文件或文件夹即可添加' }}</span>
      <span class="ml-auto">移除启动项不会删除源文件</span>
    </PageFooter>

    <UiDialog v-if="editing" :title="original ? '编辑启动项' : mode === 'scan' ? '扫描目录' : mode === 'folder' ? '添加文件夹' : '添加程序或文件'"
      :subtitle="mode === 'scan' ? '扫描所选目录及其下三层子目录，最多收录 500 项。' : '保存后可在启动台按名称或别名搜索。'"
      @close="closeEditor">
      <form id="entry" class="grid gap-3 text-ui" @submit.prevent="run(submit)">
        <label>本地路径
          <span class="mt-1 flex gap-2">
            <input v-model="editing.path" required class="launcher-input min-w-0 flex-1" placeholder="粘贴完整路径，或点击右侧选择" />
            <button type="button" class="launcher-btn" :disabled="busy" @click="run(browse)">选择…</button>
          </span>
        </label>
        <template v-if="mode !== 'scan'">
          <label>显示名称<input v-model="editing.name" class="launcher-input mt-1" maxlength="80" placeholder="默认使用文件名" /></label>
          <label>搜索别名<input v-model="aliases" class="launcher-input mt-1" maxlength="256" placeholder="多个别名用逗号隔开" /></label>
          <details v-if="exe">
            <summary class="cursor-pointer text-muted">启动参数与工作目录</summary>
            <label class="mt-3 block">启动参数<textarea v-model="args" rows="2" maxlength="2000" class="launcher-input mt-1" placeholder="每行一个参数，不要填写密钥或口令" /></label>
            <label class="mt-3 block">工作目录<input v-model="editing.workingDirectory" class="launcher-input mt-1" placeholder="默认使用程序所在目录" /></label>
          </details>
        </template>
        <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
      </form>
      <template #footer>
        <button v-if="original" class="launcher-btn danger" :disabled="busy" @click="removeCurrent">移除</button>
        <button class="launcher-btn ghost ml-auto" :disabled="busy" @click="closeEditor">取消</button>
        <button class="launcher-btn primary" form="entry" :disabled="busy">{{ mode === 'scan' ? '添加并扫描' : '保存' }}</button>
      </template>
    </UiDialog>
    <UiDialog v-if="confirm" :title="confirm" size="sm" @close="confirm = ''">
      <p class="text-ui">仅移除启动记录，保留磁盘上的原文件。</p>
      <p v-if="failure" role="alert" class="text-danger">{{ failure }}</p>
      <template #footer>
        <button class="launcher-btn ghost ml-auto" @click="confirm = ''">取消</button>
        <button class="launcher-btn danger" :disabled="busy" @click="run(remove)">确认移除</button>
      </template>
    </UiDialog>
    <UiDialog v-if="rootsOpen" title="管理扫描目录" subtitle="移除目录会一并移除从此处扫描到的启动项，保留原文件。" @close="rootsOpen = false">
      <div v-for="root in config.roots" :key="root" class="flex items-center gap-2 py-2 text-ui">
        <span class="flex-1 break-all">{{ root }}</span>
        <button class="launcher-btn danger" :disabled="busy" @click="run(() => removeRoot(root))">移除目录</button>
      </div>
      <p v-if="!config.roots.length" class="text-ui text-muted">尚未添加扫描目录</p>
      <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
    </UiDialog>
  </AppShell>
</template>
