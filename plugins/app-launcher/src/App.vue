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
import {
  cleanPath,
  defaultConfig,
  draft,
  isDriveRoot,
  isWindowsExe,
  key,
  normalizeConfig,
  parseArguments,
  previewRemoveRoot,
  removeItems,
  removeRootConfig,
  upsert,
} from './local'
import type { Config, Detail, Item } from './local'

interface ScanResult {
  config: Config
  report: { limited: boolean; unavailable: string[]; skipped: number }
  added: number
}

interface LaunchResult {
  ok?: boolean
  cancelled?: boolean
  message?: string
}

const STORE = 'local-launch-v1'
const toast = useToast()
const config = ref(defaultConfig())
const ready = ref(false)
const busy = ref(false)
const isWindows = ref(false)
const failure = ref('')
const filter = ref('')
const selected = ref(new Set<string>())
const details = reactive(new Map<string, Detail>())
const list = ref<HTMLElement | null>(null)
const editing = ref<Item>()
const original = ref<Item>()
const editorKind = ref<'file' | 'folder'>('file')
const aliases = ref('')
const args = ref('')
const pendingRemove = ref<{ paths: Set<string>; title: string } | null>(null)
const pendingRemoveRoot = ref<string | null>(null)
const rootsOpen = ref(false)
const manualRootPath = ref('')
const showManualRoot = ref(false)
const notice = ref('')
const dragging = ref(false)
const dragCount = ref(0)

const visible = computed(() => {
  const q = filter.value.trim().toLowerCase()
  return config.value.items.filter(item => [item.name, item.path, ...item.aliases].some(s => s.toLowerCase().includes(q)))
})
const { startIndex, endIndex, offsetY, totalHeight, scrollToIndex } = useVirtualList(list, {
  count: computed(() => visible.value.length), rowHeight: 60,
})
const rows = computed(() => visible.value.slice(startIndex.value, endIndex.value))
const exe = computed(() => isWindowsExe(editing.value?.path ?? '', isWindows.value))
const rootRemovalPreview = computed(() =>
  pendingRemoveRoot.value ? previewRemoveRoot(config.value, pendingRemoveRoot.value) : null,
)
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
  return exec.run({ command: 'local-manage', args: { op, ...data }, timeoutMs: op === 'launch' ? 60000 : 30000 }) as Promise<T>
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
  if (!missing.length) return
  try { await inspect(missing) } catch { toast.err('无法检查路径，请确认脚本权限已开启') }
})

async function save(next: Config) {
  if (JSON.stringify(next).length > 220000) throw new Error('配置过大，请减少启动项或缩短路径')
  await storage.set(STORE, next)
  config.value = next
}

function applyScanNotice(report: ScanResult['report']) {
  if (report.limited) notice.value = '已达到扫描上限，请选择更小的目录'
  else if (report.unavailable.length || report.skipped) notice.value = '部分目录不可用，请检查路径与访问权限'
  else notice.value = ''
}

async function refreshAll() {
  details.clear()
  notice.value = ''
  if (config.value.roots.length) {
    const result = await manage<ScanResult>('scan')
    await save(normalizeConfig(result.config))
    applyScanNotice(result.report)
    if (result.added > 0) toast.ok(`已刷新，新增 ${result.added} 项`)
    else toast.ok('已刷新')
  }
  config.value = { ...config.value }
  scrollToIndex(0, 'start')
}

function readInitialEditPath(): string {
  try {
    const raw = new URLSearchParams(location.search).get('args')
    if (!raw) return ''
    const parsed = JSON.parse(raw) as { editPath?: unknown }
    return typeof parsed?.editPath === 'string' ? parsed.editPath : ''
  } catch {
    return ''
  }
}

async function load() {
  if (!host.isLauncher()) throw new Error('请在 Chassis 中打开本地启动')
  const info = await host.info().catch(() => null)
  isWindows.value = info?.platform === 'win32'
  config.value = normalizeConfig(await storage.get<Config>(STORE))
  ready.value = true
  const editPath = readInitialEditPath()
  if (editPath) {
    const index = config.value.items.findIndex(item => key(item.path) === key(editPath))
    const target = config.value.items[index]
    if (target) {
      scrollToIndex(index, 'center')
      openEditor(target.kind ?? (details.get(target.path)?.directory ? 'folder' : 'file'), target)
    }
  }
}

function openEditor(kind: 'file' | 'folder', item?: Item, presetPath = '') {
  editorKind.value = kind
  original.value = item
  editing.value = item
    ? { ...item, aliases: [...item.aliases], arguments: [...item.arguments] }
    : draft(presetPath, kind)
  aliases.value = item?.aliases.join('，') ?? ''
  args.value = (item?.arguments ?? []).join('\n')
  failure.value = ''
}

async function addWithPicker(kind: 'file' | 'folder') {
  try {
    const picked = await dialog.pickFile({
      title: kind === 'folder' ? '选择文件夹' : '选择程序或文件',
      mode: kind,
    })
    if (!picked) return
    openEditor(kind, undefined, picked)
  } catch {
    // 无壳环境（如浏览器开发态）平滑退回手填路径。
    openEditor(kind)
    failure.value = '当前环境不支持系统选择框，请直接粘贴完整路径'
  }
}

async function browseInEditor(kind: 'file' | 'folder') {
  const item = editing.value
  if (!item) return
  const picked = await dialog.pickFile({
    title: kind === 'folder' ? '选择文件夹' : '选择程序或文件',
    mode: kind,
  })
  if (!picked) return
  const cleaned = cleanPath(picked)
  if (!item.name || item.name === draft(item.path).name) item.name = draft(cleaned).name
  item.path = cleaned
  item.kind = kind
  editorKind.value = kind
}

async function submitEditor() {
  const item = editing.value
  if (!item) return
  const path = cleanPath(item.path)
  if (!path) throw new Error('请填写绝对路径')
  const isExe = isWindowsExe(path, isWindows.value)
  const cwd = isExe ? cleanPath(item.workingDirectory) : ''
  const [info, work] = await inspect(cwd ? [path, cwd] : [path])
  if (!info?.valid) throw new Error('路径不存在，请检查后重试')
  if (cwd && (!work?.valid || !work.directory)) throw new Error('工作目录不可用')
  const resolvedKind: 'file' | 'folder' = info.directory && !/\.app$/i.test(path) ? 'folder' : 'file'
  const next = upsert(config.value, {
    ...item,
    path,
    kind: resolvedKind,
    name: item.name.trim() || draft(path).name,
    aliases: [...new Set(aliases.value.split(/[,，\n]/).map(v => v.trim()).filter(Boolean))],
    arguments: isExe ? parseArguments(args.value) : [],
    workingDirectory: cwd,
  }, original.value)
  await save(next)
  editing.value = undefined
  selected.value.clear()
  filter.value = ''
  scrollToIndex(0, 'start')
  toast.ok('已保存。程序可在主搜索中找到，文件与文件夹可在此打开')
}

async function addScanRoot(rawPath: string) {
  const path = cleanPath(rawPath)
  if (!path) throw new Error('请填写绝对路径')
  const [info] = await inspect([path])
  if (!info?.valid || !info.directory) throw new Error('请选择有效的文件夹')
  if (isDriveRoot(path)) throw new Error('请选择具体目录，避免扫描整个磁盘')
  if (config.value.roots.some(root => key(root) === key(path))) throw new Error('此目录已添加')
  // 先试扫再落盘，避免超限目录写入 roots 后导致后续无法打开。
  const result = await manage<ScanResult>('scan', { root: path })
  if (result.report.unavailable.some(root => key(root) === key(path))) {
    throw new Error('该目录不可访问，请检查路径与权限')
  }
  await save(normalizeConfig(result.config))
  applyScanNotice(result.report)
  manualRootPath.value = ''
  showManualRoot.value = false
  scrollToIndex(0, 'start')
  toast.ok(result.added > 0 ? `已扫描目录，新增 ${result.added} 项` : '已添加扫描目录，暂未发现新程序')
}

async function pickScanRoot() {
  try {
    const picked = await dialog.pickFile({ title: '选择要扫描的目录', mode: 'folder' })
    if (!picked) return
    await addScanRoot(picked)
  } catch (err) {
    if (err instanceof Error && !/dialog|选择框|未连接/i.test(err.message)) throw err
    showManualRoot.value = true
    failure.value = '当前环境不支持系统选择框，请手动输入目录路径'
  }
}

async function confirmRemoveRoot() {
  const root = pendingRemoveRoot.value
  if (!root) return
  await save(removeRootConfig(config.value, root))
  pendingRemoveRoot.value = null
  selected.value.clear()
  toast.ok('已移除扫描目录')
}

async function clearIgnoredAndRescan() {
  await save({ ...config.value, ignored: [] })
  const result = await manage<ScanResult>('scan')
  await save(normalizeConfig(result.config))
  applyScanNotice(result.report)
  toast.ok(result.added > 0 ? `已恢复并新增 ${result.added} 项` : '已清空忽略名单')
}

async function open(item: Item) {
  if (details.get(item.path)?.exe) {
    const res = await manage<LaunchResult>('launch', { path: item.path })
    if (res?.ok === false && res.message) toast.err(res.message)
  } else {
    await shell.openPath(item.path)
  }
}

function askRemoveBulk() {
  pendingRemove.value = {
    paths: new Set(selected.value),
    title: `移除所选 ${selected.value.size} 项？`,
  }
}

function askRemoveCurrent() {
  if (!original.value) return
  pendingRemove.value = {
    paths: new Set([original.value.path]),
    title: `移除「${original.value.name}」？`,
  }
  closeEditor()
}

async function confirmRemove() {
  if (!pendingRemove.value) return
  const targets = pendingRemove.value.paths
  await save(removeItems(config.value, targets))
  const nextSelected = new Set(selected.value)
  for (const path of targets) nextSelected.delete(path)
  selected.value = nextSelected
  pendingRemove.value = null
  scrollToIndex(0, 'start')
}

function closeEditor() {
  if (busy.value) return
  editing.value = undefined
  failure.value = ''
}

function onHostMessage(event: MessageEvent) {
  if (event.source !== window.parent || event.data?.__launcher !== 1) return
  const name = event.data.event
  if (name === 'dialog/drag-enter') {
    if (!ready.value || editing.value || pendingRemove.value || pendingRemoveRoot.value || rootsOpen.value) return
    dragCount.value = Number(event.data.payload?.count) || 0
    dragging.value = true
    return
  }
  if (name === 'dialog/drag-leave') {
    dragging.value = false
    dragCount.value = 0
    return
  }
  if (name !== 'dialog/drop') return
  dragging.value = false
  dragCount.value = 0
  const paths: string[] = event.data.payload?.paths
  if (!ready.value || busy.value || editing.value || pendingRemove.value || pendingRemoveRoot.value || rootsOpen.value || !Array.isArray(paths)) return
  void run(async () => {
    if (paths.length > 100) throw new Error('每次最多拖入 100 项')
    const cleanedPaths = paths.map(cleanPath).filter(Boolean)
    let next = config.value
    const seen = new Set(next.items.map(item => key(item.path)))
    const before = next.items.length
    for (const info of await inspect(cleanedPaths)) {
      if (!info.valid || seen.has(key(info.path))) continue
      const kind: 'file' | 'folder' = info.directory && !/\.app$/i.test(info.path) ? 'folder' : 'file'
      next = upsert(next, draft(info.path, kind))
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
  window.addEventListener('message', onHostMessage)
  void run(load)
})
onUnmounted(() => window.removeEventListener('message', onHostMessage))
</script>

<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="app-window" :size="18" />
      <h1 class="text-body font-semibold">本地启动</h1>
      <span class="ml-auto text-caption text-muted">{{ config.enabled ? '参与搜索' : '已暂停参与搜索' }}</span>
      <button class="switch" :class="{ active: config.enabled }" role="switch" :aria-checked="config.enabled"
        aria-label="自定义启动项参与搜索" :disabled="!ready || busy"
        @click="run(() => save({ ...config, enabled: !config.enabled }))"><span /></button>
    </PageHeader>
    <section class="relative flex min-h-0 flex-1 flex-col gap-3 p-4 text-ui">
      <div class="flex flex-wrap items-center gap-2">
        <h2 class="mr-auto font-medium">自定义启动项 <span class="ml-1 tabular-nums text-muted">{{ config.items.length }}</span></h2>
        <button class="launcher-btn primary" :disabled="busy || !ready" @click="run(() => addWithPicker('file'))">
          <UiIcon name="plus" :size="15" />添加程序或文件
        </button>
        <button class="launcher-btn" :disabled="busy || !ready" @click="run(() => addWithPicker('folder'))">
          <UiIcon name="folder" :size="15" />添加文件夹
        </button>
        <button class="launcher-btn ghost" :disabled="busy || !ready" @click="openEditor('file')">
          手动输入
        </button>
      </div>
      <div v-if="ready" class="flex items-center gap-2">
        <input v-model="filter" type="search" class="launcher-input min-w-0 flex-1" placeholder="筛选名称、别名或路径" aria-label="筛选启动项" />
        <button v-if="selected.size" class="launcher-btn danger" :disabled="busy" @click="askRemoveBulk">移除 ({{ selected.size }})</button>
        <button class="launcher-btn ghost" :disabled="busy" @click="rootsOpen = true; failure = ''">
          <UiIcon name="search" :size="14" />扫描目录{{ config.roots.length ? ` (${config.roots.length})` : '' }}
        </button>
        <button class="launcher-btn ghost" :disabled="busy" title="重新扫描目录并检查路径状态" aria-label="刷新" @click="run(refreshAll)">
          <UiIcon name="refresh" :size="16" />
        </button>
      </div>
      <p v-if="(!editing && !rootsOpen && !pendingRemove && !pendingRemoveRoot && failure) || notice" role="alert" class="text-danger">{{ failure || notice }}</p>
      <div ref="list" class="launcher-scroll min-h-0 flex-1 rounded-lg border border-line bg-panel">
        <div :style="{ height: totalHeight + 'px' }">
          <div :style="{ transform: 'translateY(' + offsetY + 'px)' }">
            <div v-for="item in rows" :key="item.path"
              class="entry flex items-center gap-3 border-b border-line px-3 hover:bg-hover"
              @dblclick="details.get(item.path)?.valid && item.enabled && run(() => open(item))">
              <input v-model="selected" type="checkbox" :value="item.path" :aria-label="'选择 ' + item.name" />
              <div class="grid size-8 shrink-0 place-items-center" :class="{ 'opacity-50': !item.enabled }">
                <img v-if="details.get(item.path)?.icon" :src="details.get(item.path)?.icon" class="size-7" alt="" />
                <UiIcon v-else :name="(item.kind === 'folder' || details.get(item.path)?.directory) ? 'folder' : 'app-window'" :size="23" class="text-muted" />
              </div>
              <div class="min-w-0 flex-1 text-left" :title="item.path">
                <span class="block truncate font-medium" :class="{ 'text-muted': !item.enabled }">{{ item.name }}
                  <span v-if="item.aliases.length" class="ml-2 text-caption font-normal text-muted">{{ item.aliases.join(' · ') }}</span>
                </span>
                <span class="mt-1 block truncate text-caption text-muted">{{ item.path }}</span>
              </div>
              <span v-if="details.get(item.path)?.valid === false" class="text-caption text-danger">路径失效</span>
              <span v-else-if="item.source && !item.customized" class="text-caption text-muted" :title="item.source">扫描</span>
              <button class="launcher-btn ghost" :disabled="busy || !details.get(item.path)?.valid || !item.enabled"
                :aria-label="'打开 ' + item.name" title="打开" @click="run(() => open(item))"><UiIcon name="external-link" :size="15" /></button>
              <button class="launcher-btn ghost" :class="{ danger: details.get(item.path)?.valid === false }" :disabled="busy"
                @click="openEditor(item.kind ?? (details.get(item.path)?.directory ? 'folder' : 'file'), item)">
                {{ details.get(item.path)?.valid === false ? '修复' : '编辑' }}
              </button>
              <button role="switch" class="switch" :class="{ active: item.enabled }" :aria-checked="item.enabled"
                :aria-label="'启用 ' + item.name" :disabled="busy"
                @click="run(() => save(upsert(config, { ...item, enabled: !item.enabled }, item)))"><span /></button>
            </div>
          </div>
        </div>
        <div v-if="!visible.length" class="grid h-full place-items-center">
          <EmptyState icon="folder" :title="busy ? '正在处理…' : !ready ? '无法读取本地启动配置' : filter ? '没有匹配的启动项' : '添加一个免安装程序'"
            :hint="ready && !filter ? '将解压后的程序拖到这里，或点击上方按钮直接选择文件与文件夹。' : undefined">
            <template #actions>
              <button v-if="!busy" class="launcher-btn" @click="!ready ? run(load) : filter ? filter = '' : run(() => addWithPicker('file'))">
                {{ !ready ? '重试' : filter ? '清除筛选' : '添加程序或文件' }}
              </button>
            </template>
          </EmptyState>
        </div>
      </div>

      <div v-if="dragging" class="drop-overlay pointer-events-none absolute inset-4 z-30 flex flex-col items-center justify-center gap-2 rounded-lg border-2 border-dashed">
        <UiIcon name="folder" :size="28" />
        <p class="text-body font-medium">松开即可添加到本地启动{{ dragCount > 1 ? `（${dragCount} 项）` : '' }}</p>
        <p class="text-caption text-muted">支持程序、快捷方式、文件与文件夹，不会自动运行</p>
      </div>
    </section>
    <PageFooter>
      <span>{{ busy ? '处理中…' : '拖入程序、文件或文件夹即可添加，双击列表项可直接打开' }}</span>
      <span class="ml-auto">移除启动项不会删除源文件</span>
    </PageFooter>

    <UiDialog v-if="editing" :title="original ? (details.get(original.path)?.valid === false ? '修复启动项' : '编辑启动项') : editorKind === 'folder' ? '添加文件夹' : '添加程序或文件'"
      subtitle="主搜索只匹配程序。文件与文件夹仍可从本页打开。"
      @close="closeEditor">
      <form id="entry" class="grid gap-3 text-ui" @submit.prevent="run(submitEditor)">
        <label>本地路径
          <span class="mt-1 flex gap-2">
            <input v-model="editing.path" required class="launcher-input min-w-0 flex-1" placeholder="粘贴完整路径，或点击右侧选择" />
            <button type="button" class="launcher-btn" :disabled="busy" @click="run(() => browseInEditor('file'))">选文件…</button>
            <button type="button" class="launcher-btn" :disabled="busy" @click="run(() => browseInEditor('folder'))">选文件夹…</button>
          </span>
        </label>
        <label>显示名称<input v-model="editing.name" class="launcher-input mt-1" maxlength="80" placeholder="默认使用文件名" /></label>
        <label>搜索别名<input v-model="aliases" class="launcher-input mt-1" maxlength="256" placeholder="多个别名用逗号隔开" /></label>
        <details v-if="exe">
          <summary class="cursor-pointer text-muted">启动参数与工作目录</summary>
          <label class="mt-3 block">启动参数<textarea v-model="args" rows="2" maxlength="2000" class="launcher-input mt-1" placeholder="每行一个参数，不要填写密钥或口令" /></label>
          <label class="mt-3 block">工作目录<input v-model="editing.workingDirectory" class="launcher-input mt-1" placeholder="默认使用程序所在目录" /></label>
        </details>
        <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
      </form>
      <template #footer>
        <button v-if="original" class="launcher-btn danger" :disabled="busy" @click="askRemoveCurrent">移除</button>
        <button class="launcher-btn ghost ml-auto" :disabled="busy" @click="closeEditor">取消</button>
        <button class="launcher-btn primary" form="entry" :disabled="busy">保存</button>
      </template>
    </UiDialog>

    <UiDialog v-if="pendingRemove" :title="pendingRemove.title" size="sm" @close="pendingRemove = null">
      <p class="text-ui">仅移除启动记录，保留磁盘上的原文件。</p>
      <p v-if="failure" role="alert" class="text-danger">{{ failure }}</p>
      <template #footer>
        <button class="launcher-btn ghost ml-auto" @click="pendingRemove = null">取消</button>
        <button class="launcher-btn danger" :disabled="busy" @click="run(confirmRemove)">确认移除</button>
      </template>
    </UiDialog>

    <UiDialog v-if="rootsOpen" title="扫描目录" subtitle="自动递归发现所选目录及其下三层子目录中的程序（最多 500 项）。" @close="rootsOpen = false">
      <div class="grid gap-3 text-ui">
        <div class="flex items-center gap-2">
          <button class="launcher-btn primary" :disabled="busy" @click="run(pickScanRoot)">
            <UiIcon name="plus" :size="15" />添加扫描目录
          </button>
          <button class="launcher-btn ghost" :disabled="busy" @click="showManualRoot = !showManualRoot">
            {{ showManualRoot ? '收起手填' : '手动输入路径' }}
          </button>
        </div>
        <form v-if="showManualRoot" class="flex gap-2" @submit.prevent="run(() => addScanRoot(manualRootPath))">
          <input v-model="manualRootPath" required class="launcher-input min-w-0 flex-1" placeholder="粘贴目录绝对路径" />
          <button class="launcher-btn primary" :disabled="busy">添加并扫描</button>
        </form>
        <div v-if="config.roots.length" class="divide-y divide-line rounded-lg border border-line">
          <div v-for="root in config.roots" :key="root" class="flex items-center gap-2 px-3 py-2">
            <span class="min-w-0 flex-1 break-all">{{ root }}</span>
            <button class="launcher-btn danger" :disabled="busy" @click="pendingRemoveRoot = root">移除</button>
          </div>
        </div>
        <p v-else class="text-muted">尚未添加扫描目录。适合用来批量收录便携软件目录。</p>
        <div v-if="config.ignored.length" class="flex items-center justify-between gap-2 rounded-lg border border-line px-3 py-2">
          <span class="text-caption text-muted">已忽略 {{ config.ignored.length }} 个曾移除的扫描项</span>
          <button class="launcher-btn ghost" :disabled="busy" @click="run(clearIgnoredAndRescan)">清空忽略并重扫</button>
        </div>
        <p v-if="failure" class="text-danger" role="alert">{{ failure }}</p>
      </div>
    </UiDialog>

    <UiDialog v-if="pendingRemoveRoot && rootRemovalPreview" title="移除扫描目录？" size="sm" @close="pendingRemoveRoot = null">
      <p class="text-ui break-all text-muted">{{ pendingRemoveRoot }}</p>
      <p class="mt-2 text-ui">
        将移除从此目录扫描的 {{ rootRemovalPreview.removed }} 项{{ rootRemovalPreview.kept ? `，另有 ${rootRemovalPreview.kept} 项已手动编辑，将保留为手工项` : '' }}。不会删除磁盘上的原文件。
      </p>
      <p v-if="failure" role="alert" class="text-danger">{{ failure }}</p>
      <template #footer>
        <button class="launcher-btn ghost ml-auto" @click="pendingRemoveRoot = null">取消</button>
        <button class="launcher-btn danger" :disabled="busy" @click="run(confirmRemoveRoot)">确认移除</button>
      </template>
    </UiDialog>
  </AppShell>
</template>
