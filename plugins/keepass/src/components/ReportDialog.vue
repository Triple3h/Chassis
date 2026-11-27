<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import type { EntryView } from '../core/model'
import type { VaultReport } from '../core/report'

const props = defineProps<{ report: VaultReport; now: number }>()
const emit = defineEmits<{ (e: 'select', uuid: string): void; (e: 'close'): void }>()

type Tab = 'overview' | 'weak' | 'duplicates' | 'expired' | 'stale' | 'noTotp'

interface DuplicateRow {
  password: string
  entries: EntryView[]
}

const tab = ref<Tab>('overview')

const tabs = computed<Array<{ id: Tab; label: string; count: number }>>(() => [
  { id: 'overview', label: '概况', count: props.report.total },
  { id: 'weak', label: '弱口令', count: props.report.weak.length },
  { id: 'duplicates', label: '重复密码', count: props.report.duplicates.length },
  { id: 'expired', label: '已过期', count: props.report.expired.length },
  { id: 'stale', label: '长期未改', count: props.report.stale.length },
  { id: 'noTotp', label: '无两步验证', count: props.report.noTotp.length },
])

const duplicates = computed<DuplicateRow[]>(() => props.report.duplicates)

function listFor(id: Tab): EntryView[] {
  switch (id) {
    case 'weak':
      return props.report.weak
    case 'expired':
      return props.report.expired
    case 'stale':
      return props.report.stale
    case 'noTotp':
      return props.report.noTotp
    default:
      return []
  }
}

function ageText(entry: EntryView): string {
  if (!entry.updatedAt) return '未知'
  const days = Math.max(0, Math.round((props.now - entry.updatedAt) / 86400000))
  return days + ' 天前'
}
</script>

<template>
  <UiDialog title="安全报告" size="wide" subtitle="只在本机内存里统计，不会写盘" @close="emit('close')">
    <div class="flex flex-wrap items-center gap-1">
      <button
        v-for="item in tabs"
        :key="item.id"
        class="launcher-btn ghost"
        :class="tab === item.id ? 'bg-active text-fg' : ''"
        @click="tab = item.id"
      >
        {{ item.label }}
        <span class="ml-1 text-[11px] text-muted">{{ item.count }}</span>
      </button>
    </div>

    <div v-if="tab === 'overview'" class="mt-3 grid grid-cols-2 gap-2">
      <div class="rounded-lg border border-line bg-panel2 px-3 py-2">
        <div class="text-[11px] text-muted">条目总数</div>
        <div class="text-[19px] font-semibold tabular-nums">{{ report.total }}</div>
      </div>
      <div class="rounded-lg border border-line bg-panel2 px-3 py-2">
        <div class="text-[11px] text-muted">弱口令</div>
        <div class="text-[19px] font-semibold tabular-nums" :class="report.weak.length ? 'text-danger' : ''">
          {{ report.weak.length }}
        </div>
      </div>
      <div class="rounded-lg border border-line bg-panel2 px-3 py-2">
        <div class="text-[11px] text-muted">重复密码（共用同一密码的组数）</div>
        <div class="text-[19px] font-semibold tabular-nums">{{ report.duplicates.length }}</div>
      </div>
      <div class="rounded-lg border border-line bg-panel2 px-3 py-2">
        <div class="text-[11px] text-muted">已过期 / 长期未改</div>
        <div class="text-[19px] font-semibold tabular-nums">
          {{ report.expired.length }} / {{ report.stale.length }}
        </div>
      </div>
      <div class="col-span-2 flex items-center gap-2 rounded-lg border border-line bg-panel2 px-3 py-2 text-[11.5px] text-muted">
        <UiIcon name="shield-check" :size="14" class="shrink-0 text-accentink" />
        建议先处理「弱口令」和「重复密码」：同一个密码在多个站点复用，一处泄露会连带丢号。
      </div>
    </div>

    <div v-else-if="tab === 'duplicates'" class="mt-2">
      <div v-if="!duplicates.length" class="py-6 text-center text-[12.5px] text-muted">没有重复密码</div>
      <div v-for="(group, index) in duplicates" :key="index" class="mt-2 rounded-lg border border-line">
        <div class="flex items-center gap-1.5 border-b border-line px-2.5 py-1.5 text-[11px] text-muted">
          <UiIcon name="copy" :size="12" />
          {{ group.entries.length }} 个条目共用同一密码
        </div>
        <button
          v-for="entry in group.entries"
          :key="entry.uuid"
          class="flex w-full items-center gap-2 border-b border-line/60 px-2.5 py-1.5 text-left last:border-b-0 hover:bg-hover"
          @click="emit('select', entry.uuid)"
        >
          <span class="min-w-0 flex-1 truncate text-[12.5px]">{{ entry.title }}</span>
          <span class="shrink-0 text-[11px] text-muted">{{ entry.groupPath }}</span>
        </button>
      </div>
    </div>

    <div v-else class="mt-2">
      <div v-if="!listFor(tab).length" class="py-6 text-center text-[12.5px] text-muted">这个分类没有条目</div>
      <div v-else class="border-t border-line">
        <button
          v-for="entry in listFor(tab)"
          :key="entry.uuid"
          class="flex w-full items-center gap-2 border-b border-line/60 px-2.5 py-1.5 text-left hover:bg-hover"
          @click="emit('select', entry.uuid)"
        >
          <span class="min-w-0 flex-1 truncate text-[12.5px]">{{ entry.title }}</span>
          <span class="shrink-0 text-[11px] text-muted">{{ entry.groupPath }}</span>
          <span class="shrink-0 text-[11px] text-faint">{{ ageText(entry) }}</span>
        </button>
      </div>
    </div>

    <template #footer>
      <span class="text-[11px] text-muted">点击条目可跳回密码库</span>
      <button class="launcher-btn ghost ml-auto" @click="emit('close')">关闭</button>
    </template>
  </UiDialog>
</template>
