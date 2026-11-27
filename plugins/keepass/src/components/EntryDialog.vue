<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import type { EntryDraft, EntryView, GroupOption } from '../core/model'
import { DEFAULT_PASSWORD_OPTIONS, generatePassword, type PasswordOptions } from '../core/password'

const props = defineProps<{ entry: EntryView | null; groups: GroupOption[]; defaultGroupId: string }>()
const emit = defineEmits<{ (e: 'save', draft: EntryDraft): void; (e: 'close'): void }>()

const title = ref(props.entry?.title ?? '')
const groupId = ref(props.entry?.groupUuid ?? props.defaultGroupId)
const username = ref(props.entry?.username ?? '')
const password = ref(props.entry?.password ?? '')
const url = ref(props.entry?.url ?? '')
const notes = ref(props.entry?.notes ?? '')
const otp = ref(props.entry?.otp ?? '')
const tags = ref((props.entry?.tags ?? []).join(', '))
const custom = ref((props.entry?.custom ?? []).map((field) => ({ key: field.key, value: field.value })))
const reveal = ref(false)
const generatorOpen = ref(false)
const generator = ref<PasswordOptions>({ ...DEFAULT_PASSWORD_OPTIONS })
const error = ref('')

const groupChoices = computed(() => props.groups.map((group) => ({ value: group.id, label: group.label })))
const heading = computed(() => (props.entry ? '编辑条目' : '新建条目'))

function addField(): void {
  custom.value = [...custom.value, { key: '', value: '' }]
}

function removeField(index: number): void {
  custom.value = custom.value.filter((_, item) => item !== index)
}

function fillGenerated(): void {
  const next = generatePassword(generator.value)
  if (!next) {
    error.value = '至少勾选一种字符类型'
    return
  }
  password.value = next
  reveal.value = true
  error.value = ''
}

function submit(): void {
  const seen = new Set<string>()
  const fields: Array<{ key: string; value: string }> = []
  for (const field of custom.value) {
    const key = field.key.trim()
    if (!key || !field.value) continue
    const lower = key.toLowerCase()
    if (['title', 'username', 'password', 'url', 'notes', 'otp'].includes(lower) || seen.has(lower)) continue
    seen.add(lower)
    fields.push({ key, value: field.value })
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
    custom: fields,
  })
}
</script>

<template>
  <UiDialog :title="heading" size="md" subtitle="修改确认后自动保存并备份上一版" @close="emit('close')">
    <form class="flex flex-col gap-2.5" @submit.prevent="submit">
      <div class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-x-2 gap-y-2">
        <label class="text-[11.5px] text-muted">标题</label>
        <input v-model="title" class="launcher-input" placeholder="未命名条目" spellcheck="false" />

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

        <label class="self-start pt-1.5 text-[11.5px] text-muted">备注</label>
        <textarea v-model="notes" class="launcher-input min-h-[64px] resize-y" rows="3" spellcheck="false" />
      </div>

      <div v-if="generatorOpen" class="rounded-lg border border-line bg-panel2 p-2.5">
        <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11.5px] text-muted">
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
          <input v-model="field.value" class="launcher-input min-w-0 flex-1" placeholder="值" spellcheck="false" />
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
