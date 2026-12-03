<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import FooterBar from './components/FooterBar.vue'
import PluginView from './components/PluginView.vue'
import { api, subscribeEvents } from './lib/api'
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
const theme = params.get('theme') === 'dark' ? 'dark' : 'light'
const initialUrl = params.get('view') ?? ''

const view = ref<PluginViewState>({ sid, url: initialUrl, pluginId, command, title })
const footer = ref<FooterButtonView[]>([])
const pluginRef = ref<InstanceType<typeof PluginView> | null>(null)
const notice = ref('')
let disposeEvents: (() => void) | null = null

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
  if (!initialUrl) {
    notice.value = '插件页地址缺失'
    return
  }
  disposeEvents = subscribeEvents((event, payload) => {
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
  })
})

onUnmounted(() => {
  disposeEvents?.()
})
</script>

<template>
  <div class="detached-shell" :class="{ 'is-hidden': Boolean(notice) }">
    <PluginView
      v-if="view.url && !notice"
      ref="pluginRef"
      :state="view"
      @crash="(reason) => (notice = reason)"
    />
    <div v-else class="detached-notice">{{ notice || '插件页加载失败' }}</div>
    <FooterBar v-if="!notice" :buttons="footer" :default-hints="[]" @action="onFooter" />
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
