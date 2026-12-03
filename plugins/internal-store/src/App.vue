<script setup lang="ts">
/**
 * 更新页（internal-store）：**插件**（plugins-latest）与**内核**（kernel-latest）两条独立通道。
 *
 * 分工（两条通道同构）：
 *   - 拉索引 / 下载 / 校验 → 逻辑层命令 `update`（子进程，网络在插件侧）
 *   - 安装 → **本页发起**：插件走 `installZip`、内核走 `applyKernelUpdate`
 *     （安装会杀掉命令进程、内核更新还会重启内核，view 跑在宿主 webview 不受影响）
 *   - 覆盖规则 / 原子替换 / 回滚 → 内核（插件只给本地路径）
 */
import { computed, onMounted, ref } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import ChangelogNotes from '@launcher/ui/ChangelogNotes.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { exec, host, hostUi, settings } from '@launcher/api'

interface PluginInfo {
  id: string
  title: string
  version: string
  builtin?: boolean
  essential?: boolean
  dir?: string
}

/** 逻辑层返回的**全量**状态（已装 ∩ 索引）：`hasUpdate` 标记有没有新版，界面默认列出所有当前版本 */
interface PluginState {
  id: string
  title: string
  current: string
  latest: string
  notes?: string | null
  hasUpdate: boolean
  minKernelOk: boolean
}

interface OverriddenItem {
  id: string
  title: string
  version: string
}

/** 列表行 = 逻辑层状态 + 本页补充的「装过新版本」（可回到 App 自带的那份） */
interface PluginRow extends PluginState {
  overridden: boolean
}

/** 内核更新（kernel-latest 通道；`hotOk=false` ⇒ 客户端机制版本不够，不给「更新」） */
interface KernelUpdateItem {
  current: string
  latest: string
  notes?: string | null
  hotVersion?: string | null
  minHotVersion?: string | null
  hotOk: boolean
}

/** 应用（壳）自身信息：壳是唯一知道自己版本与安装位置的角色 */
interface ShellInfo {
  available: boolean
  version?: string
  hotVersion?: string
  platform?: string | null
  arch?: string | null
  bundlePath?: string | null
  /** 打包态 + 安装位置可写才为 true（开发态 / 只读位置 ⇒ 不给「更新应用」） */
  canSelfUpdate?: boolean
}

/** 应用（壳）更新（app-latest 通道；更新会重启整个应用） */
interface AppUpdateItem {
  current: string
  latest: string
  notes?: string | null
  shellHotVersion?: string | null
  minShellHotVersion?: string | null
  hotOk: boolean
}

type Stage = 'idle' | 'checking' | 'error' | 'ready'

const inHost = host.isLauncher()
const stage = ref<Stage>('idle')
const error = ref('')
const notice = ref('')
const busy = ref('')
const plugins = ref<PluginState[]>([])
const overridden = ref<OverriddenItem[]>([])
const checkedAt = ref(0)
const kernelVersion = ref('')
const hotVersion = ref('')
const kernelUpdate = ref<KernelUpdateItem | null>(null)
const shellInfo = ref<ShellInfo | null>(null)
const appUpdate = ref<AppUpdateItem | null>(null)
/** 内核 / 应用通道的检查结果：`null` = 还没查完（「检查中」），false = 没查到（网络不通）—— 两者都不该显示成「已是最新」 */
const kernelChecked = ref<boolean | null>(null)
const appChecked = ref<boolean | null>(null)

const updatable = computed(() => plugins.value.filter((item) => item.hasUpdate && item.minKernelOk))

/** 列表行：逻辑层给的全量状态 + 本页的覆盖版标记（overridden 本就在全量里，索引查不到的补一行保住还原入口） */
const pluginRows = computed<PluginRow[]>(() => {
  const overriddenIds = new Set(overridden.value.map((item) => item.id))
  const rows: PluginRow[] = plugins.value.map((item) => ({ ...item, overridden: overriddenIds.has(item.id) }))
  for (const item of overridden.value) {
    if (rows.some((row) => row.id === item.id)) continue
    rows.push({
      id: item.id,
      title: item.title,
      current: item.version,
      latest: item.version,
      notes: null,
      hasUpdate: false,
      minKernelOk: true,
      overridden: true,
    })
  }
  return rows
})

/** 顶部「N 项可更新」：应用与内核也计入（「全部更新」不含应用 —— 它会重启整个应用） */
const updateCount = computed(
  () => updatable.value.length + (kernelUpdate.value?.hotOk ? 1 : 0) + (appUpdate.value?.hotOk ? 1 : 0),
)

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}

/** 已装插件里「参与更新」的那部分：出厂（builtin）且非 essential。第三方插件不参与。 */
async function collectInstalled(): Promise<Array<{ id: string; version: string }>> {
  const plugins = (await settings.plugins()) as PluginInfo[]
  const installed: Array<{ id: string; version: string }> = []
  const covered: OverriddenItem[] = []
  for (const plugin of plugins) {
    if (plugin.builtin && !plugin.essential) {
      installed.push({ id: plugin.id, version: plugin.version })
    }
    // 出厂插件的目录落在 extensions 下 = 装过新版本（可以给「恢复出厂版本」）
    const dir = (plugin.dir ?? '').replace(/\\/g, '/')
    if (plugin.builtin && dir.includes('/extensions/')) {
      covered.push({ id: plugin.id, title: plugin.title, version: plugin.version })
    }
  }
  overridden.value = covered
  return installed
}

async function check(): Promise<void> {
  if (!inHost) return
  stage.value = 'checking'
  error.value = ''
  notice.value = ''
  kernelChecked.value = null
  appChecked.value = null
  try {
    const info = await host.info()
    kernelVersion.value = info.version
    hotVersion.value = info.hotVersion ?? ''
    const installed = await collectInstalled()
    const result = (await exec.run({
      command: 'update',
      args: { mode: 'check', installed, kernel: info.version },
      timeoutMs: 20000,
    })) as { ok?: boolean; error?: string; plugins?: PluginState[]; checkedAt?: number }
    if (!result?.ok) {
      error.value = result?.error ?? '无法检查更新'
      stage.value = 'error'
      return
    }
    plugins.value = result.plugins ?? []
    checkedAt.value = result.checkedAt ?? Date.now()
    stage.value = 'ready'
    await checkKernel()
    await checkApp()
  } catch (err) {
    error.value = messageOf(err)
    stage.value = 'error'
  }
}

/** 内核通道（kernel-latest）：失败不覆盖插件那侧的错误（两个通道网络条件相同，插件侧已会提示） */
async function checkKernel(): Promise<void> {
  if (!kernelVersion.value) return
  try {
    const result = (await exec.run({
      command: 'update',
      args: { mode: 'check-kernel', current: kernelVersion.value, hotVersion: hotVersion.value },
      timeoutMs: 20000,
    })) as { ok?: boolean; update?: KernelUpdateItem | null }
    kernelChecked.value = !!result?.ok
    kernelUpdate.value = result?.ok ? (result.update ?? null) : null
  } catch {
    kernelChecked.value = false
    kernelUpdate.value = null
  }
}

/**
 * 应用（壳）通道：先问壳自己的版本 / 安装位置（`pluginAction('shellInfo')`），再拉 app-latest 索引。
 *
 * 壳不在可自更新状态（开发态 / 只读安装位置）⇒ 不查也不显示「更新」：
 * 查出来的更新也装不上（替换 `.app` 只能由壳在打包态做）。
 */
async function checkApp(): Promise<void> {
  try {
    const info = (await settings.pluginAction('shellInfo', {})) as ShellInfo | null
    shellInfo.value = info?.available ? info : null
    if (!shellInfo.value?.canSelfUpdate || !shellInfo.value.version) {
      appUpdate.value = null
      return
    }
    const result = (await exec.run({
      command: 'update',
      args: {
        mode: 'check-app',
        current: shellInfo.value.version,
        shellHotVersion: shellInfo.value.hotVersion ?? '',
      },
      timeoutMs: 20000,
    })) as { ok?: boolean; update?: AppUpdateItem | null }
    appChecked.value = !!result?.ok
    appUpdate.value = result?.ok ? (result.update ?? null) : null
  } catch {
    // 壳信息拿不到（老壳 / 未连接）：这一块整体不显示，不影响插件与内核两条通道
    shellInfo.value = null
    appUpdate.value = null
    appChecked.value = false
  }
}

/** 应用更新：下载在逻辑层 → 解压 → **本页发起** `applyShellUpdate`（壳校验候选包后整体重启） */
async function updateApp(): Promise<void> {
  const item = appUpdate.value
  if (busy.value || !item || !item.hotOk || !shellInfo.value?.canSelfUpdate) return
  busy.value = 'app'
  error.value = ''
  try {
    notice.value = `正在下载应用 ${item.latest}…`
    const downloaded = (await exec.run({
      command: 'update',
      args: {
        mode: 'download-app',
        current: item.current,
        shellHotVersion: shellInfo.value.hotVersion ?? '',
      },
      timeoutMs: 180000,
    })) as { ok?: boolean; error?: string; appPath?: string; version?: string }
    if (!downloaded?.ok || !downloaded.appPath) {
      error.value = downloaded?.error ?? '下载失败'
      notice.value = ''
      return
    }
    const version = downloaded.version ?? item.latest
    notice.value = `正在应用 ${version}（应用会整体重启，稍等几秒）…`
    await settings.pluginAction('applyShellUpdate', { appPath: downloaded.appPath, version })
    notice.value = `应用已更新到 ${version}，正在重启…`
  } catch (err) {
    error.value = messageOf(err)
    notice.value = ''
  } finally {
    busy.value = ''
  }
}

/** 内核更新：下载在逻辑层 → 解压 → **本页发起** `applyKernelUpdate`（内核会优雅重启，本页自动重开） */
async function updateKernel(): Promise<void> {
  const item = kernelUpdate.value
  if (busy.value || !item || !item.hotOk) return
  busy.value = 'kernel'
  error.value = ''
  try {
    notice.value = `正在下载内核 ${item.latest}…`
    const downloaded = (await exec.run({
      command: 'update',
      args: { mode: 'download-kernel', current: item.current, hotVersion: hotVersion.value },
      timeoutMs: 120000,
    })) as { ok?: boolean; error?: string; path?: string; uiPath?: string; version?: string }
    if (!downloaded?.ok || !downloaded.path) {
      error.value = downloaded?.error ?? '下载失败'
      notice.value = ''
      return
    }
    const version = downloaded.version ?? item.latest
    notice.value = `正在应用内核 ${version}（优雅重启，本页会自动重开）…`
    await settings.pluginAction('applyKernelUpdate', {
      path: downloaded.path,
      uiPath: downloaded.uiPath,
      version,
    })
    notice.value = `内核已更新到 ${version}，正在重启…`
  } catch (err) {
    error.value = messageOf(err)
    notice.value = ''
  } finally {
    busy.value = ''
  }
}

async function updateOne(item: PluginState): Promise<void> {
  if (busy.value || !item.minKernelOk) return
  busy.value = item.id
  error.value = ''
  try {
    notice.value = `正在下载 ${item.title} ${item.latest}…`
    const downloaded = (await exec.run({
      command: 'update',
      args: { mode: 'download', id: item.id },
      timeoutMs: 90000,
    })) as { ok?: boolean; error?: string; path?: string }
    if (!downloaded?.ok || !downloaded.path) {
      error.value = downloaded?.error ?? '下载失败'
      notice.value = ''
      return
    }
    notice.value = `正在安装 ${item.title}…`
    await settings.pluginAction('installZip', { path: downloaded.path, overwrite: true })
    notice.value = `${item.title} 已更新到 ${item.latest}`
    await check()
  } catch (err) {
    error.value = messageOf(err)
    notice.value = ''
  } finally {
    busy.value = ''
  }
}

async function updateAll(): Promise<void> {
  for (const item of updatable.value) {
    await updateOne(item)
  }
  // 内核放最后：它会重启内核（页面重开），前面插件的进度与提示要先落定
  if (kernelUpdate.value?.hotOk) await updateKernel()
}

async function revert(item: { id: string; title: string }): Promise<void> {
  if (busy.value) return
  busy.value = revertKey(item.id)
  error.value = ''
  try {
    await settings.pluginAction('revertToBuiltin', { id: item.id })
    notice.value = `${item.title} 已恢复出厂版本`
    await check()
  } catch (err) {
    error.value = messageOf(err)
  } finally {
    busy.value = ''
  }
}

/** 恢复出厂版本的忙碌标记：与「更新」的 `busy = id` 区分开（同一行两个按钮，别让另一个也显示「更新中…」） */
function revertKey(id: string): string {
  return `revert:${id}`
}

function formatTime(value: number): string {
  return new Date(value).toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' })
}

onMounted(async () => {
  await hostUi.setFooter([
    { type: 'button', id: 'check', label: '检查更新', icon: 'refresh', onClick: () => void check() },
    { type: 'button', id: 'update-all', label: '全部更新', icon: 'download', onClick: () => void updateAll() },
  ])
  await check()
})
</script>

<template>
  <AppShell>
    <div class="flex h-full flex-col">
    <PageHeader>
      <div class="flex items-center gap-2">
        <UiIcon name="refresh" :size="15" class="text-muted" />
        <h1 class="text-body font-semibold">更新</h1>
        <span v-if="updateCount" class="launcher-chip text-caption text-accentink">{{ updateCount }} 项可更新</span>
      </div>
      <div class="ml-auto text-caption text-muted tabular-nums">
        <span v-if="shellInfo">应用 v{{ shellInfo.version }}</span>
        <span v-if="shellInfo && kernelVersion" class="mx-1">·</span>
        <span v-if="kernelVersion">内核 v{{ kernelVersion }}</span>
        <span v-if="shellInfo || kernelVersion" class="mx-1">·</span>
        {{ stage === 'checking' ? '检查中…' : checkedAt ? `检查于 ${formatTime(checkedAt)}` : '' }}
      </div>
    </PageHeader>

      <div class="flex-1 overflow-y-auto px-4 py-3">
        <p v-if="!inHost" class="text-ui text-muted">请在启动台中打开此页。</p>

        <template v-else>
          <!-- 刷新时保留上一轮内容：只有「首次检查、还没有任何内容」才整页替换 -->
          <p v-if="stage === 'checking' && !pluginRows.length && !shellInfo && !kernelVersion" class="text-ui text-muted">正在检查更新…</p>

          <div v-else-if="stage === 'error' && !pluginRows.length && !shellInfo && !kernelVersion" class="space-y-3">
            <p class="text-ui text-danger">{{ error || '无法检查更新' }}</p>
            <button
              type="button"
              class="inline-flex h-7 items-center rounded-full border border-line px-3 text-ui font-medium hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
              @click="check"
            >
              重试
            </button>
          </div>

          <template v-else>
            <!-- 三块（应用 / 内核 / 插件）都常显当前版本；可更新只用「有新版本」标记，卡片边框保持中性 -->
            <section
              v-if="shellInfo"
              class="mb-3 rounded-lg border border-line bg-panel px-4 py-3"
            >
              <div class="flex items-center justify-between gap-3">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <UiIcon name="refresh" :size="14" class="text-muted" />
                    <span class="text-body font-semibold">应用</span>
                    <span v-if="appUpdate" class="launcher-chip shrink-0 text-caption text-accentink">有新版本</span>
                  </div>
                  <div class="mt-1 flex items-baseline gap-1 text-caption text-muted tabular-nums">
                    <span class="w-14">v{{ shellInfo.version }}</span>
                    <template v-if="appUpdate">
                      <span class="text-faint" aria-hidden="true">→</span>
                      <span>v{{ appUpdate.latest }}</span>
                    </template>
                  </div>
                </div>
                <button
                  v-if="appUpdate"
                  type="button"
                  class="h-7 shrink-0 rounded-full px-3 text-ui font-semibold disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                  :class="appUpdate.hotOk ? 'bg-accent text-accentfg' : 'border border-line text-muted'"
                  :disabled="!appUpdate.hotOk || !shellInfo.canSelfUpdate || !!busy"
                  @click="updateApp"
                >
                  {{ busy === 'app' ? '更新中…' : '更新应用' }}
                </button>
              </div>
              <ChangelogNotes v-if="appUpdate?.notes" :notes="appUpdate.notes" />
              <p v-if="!shellInfo.canSelfUpdate" class="mt-1 text-caption text-muted">
                开发态或安装位置不可写：自更新只在打包安装的应用里生效
              </p>
              <p v-else-if="appUpdate && !appUpdate.hotOk" class="mt-1 text-caption text-danger">
                当前壳的自更新机制版本过低（需要 {{ appUpdate.minShellHotVersion ?? '—' }}），请手动换包
              </p>
              <p v-else-if="appUpdate" class="mt-1 text-caption text-muted">
                更新会重启整个应用（含内核）；由你决定何时更新（托盘菜单与「关于」页也会提示）。
              </p>
              <p v-else-if="appChecked === null" class="mt-1 text-caption text-muted">检查中…</p>
              <p v-else-if="!appChecked" class="mt-1 text-caption text-muted">
                没查到最新版本（网络不通？可点「检查更新」重试）
              </p>
              <p v-else class="mt-1 text-caption text-muted">已是最新（发现新版本会在托盘与「关于」页提示）。</p>
            </section>

            <section
              v-if="kernelVersion"
              class="mb-3 rounded-lg border border-line bg-panel px-4 py-3"
            >
              <div class="flex items-center justify-between gap-3">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <UiIcon name="cpu" :size="14" class="text-muted" />
                    <span class="text-body font-semibold">内核</span>
                    <span v-if="kernelUpdate" class="launcher-chip shrink-0 text-caption text-accentink">有新版本</span>
                  </div>
                  <div class="mt-1 flex items-baseline gap-1 text-caption text-muted tabular-nums">
                    <span class="w-14">v{{ kernelVersion }}</span>
                    <template v-if="kernelUpdate">
                      <span class="text-faint" aria-hidden="true">→</span>
                      <span>v{{ kernelUpdate.latest }}</span>
                    </template>
                  </div>
                </div>
                <button
                  v-if="kernelUpdate"
                  type="button"
                  class="h-7 shrink-0 rounded-full px-3 text-ui font-semibold disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                  :class="kernelUpdate.hotOk ? 'bg-accent text-accentfg' : 'border border-line text-muted'"
                  :disabled="!kernelUpdate.hotOk || !!busy"
                  @click="updateKernel"
                >
                  {{ busy === 'kernel' ? '更新中…' : '更新内核' }}
                </button>
              </div>
              <ChangelogNotes v-if="kernelUpdate?.notes" :notes="kernelUpdate.notes" />
              <p v-if="kernelUpdate && !kernelUpdate.hotOk" class="mt-1 text-caption text-danger">
                当前热更新机制版本过低（需要 {{ kernelUpdate.minHotVersion ?? '—' }}），请先升级应用
              </p>
              <p v-else-if="kernelUpdate" class="mt-1 text-caption text-muted">
                替换内核与 UI 并优雅重启内核（不重启 App）；连续两次启动失败会自动回滚。
              </p>
              <p v-else-if="kernelChecked === null" class="mt-1 text-caption text-muted">检查中…</p>
              <p v-else-if="!kernelChecked" class="mt-1 text-caption text-muted">
                没查到最新版本（网络不通？可点「检查更新」重试）
              </p>
              <p v-else class="mt-1 text-caption text-muted">已是最新。</p>
            </section>

            <div v-if="pluginRows.length" class="mb-2 text-caption text-muted">
              插件 · 共 {{ pluginRows.length }} 个
            </div>
            <ul v-if="pluginRows.length" class="space-y-2">
              <li
                v-for="item in pluginRows"
                :key="item.id"
                class="rounded-lg border border-line bg-panel px-4 py-3"
              >
                <div class="flex items-center justify-between gap-3">
                  <div class="min-w-0">
                    <div class="flex items-center gap-2">
                      <span class="truncate text-body font-medium">{{ item.title }}</span>
                      <span v-if="item.hasUpdate" class="launcher-chip shrink-0 text-caption text-accentink">有新版本</span>
                    </div>
                    <div class="mt-1 flex items-baseline gap-1 text-caption text-muted tabular-nums">
                      <span class="w-14">v{{ item.current }}</span>
                      <template v-if="item.hasUpdate">
                        <span class="text-faint" aria-hidden="true">→</span>
                        <span>v{{ item.latest }}</span>
                      </template>
                    </div>
                  </div>
                  <div class="flex shrink-0 items-center gap-2">
                    <button
                      v-if="item.hasUpdate"
                      type="button"
                      class="h-7 rounded-full border border-line px-3 text-ui font-medium hover:bg-hover disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                      :disabled="!item.minKernelOk || !!busy"
                      @click="updateOne(item)"
                    >
                      {{ busy === item.id ? '更新中…' : '更新' }}
                    </button>
                    <button
                      v-if="item.overridden"
                      type="button"
                      class="h-7 rounded-full border border-line px-3 text-ui text-muted hover:bg-hover disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                      :disabled="!!busy"
                      @click="revert(item)"
                    >
                      {{ busy === revertKey(item.id) ? '处理中…' : '恢复出厂版本' }}
                    </button>
                  </div>
                </div>
                <ChangelogNotes v-if="item.hasUpdate && item.notes" :notes="item.notes" />
                <p v-if="item.hasUpdate && !item.minKernelOk" class="mt-1 text-caption text-danger">
                  当前底座版本过低，请先升级应用
                </p>
              </li>
            </ul>
            <div v-else class="flex items-center gap-3">
              <p class="text-ui text-muted">没有可展示的出厂插件。</p>
              <button
                type="button"
                class="inline-flex h-7 items-center rounded-full border border-line px-3 text-ui font-medium hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                @click="check"
              >
                重新检查
              </button>
            </div>
          </template>
        </template>
      </div>
    <footer
      v-if="error || notice"
      class="border-t border-line px-3 py-2 text-caption"
      :class="error ? 'text-danger' : 'text-muted'"
    >
      {{ error || notice }}
    </footer>
    </div>
  </AppShell>
</template>
