<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { formatRelative, type EntryView, type GroupView } from '../core/model'
import { iconNameById } from '../core/icons'
import { evaluatePasswordStrength, tokenizePassword } from '../core/password'

interface TotpView {
  code: string
  secondsLeft: number
  period: number
}

const props = defineProps<{
  entry: EntryView | null
  group: GroupView | null
  groupTone?: number | null
  usageCount?: number
  /** 分组摘要里显示的名字（根组显示「全部条目」） */
  groupTitle: string
  isRootGroup: boolean
  isSmartScope?: boolean
  /** 回收站里不许新建 */
  readonlyGroup?: boolean
  isRecycle?: boolean
  duplicateCount?: number
  totp: TotpView | null
  now: number
}>()

const emit = defineEmits<{
  (e: 'copy', value: string, label: string, secret: boolean): void
  (e: 'edit'): void
  (e: 'remove'): void
  (e: 'restore'): void
  (e: 'remove-permanent'): void
  (e: 'open', url: string): void
  (e: 'new-entry'): void
  (e: 'rename-group'): void
  (e: 'delete-group'): void
  (e: 'history'): void
  (e: 'export-attachment', name: string): void
  (e: 'filter-tag', tag: string): void
  (e: 'reveal'): void
}>()

const revealed = ref<Set<string>>(new Set())
const copiedKey = ref('')
let copiedTimer = 0

watch(
  () => props.entry?.uuid,
  () => {
    revealed.value = new Set()
    copiedKey.value = ''
    window.clearTimeout(copiedTimer)
  },
)

onUnmounted(() => {
  window.clearTimeout(copiedTimer)
})

function triggerCopy(key: string, value: string, label: string, secret: boolean): void {
  if (!value) return
  emit('copy', value, label, secret)
  copiedKey.value = key
  window.clearTimeout(copiedTimer)
  copiedTimer = window.setTimeout(() => {
    copiedKey.value = ''
  }, 1500)
}

interface Row {
  key: string
  label: string
  value: string
  secret: boolean
  url: boolean
  isPassword?: boolean
}

const rows = computed<Row[]>(() => {
  const entry = props.entry
  if (!entry) return []
  const out: Row[] = []
  if (entry.username) out.push({ key: 'UserName', label: '用户名', value: entry.username, secret: false, url: false })
  if (entry.password) out.push({ key: 'Password', label: '密码', value: entry.password, secret: true, url: false, isPassword: true })
  if (entry.url) out.push({ key: 'URL', label: '网址', value: entry.url, secret: false, url: true })
  for (const field of entry.custom) {
    out.push({ key: 'custom:' + field.key, label: field.key, value: field.value, secret: field.secret, url: false })
  }
  return out
})

const passwordTokens = computed(() => tokenizePassword(props.entry?.password ?? ''))
const passwordStrength = computed(() => evaluatePasswordStrength(props.entry?.password ?? ''))

const strengthTextClass = computed(() => {
  if (passwordStrength.value.tone === 'danger') return 'text-danger'
  if (passwordStrength.value.tone === 'warn') return 'text-warn'
  if (passwordStrength.value.tone === 'success') return 'text-success'
  return 'text-muted'
})

const strengthSegClass = computed(() => {
  if (passwordStrength.value.tone === 'danger') return 'is-danger'
  if (passwordStrength.value.tone === 'warn') return 'is-warn'
  if (passwordStrength.value.tone === 'success') return 'is-success'
  return ''
})

/** 面包屑最多显示尾段两层，前面用省略号收掉 */
const breadcrumb = computed<string[]>(() => {
  const path = props.entry?.groupPath ?? ''
  const parts = path.split(' / ').filter(Boolean)
  return parts.length > 2 ? ['…', ...parts.slice(-2)] : parts
})

const initial = computed(() => (props.entry ? props.entry.title.trim().slice(0, 1).toUpperCase() || '·' : ''))

const formattedTotp = computed(() => {
  const code = props.totp?.code ?? ''
  if (code.length === 6) return code.slice(0, 3) + ' ' + code.slice(3)
  if (code.length === 8) return code.slice(0, 4) + ' ' + code.slice(4)
  return code
})

const RING_CIRCUMFERENCE = 65.97
const totpRingOffset = computed(() => {
  const totp = props.totp
  if (!totp || !totp.period) return 0
  const ratio = Math.max(0, Math.min(1, totp.secondsLeft / totp.period))
  return RING_CIRCUMFERENCE * (1 - ratio)
})

const updatedText = computed(() => (props.entry ? formatRelative(props.entry.updatedAt, props.now) : ''))
const createdText = computed(() => (props.entry ? formatRelative(props.entry.createdAt, props.now) : ''))
const expired = computed(
  () => props.entry?.expires === true && props.entry.expiryTime > 0 && props.entry.expiryTime < props.now,
)
const expiryText = computed(() => {
  if (!props.entry?.expires || !props.entry.expiryTime) return ''
  return new Date(props.entry.expiryTime).toLocaleDateString('zh-CN')
})

function formatBytes(size: number): string {
  if (size < 1024) return size + ' B'
  if (size < 1024 * 1024) return (size / 1024).toFixed(0) + ' KB'
  return (size / 1024 / 1024).toFixed(1) + ' MB'
}

function isRevealed(key: string): boolean {
  return revealed.value.has(key)
}

function toggle(key: string): void {
  const next = new Set(revealed.value)
  if (next.has(key)) {
    next.delete(key)
  } else {
    next.add(key)
    emit('reveal')
  }
  revealed.value = next
}

function masked(value: string): string {
  return '•'.repeat(Math.min(16, Math.max(8, value.length)))
}
</script>

<template>
  <aside class="kdbx-detail flex min-w-0 flex-col border-l border-line">
    <template v-if="entry">
      <header class="flex shrink-0 items-start gap-3 border-b border-line px-4 py-3">
        <span
          class="grid h-10 w-10 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-title font-semibold text-accentink"
        >
          <UiIcon v-if="entry.icon > 0 && iconNameById(entry.icon)" :name="iconNameById(entry.icon)!" :size="18" />
          <template v-else>{{ initial }}</template>
        </span>
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-title font-semibold text-fg">{{ entry.title }}</h2>
          <div class="mt-0.5 flex min-w-0 flex-wrap items-center gap-1 text-caption text-muted">
            <span
              v-if="groupTone !== null && groupTone !== undefined"
              class="kdbx-group-dot"
              :class="'kdbx-group-tone-' + groupTone"
              aria-hidden="true"
            />
            <template v-for="(part, index) in breadcrumb" :key="index">
              <UiIcon v-if="index" name="chevron-right" :size="10" class="shrink-0 text-faint" />
              <span class="truncate">{{ part }}</span>
            </template>
            <span v-if="isRecycle" class="launcher-chip ml-1">回收站</span>
            <span v-if="expired" class="rounded-full bg-delbg px-2 py-0.5 text-micro font-medium text-delfg">
              已过期
            </span>
          </div>
        </div>
      </header>

      <div class="kdbx-pane flex flex-col gap-3 px-4 py-3">
        <!-- 两步验证实时卡片 -->
        <button
          v-if="totp"
          type="button"
          class="kdbx-card flex w-full items-center gap-3 px-3 py-2.5 text-left hover:bg-hover"
          title="点击复制验证码"
          @click="triggerCopy('totp', totp.code, '验证码', true)"
        >
          <div class="min-w-0 flex-1">
            <div class="text-caption text-muted">两步验证 (TOTP)</div>
            <div class="kdbx-code mt-0.5 text-hero font-semibold leading-6 text-fg">{{ formattedTotp }}</div>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <svg width="26" height="26" viewBox="0 0 26 26" aria-hidden="true">
              <circle
                cx="13"
                cy="13"
                r="10.5"
                fill="none"
                stroke="var(--launcher-line)"
                stroke-width="2"
              />
              <circle
                cx="13"
                cy="13"
                r="10.5"
                fill="none"
                :stroke="totp.secondsLeft <= 5 ? 'var(--launcher-danger)' : 'var(--launcher-accent)'"
                stroke-width="2"
                stroke-linecap="round"
                :stroke-dasharray="RING_CIRCUMFERENCE"
                :stroke-dashoffset="totpRingOffset"
                transform="rotate(-90 13 13)"
              />
            </svg>
            <span
              class="w-7 text-right font-mono text-caption font-medium tabular-nums"
              :class="totp.secondsLeft <= 5 ? 'text-danger' : 'text-muted'"
            >
              {{ totp.secondsLeft }}s
            </span>
            <UiIcon
              :name="copiedKey === 'totp' ? 'check' : 'copy'"
              :size="14"
              :class="copiedKey === 'totp' ? 'text-success' : 'text-muted'"
            />
          </div>
        </button>

        <!-- 凭据与字段分组卡片 -->
        <div v-if="rows.length" class="kdbx-card divide-y divide-line">
          <div v-for="row in rows" :key="row.key" class="px-3 py-2.5">
            <div class="flex items-start gap-2">
              <div class="min-w-0 flex-1">
                <div class="text-caption text-muted">{{ row.label }}</div>
                <div
                  v-if="row.isPassword && isRevealed(row.key)"
                  class="mt-0.5 select-all break-all font-mono text-ui leading-5"
                >
                  <span
                    v-for="(tok, idx) in passwordTokens"
                    :key="idx"
                    :class="
                      tok.kind === 'digit'
                        ? 'kdbx-tok-digit'
                        : tok.kind === 'symbol'
                          ? 'kdbx-tok-symbol'
                          : 'kdbx-tok-letter'
                    "
                  >{{ tok.text }}</span>
                </div>
                <div
                  v-else
                  class="mt-0.5 select-all break-all text-ui leading-5"
                  :class="row.secret && !isRevealed(row.key) ? 'kdbx-mask text-muted' : 'text-fg'"
                >
                  {{ row.secret && !isRevealed(row.key) ? masked(row.value) : row.value }}
                </div>
              </div>

              <div class="flex shrink-0 items-center gap-0.5 pt-0.5">
                <button
                  v-if="row.url"
                  type="button"
                  class="kdbx-icon-btn"
                  title="在浏览器中打开"
                  aria-label="在浏览器中打开"
                  @click="emit('open', row.value)"
                >
                  <UiIcon name="external" :size="13" />
                </button>
                <button
                  v-if="row.secret"
                  type="button"
                  class="kdbx-icon-btn"
                  :title="isRevealed(row.key) ? '隐藏' : '显示'"
                  :aria-label="isRevealed(row.key) ? '隐藏' : '显示'"
                  @click="toggle(row.key)"
                >
                  <UiIcon :name="isRevealed(row.key) ? 'eye-off' : 'eye'" :size="13" />
                </button>
                <button
                  type="button"
                  class="kdbx-icon-btn"
                  :class="copiedKey === row.key ? 'is-success' : ''"
                  :title="'复制' + row.label"
                  :aria-label="'复制' + row.label"
                  @click="triggerCopy(row.key, row.value, row.label, row.secret)"
                >
                  <UiIcon :name="copiedKey === row.key ? 'check' : 'copy'" :size="13" />
                </button>
              </div>
            </div>

            <!-- 密码强度与复用提示 -->
            <div v-if="row.isPassword" class="mt-2 flex items-center gap-2">
              <div class="flex w-20 shrink-0 items-center gap-1" aria-hidden="true">
                <span
                  v-for="seg in 4"
                  :key="seg"
                  class="kdbx-meter-seg"
                  :class="seg <= passwordStrength.score ? strengthSegClass : ''"
                />
              </div>
              <span class="text-caption tabular-nums" :class="strengthTextClass">
                {{ passwordStrength.label }}
              </span>
              <span v-if="(duplicateCount ?? 0) > 1" class="text-caption text-warn">
                · 与另外 {{ (duplicateCount ?? 1) - 1 }} 条复用
              </span>
            </div>
          </div>
        </div>

        <!-- 标签 -->
        <div v-if="entry.tags.length" class="flex flex-wrap gap-1.5">
          <button
            v-for="tag in entry.tags"
            :key="tag"
            type="button"
            class="launcher-chip hover:text-fg"
            :title="'按标签筛选：' + tag"
            @click="emit('filter-tag', tag)"
          >
            {{ tag }}
          </button>
        </div>

        <!-- 备注 -->
        <div v-if="entry.notes" class="kdbx-card p-3">
          <div class="flex items-center justify-between gap-2">
            <span class="text-caption text-muted">备注</span>
            <button
              type="button"
              class="kdbx-icon-btn kdbx-icon-btn-sm"
              :class="copiedKey === 'notes' ? 'is-success' : ''"
              title="复制备注"
              aria-label="复制备注"
              @click="triggerCopy('notes', entry.notes, '备注', false)"
            >
              <UiIcon :name="copiedKey === 'notes' ? 'check' : 'copy'" :size="12" />
            </button>
          </div>
          <p class="mt-1 whitespace-pre-wrap break-words text-ui leading-5 text-fg">{{ entry.notes }}</p>
        </div>

        <!-- 附件 -->
        <div v-if="entry.attachments.length" class="kdbx-card divide-y divide-line">
          <div class="px-3 py-2 text-caption text-muted">附件（{{ entry.attachments.length }}）</div>
          <div
            v-for="item in entry.attachments"
            :key="item.name"
            class="flex items-center gap-2 px-3 py-2 text-ui"
          >
            <UiIcon name="file" :size="13" class="shrink-0 text-muted" />
            <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
            <span class="shrink-0 text-caption tabular-nums text-faint">{{ formatBytes(item.size) }}</span>
            <button
              type="button"
              class="kdbx-icon-btn kdbx-icon-btn-sm"
              title="导出附件"
              aria-label="导出附件"
              @click="emit('export-attachment', item.name)"
            >
              <UiIcon name="download" :size="12" />
            </button>
          </div>
        </div>

        <!-- 过期与时间元信息 -->
        <div v-if="entry.expires && entry.expiryTime" class="flex items-center gap-2 text-caption">
          <UiIcon name="timer" :size="12" :class="expired ? 'text-danger' : 'text-muted'" />
          <span :class="expired ? 'text-danger' : 'text-muted'">
            {{ expired ? '已过期' : '过期时间' }} · {{ expiryText }}
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-muted">
          <span class="whitespace-nowrap">修改于 {{ updatedText }}</span>
          <span class="whitespace-nowrap">创建于 {{ createdText }}</span>
          <span v-if="(usageCount ?? 0) > 0" class="whitespace-nowrap tabular-nums">使用 {{ usageCount }} 次</span>
          <button
            type="button"
            class="launcher-btn ghost ml-auto"
            title="复制全部字段"
            @click="
              triggerCopy(
                'all',
                [entry.title, entry.username, entry.password, entry.url, entry.notes].filter(Boolean).join('\n'),
                '条目内容',
                true,
              )
            "
          >
            <UiIcon :name="copiedKey === 'all' ? 'check' : 'copy'" :size="12" />
            复制全部
          </button>
        </div>
      </div>

      <!-- 底部粘性主操作栏 -->
      <footer class="flex shrink-0 items-center gap-2 border-t border-line px-4 py-3">
        <template v-if="isRecycle">
          <button type="button" class="launcher-btn primary flex-1 justify-center" @click="emit('restore')">
            <UiIcon name="refresh" :size="13" />
            恢复条目
          </button>
          <button type="button" class="launcher-btn ghost danger" @click="emit('remove-permanent')">
            <UiIcon name="trash" :size="13" />
            永久删除
          </button>
        </template>
        <template v-else>
          <button type="button" class="launcher-btn primary flex-1 justify-center" @click="emit('edit')">
            <UiIcon name="pencil" :size="13" />
            编辑
          </button>
          <button
            v-if="entry.historyCount > 0"
            type="button"
            class="launcher-btn"
            :title="'查看历史版本（' + entry.historyCount + '）'"
            @click="emit('history')"
          >
            <UiIcon name="history" :size="13" />
            <span class="tabular-nums">{{ entry.historyCount }}</span>
          </button>
          <button
            type="button"
            class="kdbx-icon-btn is-danger"
            title="移入回收站"
            aria-label="移入回收站"
            @click="emit('remove')"
          >
            <UiIcon name="trash" :size="14" />
          </button>
        </template>
      </footer>
    </template>

    <template v-else>
      <header class="flex shrink-0 items-start gap-3 border-b border-line px-4 py-3">
        <span
          class="grid h-10 w-10 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-accentink"
        >
          <UiIcon :name="isRecycle ? 'trash' : isSmartScope ? 'shield-check' : 'folder'" :size="18" />
        </span>
        <div class="min-w-0 flex-1">
          <h2 class="truncate text-title font-semibold text-fg">{{ groupTitle }}</h2>
          <p class="mt-0.5 truncate text-caption text-muted">
            {{ isSmartScope ? '智能视图' : group?.path ?? '' }}
          </p>
        </div>
      </header>
      <div class="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-4 text-center">
        <UiIcon name="folder" :size="32" class="text-faint" />
        <div class="text-body font-medium">{{ groupTitle }}</div>
        <div class="text-caption tabular-nums text-muted">{{ group?.total ?? 0 }} 个条目</div>
        <div class="mt-2 flex flex-wrap items-center justify-center gap-2">
          <button v-if="!readonlyGroup" type="button" class="launcher-btn primary" @click="emit('new-entry')">
            新建条目
          </button>
          <template v-if="!isRootGroup && !readonlyGroup && !isSmartScope">
            <button type="button" class="launcher-btn" @click="emit('rename-group')">重命名</button>
            <button type="button" class="launcher-btn ghost danger" @click="emit('delete-group')">删除分组</button>
          </template>
        </div>
      </div>
    </template>
  </aside>
</template>
