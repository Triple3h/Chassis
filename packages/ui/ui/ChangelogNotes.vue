<script setup lang="ts">
/**
 * 更新页的变更说明（notes）：分类标题 + 圆点条目 + 行内加粗 / 代码。
 *
 * 发布索引里的 notes 是 Keep a Changelog 片段（`### Changed` / `- …`），
 * 直接当纯文本塞进 `<p>` 会把换行压平、`###` / `**` 原样露出来。
 */
import { computed } from 'vue'
import { parseChangelog } from '../lib/changelog'

const props = defineProps<{ notes?: string | null }>()

const groups = computed(() => parseChangelog(props.notes))
</script>

<template>
  <div v-if="groups.length" class="mt-2 space-y-2 text-caption leading-normal text-faint">
    <div v-for="(group, groupIndex) in groups" :key="groupIndex">
      <div v-if="group.title" class="mb-1 text-caption font-medium text-muted">
        {{ group.title }}
      </div>
      <ul class="space-y-1">
        <li v-for="(item, itemIndex) in group.items" :key="itemIndex" class="flex gap-2">
          <span class="mt-2 size-[3px] shrink-0 rounded-full bg-accent/60" />
          <span class="min-w-0 break-words">
            <template v-for="(segment, segmentIndex) in item" :key="segmentIndex">
              <strong v-if="segment.bold" class="font-medium text-muted">{{ segment.text }}</strong>
              <code v-else-if="segment.code" class="rounded bg-hover px-1 py-px font-mono text-caption">{{ segment.text }}</code>
              <template v-else>{{ segment.text }}</template>
            </template>
          </span>
        </li>
      </ul>
    </div>
  </div>
</template>
