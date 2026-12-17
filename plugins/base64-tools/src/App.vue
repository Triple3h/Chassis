<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import AppShell from '@launcher/ui/AppShell.vue'
import PageFooter from '@launcher/ui/PageFooter.vue'
import PageHeader from '@launcher/ui/PageHeader.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { isMod, isTypingTarget, modLabel } from '@launcher/ui/keys'
import { useTheme } from '@launcher/ui/theme'
import { host, hostUi } from '@launcher/api'
import { classifySeed } from './core/inspect'
import FileToBase64Pane from './components/FileToBase64Pane.vue'
import Base64ToFilePane from './components/Base64ToFilePane.vue'
import TextCodecPane from './components/TextCodecPane.vue'
import InspectorPane from './components/InspectorPane.vue'

type TabId = 'file-to-b64' | 'b64-to-file' | 'text' | 'inspector'

interface TabDef {
  id: TabId
  label: string
  icon: string
  keyHint: string
}

const tabs: TabDef[] = [
  { id: 'file-to-b64', label: '图片 / 文件 → Base64', icon: 'upload', keyHint: '1' },
  { id: 'b64-to-file', label: 'Base64 → 图片 / 文件', icon: 'image', keyHint: '2' },
  { id: 'text', label: '文本 / Hex 互转', icon: 'code', keyHint: '3' },
  { id: 'inspector', label: '速查解析', icon: 'key', keyHint: '4' },
]

useTheme()

const activeTab = ref<TabId>('file-to-b64')
const filePaneRef = ref<InstanceType<typeof FileToBase64Pane> | null>(null)
const decodePaneRef = ref<InstanceType<typeof Base64ToFilePane> | null>(null)
const textPaneRef = ref<InstanceType<typeof TextCodecPane> | null>(null)
const inspectorPaneRef = ref<InstanceType<typeof InspectorPane> | null>(null)

const mod = modLabel
let offSearchWatch: (() => void) | null = null

function applySeedContent(raw: string): void {
  const route = classifySeed(raw)
  if (!route) return
  activeTab.value = route.tab
  if (route.tab === 'file-to-b64') {
    void filePaneRef.value?.loadFromPath(route.filePath)
  } else if (route.tab === 'b64-to-file') {
    decodePaneRef.value?.setSource(route.base64)
  } else if (route.tab === 'text') {
    textPaneRef.value?.seed(route.direction, route.payload)
  } else if (route.tab === 'inspector') {
    inspectorPaneRef.value?.seedJwt(route.payload)
  }
}

function openInDecodePane(payload: string): void {
  activeTab.value = 'b64-to-file'
  decodePaneRef.value?.setSource(payload)
}

function onGlobalKeydown(e: KeyboardEvent): void {
  if (!isMod(e)) return
  const index = ['1', '2', '3', '4'].indexOf(e.key)
  if (index >= 0) {
    e.preventDefault()
    activeTab.value = tabs[index]!.id
  }
}

/** 全局监听图片粘贴：在「图片 / 文件 → Base64」页直接 ⌘V / Ctrl+V 粘贴截图即可转 Base64 */
function onGlobalPaste(e: ClipboardEvent): void {
  const dt = e.clipboardData
  if (!dt) return
  const items = Array.from(dt.items ?? [])
  const imgItem = items.find((item) => item.kind === 'file' && item.type.startsWith('image/'))
  if (!imgItem) return
  if (activeTab.value !== 'file-to-b64' && isTypingTarget(e.target)) return
  const blob = imgItem.getAsFile()
  if (!blob) return
  e.preventDefault()
  activeTab.value = 'file-to-b64'
  void filePaneRef.value?.loadFromBlob(blob, 'pasted-image')
}

onMounted(() => {
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('paste', onGlobalPaste)

  if (host.isLauncher()) {
    void host.info().catch(() => null)
    void hostUi
      .getSearchContent()
      .then((content) => {
        if (content && content.trim()) {
          applySeedContent(content)
          void hostUi.clearSearchContent().catch(() => false)
        }
      })
      .catch(() => null)
    offSearchWatch = hostUi.watchSearchContent((value) => {
      if (value && value.trim()) applySeedContent(value)
    })
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('paste', onGlobalPaste)
  offSearchWatch?.()
})
</script>

<template>
  <AppShell>
    <PageHeader>
      <UiIcon name="file-code" :size="16" class="text-accentink" variant="duotone" />
      <span class="text-body font-semibold text-fg">Base64 工具箱</span>
      <span class="launcher-chip">纯本地离线 · Win / Mac</span>
    </PageHeader>

    <!-- 四大功能页标签栏 -->
    <nav class="launcher-tabbar" role="tablist" aria-label="Base64 工具模式">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        type="button"
        role="tab"
        class="launcher-tab"
        :class="{ 'is-active': activeTab === tab.id }"
        :aria-selected="activeTab === tab.id"
        @click="activeTab = tab.id"
      >
        <UiIcon :name="tab.icon" :size="14" />
        <span>{{ tab.label }}</span>
        <span class="launcher-tab-n text-caption">{{ mod }}{{ tab.keyHint }}</span>
      </button>
    </nav>

    <!-- 保留各标签页状态（v-show 避免切 tab 丢掉已加载的大图与输入内容） -->
    <main class="flex flex-1 min-h-0 flex-col overflow-hidden">
      <FileToBase64Pane
        v-show="activeTab === 'file-to-b64'"
        ref="filePaneRef"
        @send-to-decode="openInDecodePane"
      />
      <Base64ToFilePane
        v-show="activeTab === 'b64-to-file'"
        ref="decodePaneRef"
      />
      <TextCodecPane
        v-show="activeTab === 'text'"
        ref="textPaneRef"
        @open-as-file="openInDecodePane"
      />
      <InspectorPane
        v-show="activeTab === 'inspector'"
        ref="inspectorPaneRef"
        @open-as-file="openInDecodePane"
      />
    </main>

    <PageFooter>
      <span><span class="launcher-kbd">{{ mod }}1-4</span> 切换工具</span>
      <span><span class="launcher-kbd">{{ mod }}V</span> 粘贴截图 / 内容</span>
      <span><span class="launcher-kbd">Esc</span> 返回启动台</span>
      <span class="ml-auto">支持 Data URI · HTML/CSS/MD · URL-Safe · JWT · Basic Auth</span>
    </PageFooter>
  </AppShell>
</template>
