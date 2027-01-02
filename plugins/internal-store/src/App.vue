<script setup lang="ts">
/**
 * 更新中心（internal-store）：统一管理**应用（壳）**、**内核**与**出厂插件**三条独立更新通道。
 *
 * 交互原则：
 *   - 顶部状态英雄卡一眼给出三通道总览，并提供 12 小时后台自动检查开关；
 *   - 三条通道并行检查、互不阻断（单通道失败不影响其余通道查看与更新）；
 *   - 每次检查或更新完成后即时回写内核摘要（`syncUpdateSummary`），联动底栏轻胶囊、托盘与设置页徽标；
 *   - 应用更新会重启整个进程，执行前通过对话框二次确认；内核与插件支持热更新。
 */
import { computed, onMounted, onUnmounted, ref } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import ChangelogNotes from '@launcher/ui/ChangelogNotes.vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { brandMarkSvg, iconTone } from '@launcher/ui/icons'
import { exec, host, hostUi, settings } from '@launcher/api'

import { language, pluginName, setLanguage, t } from '@launcher/ui/locale'

let languageReceived = false

function onLanguage(event: MessageEvent): void {
  if (window.parent === window || event.source !== window.parent) return
  const data = event.data
  if (data?.__launcher !== 1 || data.event !== 'language/changed') return
  const next = data.payload?.language
  if (next !== 'zh-CN' && next !== 'en-US') return
  languageReceived = true
  setLanguage(next)
}

const brandLogoMarkup = brandMarkSvg(17)

interface PluginInfo {
  id: string
  title: string
  version: string
  icon?: string
  builtin?: boolean
  essential?: boolean
  dir?: string
}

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

interface PluginRow extends PluginState {
  overridden: boolean
  icon: string
}

interface KernelUpdateItem {
  current: string
  latest: string
  notes?: string | null
  hotVersion?: string | null
  minHotVersion?: string | null
  hotOk: boolean
}

interface ShellInfo {
  available: boolean
  updateFailure?: string | null
  version?: string
  hotVersion?: string
  platform?: string | null
  arch?: string | null
  bundlePath?: string | null
  canSelfUpdate?: boolean
}

interface AppUpdateItem {
  current: string
  latest: string
  asset: { sha256: string }
  notes?: string | null
  shellHotVersion?: string | null
  minShellHotVersion?: string | null
  hotOk: boolean
}

type ChannelState = 'idle' | 'checking' | 'ready' | 'error'

const inHost = host.isLauncher()
const checkingAll = ref(false)
const pluginsState = ref<ChannelState>('idle')
const kernelState = ref<ChannelState>('idle')
const appState = ref<ChannelState>('idle')

const pluginsError = ref('')
const kernelError = ref('')
const appError = ref('')
const actionError = ref('')
const notice = ref('')
const busy = ref('')

const plugins = ref<PluginState[]>([])
const pluginIcons = ref<Record<string, string>>({})
const overridden = ref<OverriddenItem[]>([])
const checkedAt = ref(0)
const kernelVersion = ref('')
const hotVersion = ref('')
const kernelUpdate = ref<KernelUpdateItem | null>(null)
const shellInfo = ref<ShellInfo | null>(null)
const lastUpdateFailure = ref('')
const appUpdate = ref<AppUpdateItem | null>(null)

const autoUpdateCheck = ref(true)
const savingAutoCheck = ref(false)
const confirmAppUpdateOpen = ref(false)
const showUpToDate = ref(true)
const pluginQuery = ref('')

const pluginRows = computed<PluginRow[]>(() => {
  const overriddenIds = new Set(overridden.value.map((item) => item.id))
  const icons = pluginIcons.value
  const rows: PluginRow[] = plugins.value.map((item) => ({
    ...item,
    overridden: overriddenIds.has(item.id),
    icon: icons[item.id] || 'puzzle',
  }))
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
      icon: icons[item.id] || 'puzzle',
    })
  }
  return rows
})

const filteredPluginRows = computed(() => {
  const q = pluginQuery.value.trim().toLowerCase()
  if (!q) return pluginRows.value
  return pluginRows.value.filter(
    (item) => item.title.toLowerCase().includes(q) || item.id.toLowerCase().includes(q) || pluginName(item.id, item.title).toLowerCase().includes(q),
  )
})

const updatablePlugins = computed(() => filteredPluginRows.value.filter((item) => item.hasUpdate))
const allUpdatablePlugins = computed(() => pluginRows.value.filter((item) => item.hasUpdate))
const readyUpdatablePlugins = computed(() => allUpdatablePlugins.value.filter((item) => item.minKernelOk))
const upToDatePlugins = computed(() => filteredPluginRows.value.filter((item) => !item.hasUpdate))

/** 可一键热更新的数量（插件 + 内核，不含会整包重启的应用） */
const hotUpdateCount = computed(
  () => readyUpdatablePlugins.value.length + (kernelUpdate.value?.hotOk ? 1 : 0),
)

/** 顶部总可更新项数（应用 + 内核 + 插件） */
const totalUpdateCount = computed(() => {
  const appCount = appUpdate.value && shellInfo.value?.canSelfUpdate ? 1 : 0
  const kernelCount = kernelUpdate.value ? 1 : 0
  return appCount + kernelCount + allUpdatablePlugins.value.length
})

const heroHeadline = computed(() => {
  if (isInitialChecking.value || checkingAll.value) return t('正在检查更新…', 'Checking for updates…')
  if (allChannelsFailed.value) return t('无法检查更新', 'Unable to check for updates')
  if (totalUpdateCount.value > 0) return t(`发现 ${totalUpdateCount.value} 项可用更新`, `Available updates (${totalUpdateCount.value})`)
  return t('所有组件已是最新', 'Everything is up to date')
})

const heroSubtitle = computed(() => {
  const parts: string[] = []
  if (totalUpdateCount.value > 0) {
    if (appUpdate.value) parts.push(t(`应用 v${appUpdate.value.latest}`, `App v${appUpdate.value.latest}`))
    if (kernelUpdate.value) parts.push(t(`内核 v${kernelUpdate.value.latest}`, `Kernel v${kernelUpdate.value.latest}`))
    if (allUpdatablePlugins.value.length > 0) parts.push(t(`${allUpdatablePlugins.value.length} 个插件`, `Plugins (${allUpdatablePlugins.value.length})`))
  } else {
    if (shellInfo.value?.version) parts.push(t(`应用 v${shellInfo.value.version}`, `App v${shellInfo.value.version}`))
    if (kernelVersion.value) parts.push(t(`内核 v${kernelVersion.value}`, `Kernel v${kernelVersion.value}`))
    if (pluginRows.value.length > 0) parts.push(t(`${pluginRows.value.length} 个出厂插件`, `Built-in plugins (${pluginRows.value.length})`))
  }
  if (checkedAt.value && !checkingAll.value) {
    parts.push(t(`检查于 ${formatTime(checkedAt.value)}`, `Checked at ${formatTime(checkedAt.value)}`))
  }
  return parts.join(' · ') || t('并行检查应用、内核与出厂插件三条独立通道', 'Checking the app, kernel and built-in plugins')
})

const isInitialChecking = computed(
  () =>
    checkingAll.value &&
    !pluginRows.value.length &&
    !shellInfo.value &&
    !kernelVersion.value,
)

const allChannelsFailed = computed(
  () =>
    !checkingAll.value &&
    pluginsState.value === 'error' &&
    !pluginRows.value.length &&
    !shellInfo.value &&
    !kernelVersion.value,
)

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err)
}

function revertKey(id: string): string {
  return `revert:${id}`
}

function formatTime(value: number): string {
  return new Date(value).toLocaleTimeString(language.value, { hour: '2-digit', minute: '2-digit' })
}

async function loadAutoCheckConfig(): Promise<void> {
  try {
    const cfg = (await settings.get()) as { autoUpdateCheck?: boolean; language?: string } | null
    if (!languageReceived) setLanguage(cfg?.language)
    if (cfg && typeof cfg.autoUpdateCheck === 'boolean') {
      autoUpdateCheck.value = cfg.autoUpdateCheck
    }
  } catch {
    /* ignore */
  }
}

async function toggleAutoCheck(event: Event): Promise<void> {
  const checked = (event.target as HTMLInputElement).checked
  autoUpdateCheck.value = checked
  savingAutoCheck.value = true
  try {
    await settings.patch({ autoUpdateCheck: checked })
    notice.value = checked ? t('已开启后台自动检查（每 12 小时）', 'Automatic checks enabled every 12 hours') : t('已关闭后台自动检查，可随时手动检查', 'Automatic checks disabled. You can still check manually.')
  } catch (err) {
    autoUpdateCheck.value = !checked
    actionError.value = messageOf(err)
  } finally {
    savingAutoCheck.value = false
  }
}

/** 把本页最新检查 / 更新结果回写内核缓存，即时同步底栏轻胶囊、托盘菜单与设置页徽标 */
async function syncKernelSummary(): Promise<void> {
  if (!inHost) return
  const payload: Record<string, unknown> = { checkedAt: checkedAt.value || Date.now() }
  if (appState.value === 'ready') {
    payload.app = appUpdate.value
      ? {
          current: appUpdate.value.current,
          latest: appUpdate.value.latest,
          sha256: appUpdate.value.asset.sha256,
          notes: appUpdate.value.notes ?? null,
          hotOk: appUpdate.value.hotOk,
        }
      : null
  }
  if (kernelState.value === 'ready') {
    payload.kernel = kernelUpdate.value
      ? {
          current: kernelUpdate.value.current,
          latest: kernelUpdate.value.latest,
          notes: kernelUpdate.value.notes ?? null,
          hotOk: kernelUpdate.value.hotOk,
        }
      : null
  }
  if (pluginsState.value === 'ready') {
    payload.plugins = allUpdatablePlugins.value.map((item) => ({
      id: item.id,
      title: item.title,
      current: item.current,
      latest: item.latest,
      minKernelOk: item.minKernelOk,
    }))
  }
  try {
    await settings.pluginAction('syncUpdateSummary', payload)
  } catch {
    /* 非关键路径，忽略同步错误 */
  }
}

async function collectInstalled(): Promise<Array<{ id: string; version: string }>> {
  const list = (await settings.plugins()) as PluginInfo[]
  const installed: Array<{ id: string; version: string }> = []
  const covered: OverriddenItem[] = []
  const icons: Record<string, string> = {}
  for (const plugin of list) {
    if (plugin.icon) icons[plugin.id] = plugin.icon
    if (plugin.builtin && !plugin.essential) {
      installed.push({ id: plugin.id, version: plugin.version })
    }
    const dir = (plugin.dir ?? '').replace(/\\/g, '/')
    if (plugin.builtin && dir.includes('/extensions/')) {
      covered.push({ id: plugin.id, title: plugin.title, version: plugin.version })
    }
  }
  pluginIcons.value = icons
  overridden.value = covered
  return installed
}

async function checkPlugins(syncAfter = false): Promise<void> {
  pluginsState.value = 'checking'
  pluginsError.value = ''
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
      pluginsError.value = result?.error ?? t('无法检查更新', 'Unable to check for updates')
      pluginsState.value = 'error'
      return
    }
    plugins.value = result.plugins ?? []
    pluginsState.value = 'ready'
    // 有可更新插件时默认先折叠「已是最新」，聚焦待处理项；全部最新时默认展开方便核对版本
    showUpToDate.value = allUpdatablePlugins.value.length === 0
    if (syncAfter) {
      checkedAt.value = Date.now()
      await syncKernelSummary()
    }
  } catch (err) {
    pluginsError.value = messageOf(err) || t('无法检查更新', 'Unable to check for updates')
    pluginsState.value = 'error'
  }
}

async function checkKernel(syncAfter = false): Promise<void> {
  kernelState.value = 'checking'
  kernelError.value = ''
  try {
    if (!kernelVersion.value) {
      const info = await host.info()
      kernelVersion.value = info.version
      hotVersion.value = info.hotVersion ?? ''
    }
    if (!kernelVersion.value) {
      kernelState.value = 'error'
      kernelError.value = t('未获取到内核版本', 'Kernel version unavailable')
      return
    }
    const result = (await exec.run({
      command: 'update',
      args: { mode: 'check-kernel', current: kernelVersion.value, hotVersion: hotVersion.value },
      timeoutMs: 20000,
    })) as { ok?: boolean; error?: string; update?: KernelUpdateItem | null }
    if (!result?.ok) {
      kernelUpdate.value = null
      kernelError.value = result?.error ?? t('内核通道检查失败', 'Unable to check for kernel updates')
      kernelState.value = 'error'
      return
    }
    kernelUpdate.value = result.update ?? null
    kernelState.value = 'ready'
    if (syncAfter) {
      checkedAt.value = Date.now()
      await syncKernelSummary()
    }
  } catch (err) {
    kernelUpdate.value = null
    kernelError.value = messageOf(err)
    kernelState.value = 'error'
  }
}

async function checkApp(syncAfter = false): Promise<void> {
  appState.value = 'checking'
  appError.value = ''
  try {
    const info = (await settings.pluginAction('shellInfo', {})) as ShellInfo | null
    lastUpdateFailure.value = info?.updateFailure ?? ''
    shellInfo.value = info?.available ? info : null
    if (!shellInfo.value?.canSelfUpdate || !shellInfo.value.version) {
      appUpdate.value = null
      appState.value = 'ready'
      if (syncAfter) await syncKernelSummary()
      return
    }
    const result = (await exec.run({
      command: 'update',
      args: {
        mode: 'check-app',
        current: shellInfo.value.version,
        shellHotVersion: shellInfo.value.hotVersion ?? '',
      },
      timeoutMs: 30000,
    })) as { ok?: boolean; error?: string; update?: AppUpdateItem | null }
    if (!result?.ok) {
      appUpdate.value = null
      appError.value = result?.error ?? t('应用通道检查失败', 'Unable to check for app updates')
      appState.value = 'error'
      return
    }
    appUpdate.value = result.update ?? null
    appState.value = 'ready'
    if (syncAfter) {
      checkedAt.value = Date.now()
      await syncKernelSummary()
    }
  } catch (err) {
    shellInfo.value = null
    appUpdate.value = null
    appError.value = messageOf(err)
    appState.value = 'error'
  }
}

async function checkAll(): Promise<void> {
  if (!inHost || checkingAll.value) return
  checkingAll.value = true
  actionError.value = ''
  notice.value = ''
  try {
    try {
      const info = await host.info()
      kernelVersion.value = info.version
      hotVersion.value = info.hotVersion ?? ''
    } catch {
      /* 各通道内部会自行兜底报错 */
    }
    await Promise.allSettled([checkPlugins(false), checkKernel(false), checkApp(false)])
    checkedAt.value = Date.now()
    await syncKernelSummary()
  } finally {
    checkingAll.value = false
  }
}

function requestUpdateApp(): void {
  const item = appUpdate.value
  if (busy.value || !item || !item.hotOk || !shellInfo.value?.canSelfUpdate) return
  confirmAppUpdateOpen.value = true
}

async function performUpdateApp(): Promise<void> {
  confirmAppUpdateOpen.value = false
  const item = appUpdate.value
  if (busy.value || !item || !item.hotOk || !shellInfo.value?.canSelfUpdate) return
  busy.value = 'app'
  actionError.value = ''
  try {
    notice.value = t(`正在下载应用 v${item.latest}…`, `Downloading Chassis v${item.latest}…`)
    const downloaded = (await exec.run({
      command: 'update',
      args: {
        mode: 'download-app',
        current: item.current,
        expectedVersion: item.latest,
        expectedSha256: item.asset.sha256,
        shellHotVersion: shellInfo.value.hotVersion ?? '',
      },
      timeoutMs: 180000,
    })) as { ok?: boolean; error?: string; appPath?: string; version?: string; sha256?: string }
    if (!downloaded?.ok || !downloaded.appPath) {
      actionError.value = downloaded?.error ?? t('应用更新包下载失败', 'App download failed')
      notice.value = ''
      return
    }
    if (downloaded.version !== item.latest || !downloaded.sha256 ||
      downloaded.sha256.toLowerCase() !== item.asset.sha256.toLowerCase()) {
      throw new Error(t('更新包与确认时的版本或摘要不一致，请重新检查更新。', 'The version or checksum changed. Check for updates again.'))
    }
    const version = downloaded.version
    notice.value = t(`正在应用 v${version}，应用将在几秒后自动重启…`, `Installing v${version}. Chassis will restart shortly…`)
    await settings.pluginAction('applyShellUpdate', { appPath: downloaded.appPath, version }, { timeoutMs: 35000 })
    notice.value = t(`正在重启，启动后将验证 v${version}…`, `Restarting to verify v${version}…`)
  } catch (err) {
    actionError.value = messageOf(err)
    notice.value = ''
  } finally {
    busy.value = ''
  }
}

async function updateKernel(): Promise<void> {
  const item = kernelUpdate.value
  if (busy.value || !item || !item.hotOk) return
  busy.value = 'kernel'
  actionError.value = ''
  try {
    notice.value = t(`正在下载内核 v${item.latest}…`, `Downloading kernel v${item.latest}…`)
    const downloaded = (await exec.run({
      command: 'update',
      args: { mode: 'download-kernel', current: item.current, hotVersion: hotVersion.value },
      timeoutMs: 120000,
    })) as { ok?: boolean; error?: string; path?: string; uiPath?: string; version?: string }
    if (!downloaded?.ok || !downloaded.path) {
      actionError.value = downloaded?.error ?? t('内核更新包下载失败', 'Kernel download failed')
      notice.value = ''
      return
    }
    const version = downloaded.version ?? item.latest
    notice.value = t(`正在应用内核 v${version}（优雅重启内核，本页会自动重开）…`, `Installing kernel v${version}. This page will reopen automatically…`)
    await settings.pluginAction('applyKernelUpdate', {
      path: downloaded.path,
      uiPath: downloaded.uiPath,
      version,
    })
    notice.value = t(`内核已更新到 v${version}，正在重启…`, `Updated to kernel v${version}. Restarting the kernel…`)
  } catch (err) {
    actionError.value = messageOf(err)
    notice.value = ''
  } finally {
    busy.value = ''
  }
}

async function updateOne(item: PluginState, refreshAfter = true): Promise<boolean> {
  if (busy.value || !item.minKernelOk) return false
  busy.value = item.id
  actionError.value = ''
  try {
    notice.value = t(`正在下载 ${item.title} v${item.latest}…`, `Downloading ${pluginName(item.id, item.title)} v${item.latest}…`)
    const downloaded = (await exec.run({
      command: 'update',
      args: { mode: 'download', id: item.id },
      timeoutMs: 90000,
    })) as { ok?: boolean; error?: string; path?: string }
    if (!downloaded?.ok || !downloaded.path) {
      actionError.value = downloaded?.error ?? t(`${item.title} 下载失败`, `Unable to download ${pluginName(item.id, item.title)}`)
      notice.value = ''
      return false
    }
    notice.value = t(`正在安装 ${item.title}…`, `Installing ${pluginName(item.id, item.title)}…`)
    await settings.pluginAction('installZip', { path: downloaded.path, overwrite: true })
    notice.value = t(`${item.title} 已更新到 v${item.latest}`, `Updated ${pluginName(item.id, item.title)} to v${item.latest}`)
    if (refreshAfter) await checkPlugins(true)
    return true
  } catch (err) {
    actionError.value = messageOf(err)
    notice.value = ''
    return false
  } finally {
    busy.value = ''
  }
}

async function updateAllHot(): Promise<void> {
  if (busy.value || hotUpdateCount.value === 0) return
  const targets = [...readyUpdatablePlugins.value]
  for (const item of targets) {
    const ok = await updateOne(item, false)
    if (!ok) {
      await checkPlugins(true)
      return
    }
  }
  if (targets.length > 0) await checkPlugins(true)
  // 内核放最后：它会优雅重启内核并重开本页，先让前面插件更新落定
  if (kernelUpdate.value?.hotOk) await updateKernel()
}

async function revert(item: { id: string; title: string }): Promise<void> {
  if (busy.value) return
  busy.value = revertKey(item.id)
  actionError.value = ''
  try {
    await settings.pluginAction('revertToBuiltin', { id: item.id })
    notice.value = t(`${item.title} 已恢复出厂版本`, `Restored the built-in version of ${pluginName(item.id, item.title)}`)
    await checkPlugins(true)
  } catch (err) {
    actionError.value = messageOf(err)
  } finally {
    busy.value = ''
  }
}

async function openSettings(): Promise<void> {
  try {
    await settings.pluginAction('openView', { command: 'internal-settings:settings' })
  } catch (err) {
    actionError.value = messageOf(err)
  }
}

onUnmounted(() => window.removeEventListener('message', onLanguage))

onMounted(async () => {
  window.addEventListener('message', onLanguage)
  await hostUi.setFooter([])
  await loadAutoCheckConfig()
  await checkAll()
})
</script>

<template>
  <AppShell>
    <div class="flex h-full flex-col">
      <PageHeader>
        <div class="flex min-w-0 items-center gap-2">
          <UiIcon name="package" :size="16" variant="duotone" class="text-accentink" />
          <h1 class="text-body font-semibold">{{ t('更新中心', 'Updates') }}</h1>
        </div>

        <div class="ml-auto flex items-center gap-2">
          <button
            v-if="hotUpdateCount > 0"
            type="button"
            class="launcher-btn primary"
            :disabled="!!busy || checkingAll"
            @click="updateAllHot"
          >
            <UiIcon name="download" :size="13" />
            <span>{{ t('更新全部', 'Update all') }} ({{ hotUpdateCount }})</span>
          </button>
          <button
            type="button"
            class="launcher-btn"
            :disabled="checkingAll || !!busy"
            @click="checkAll"
          >
            <UiIcon name="refresh" :size="13" :class="checkingAll ? 'animate-spin' : ''" />
            <span>{{ checkingAll ? t('检查中…', 'Checking…') : t('重新检查', 'Check again') }}</span>
          </button>
          <button
            v-if="inHost"
            type="button"
            class="launcher-btn ghost"
            :title="t('返回设置', 'Back to settings')"
            @click="openSettings"
          >
            <UiIcon name="settings" :size="14" />
            <span>{{ t('设置', 'Settings') }}</span>
          </button>
        </div>
      </PageHeader>

      <div class="launcher-scroll flex-1 px-5 py-4">
        <div class="mx-auto max-w-3xl space-y-5">
          <p v-if="!inHost" class="text-ui text-muted">{{ t('请在启动台中打开此页。', 'Open this page in Chassis.') }}</p>

          <template v-else>
            <!-- 顶部总览英雄卡 -->
            <section class="store-hero" :class="totalUpdateCount > 0 ? 'has-updates' : ''">
              <div class="flex min-w-0 items-center gap-3">
                <div
                  class="store-emblem"
                  :class="
                    allChannelsFailed
                      ? 'is-danger'
                      : totalUpdateCount > 0
                        ? 'is-accent'
                        : !checkingAll && checkedAt
                          ? 'is-ok'
                          : ''
                  "
                >
                  <UiIcon
                    :name="
                      checkingAll
                        ? 'refresh'
                        : allChannelsFailed
                          ? 'alert'
                          : totalUpdateCount > 0
                            ? 'download'
                            : 'shield-check'
                    "
                    :size="18"
                    :class="checkingAll ? 'animate-spin' : ''"
                  />
                </div>
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <h2 class="truncate text-body font-semibold text-fg">{{ heroHeadline }}</h2>
                  </div>
                  <p class="mt-0.5 truncate text-caption text-muted tabular-nums">{{ heroSubtitle }}</p>
                </div>
              </div>

              <label
                class="store-switch shrink-0"
                :title="t('每 12 小时后台静默检查，发现新版仅提示，不自动下载或重启', 'Check every 12 hours and notify me without downloading or restarting.')"
              >
                <span class="text-caption text-muted">{{ t('自动检查（12h）', 'Auto-check (12 h)') }}</span>
                <input
                  type="checkbox"
                  :checked="autoUpdateCheck"
                  :disabled="savingAutoCheck"
                  @change="toggleAutoCheck"
                />
                <span class="store-switch-track" aria-hidden="true" />
              </label>
            </section>

            <!-- 顶部实时状态 / 错误提示条 -->
            <div v-if="lastUpdateFailure" role="alert" class="rounded-lg bg-panelstrong px-4 py-2.5 text-ui text-danger">
              <strong>{{ t('上次应用更新未完成', 'The previous app update did not complete') }}</strong>
              <p class="mt-1 break-words">{{ lastUpdateFailure }}</p>
            </div>
            <div
              v-if="actionError || notice"
              class="flex items-center justify-between gap-3 rounded-lg border border-line bg-panelstrong px-4 py-2.5 text-ui"
              :class="actionError ? 'text-danger' : 'text-fg'"
            >
              <div class="flex min-w-0 items-center gap-2">
                <UiIcon :name="actionError ? 'alert' : 'info'" :size="15" class="shrink-0" />
                <span class="break-words">{{ actionError || notice }}</span>
              </div>
              <button
                type="button"
                class="launcher-btn ghost shrink-0"
                :aria-label="t('关闭提示', 'Dismiss')"
                @click="actionError = ''; notice = ''"
              >
                <UiIcon name="x" :size="13" />
              </button>
            </div>

            <!-- 首次加载中（保留 design-shots 探针文案） -->
            <div v-if="isInitialChecking" class="rounded-xl border border-line bg-panelstrong px-4 py-10 text-center">
              <p class="text-ui text-muted">{{ t('正在检查更新…', 'Checking for updates…') }}</p>
            </div>

            <!-- 全部通道均不可用 -->
            <div v-else-if="allChannelsFailed" class="rounded-xl border border-line bg-panelstrong px-4 py-8 text-center space-y-3">
              <p class="text-ui text-danger">{{ pluginsError || t('无法检查更新', 'Unable to check for updates') }}</p>
              <button type="button" class="launcher-btn" @click="checkAll">{{ t('重试', 'Retry') }}</button>
            </div>

            <template v-else>
              <!-- 分组 1：底座与内核（双列 Bento 对称卡片，减少大面积留白） -->
              <section v-if="shellInfo || kernelVersion" class="space-y-2.5">
                <div class="flex items-center justify-between px-1">
                  <h2 class="text-caption font-semibold text-muted">{{ t('底座与内核', 'App and kernel') }}</h2>
                  <span class="text-caption text-faint">{{ t('应用更新会重启软件 · 内核支持平滑热更新', 'App updates restart Chassis. Kernel updates do not.') }}</span>
                </div>

                <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <!-- 应用（壳）卡片 -->
                  <div
                    v-if="shellInfo"
                    class="store-bento-card"
                    :class="appUpdate ? 'is-updatable' : ''"
                  >
                    <div class="flex items-start justify-between gap-2">
                      <div class="flex min-w-0 items-center gap-2.5">
                        <span class="store-card-icon launcher-brand-mark" aria-hidden="true" v-html="brandLogoMarkup" />
                        <div class="min-w-0">
                          <div class="truncate text-body font-semibold text-fg">{{ t('应用（Chassis）', 'Chassis') }}</div>
                          <div class="mt-0.5 flex items-baseline gap-1.5 text-caption text-muted tabular-nums">
                            <span>v{{ shellInfo.version }}</span>
                            <template v-if="appUpdate">
                              <span class="text-faint" aria-hidden="true">→</span>
                              <span class="font-medium text-accentink">v{{ appUpdate.latest }}</span>
                            </template>
                          </div>
                        </div>
                      </div>

                      <span v-if="appUpdate" class="launcher-chip shrink-0 text-caption text-accentink">{{ t('有新版本', 'Update available') }}</span>
                      <span v-else-if="!shellInfo.canSelfUpdate" class="launcher-chip shrink-0 text-caption">{{ t('手动更新', 'Manual update') }}</span>
                      <span v-else-if="appState === 'checking'" class="launcher-chip shrink-0 text-caption">{{ t('检查中…', 'Checking…') }}</span>
                      <span v-else-if="appState === 'error'" class="launcher-chip shrink-0 text-caption text-danger">{{ t('检查失败', 'Check failed') }}</span>
                      <span v-else class="launcher-chip shrink-0 text-caption">{{ t('已是最新', 'Up to date') }}</span>
                    </div>

                    <ChangelogNotes v-if="appUpdate?.notes" :notes="appUpdate.notes" />

                    <div class="flex items-center justify-between gap-2 pt-1">
                      <p v-if="!shellInfo.canSelfUpdate" class="text-caption text-muted">
                        {{ t('开发态或目录不可写，仅打包安装后支持自更新', 'Automatic updates require a writable installation directory.') }}
                      </p>
                      <p v-else-if="appUpdate && !appUpdate.hotOk" class="text-caption text-danger">
                        {{ t(`自更新机制过低（需 ${appUpdate.minShellHotVersion ?? '—'}），请手动换包`, `Install manually. Requires updater ${appUpdate.minShellHotVersion ?? '—'}.`) }}
                      </p>
                      <p v-else-if="appState === 'error' && appError" class="truncate text-caption text-danger">
                        {{ appError }}
                      </p>
                      <p v-else class="text-caption text-faint">
                        {{ appUpdate ? t('替换后将自动重启应用', 'Chassis will restart after installation.') : t('发现新版本会在底栏与托盘提示', 'The status bar and tray will notify you of updates.') }}
                      </p>

                      <button
                        v-if="appUpdate"
                        type="button"
                        class="launcher-btn shrink-0"
                        :class="appUpdate.hotOk && shellInfo.canSelfUpdate ? 'primary' : ''"
                        :disabled="!appUpdate.hotOk || !shellInfo.canSelfUpdate || !!busy"
                        @click="requestUpdateApp"
                      >
                        {{ busy === 'app' ? t('更新中…', 'Updating…') : t('更新应用', 'Update app') }}
                      </button>
                      <button
                        v-else-if="appState === 'error'"
                        type="button"
                        class="launcher-btn shrink-0"
                        :disabled="!!busy"
                        @click="checkApp(true)"
                      >
                        {{ t('重试', 'Retry') }}
                      </button>
                    </div>
                  </div>

                  <!-- 内核卡片 -->
                  <div
                    v-if="kernelVersion"
                    class="store-bento-card"
                    :class="kernelUpdate ? 'is-updatable' : ''"
                  >
                    <div class="flex items-start justify-between gap-2">
                      <div class="flex min-w-0 items-center gap-2.5">
                        <span class="store-card-icon launcher-tile" data-tone="rose">
                          <UiIcon name="cpu" :size="15" variant="duotone" />
                        </span>
                        <div class="min-w-0">
                          <div class="truncate text-body font-semibold text-fg">{{ t('内核与主界面', 'Kernel and launcher') }}</div>
                          <div class="mt-0.5 flex items-baseline gap-1.5 text-caption text-muted tabular-nums">
                            <span>v{{ kernelVersion }}</span>
                            <template v-if="kernelUpdate">
                              <span class="text-faint" aria-hidden="true">→</span>
                              <span class="font-medium text-accentink">v{{ kernelUpdate.latest }}</span>
                            </template>
                          </div>
                        </div>
                      </div>

                      <span v-if="kernelUpdate" class="launcher-chip shrink-0 text-caption text-accentink">{{ t('有新版本', 'Update available') }}</span>
                      <span v-else-if="kernelState === 'checking'" class="launcher-chip shrink-0 text-caption">{{ t('检查中…', 'Checking…') }}</span>
                      <span v-else-if="kernelState === 'error'" class="launcher-chip shrink-0 text-caption text-danger">{{ t('检查失败', 'Check failed') }}</span>
                      <span v-else class="launcher-chip shrink-0 text-caption">{{ t('已是最新', 'Up to date') }}</span>
                    </div>

                    <ChangelogNotes v-if="kernelUpdate?.notes" :notes="kernelUpdate.notes" />

                    <div class="flex items-center justify-between gap-2 pt-1">
                      <p v-if="kernelUpdate && !kernelUpdate.hotOk" class="text-caption text-danger">
                        {{ t(`热更新机制过低（需 ${kernelUpdate.minHotVersion ?? '—'}），请先升级应用`, `Update Chassis first. Requires updater ${kernelUpdate.minHotVersion ?? '—'}.`) }}
                      </p>
                      <p v-else-if="kernelState === 'error' && kernelError" class="truncate text-caption text-danger">
                        {{ kernelError }}
                      </p>
                      <p v-else class="text-caption text-faint">
                        {{ kernelUpdate ? t('平滑热替换，失败自动回滚', 'Rolls back automatically if the update fails.') : t('独立热更新通道，无需重启应用', 'Updates without restarting Chassis.') }}
                      </p>

                      <button
                        v-if="kernelUpdate"
                        type="button"
                        class="launcher-btn shrink-0"
                        :class="kernelUpdate.hotOk ? 'primary' : ''"
                        :disabled="!kernelUpdate.hotOk || !!busy"
                        @click="updateKernel"
                      >
                        {{ busy === 'kernel' ? t('更新中…', 'Updating…') : t('更新内核', 'Update kernel') }}
                      </button>
                      <button
                        v-else-if="kernelState === 'error'"
                        type="button"
                        class="launcher-btn shrink-0"
                        :disabled="!!busy"
                        @click="checkKernel(true)"
                      >
                        {{ t('重试', 'Retry') }}
                      </button>
                    </div>
                  </div>
                </div>
              </section>

              <!-- 分组 2：出厂插件更新 -->
              <section class="space-y-2.5">
                <div class="flex items-center justify-between gap-3 px-1">
                  <div class="flex items-center gap-2">
                    <h2 class="text-caption font-semibold text-muted tabular-nums">
                      {{ t(`插件 · 共 ${pluginRows.length} 个`, `Plugins (${pluginRows.length})`) }}
                    </h2>
                    <span
                      v-if="allUpdatablePlugins.length"
                      class="launcher-chip text-caption text-accentink"
                    >
                      {{ t(`${allUpdatablePlugins.length} 个可更新`, `${allUpdatablePlugins.length} available`) }}
                    </span>
                  </div>

                  <div class="flex items-center gap-2">
                    <label v-if="pluginRows.length > 6" class="store-filter">
                      <UiIcon name="search" :size="12" />
                      <input
                        v-model="pluginQuery"
                        type="search"
                        :placeholder="t('筛选插件…', 'Filter plugins…')"
                        :aria-label="t('筛选插件', 'Filter plugins')"
                      />
                    </label>
                    <button
                      v-if="pluginsState === 'error'"
                      type="button"
                      class="launcher-btn tiny"
                      :disabled="!!busy"
                      @click="checkPlugins(true)"
                    >
                      {{ t('重试检查', 'Check again') }}
                    </button>
                  </div>
                </div>

                <!-- 插件通道单独报错且无旧缓存 -->
                <div
                  v-if="pluginsState === 'error' && !pluginRows.length"
                  class="flex items-center justify-between gap-3 rounded-xl border border-line bg-panelstrong px-4 py-3"
                >
                  <p class="text-ui text-danger">{{ pluginsError || t('无法检查更新', 'Unable to check for updates') }}</p>
                  <button type="button" class="launcher-btn" @click="checkPlugins(true)">{{ t('重试', 'Retry') }}</button>
                </div>

                <template v-else-if="pluginRows.length">
                  <!-- 子组 A：可更新插件（置顶） -->
                  <div
                    v-if="updatablePlugins.length"
                    class="divide-y divide-line rounded-xl border border-line bg-panelstrong"
                  >
                    <div v-for="item in updatablePlugins" :key="item.id" class="px-4 py-3">
                      <div class="flex items-center justify-between gap-3">
                        <div class="flex min-w-0 items-center gap-2.5">
                          <span class="store-card-icon launcher-tile" :data-tone="iconTone(item.icon)">
                            <UiIcon :name="item.icon" :size="15" variant="duotone" />
                          </span>
                          <div class="min-w-0">
                            <div class="flex items-center gap-2">
                              <span class="truncate text-body font-medium text-fg">{{ pluginName(item.id, item.title) }}</span>
                              <span class="launcher-chip shrink-0 text-caption text-accentink">{{ t('有新版本', 'Update available') }}</span>
                            </div>
                            <div class="mt-0.5 flex items-baseline gap-1.5 text-caption text-muted tabular-nums">
                              <span>v{{ item.current }}</span>
                              <span class="text-faint" aria-hidden="true">→</span>
                              <span class="font-medium text-fg">v{{ item.latest }}</span>
                            </div>
                          </div>
                        </div>
                        <div class="flex shrink-0 items-center gap-2">
                          <button
                            type="button"
                            class="launcher-btn primary"
                            :disabled="!item.minKernelOk || !!busy"
                            @click="updateOne(item)"
                          >
                            {{ busy === item.id ? t('更新中…', 'Updating…') : t('更新', 'Update') }}
                          </button>
                          <button
                            v-if="item.overridden"
                            type="button"
                            class="launcher-btn"
                            :disabled="!!busy"
                            @click="revert(item)"
                          >
                            {{ busy === revertKey(item.id) ? t('处理中…', 'Working…') : t('恢复出厂', 'Restore built-in') }}
                          </button>
                        </div>
                      </div>
                      <ChangelogNotes v-if="item.notes" :notes="item.notes" />
                      <p v-if="!item.minKernelOk" class="mt-2 text-caption text-danger">
                        {{ t('当前底座版本过低，请先升级内核或应用。', 'Update the kernel or app first.') }}
                      </p>
                    </div>
                  </div>

                  <!-- 子组 B：已是最新插件（紧凑双列磁贴，折叠收放自如） -->
                  <div
                    v-if="upToDatePlugins.length"
                    class="rounded-xl border border-line bg-panelstrong"
                  >
                    <button
                      type="button"
                      class="flex w-full items-center justify-between px-4 py-2.5 text-left transition hover:bg-hover"
                      :aria-expanded="showUpToDate"
                      @click="showUpToDate = !showUpToDate"
                    >
                      <span class="text-caption font-medium text-muted tabular-nums">
                        {{ t('已是最新', 'Up to date') }} ({{ upToDatePlugins.length }})
                      </span>
                      <UiIcon
                        :name="showUpToDate ? 'chevron-up' : 'chevron-down'"
                        :size="14"
                        class="text-faint"
                      />
                    </button>

                    <div
                      v-if="showUpToDate"
                      class="grid grid-cols-1 gap-2 border-t border-line p-3 sm:grid-cols-2"
                    >
                      <div
                        v-for="item in upToDatePlugins"
                        :key="item.id"
                        class="store-plugin-tile"
                      >
                        <div class="flex min-w-0 items-center gap-2.5">
                          <span class="store-plugin-icon launcher-tile" :data-tone="iconTone(item.icon)">
                            <UiIcon :name="item.icon" :size="14" variant="duotone" />
                          </span>
                          <span class="truncate text-ui font-medium text-fg">{{ pluginName(item.id, item.title) }}</span>
                          <span v-if="item.overridden" class="launcher-chip shrink-0 text-caption">{{ t('热更新', 'Updated') }}</span>
                        </div>
                        <div class="flex shrink-0 items-center gap-2">
                          <span class="store-version-pill">v{{ item.current }}</span>
                          <button
                            v-if="item.overridden"
                            type="button"
                            class="launcher-btn tiny"
                            :disabled="!!busy"
                            @click="revert(item)"
                          >
                            {{ busy === revertKey(item.id) ? t('处理中…', 'Working…') : t('恢复', 'Restore') }}
                          </button>
                        </div>
                      </div>
                    </div>
                  </div>

                  <div
                    v-else-if="pluginQuery.trim() && !updatablePlugins.length"
                    class="rounded-xl border border-line bg-panelstrong px-4 py-6 text-center text-caption text-muted"
                  >
                    {{ t(`没有匹配「${pluginQuery.trim()}」的出厂插件`, `No built-in plugins match “${pluginQuery.trim()}”`) }}
                  </div>
                </template>

                <div
                  v-else
                  class="flex items-center justify-between gap-3 rounded-xl border border-line bg-panelstrong px-4 py-3"
                >
                  <p class="text-ui text-muted">{{ t('没有可展示的出厂插件。', 'No built-in plugins to show.') }}</p>
                  <button type="button" class="launcher-btn" @click="checkAll">{{ t('重新检查', 'Check again') }}</button>
                </div>
              </section>
            </template>
          </template>
        </div>
      </div>
    </div>

    <!-- 应用整包更新二次确认对话框 -->
    <UiDialog
      v-if="confirmAppUpdateOpen && appUpdate"
      :title="t('确认更新应用', 'Update Chassis?')"
      :subtitle="`v${appUpdate.current} → v${appUpdate.latest}`"
      size="sm"
      @close="confirmAppUpdateOpen = false"
    >
      <p class="text-ui text-fg">
        <template v-if="language === 'en-US'">After downloading and installing the update, <strong>Chassis will restart</strong>, including all open plugin windows.</template>
        <template v-else>更新将下载新版应用安装包，并在替换完成后<strong>自动重启整个 Chassis</strong>（包含当前打开的插件页）。</template>
      </p>
      <p class="mt-2 text-caption text-muted">
        {{ t('若新版本启动异常，启动守卫会自动回滚到当前版本。', 'If startup fails, Chassis will restore the current version.') }}
      </p>
      <template #footer>
        <button type="button" class="launcher-btn" @click="confirmAppUpdateOpen = false">{{ t('取消', 'Cancel') }}</button>
        <button type="button" class="launcher-btn primary" @click="performUpdateApp">{{ t('下载并重启', 'Download and restart') }}</button>
      </template>
    </UiDialog>
  </AppShell>
</template>
