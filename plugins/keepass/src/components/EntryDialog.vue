<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { dialog as dialogApi } from '@launcher/api'
import type { AttachmentView, EntryDraft, EntryView, GroupOption } from '../core/model'
import { ENTRY_ICONS, iconNameById } from '../core/icons'
import { evaluatePasswordStrength } from '../core/password'
import type { GeneratorPrefs } from '../core/prefs'
import { parseOtp, totpCode } from '../core/totp'
import { readAnyFile } from '../core/vaultFile'
import PasswordGeneratorPanel from './PasswordGeneratorPanel.vue'

const ATTACHMENT_LIMIT = 8 * 1024 * 1024

const props = defineProps<{
  entry: EntryView | null
  groups: GroupOption[]
  defaultGroupId: string
  generatorPrefs: GeneratorPrefs
}>()

const emit = defineEmits<{
  (e: 'save', draft: EntryDraft): void
  (e: 'close'): void
  (e: 'update:generatorPrefs', value: GeneratorPrefs): void
  (e: 'copy', value: string, label: string, secret: boolean): void
}>()

function toLocalInput(ms: number): string {
  const date = new Date(ms)
  const pad = (value: number): string => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

const titleEl = ref<HTMLInputElement | null>(null)
const title = ref(props.entry?.title ?? '')
const groupId = ref(props.entry?.groupUuid ?? props.defaultGroupId)
const username = ref(props.entry?.username ?? '')
const password = ref(props.entry?.password ?? '')
const url = ref(props.entry?.url ?? '')
const notes = ref(props.entry?.notes ?? '')
const otp = ref(props.entry?.otp ?? '')
const tags = ref((props.entry?.tags ?? []).join(', '))
const icon = ref(props.entry?.icon ?? 0)
const expires = ref(props.entry?.expires ?? false)
const expiryTime = ref(
  toLocalInput(props.entry?.expiryTime || Date.now() + 30 * 24 * 60 * 60 * 1000),
)
const custom = ref(
  (props.entry?.custom ?? []).map((field) => ({ key: field.key, value: field.value, secret: field.secret })),
)
const existingAttachments = ref<AttachmentView[]>([...(props.entry?.attachments ?? [])])
const attachmentsRemove = ref<Set<string>>(new Set())
const attachmentsAdd = ref<Array<{ name: string; bytes: Uint8Array }>>([])
const attachmentBusy = ref(false)
const attachmentError = ref('')
const reveal = ref(false)
const iconPickerOpen = ref(false)
const generatorOpen = ref(false)
const generatorAutoSync = ref(false)
const showCustom = ref((props.entry?.custom.length ?? 0) > 0)
const showAttachments = ref((props.entry?.attachments.length ?? 0) > 0)
const showExpiry = ref(props.entry?.expires ?? false)
const totpPreview = ref('')
const error = ref('')

const groupChoices = computed(() => props.groups.map((group) => ({ value: group.id, label: group.label })))
const heading = computed(() => (props.entry ? '编辑条目' : '新建条目'))
const keptAttachments = computed(() => existingAttachments.value.filter((item) => !attachmentsRemove.value.has(item.name)))
const currentIconName = computed(() => iconNameById(icon.value) ?? 'key')
const passwordStrength = computed(() => evaluatePasswordStrength(password.value))
const parsedTags = computed(() =>
  tags.value
    .split(/[,，]/)
    .map((item) => item.trim())
    .filter(Boolean),
)
const otpParsed = computed(() => {
  const raw = otp.value.trim()
  if (!raw) return null
  return parseOtp(raw)
})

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

let totpReq = 0
watch(
  otp,
  async (val) => {
    const raw = val.trim()
    const params = raw ? parseOtp(raw) : null
    if (!params) {
      totpPreview.value = ''
      return
    }
    const req = ++totpReq
    try {
      const code = await totpCode(params, Date.now())
      if (req !== totpReq) return
      totpPreview.value = code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code
    } catch {
      if (req === totpReq) totpPreview.value = ''
    }
  },
  { immediate: true },
)

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  // 若抽屉内有打开的自绘下拉菜单，先把 Escape 让给它收起菜单
  if (document.querySelector('.launcher-menu[role="listbox"]')) return
  event.preventDefault()
  event.stopPropagation()
  emit('close')
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown, true)
  if (!props.entry) {
    void nextTick(() => titleEl.value?.focus())
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown, true)
})

function formatBytes(size: number): string {
  if (size < 1024) return size + ' B'
  if (size < 1024 * 1024) return (size / 1024).toFixed(0) + ' KB'
  return (size / 1024 / 1024).toFixed(1) + ' MB'
}

function toggleGenerator(): void {
  if (generatorOpen.value) {
    generatorOpen.value = false
    return
  }
  generatorAutoSync.value = !password.value
  generatorOpen.value = true
  if (generatorAutoSync.value) reveal.value = true
}

function onGenerated(value: string): void {
  password.value = value
  reveal.value = true
  error.value = ''
}

function applyGenerated(value: string): void {
  password.value = value
  reveal.value = true
  generatorOpen.value = false
  error.value = ''
}

function addField(): void {
  showCustom.value = true
  custom.value = [...custom.value, { key: '', value: '', secret: false }]
}

function removeField(index: number): void {
  custom.value = custom.value.filter((_, item) => item !== index)
}

function toggleFieldSecret(index: number): void {
  const field = custom.value[index]
  if (field) field.secret = !field.secret
}

function enableExpiry(): void {
  showExpiry.value = true
  expires.value = true
}

async function pickAttachment(): Promise<void> {
  if (attachmentBusy.value) return
  showAttachments.value = true
  attachmentError.value = ''
  try {
    const path = await dialogApi.pickFile({ title: '添加附件' })
    if (!path) return
    attachmentBusy.value = true
    const { bytes } = await readAnyFile(path, ATTACHMENT_LIMIT)
    const name = path.split(/[\\/]/).pop() || '附件'
    attachmentsRemove.value.delete(name)
    attachmentsAdd.value = [...attachmentsAdd.value.filter((item) => item.name !== name), { name, bytes }]
  } catch (err) {
    attachmentError.value = err instanceof Error ? err.message : String(err)
  } finally {
    attachmentBusy.value = false
  }
}

function dropExisting(name: string): void {
  const next = new Set(attachmentsRemove.value)
  next.add(name)
  attachmentsRemove.value = next
}

function dropAdded(name: string): void {
  attachmentsAdd.value = attachmentsAdd.value.filter((item) => item.name !== name)
}

function submit(): void {
  const seen = new Set<string>()
  const fields: Array<{ key: string; value: string; secret: boolean }> = []
  for (const field of custom.value) {
    const key = field.key.trim()
    if (!key || !field.value) continue
    const lower = key.toLowerCase()
    if (['title', 'username', 'password', 'url', 'notes', 'otp'].includes(lower) || seen.has(lower)) continue
    seen.add(lower)
    fields.push({ key, value: field.value, secret: field.secret })
  }
  if (!groupId.value) {
    error.value = '请选择分组'
    return
  }
  emit('save', {
    uuid: props.entry?.uuid,
    title: title.value.trim() || '未命名条目',
    username: username.value,
    password: password.value,
    url: url.value,
    notes: notes.value,
    otp: otp.value.trim(),
    tags: parsedTags.value,
    groupId: groupId.value,
    icon: icon.value,
    expires: expires.value,
    expiryTime: expires.value ? new Date(expiryTime.value).getTime() || 0 : 0,
    custom: fields,
    attachmentsAdd: attachmentsAdd.value,
    attachmentsRemove: [...attachmentsRemove.value],
  })
}
</script>

<template>
  <div class="kdbx-drawer-backdrop" @click.self="emit('close')">
    <div
      class="kdbx-drawer-panel"
      role="dialog"
      aria-modal="true"
      :aria-label="heading"
    >
      <header class="flex shrink-0 items-center justify-between gap-3 border-b border-line px-5 py-3.5">
        <div class="min-w-0 flex-1">
          <div class="truncate text-title font-semibold text-fg">{{ heading }}</div>
          <div class="mt-0.5 text-caption text-muted">确认保存后自动写入并备份上一版</div>
        </div>
        <button type="button" class="kdbx-icon-btn" title="关闭 (Esc)" aria-label="关闭" @click="emit('close')">
          <UiIcon name="close" :size="14" />
        </button>
      </header>

      <form
        class="flex min-h-0 flex-1 flex-col"
        @submit.prevent="submit"
        @keydown.meta.enter.prevent="submit"
        @keydown.ctrl.enter.prevent="submit"
      >
        <div class="kdbx-pane flex flex-col gap-3.5 px-5 py-4">
          <!-- 身份与所属分组 -->
          <div class="flex flex-col gap-2">
            <div class="flex items-center gap-2">
              <button
                type="button"
                class="grid h-9 w-9 shrink-0 place-items-center rounded-md border border-line bg-panel2 text-accentink hover:bg-hover"
                :title="iconPickerOpen ? '收起图标' : '更换图标'"
                @click="iconPickerOpen = !iconPickerOpen"
              >
                <UiIcon :name="currentIconName" :size="16" />
              </button>
              <input
                ref="titleEl"
                v-model="title"
                class="launcher-input min-w-0 flex-1"
                placeholder="条目标题（如：GitHub、公司邮箱）"
                spellcheck="false"
              />
              <UiSelect v-model="groupId" :options="groupChoices" class="w-36 shrink-0" />
            </div>

            <div v-if="iconPickerOpen" class="kdbx-card flex flex-wrap gap-1 p-2">
              <button
                v-for="choice in ENTRY_ICONS"
                :key="choice.id"
                type="button"
                class="grid h-7 w-7 place-items-center rounded-sm border text-muted hover:bg-hover hover:text-fg"
                :class="icon === choice.id ? 'border-line bg-active text-accentink' : 'border-transparent'"
                :title="choice.label"
                @click="icon = choice.id; iconPickerOpen = false"
              >
                <UiIcon :name="choice.name" :size="14" />
              </button>
            </div>
          </div>

          <!-- 凭据卡片（纵向标签更适配右侧抽屉宽度） -->
          <div class="kdbx-card flex flex-col gap-3 p-3.5">
            <label class="flex flex-col gap-1">
              <span class="text-caption text-muted">用户名</span>
              <input v-model="username" class="launcher-input bg-panelstrong" placeholder="登录名 / 邮箱 / 手机号" spellcheck="false" />
            </label>

            <div class="flex flex-col gap-1.5">
              <label class="text-caption text-muted">密码</label>
              <div class="flex items-center gap-2">
                <div class="relative min-w-0 flex-1">
                  <input
                    v-model="password"
                    :type="reveal ? 'text' : 'password'"
                    class="launcher-input w-full bg-panelstrong pr-9 font-mono"
                    placeholder="输入或随机生成强密码"
                    spellcheck="false"
                    autocomplete="off"
                  />
                  <button
                    type="button"
                    class="kdbx-icon-btn kdbx-icon-btn-sm absolute right-1.5 top-1/2 -translate-y-1/2"
                    :title="reveal ? '隐藏密码' : '显示密码'"
                    @click="reveal = !reveal"
                  >
                    <UiIcon :name="reveal ? 'eye-off' : 'eye'" :size="13" />
                  </button>
                </div>
                <button
                  type="button"
                  class="launcher-btn shrink-0"
                  :class="generatorOpen ? 'bg-active text-accentink' : ''"
                  @click="toggleGenerator"
                >
                  <UiIcon name="wand" :size="13" />
                  {{ generatorOpen ? '收起' : '随机生成' }}
                </button>
              </div>

              <div v-if="password" class="flex items-center gap-2 pt-0.5">
                <div class="flex flex-1 items-center gap-1" aria-hidden="true">
                  <span
                    v-for="seg in 4"
                    :key="seg"
                    class="kdbx-meter-seg"
                    :class="seg <= passwordStrength.score ? strengthSegClass : ''"
                  />
                </div>
                <span class="shrink-0 text-caption font-medium tabular-nums" :class="strengthTextClass">
                  {{ passwordStrength.label }} · ~{{ passwordStrength.entropyBits }} bit
                </span>
              </div>

              <PasswordGeneratorPanel
                v-if="generatorOpen"
                :model-value="generatorPrefs"
                mode="inline"
                :auto-sync="generatorAutoSync"
                @update:model-value="emit('update:generatorPrefs', $event)"
                @generated="onGenerated"
                @apply="applyGenerated"
                @keep="generatorOpen = false"
                @copy="emit('copy', $event, '密码', true)"
              />
            </div>

            <label class="flex flex-col gap-1">
              <span class="text-caption text-muted">网址</span>
              <input v-model="url" class="launcher-input bg-panelstrong" placeholder="https://" spellcheck="false" />
            </label>

            <div class="flex flex-col gap-1">
              <label class="text-caption text-muted">两步验证</label>
              <input
                v-model="otp"
                class="launcher-input bg-panelstrong font-mono"
                placeholder="otpauth://totp/... 或 Base32 密钥（可选）"
                spellcheck="false"
              />
              <div v-if="otp.trim()" class="flex items-center gap-2 text-caption">
                <template v-if="otpParsed">
                  <UiIcon name="shield-check" :size="12" class="text-success" />
                  <span class="text-success">密钥有效</span>
                  <span v-if="totpPreview" class="font-mono font-semibold tabular-nums text-fg">{{ totpPreview }}</span>
                </template>
                <template v-else>
                  <UiIcon name="alert" :size="12" class="text-danger" />
                  <span class="text-danger">无法识别，请填 Base32 密钥或 otpauth://totp/ 链接</span>
                </template>
              </div>
            </div>
          </div>

          <!-- 标签与备注 -->
          <div class="flex flex-col gap-3 px-0.5">
            <div class="flex flex-col gap-1.5">
              <label class="text-caption text-muted">标签</label>
              <input v-model="tags" class="launcher-input" placeholder="用逗号分隔，如：工作, 重要" spellcheck="false" />
              <div v-if="parsedTags.length" class="flex flex-wrap gap-1">
                <span v-for="tag in parsedTags" :key="tag" class="launcher-chip">{{ tag }}</span>
              </div>
            </div>

            <label class="flex flex-col gap-1">
              <span class="text-caption text-muted">备注</span>
              <textarea
                v-model="notes"
                class="launcher-input min-h-20 resize-y"
                rows="4"
                placeholder="恢复码、密保提示或其他说明"
                spellcheck="false"
              />
            </label>
          </div>

          <!-- 可选扩展区：按需展开 -->
          <div class="flex flex-col gap-2.5 border-t border-line pt-3 pb-2">
            <!-- 过期时间 -->
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-caption text-muted">过期时间</span>
              <template v-if="showExpiry || expires">
                <label class="ml-auto flex items-center gap-1.5 text-caption text-fg">
                  <input v-model="expires" type="checkbox" />
                  到期提醒
                </label>
                <input
                  v-if="expires"
                  v-model="expiryTime"
                  type="datetime-local"
                  class="launcher-input kdbx-input-compact w-48"
                />
              </template>
              <button v-else type="button" class="launcher-btn ghost ml-auto" @click="enableExpiry">
                <UiIcon name="timer" :size="12" />
                设置过期时间
              </button>
            </div>

            <!-- 自定义字段 -->
            <div>
              <div class="flex items-center gap-2">
                <span class="text-caption text-muted">自定义字段</span>
                <span v-if="custom.length" class="launcher-chip">{{ custom.length }}</span>
                <button type="button" class="launcher-btn ghost ml-auto" @click="addField">
                  <UiIcon name="plus" :size="12" />
                  添加字段
                </button>
              </div>
              <div v-if="showCustom && custom.length" class="mt-2 flex flex-col gap-2">
                <div v-for="(field, index) in custom" :key="index" class="flex items-center gap-2">
                  <input v-model="field.key" class="launcher-input kdbx-input-compact w-28 shrink-0" placeholder="字段名" spellcheck="false" />
                  <input
                    v-model="field.value"
                    class="launcher-input kdbx-input-compact min-w-0 flex-1"
                    :type="field.secret ? 'password' : 'text'"
                    placeholder="值"
                    spellcheck="false"
                  />
                  <button
                    type="button"
                    class="kdbx-icon-btn"
                    :class="field.secret ? 'is-active' : ''"
                    :title="field.secret ? '取消保密' : '标记为保密'"
                    @click="toggleFieldSecret(index)"
                  >
                    <UiIcon :name="field.secret ? 'lock' : 'unlock'" :size="13" />
                  </button>
                  <button type="button" class="kdbx-icon-btn is-danger" title="删除字段" @click="removeField(index)">
                    <UiIcon name="close" :size="13" />
                  </button>
                </div>
              </div>
            </div>

            <!-- 附件 -->
            <div>
              <div class="flex items-center gap-2">
                <span class="text-caption text-muted">附件</span>
                <span class="text-caption text-faint">单个 ≤ 8 MB</span>
                <button type="button" class="launcher-btn ghost ml-auto" :disabled="attachmentBusy" @click="pickAttachment">
                  <UiIcon name="upload" :size="12" />
                  添加附件
                </button>
              </div>
              <div v-if="attachmentError" class="mt-1 text-caption text-danger">{{ attachmentError }}</div>
              <div v-if="showAttachments && (keptAttachments.length || attachmentsAdd.length)" class="mt-1 flex flex-col gap-1">
                <div v-for="item in keptAttachments" :key="'keep:' + item.name" class="flex items-center gap-2 rounded-sm px-2 py-1 text-caption hover:bg-hover">
                  <UiIcon name="file" :size="12" class="shrink-0 text-muted" />
                  <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
                  <span class="shrink-0 text-caption tabular-nums text-faint">{{ formatBytes(item.size) }}</span>
                  <button type="button" class="kdbx-icon-btn kdbx-icon-btn-sm is-danger" title="移除附件" @click="dropExisting(item.name)">
                    <UiIcon name="close" :size="12" />
                  </button>
                </div>
                <div v-for="item in attachmentsAdd" :key="'add:' + item.name" class="flex items-center gap-2 rounded-sm px-2 py-1 text-caption hover:bg-hover">
                  <UiIcon name="upload" :size="12" class="shrink-0 text-accentink" />
                  <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
                  <span class="shrink-0 text-caption tabular-nums text-faint">{{ formatBytes(item.bytes.length) }} · 新增</span>
                  <button type="button" class="kdbx-icon-btn kdbx-icon-btn-sm is-danger" title="取消添加" @click="dropAdded(item.name)">
                    <UiIcon name="close" :size="12" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <p v-if="error" class="text-caption text-danger">{{ error }}</p>
        </div>

        <footer class="flex shrink-0 items-center gap-2 border-t border-line bg-panel px-5 py-3">
          <span class="text-caption text-muted">⌘Enter 保存</span>
          <button type="button" class="launcher-btn ghost ml-auto" @click="emit('close')">取消</button>
          <button type="submit" class="launcher-btn primary">保存</button>
        </footer>
      </form>
    </div>
  </div>
</template>
