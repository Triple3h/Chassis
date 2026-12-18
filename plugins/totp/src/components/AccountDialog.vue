<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { accountInitial, accountTone } from '../core/avatar'
import { cleanSecret, formatSecret, validateSecret } from '../core/base32'
import { ALGORITHMS, normalizeAccount, type Account } from '../core/types'

const props = defineProps<{ account?: Account | null }>()
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'save', account: Account): void
  (e: 'delete', id: string): void
  (e: 'export', id: string): void
}>()

const isEdit = computed(() => !!props.account)
const draft = ref<Account>(
  normalizeAccount(
    props.account ?? {
      secret: '',
      issuer: '',
      name: '',
      algorithm: 'SHA1',
      digits: 6,
      period: 30,
      type: 'totp',
    },
  ),
)
const showSecret = ref(false)
const touched = ref(false)
const confirmDelete = ref(false)

const ALGORITHM_OPTIONS = ALGORITHMS.map((item) => ({ value: item, label: item }))
const DIGIT_OPTIONS = [
  { value: 6, label: '6 位' },
  { value: 8, label: '8 位' },
]

const secretError = computed(() => (draft.value.secret ? validateSecret(draft.value.secret) : '密钥不能为空'))
const canSave = computed(() => !secretError.value)

/** 密钥输入时实时清洗：去空格/连字符/填充并转大写 */
function onSecretInput(e: Event) {
  const el = e.target as HTMLInputElement
  draft.value.secret = cleanSecret(el.value)
}

function save() {
  touched.value = true
  if (!canSave.value) return
  emit('save', normalizeAccount({ ...draft.value, id: props.account?.id }))
}

function requestDelete() {
  if (!confirmDelete.value) {
    confirmDelete.value = true
    return
  }
  emit('delete', draft.value.id)
}
</script>

<template>
  <UiDialog
    :title="isEdit ? '编辑账户' : '添加账户'"
    subtitle="密钥仅保存在本机插件数据目录中，不会联网"
    size="md"
    @close="emit('close')"
  >
    <div class="space-y-4" @keydown.enter="save">
      <!-- ── 头部身份预览 + 类型分段控件 ──────────────────────── -->
      <div class="flex items-center gap-3 rounded-lg border border-line bg-panel2 px-4 py-3">
        <span class="totp-avatar launcher-tile" :data-tone="accountTone(draft)">
          {{ accountInitial(draft) }}
        </span>
        <div class="min-w-0 flex-1">
          <div class="truncate text-body font-semibold text-fg">
            {{ draft.issuer.trim() || '未命名服务' }}
          </div>
          <div class="truncate text-caption text-muted">
            {{ draft.name.trim() || '输入服务名与账号即可实时预览' }}
          </div>
        </div>
        <div class="totp-seg shrink-0" role="tablist" aria-label="令牌类型">
          <button
            v-for="t in [{ v: 'totp', l: 'TOTP' }, { v: 'hotp', l: 'HOTP' }]"
            :key="t.v"
            type="button"
            role="tab"
            class="totp-seg-btn"
            :class="{ 'is-active': draft.type === t.v }"
            :aria-selected="draft.type === t.v"
            @click="draft.type = t.v as 'totp' | 'hotp'"
          >
            {{ t.l }}
          </button>
        </div>
      </div>

      <!-- ── 身份字段 ────────────────────────────────────────── -->
      <div class="grid grid-cols-2 gap-3">
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">服务 / 发行方</span>
          <input v-model="draft.issuer" class="launcher-input" placeholder="如 GitHub、Google" spellcheck="false" />
        </label>
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">账号</span>
          <input v-model="draft.name" class="launcher-input" placeholder="ada@example.com" spellcheck="false" />
        </label>
      </div>

      <!-- ── Base32 密钥 ─────────────────────────────────────── -->
      <label class="block">
        <span class="mb-1 flex items-center justify-between gap-2 text-caption font-medium text-muted">
          <span>密钥（Base32）</span>
          <span v-if="draft.secret && showSecret" class="launcher-code truncate font-normal text-muted">
            {{ formatSecret(draft.secret) }}
          </span>
        </span>
        <div class="totp-input-wrap">
          <input
            :value="draft.secret"
            class="launcher-input launcher-code"
            :type="showSecret ? 'text' : 'password'"
            placeholder="JBSWY3DPEHPK3PXP"
            spellcheck="false"
            autocomplete="off"
            @input="onSecretInput"
          />
          <button
            type="button"
            class="totp-icon-btn totp-icon-btn-sm totp-input-eye"
            :title="showSecret ? '隐藏密钥' : '显示密钥'"
            :aria-label="showSecret ? '隐藏密钥' : '显示密钥'"
            @click="showSecret = !showSecret"
          >
            <UiIcon :name="showSecret ? 'eye-off' : 'eye'" :size="14" />
          </button>
        </div>
        <span v-if="touched && secretError" class="mt-1 block text-caption text-danger">{{ secretError }}</span>
      </label>

      <!-- ── 算法与周期参数 ──────────────────────────────────── -->
      <div class="grid grid-cols-3 gap-3 rounded-lg border border-line bg-panel2 p-3">
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">哈希算法</span>
          <UiSelect
            :model-value="draft.algorithm"
            :options="ALGORITHM_OPTIONS"
            @update:model-value="(value) => (draft.algorithm = value as Account['algorithm'])"
          />
        </label>
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">位数</span>
          <UiSelect
            :model-value="draft.digits"
            :options="DIGIT_OPTIONS"
            @update:model-value="(value) => (draft.digits = Number(value))"
          />
        </label>
        <label v-if="draft.type === 'totp'" class="block">
          <span class="mb-1 block text-caption font-medium text-muted">周期（秒）</span>
          <input v-model.number="draft.period" type="number" min="1" class="launcher-input tabular-nums" />
        </label>
        <label v-else class="block">
          <span class="mb-1 block text-caption font-medium text-muted">计数器</span>
          <input v-model.number="draft.counter" type="number" min="0" class="launcher-input tabular-nums" />
        </label>
      </div>

      <!-- ── 分组与备注 ──────────────────────────────────────── -->
      <div class="grid grid-cols-2 gap-3">
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">分组（可选）</span>
          <input v-model="draft.group" class="launcher-input" placeholder="如 工作、个人、服务器" spellcheck="false" />
        </label>
        <label class="block">
          <span class="mb-1 block text-caption font-medium text-muted">备注（可选）</span>
          <input v-model="draft.note" class="launcher-input" placeholder="备用邮箱绑定" spellcheck="false" />
        </label>
      </div>
    </div>

    <template #footer>
      <div v-if="isEdit" class="flex items-center gap-2">
        <button type="button" class="launcher-btn danger" @click="requestDelete">
          <UiIcon name="trash" :size="14" />{{ confirmDelete ? '再次点击确认删除' : '删除' }}
        </button>
        <button v-if="confirmDelete" type="button" class="totp-pill" @click="confirmDelete = false">
          取消删除
        </button>
        <button
          v-else
          type="button"
          class="launcher-btn"
          title="导出此账户二维码或备份"
          @click="emit('export', draft.id)"
        >
          <UiIcon name="qr-code" :size="14" />导出
        </button>
      </div>
      <div class="ml-auto flex items-center gap-2">
        <button type="button" class="launcher-btn" @click="emit('close')">取消</button>
        <button type="button" class="launcher-btn primary" :disabled="!canSave" @click="save">
          <UiIcon name="check" :size="14" />保存
        </button>
      </div>
    </template>
  </UiDialog>
</template>
