<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import { passwordHint } from '../core/vault'
import type { Account, Settings } from '../core/types'

export type VaultDone = (ok: boolean, message: string) => void

const props = defineProps<{
  settings: Settings
  accounts: Account[]
  hasVault: boolean
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'update', settings: Settings): void
  (e: 'enable-vault', password: string, done: VaultDone): void
  (e: 'disable-vault', password: string, done: VaultDone): void
  (e: 'export'): void
  (e: 'clear-all'): void
}>()

const local = ref<Settings>({ ...props.settings })
const password = ref('')
const password2 = ref('')
const showPwd = ref(false)
const vaultBusy = ref(false)
const feedback = ref('')
const feedbackOk = ref(true)
const confirmClear = ref(false)

const CLEAR_CLIPBOARD_OPTIONS = [
  { value: 0, label: '不清空' },
  { value: 15, label: '15 秒后' },
  { value: 30, label: '30 秒后' },
  { value: 60, label: '60 秒后' },
]

const strength = computed(() => {
  if (props.hasVault) return password.value ? '输入当前口令以验证并关闭加密' : '输入当前口令以关闭加密'
  if (password2.value && password.value !== password2.value) return '两次输入的口令不一致'
  return password.value ? (passwordHint(password.value) ?? '口令强度良好') : '至少 8 位'
})

const pwdScore = computed(() => {
  const p = password.value
  if (!p) return 0
  let s = 1
  if (p.length >= 8) s++
  if (/[a-z]/.test(p) && /[A-Z]/.test(p)) s++
  if (/[0-9]/.test(p) && /[^a-zA-Z0-9]/.test(p)) s++
  else if (p.length >= 14) s++
  return Math.min(4, s)
})
const pwdTone = computed(() => (pwdScore.value <= 1 ? 'is-danger' : pwdScore.value <= 2 ? 'is-warn' : 'is-ok'))
const pwdMismatch = computed(() => Boolean(!props.hasVault && password2.value && password.value !== password2.value))

const canSubmit = computed(() => {
  if (vaultBusy.value) return false
  if (props.hasVault) return password.value.length > 0
  return password.value.length >= 8 && password.value === password2.value
})

function patch(next: Partial<Settings>) {
  local.value = { ...local.value, ...next }
  emit('update', local.value)
}

function submitVault() {
  feedback.value = ''
  if (!canSubmit.value) return
  vaultBusy.value = true
  const onDone: VaultDone = (ok, message) => {
    vaultBusy.value = false
    feedbackOk.value = ok
    feedback.value = message
    if (ok) {
      password.value = ''
      password2.value = ''
    }
  }
  if (props.hasVault) {
    emit('disable-vault', password.value, onDone)
  } else {
    emit('enable-vault', password.value, onDone)
  }
}

function requestClearAll() {
  if (!props.accounts.length) return
  if (!confirmClear.value) {
    confirmClear.value = true
    return
  }
  confirmClear.value = false
  emit('clear-all')
}
</script>

<template>
  <UiDialog title="设置" subtitle="所有账户与偏好仅保存在本机插件数据目录" size="md" @close="emit('close')">
    <div class="space-y-3">
      <!-- ── 1. 显示与行为（Inset Grouped 卡片） ───────────────── -->
      <section class="space-y-2">
        <h3 class="px-1 text-caption font-semibold text-muted">显示与行为</h3>
        <div class="totp-group-card">
          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">隐私模式</div>
              <div class="text-caption text-muted">默认遮挡验证码，仅选中行显示真实数字</div>
            </div>
            <button
              type="button"
              role="switch"
              class="totp-switch"
              :class="{ 'is-on': local.hideCodes }"
              :aria-checked="local.hideCodes"
              aria-label="隐私模式"
              @click="patch({ hideCodes: !local.hideCodes })"
            >
              <span class="totp-switch-thumb" />
            </button>
          </div>

          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">倒计时圆环</div>
              <div class="text-caption text-muted">在每行右侧显示剩余有效期的环形进度</div>
            </div>
            <button
              type="button"
              role="switch"
              class="totp-switch"
              :class="{ 'is-on': local.showRing }"
              :aria-checked="local.showRing"
              aria-label="显示倒计时圆环"
              @click="patch({ showRing: !local.showRing })"
            >
              <span class="totp-switch-thumb" />
            </button>
          </div>

          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">按名称自动排序</div>
              <div class="text-caption text-muted">关闭后可直接拖拽账户卡片自定义排列顺序</div>
            </div>
            <button
              type="button"
              role="switch"
              class="totp-switch"
              :class="{ 'is-on': local.sortByName }"
              :aria-checked="local.sortByName"
              aria-label="按名称排序"
              @click="patch({ sortByName: !local.sortByName })"
            >
              <span class="totp-switch-thumb" />
            </button>
          </div>

          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">自动清空剪贴板</div>
              <div class="text-caption text-muted">复制验证码后定时自动擦除剪贴板内容</div>
            </div>
            <UiSelect
              class="totp-select-compact !w-24 shrink-0"
              :model-value="local.clearClipboardAfter"
              :options="CLEAR_CLIPBOARD_OPTIONS"
              @update:model-value="(value) => patch({ clearClipboardAfter: Number(value) })"
            />
          </div>
        </div>
      </section>

      <!-- ── 2. 安全与口令保护 ────────────────────────────────── -->
      <section class="space-y-2">
        <div class="flex items-center justify-between px-1">
          <h3 class="text-caption font-semibold text-muted">口令加密保护</h3>
          <span class="launcher-chip" :class="hasVault ? 'totp-badge-ok' : ''">
            <UiIcon :name="hasVault ? 'lock' : 'unlock'" :size="11" />
            {{ hasVault ? '已开启' : '未开启' }}
          </span>
        </div>

        <div class="totp-group-card space-y-2 p-3">
          <p class="text-caption text-muted">
            开启后账户表将经 PBKDF2(250k) + AES-GCM-256 加密落盘，明文密钥不会留在磁盘文件中。
          </p>

          <div :class="hasVault ? 'grid grid-cols-1 gap-2' : 'grid grid-cols-2 gap-2'">
            <div class="totp-input-wrap">
              <input
                v-model="password"
                class="launcher-input"
                :type="showPwd ? 'text' : 'password'"
                :placeholder="hasVault ? '输入当前口令以关闭加密' : '设置口令（至少 8 位）'"
                :autocomplete="hasVault ? 'current-password' : 'new-password'"
                @keydown.enter="submitVault"
              />
              <button
                type="button"
                class="totp-icon-btn totp-icon-btn-sm totp-input-eye"
                :title="showPwd ? '隐藏口令' : '显示口令'"
                @click="showPwd = !showPwd"
              >
                <UiIcon :name="showPwd ? 'eye-off' : 'eye'" :size="13" />
              </button>
            </div>
            <input
              v-if="!hasVault"
              v-model="password2"
              class="launcher-input"
              :type="showPwd ? 'text' : 'password'"
              placeholder="再输一次确认"
              autocomplete="new-password"
              @keydown.enter="submitVault"
            />
          </div>

          <div v-if="!hasVault && password" class="flex items-center gap-2">
            <div class="flex flex-1 gap-1">
              <span
                v-for="n in 4"
                :key="n"
                class="totp-meter-seg"
                :class="n <= pwdScore ? pwdTone : ''"
              />
            </div>
          </div>

          <div class="flex items-center gap-2">
            <span
              class="text-caption"
              :class="pwdMismatch ? 'text-danger' : !hasVault && password && passwordHint(password) ? 'text-warn' : 'text-muted'"
            >
              {{ strength }}
            </span>
            <button type="button" class="launcher-btn ml-auto" :disabled="!canSubmit" @click="submitVault">
              <UiIcon :name="hasVault ? 'unlock' : 'lock'" :size="14" />
              {{ vaultBusy ? '处理中…' : hasVault ? '关闭口令保护' : '开启口令保护' }}
            </button>
          </div>

          <div v-if="feedback" class="totp-banner" :class="feedbackOk ? 'is-ok' : 'is-danger'">
            <UiIcon :name="feedbackOk ? 'check-circle' : 'alert-circle'" :size="14" class="shrink-0" />
            <span>{{ feedback }}</span>
          </div>
        </div>
      </section>

      <!-- ── 3. 数据备份与清理 ────────────────────────────────── -->
      <section class="space-y-2">
        <h3 class="px-1 text-caption font-semibold text-muted">数据管理</h3>
        <div class="totp-group-card">
          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">导出与备份</div>
              <div class="text-caption text-muted">
                按需勾选账户导出迁移二维码、标准链接或加密 JSON（共 <span class="tabular-nums">{{ accounts.length }}</span> 个）
              </div>
            </div>
            <button type="button" class="launcher-btn shrink-0" :disabled="!accounts.length" @click="emit('export')">
              <UiIcon name="download" :size="14" />可选导出
            </button>
          </div>

          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="text-body font-medium text-fg">清空全部账户</div>
              <div class="text-caption text-muted">删除本机保存的所有双重验证条目，操作不可恢复</div>
            </div>
            <div class="flex shrink-0 items-center gap-2">
              <button v-if="confirmClear" type="button" class="totp-pill" @click="confirmClear = false">
                取消
              </button>
              <button type="button" class="launcher-btn danger" :disabled="!accounts.length" @click="requestClearAll">
                <UiIcon name="trash" :size="14" />{{ confirmClear ? '确认清空' : '清空全部' }}
              </button>
            </div>
          </div>
        </div>
      </section>
    </div>

    <template #footer>
      <span class="launcher-hint text-caption text-muted">
        <UiIcon name="check-circle" :size="12" />偏好更改已自动保存
      </span>
      <button type="button" class="launcher-btn ml-auto" @click="emit('close')">完成</button>
    </template>
  </UiDialog>
</template>
