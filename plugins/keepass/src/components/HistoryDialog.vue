<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { formatRelative, type EntryView } from '../core/model'

const props = defineProps<{ entry: EntryView; items: EntryView[]; now: number }>()
const emit = defineEmits<{
  (e: 'restore', index: number): void
  (e: 'copy', value: string, label: string, secret: boolean): void
  (e: 'close'): void
}>()

interface Row {
  index: number
  view: EntryView
  time: string
  relative: string
  fields: string[]
}

const expanded = ref<number | null>(null)
const revealedPassword = ref<Set<number>>(new Set())

const rows = computed<Row[]>(() =>
  props.items
    .map((view, index) => {
      const fields: string[] = []
      if (view.title !== props.entry.title) fields.push('标题')
      if (view.username !== props.entry.username) fields.push('用户名')
      if (view.password !== props.entry.password) fields.push('密码')
      if (view.url !== props.entry.url) fields.push('网址')
      if (view.notes !== props.entry.notes) fields.push('备注')
      if (view.otp !== props.entry.otp) fields.push('TOTP')
      if (view.tags.join(',') !== props.entry.tags.join(',')) fields.push('标签')
      return {
        index,
        view,
        time: new Date(view.updatedAt || 0).toLocaleString('zh-CN'),
        relative: formatRelative(view.updatedAt, props.now),
        fields,
      }
    })
    // kdbxweb 的历史是「旧 → 新」：界面按最新在前显示，但 index 仍指向原数组
    .reverse(),
)

function toggleExpand(index: number): void {
  expanded.value = expanded.value === index ? null : index
}

function toggleReveal(index: number): void {
  const next = new Set(revealedPassword.value)
  if (next.has(index)) next.delete(index)
  else next.add(index)
  revealedPassword.value = next
}
</script>

<template>
  <UiDialog title="历史版本" size="wide" subtitle="可单独复制历史密码，或恢复整条到历史版本" @close="emit('close')">
    <div v-if="!rows.length" class="py-6 text-center text-ui text-muted">还没有历史版本</div>
    <div v-else class="border-t border-line">
      <div
        v-for="row in rows"
        :key="row.index"
        class="border-b border-line px-1 py-2 text-ui"
      >
        <div class="flex items-center gap-2">
          <button
            type="button"
            class="kdbx-icon-btn kdbx-icon-btn-sm"
            :title="expanded === row.index ? '收起详情' : '查看该版本内容'"
            @click="toggleExpand(row.index)"
          >
            <UiIcon :name="expanded === row.index ? 'chevron-down' : 'chevron-right'" :size="12" />
          </button>
          <div class="min-w-0 flex-1 cursor-pointer" @click="toggleExpand(row.index)">
            <div class="truncate font-medium">{{ row.view.title }}</div>
            <div class="truncate text-caption text-muted">
              {{ row.time }}（{{ row.relative }}）{{ row.fields.length ? ' · 变更：' + row.fields.join(' / ') : '' }}
            </div>
          </div>
          <button
            v-if="row.view.password"
            type="button"
            class="launcher-btn ghost shrink-0"
            title="复制此版本密码"
            @click="emit('copy', row.view.password, '历史密码', true)"
          >
            <UiIcon name="copy" :size="12" />
            复制密码
          </button>
          <button type="button" class="launcher-btn shrink-0" @click="emit('restore', row.index)">恢复此版本</button>
        </div>

        <div v-if="expanded === row.index" class="kdbx-card mt-2 ml-8 flex flex-col gap-1.5 p-2.5 text-caption">
          <div v-if="row.view.username" class="flex items-center gap-2">
            <span class="w-12 shrink-0 text-muted">用户名</span>
            <span class="min-w-0 flex-1 truncate text-fg">{{ row.view.username }}</span>
            <button type="button" class="kdbx-icon-btn kdbx-icon-btn-sm" title="复制用户名" @click="emit('copy', row.view.username, '历史用户名', false)">
              <UiIcon name="copy" :size="11" />
            </button>
          </div>
          <div v-if="row.view.password" class="flex items-center gap-2">
            <span class="w-12 shrink-0 text-muted">密码</span>
            <span class="min-w-0 flex-1 break-all font-mono text-fg">
              {{ revealedPassword.has(row.index) ? row.view.password : '••••••••••••' }}
            </span>
            <button type="button" class="kdbx-icon-btn kdbx-icon-btn-sm" :title="revealedPassword.has(row.index) ? '隐藏' : '显示'" @click="toggleReveal(row.index)">
              <UiIcon :name="revealedPassword.has(row.index) ? 'eye-off' : 'eye'" :size="11" />
            </button>
            <button type="button" class="kdbx-icon-btn kdbx-icon-btn-sm" title="复制密码" @click="emit('copy', row.view.password, '历史密码', true)">
              <UiIcon name="copy" :size="11" />
            </button>
          </div>
          <div v-if="row.view.url" class="flex items-center gap-2">
            <span class="w-12 shrink-0 text-muted">网址</span>
            <span class="min-w-0 flex-1 truncate text-fg">{{ row.view.url }}</span>
          </div>
        </div>
      </div>
    </div>
    <template #footer>
      <span class="text-caption tabular-nums text-muted">共 {{ rows.length }} 个历史版本</span>
      <button type="button" class="launcher-btn ghost ml-auto" @click="emit('close')">关闭</button>
    </template>
  </UiDialog>
</template>
