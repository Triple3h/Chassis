<script setup lang="ts">
import { computed } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { formatRelative, type EntryView } from '../core/model'

const props = defineProps<{ entry: EntryView; items: EntryView[]; now: number }>()
const emit = defineEmits<{ (e: 'restore', index: number): void; (e: 'close'): void }>()

interface Row {
  index: number
  view: EntryView
  time: string
  relative: string
  fields: string[]
}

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
</script>

<template>
  <UiDialog title="历史版本" size="wide" subtitle="恢复会先把当前内容也推进历史，随时可以再换回来" @close="emit('close')">
    <div v-if="!rows.length" class="py-6 text-center text-[12.5px] text-muted">还没有历史版本</div>
    <div v-else class="border-t border-line">
      <div
        v-for="row in rows"
        :key="row.index"
        class="flex items-center gap-2 border-b border-line px-1 py-2 text-[12.5px]"
      >
        <UiIcon name="history" :size="13" class="shrink-0 text-muted" />
        <div class="min-w-0 flex-1">
          <div class="truncate">{{ row.view.title }}</div>
          <div class="truncate text-[11px] text-muted">
            {{ row.time }}（{{ row.relative }}）{{ row.fields.length ? ' · 变更：' + row.fields.join(' / ') : '' }}
          </div>
        </div>
        <button class="launcher-btn shrink-0" @click="emit('restore', row.index)">恢复此版本</button>
      </div>
    </div>
    <template #footer>
      <span class="text-[11px] text-muted">共 {{ rows.length }} 个历史版本</span>
      <button class="launcher-btn ghost ml-auto" @click="emit('close')">关闭</button>
    </template>
  </UiDialog>
</template>
