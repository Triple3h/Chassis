<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import FooterBar from './components/FooterBar.vue'
import PluginView from './components/PluginView.vue'
import { api, subscribeEvents } from './lib/api'
import { setLanguage, t } from './lib/locale'
import type { FooterButtonView, PluginViewState } from './stores/ui'

/**
 * 独立插件窗口（requirements §3.1「独立窗口」）。
 *
 * 同一个 UI 包，只是布局减到「插件页 + footer」：没有搜索、没有宿主动效、没有尺寸记忆。
 * 窗口本身由壳用原生标题栏创建，拖动 / 缩放完全交给系统。
 */
const params = new URLSearchParams(location.search)
const sid = params.get('sid') ?? ''
const pluginId = params.get('plugin') ?? ''
const command = params.get('command') ?? ''
const title = params.get('title') ?? 'Chassis'
let theme = params.get('theme') === 'dark' ? 'dark' : 'light'
let accent = ''
let themeRevision = 0
let languageRevision = 0
const initialUrl = params.get('view') ?? ''

const view = ref<PluginViewState>({ sid, url: initialUrl, pluginId, command, title })
const footer = ref<FooterButtonView[]>([])
const pluginRef = ref<InstanceType<typeof PluginView> | null>(null)
const notice = ref('')
const canNativeDrop = ref(false)
let disposeEvents: (() => void) | null = null

function syncAppearance(): void {
  document.documentElement.dataset.theme = theme
  if (accent) document.documentElement.style.setProperty('--color-accent', accent)
  pluginRef.value?.postEvent('theme/changed', { theme, accent })
}

function onConnection(connected: boolean): void {
  const revision = ++themeRevision
  const languageAtConnect = ++languageRevision
  if (!connected) return
  void api.bootstrap().then((state) => {
    if (languageAtConnect === languageRevision) setLanguage(state.config.language)
    if (revision === themeRevision) {
      theme = state.theme
      accent = state.config.accent
      syncAppearance()
    }
    const plugin = state.plugins.find(item => item.id === pluginId)
    canNativeDrop.value = Boolean(
      plugin?.builtin && plugin.essential && plugin.capabilities.includes('dialog.pick') &&
      !plugin.deniedCapabilities.includes('dialog.pick'),
    )
  }).catch(() => undefined)
}

function onNativeDrop(event: Event): void {
  if (!canNativeDrop.value) return
  const paths: unknown = (event as CustomEvent).detail
  if (Array.isArray(paths) && paths.every(path => typeof path === 'string')) {
    pluginRef.value?.postEvent('dialog/drop', { paths })
  }
}

function onNativeDragEnter(event: Event): void {
  if (!canNativeDrop.value) return
  const count = Number((event as CustomEvent).detail)
  pluginRef.value?.postEvent('dialog/drag-enter', { count: Number.isFinite(count) ? count : 0 })
}

function onNativeDragLeave(): void {
  if (!canNativeDrop.value) return
  pluginRef.value?.postEvent('dialog/drag-leave', {})
}

function requestClose(): void {
  // 内核收到后关掉会话；壳随后销毁这个窗口（destroyed → 内核再兜一次，幂等）
  void api.closeDetached(view.value.sid).catch(() => undefined)
}

/**
 * 插件重载 / 停用 / 卸载：内核会关闭会话，并顺手关掉对应独立窗口
 * （会话关闭 → window.closeDetached），这里不需要自行重开。
 */

function onFooter(button: { id: string }): void {
  pluginRef.value?.postEvent('footer/click', { id: button.id })
}

onMounted(() => {
  document.documentElement.dataset.theme = theme
  document.documentElement.classList.add('is-detached')
  window.addEventListener('chassis:drop', onNativeDrop)
  window.addEventListener('chassis:drag-enter', onNativeDragEnter)
  window.addEventListener('chassis:drag-leave', onNativeDragLeave)
  if (!initialUrl) {
    notice.value = t('插件页地址缺失', 'Missing plugin URL')
    return
  }
  disposeEvents = subscribeEvents((event, payload) => {
    if (event === 'config/changed') {
      const next = (payload as { config?: { language?: string } } | null)?.config?.language
      if (next) {
        languageRevision++
        setLanguage(next)
      }
      return
    }
    if (event === 'ui/theme') {
      const next = payload as { theme?: string; accent?: string } | null
      if (next?.theme !== 'light' && next?.theme !== 'dark') return
      themeRevision++
      theme = next.theme
      accent = next.accent ?? ''
      syncAppearance()
      return
    }
    if (event === 'ui/footer') {
      const data = payload as { sid: string; buttons: typeof footer.value }
      if (data?.sid === view.value.sid) footer.value = data.buttons ?? []
      return
    }
    if (event === 'session/closed') {
      const info = payload as { sid?: string; reason?: string }
      if (info?.sid !== view.value.sid) return
      requestClose()
    }
  }, onConnection)
})

onUnmounted(() => {
  window.removeEventListener('chassis:drop', onNativeDrop)
  window.removeEventListener('chassis:drag-enter', onNativeDragEnter)
  window.removeEventListener('chassis:drag-leave', onNativeDragLeave)
  disposeEvents?.()
})
</script>

<template>
  <div class="detached-shell" :class="{ 'is-hidden': Boolean(notice) }">
    <PluginView
      v-if="view.url && !notice"
      ref="pluginRef"
      :state="view"
      @loaded="syncAppearance"
      @crash="(reason) => (notice = reason)"
    />
    <div v-else class="detached-notice">{{ notice || t('插件页加载失败', 'Could not load plugin') }}</div>
    <FooterBar v-if="!notice && footer.length" detached :buttons="footer" :default-hints="[]" @action="onFooter" />
  </div>
</template>

<style scoped>
.detached-shell {
  height: 100vh;
  display: flex;
  flex-direction: column;
  background: var(--bg-solid);
  color: var(--fg);
}

.detached-notice {
  flex: 1;
  display: grid;
  place-items: center;
  padding: 24px;
  font-size: var(--text-body);
  color: var(--fg-muted);
}
</style>
