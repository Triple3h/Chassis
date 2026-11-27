<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { formatRelative, type EntryView } from '../core/model'

interface TotpView {
  code: string
  secondsLeft: number
}

const props = defineProps<{ entry: EntryView; totp: TotpView | null; now: number }>()
const emit = defineEmits<{
  (e: 'copy', value: string, label: string, secret: boolean): void
  (e: 'edit'): void
  (e: 'remove'): void
  (e: 'open', url: string): void
}>()

const revealed = ref<Set<string>>(new Set())

watch(
  () => props.entry.uuid,
  () => {
    revealed.value = new Set()
  },
)

interface Row {
  key: string
  label: string
  value: string
  secret: boolean
  url: boolean
}

const rows = computed<Row[]>(() => {
  const entry = props.entry
  const out: Row[] = []
  if (entry.username) out.push({ key: 'UserName', label: '用户名', value: entry.username, secret: false, url: false })
  if (entry.password) out.push({ key: 'Password', label: '密码', value: entry.password, secret: true, url: false })
  if (entry.url) out.push({ key: 'URL', label: '网址', value: entry.url, secret: false, url: true })
  for (const field of entry.custom) {
    out.push({ key: 'custom:' + field.key, label: field.key, value: field.value, secret: field.secret, url: false })
  }
  return out
})

const formattedTotp = computed(() => {
  const code = props.totp?.code ?? ''
  if (code.length === 6) return code.slice(0, 3) + ' ' + code.slice(3)
  if (code.length === 8) return code.slice(0, 4) + ' ' + code.slice(4)
  return code
})

const updatedText = computed(() => formatRelative(props.entry.updatedAt, props.now))
const createdText = computed(() => formatRelative(props.entry.createdAt, props.now))

function isRevealed(key: string): boolean {
  return revealed.value.has(key)
}

function toggle(key: string): void {
  const next = new Set(revealed.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  revealed.value = next
}

function masked(value: string): string {
  return '•'.repeat(Math.min(16, Math.max(8, value.length)))
}
</script>

<template>
  <div class="launcher-scroll min-h-0 flex-1 overflow-y-auto">
    <div class="px-4 py-3">
      <div class="flex items-start gap-1.5">
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-[15px] font-semibold leading-6">{{ entry.title }}</h2>
          <p class="mt-0.5 truncate text-[11.5px] text-muted">{{ entry.groupPath }}</p>
        </div>
        <button class="launcher-btn ghost" title="编辑（⌘E）" @click="emit('edit')">
          <UiIcon name="pencil" :size="13" />
        </button>
        <button class="launcher-btn ghost danger" title="删除（移入回收站）" @click="emit('remove')">
          <UiIcon name="trash" :size="13" />
        </button>
      </div>

      <div v-if="entry.tags.length" class="mt-1.5 flex flex-wrap gap-1">
        <span v-for="tag in entry.tags" :key="tag" class="launcher-chip">{{ tag }}</span>
      </div>

      <div class="mt-3 border-t border-line">
        <div v-for="row in rows" :key="row.key" class="flex items-center gap-1.5 border-b border-line py-1.5">
          <span class="w-[70px] shrink-0 truncate text-[11px] text-muted">{{ row.label }}</span>
          <span
            class="min-w-0 flex-1 truncate text-[12.5px]"
            :class="row.secret && !isRevealed(row.key) ? 'kdbx-mask text-muted' : ''"
          >
            {{ row.secret && !isRevealed(row.key) ? masked(row.value) : row.value }}
          </span>
          <button v-if="row.url" class="launcher-btn ghost" title="打开网址" @click="emit('open', row.value)">
            <UiIcon name="external" :size="12" />
          </button>
          <button
            v-if="row.secret"
            class="launcher-btn ghost"
            :title="isRevealed(row.key) ? '隐藏' : '显示'"
            @click="toggle(row.key)"
          >
            <UiIcon :name="isRevealed(row.key) ? 'eye-off' : 'eye'" :size="12" />
          </button>
          <button class="launcher-btn ghost" title="复制" @click="emit('copy', row.value, row.label, row.secret)">
            <UiIcon name="copy" :size="12" />
          </button>
        </div>
      </div>

      <div v-if="totp" class="mt-2 flex items-center gap-2 rounded-lg border border-line bg-panel2 px-2.5 py-1.5">
        <UiIcon name="timer" :size="14" class="shrink-0 text-accentink" />
        <span class="text-[11px] text-muted">验证码</span>
        <button
          class="kdbx-code text-[15px] font-semibold"
          title="点击复制"
          @click="emit('copy', totp.code, '验证码', true)"
        >
          {{ formattedTotp }}
        </button>
        <span class="ml-auto text-[11px] text-faint">{{ totp.secondsLeft }} 秒</span>
      </div>

      <div v-if="entry.notes" class="mt-3">
        <div class="text-[11px] text-muted">备注</div>
        <p class="mt-1 whitespace-pre-wrap break-words text-[12px] leading-5">{{ entry.notes }}</p>
      </div>

      <div class="mt-3 flex items-center gap-2 text-[10.5px] text-faint">
        <span>修改于 {{ updatedText }}</span>
        <span>创建于 {{ createdText }}</span>
        <button
          class="launcher-btn ghost ml-auto"
          title="复制全部字段"
          @click="emit('copy', [entry.title, entry.username, entry.password, entry.url, entry.notes].filter(Boolean).join('\n'), '条目内容', true)"
        >
          <UiIcon name="copy" :size="12" />
          复制全部
        </button>
      </div>
    </div>
  </div>
</template>
