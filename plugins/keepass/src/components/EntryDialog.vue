<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { dialog as dialogApi } from '@launcher/api'
import type { AttachmentView, EntryDraft, EntryView, GroupOption } from '../core/model'
import { ENTRY_ICONS } from '../core/icons'
import { DEFAULT_PASSWORD_OPTIONS, generatePassword, type PasswordOptions } from '../core/password'
import { DEFAULT_PASSPHRASE_OPTIONS, generatePassphrase, type PassphraseOptions } from '../core/passphrase'
import { readAnyFile } from '../core/vaultFile'

const ATTACHMENT_LIMIT = 8 * 1024 * 1024

const props = defineProps<{ entry: EntryView | null; groups: GroupOption[]; defaultGroupId: string }>()
const emit = defineEmits<{ (e: 'save', draft: EntryDraft): void; (e: 'close'): void }>()

function toLocalInput(ms: number): string {
  const date = new Date(ms)
  const pad = (value: number): string => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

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
const generatorOpen = ref(false)
const generatorMode = ref<'password' | 'passphrase'>('password')
const generator = ref<PasswordOptions>({ ...DEFAULT_PASSWORD_OPTIONS })
const passphrase = ref<PassphraseOptions>({ ...DEFAULT_PASSPHRASE_OPTIONS })
const error = ref('')

const groupChoices = computed(() => props.groups.map((group) => ({ value: group.id, label: group.label })))
const heading = computed(() => (props.entry ? '编辑条目' : '新建条目'))
const keptAttachments = computed(() => existingAttachments.value.filter((item) => !attachmentsRemove.value.has(item.name)))

function formatBytes(size: number): string {
  if (size < 1024) return size + ' B'
  if (size < 1024 * 1024) return (size / 1024).toFixed(0) + ' KB'
  return (size / 1024 / 1024).toFixed(1) + ' MB'
}

function addField(): void {
  custom.value = [...custom.value, { key: '', value: '', secret: false }]
}

function removeField(index: number): void {
  custom.value = custom.value.filter((_, item) => item !== index)
}

function toggleFieldSecret(index: number): void {
  const field = custom.value[index]
  if (field) field.secret = !field.secret
}

function fillGenerated(): void {
  if (generatorMode.value === 'password') {
    const next = generatePassword(generator.value)
    if (!next) {
      error.value = '至少勾选一种字符类型'
      return
    }
    password.value = next
  } else {
    password.value = generatePassphrase(passphrase.value)
  }
  reveal.value = true
  error.value = ''
}

async function pickAttachment(): Promise<void> {
  if (attachmentBusy.value) return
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
    tags: tags.value
      .split(/[,，]/)
      .map((tag) => tag.trim())
      .filter(Boolean),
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
  <UiDialog :title="heading" size="md" subtitle="修改确认后自动保存并备份上一版" @close="emit('close')">
    <form class="flex flex-col gap-2.5" @submit.prevent="submit">
      <div class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-x-2 gap-y-2">
        <label class="text-[11.5px] text-muted">标题</label>
        <input v-model="title" class="launcher-input" placeholder="未命名条目" spellcheck="false" />

        <label class="self-start pt-1.5 text-[11.5px] text-muted">图标</label>
        <div class="flex flex-wrap gap-1">
          <button
            v-for="choice in ENTRY_ICONS"
            :key="choice.id"
            type="button"
            class="grid h-6 w-6 place-items-center rounded-sm border text-muted hover:bg-hover hover:text-fg"
            :class="icon === choice.id ? 'is-selected border-line bg-active text-accentink' : 'border-line bg-panel2'"
            :title="choice.label"
            @click="icon = choice.id"
          >
            <UiIcon :name="choice.name" :size="13" />
          </button>
        </div>

        <label class="text-[11.5px] text-muted">分组</label>
        <UiSelect v-model="groupId" :options="groupChoices" />

        <label class="text-[11.5px] text-muted">用户名</label>
        <input v-model="username" class="launcher-input" placeholder="登录名 / 邮箱" spellcheck="false" />

        <label class="text-[11.5px] text-muted">密码</label>
        <div class="flex items-center gap-1.5">
          <div class="relative min-w-0 flex-1">
            <input
              v-model="password"
              :type="reveal ? 'text' : 'password'"
              class="launcher-input w-full pr-8"
              placeholder="口令"
              spellcheck="false"
              autocomplete="off"
            />
            <button
              type="button"
              class="launcher-btn ghost absolute right-0.5 top-1/2 -translate-y-1/2"
              :title="reveal ? '隐藏' : '显示'"
              @click="reveal = !reveal"
            >
              <UiIcon :name="reveal ? 'eye-off' : 'eye'" :size="12" />
            </button>
          </div>
          <button type="button" class="launcher-btn shrink-0" @click="generatorOpen = !generatorOpen">
            <UiIcon name="wand" :size="12" />
            生成
          </button>
        </div>

        <label class="text-[11.5px] text-muted">网址</label>
        <input v-model="url" class="launcher-input" placeholder="https://" spellcheck="false" />

        <label class="text-[11.5px] text-muted">TOTP</label>
        <input v-model="otp" class="launcher-input" placeholder="otpauth://totp/... 或 Base32 密钥（可选）" spellcheck="false" />

        <label class="text-[11.5px] text-muted">标签</label>
        <input v-model="tags" class="launcher-input" placeholder="用逗号分隔" spellcheck="false" />

        <label class="text-[11.5px] text-muted">过期</label>
        <div class="flex flex-wrap items-center gap-2">
          <label class="flex items-center gap-1 text-[11.5px] text-muted">
            <input v-model="expires" type="checkbox" />
            启用过期时间
          </label>
          <input
            v-if="expires"
            v-model="expiryTime"
            type="datetime-local"
            class="launcher-input h-7 w-[190px] px-1.5 text-[11.5px]"
          />
        </div>

        <label class="self-start pt-1.5 text-[11.5px] text-muted">备注</label>
        <textarea v-model="notes" class="launcher-input min-h-[64px] resize-y" rows="3" spellcheck="false" />
      </div>

      <div v-if="generatorOpen" class="rounded-lg border border-line bg-panel2 p-2.5">
        <div class="flex items-center gap-1.5 text-[11.5px]">
          <button
            type="button"
            class="launcher-btn ghost"
            :class="generatorMode === 'password' ? 'bg-active text-fg' : ''"
            @click="generatorMode = 'password'"
          >
            密码
          </button>
          <button
            type="button"
            class="launcher-btn ghost"
            :class="generatorMode === 'passphrase' ? 'bg-active text-fg' : ''"
            @click="generatorMode = 'passphrase'"
          >
            密码短语
          </button>
        </div>
        <div v-if="generatorMode === 'password'" class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11.5px] text-muted">
          <label class="flex items-center gap-1">
            长度
            <input v-model.number="generator.length" type="number" min="4" max="64" class="launcher-input h-6 w-14 px-1.5" />
          </label>
          <label class="flex items-center gap-1"><input v-model="generator.uppercase" type="checkbox" /> 大写</label>
          <label class="flex items-center gap-1"><input v-model="generator.lowercase" type="checkbox" /> 小写</label>
          <label class="flex items-center gap-1"><input v-model="generator.digits" type="checkbox" /> 数字</label>
          <label class="flex items-center gap-1"><input v-model="generator.symbols" type="checkbox" /> 符号</label>
          <label class="flex items-center gap-1"><input v-model="generator.avoidAmbiguous" type="checkbox" /> 排除易混</label>
          <button type="button" class="launcher-btn primary ml-auto" @click="fillGenerated">生成并填入</button>
        </div>
        <div v-else class="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11.5px] text-muted">
          <label class="flex items-center gap-1">
            词数
            <input v-model.number="passphrase.words" type="number" min="3" max="12" class="launcher-input h-6 w-12 px-1.5" />
          </label>
          <label class="flex items-center gap-1">
            分隔符
            <input v-model="passphrase.separator" class="launcher-input h-6 w-12 px-1.5" maxlength="3" />
          </label>
          <label class="flex items-center gap-1"><input v-model="passphrase.capitalize" type="checkbox" /> 首字母大写</label>
          <label class="flex items-center gap-1"><input v-model="passphrase.includeNumber" type="checkbox" /> 带数字</label>
          <button type="button" class="launcher-btn primary ml-auto" @click="fillGenerated">生成并填入</button>
        </div>
      </div>

      <div class="border-t border-line pt-2">
        <div class="flex items-center gap-1.5">
          <span class="text-[11.5px] text-muted">附件</span>
          <span class="text-[11px] text-faint">单个 ≤ 8 MB</span>
          <button type="button" class="launcher-btn ghost ml-auto" :disabled="attachmentBusy" @click="pickAttachment">
            <UiIcon name="upload" :size="12" />
            添加
          </button>
        </div>
        <div v-if="attachmentError" class="mt-1 text-[11px] text-danger">{{ attachmentError }}</div>
        <div v-if="!keptAttachments.length && !attachmentsAdd.length" class="mt-1 text-[11px] text-faint">没有附件</div>
        <div v-for="item in keptAttachments" :key="'keep:' + item.name" class="mt-1 flex items-center gap-1.5 text-[11.5px]">
          <UiIcon name="file" :size="12" class="shrink-0 text-muted" />
          <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
          <span class="shrink-0 text-[11px] text-faint">{{ formatBytes(item.size) }}</span>
          <button type="button" class="launcher-btn ghost danger" title="移除附件" @click="dropExisting(item.name)">
            <UiIcon name="close" :size="12" />
          </button>
        </div>
        <div v-for="item in attachmentsAdd" :key="'add:' + item.name" class="mt-1 flex items-center gap-1.5 text-[11.5px]">
          <UiIcon name="upload" :size="12" class="shrink-0 text-accentink" />
          <span class="min-w-0 flex-1 truncate">{{ item.name }}</span>
          <span class="shrink-0 text-[11px] text-faint">{{ formatBytes(item.bytes.length) }} · 新增</span>
          <button type="button" class="launcher-btn ghost danger" title="取消添加" @click="dropAdded(item.name)">
            <UiIcon name="close" :size="12" />
          </button>
        </div>
      </div>

      <div class="border-t border-line pt-2">
        <div class="flex items-center gap-1.5">
          <span class="text-[11.5px] text-muted">自定义字段</span>
          <button type="button" class="launcher-btn ghost ml-auto" @click="addField">
            <UiIcon name="plus" :size="12" />
            添加
          </button>
        </div>
        <div v-if="!custom.length" class="mt-1 text-[11px] text-faint">没有自定义字段</div>
        <div v-for="(field, index) in custom" :key="index" class="mt-1.5 flex items-center gap-1.5">
          <input v-model="field.key" class="launcher-input w-[130px] shrink-0" placeholder="字段名" spellcheck="false" />
          <input
            v-model="field.value"
            class="launcher-input min-w-0 flex-1"
            :type="field.secret ? 'password' : 'text'"
            placeholder="值"
            spellcheck="false"
          />
          <button
            type="button"
            class="launcher-btn ghost"
            :class="field.secret ? 'text-accentink' : ''"
            :title="field.secret ? '取消保密' : '标记为保密'"
            @click="toggleFieldSecret(index)"
          >
            <UiIcon :name="field.secret ? 'lock' : 'unlock'" :size="12" />
          </button>
          <button type="button" class="launcher-btn ghost danger" title="删除字段" @click="removeField(index)">
            <UiIcon name="close" :size="12" />
          </button>
        </div>
      </div>
    </form>

    <p v-if="error" class="mt-2 text-[11.5px] text-danger">{{ error }}</p>

    <template #footer>
      <button class="launcher-btn ghost" @click="emit('close')">取消</button>
      <button class="launcher-btn primary ml-auto" @click="submit">保存</button>
    </template>
  </UiDialog>
</template>
