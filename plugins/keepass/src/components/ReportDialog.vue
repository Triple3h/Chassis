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
    <div class="launcher-tabbar -mx-5 -mt-4 mb-3">
      <button
        v-for="item in tabs"
        :key="item.id"
        type="button"
        class="launcher-tab"
        :class="tab === item.id ? 'is-active' : ''"
        @click="tab = item.id"
      >
        <span>{{ item.label }}</span>
        <span class="launcher-tab-n">{{ item.count }}</span>
      </button>
    </div>

    <div v-if="tab === 'overview'" class="grid grid-cols-2 gap-2">
      <div class="rounded-lg border border-line bg-panel2 px-3 py-2.5">
        <div class="text-caption text-muted">条目总数</div>
        <div class="text-hero font-semibold tabular-nums">{{ report.total }}</div>
      </div>
      <button
        type="button"
        class="rounded-lg border border-line bg-panel2 px-3 py-2.5 text-left hover:bg-hover"
        @click="tab = 'weak'"
      >
        <div class="text-caption text-muted">弱口令</div>
        <div class="text-hero font-semibold tabular-nums" :class="report.weak.length ? 'text-danger' : 'text-success'">
          {{ report.weak.length }}
        </div>
      </button>
      <button
        type="button"
        class="rounded-lg border border-line bg-panel2 px-3 py-2.5 text-left hover:bg-hover"
        @click="tab = 'duplicates'"
      >
        <div class="text-caption text-muted">重复密码（共用同一密码的组数）</div>
        <div class="text-hero font-semibold tabular-nums" :class="report.duplicates.length ? 'text-warn' : ''">
          {{ report.duplicates.length }}
        </div>
      </button>
      <button
        type="button"
        class="rounded-lg border border-line bg-panel2 px-3 py-2.5 text-left hover:bg-hover"
        @click="tab = report.expired.length ? 'expired' : 'stale'"
      >
        <div class="text-caption text-muted">已过期 / 长期未改</div>
        <div class="text-hero font-semibold tabular-nums">
          {{ report.expired.length }} / {{ report.stale.length }}
        </div>
      </button>
      <div class="col-span-2 flex items-center gap-2 rounded-lg border border-line bg-panel2 px-3 py-2.5 text-caption text-muted">
        <UiIcon name="shield-check" :size="14" class="shrink-0 text-accentink" />
        建议优先处理「弱口令」和「重复密码」：同一密码在多个站点复用，一处泄露会连带丢号。
      </div>
    </div>

    <div v-else-if="tab === 'duplicates'">
      <div v-if="!duplicates.length" class="py-6 text-center text-ui text-muted">没有重复密码</div>
      <div v-for="(group, index) in duplicates" :key="index" class="mt-2 rounded-lg border border-line">
        <div class="flex items-center gap-2 border-b border-line px-3 py-2 text-caption text-muted">
          <UiIcon name="copy" :size="12" />
          {{ group.entries.length }} 个条目共用同一密码
        </div>
        <button
          v-for="entry in group.entries"
          :key="entry.uuid"
          type="button"
          class="flex w-full items-center gap-2 border-b border-line/60 px-3 py-2 text-left last:border-b-0 hover:bg-hover"
          @click="emit('select', entry.uuid)"
        >
          <span class="min-w-0 flex-1 truncate text-ui">{{ entry.title }}</span>
          <span class="shrink-0 text-caption text-muted">{{ entry.groupPath }}</span>
        </button>
      </div>
    </div>

    <div v-else>
      <div v-if="!listFor(tab).length" class="py-6 text-center text-ui text-muted">这个分类没有条目</div>
      <div v-else class="border-t border-line">
        <button
          v-for="entry in listFor(tab)"
          :key="entry.uuid"
          type="button"
          class="flex w-full items-center gap-2 border-b border-line/60 px-3 py-2 text-left hover:bg-hover"
          @click="emit('select', entry.uuid)"
        >
          <span class="min-w-0 flex-1 truncate text-ui">{{ entry.title }}</span>
          <span class="shrink-0 text-caption text-muted">{{ entry.groupPath }}</span>
          <span class="shrink-0 text-caption tabular-nums text-faint">{{ ageText(entry) }}</span>
        </button>
      </div>
    </div>

    <template #footer>
      <span class="text-caption text-muted">点击卡片或条目可跳转处理</span>
      <button type="button" class="launcher-btn ghost ml-auto" @click="emit('close')">关闭</button>
    </template>
  </UiDialog>
</template>
