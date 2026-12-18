<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { copyText } from '@launcher/ui/clipboard'
import { accountInitial, accountTone } from '../core/avatar'
import { buildEncryptedBackupJson, buildOtpAuthLines, buildPlainBackupJson } from '../core/backup'
import { saveExportFile } from '../core/hostFile'
import { encodeMigrationUris, type MigrationExportResult } from '../core/migration'
import { buildOtpAuthUri } from '../core/otpauth'
import { generateQrCode, type GeneratedQr } from '../core/qr'
import { passwordHint } from '../core/vault'
import type { Account } from '../core/types'

const props = defineProps<{
  accounts: Account[]
  /** 预选的账户 id（省略时默认全选） */
  initialIds?: string[]
}>()

const emit = defineEmits<{ (e: 'close'): void }>()

const toast = useToast()
const mode = ref<'migration' | 'otpauth' | 'json'>('migration')
const search = ref('')
const groupFilter = ref('')
const selectedIds = ref<Set<string>>(
  new Set(props.initialIds?.length ? props.initialIds : props.accounts.map((a) => a.id)),
)

const encryptExport = ref(false)
const password = ref('')
const password2 = ref('')
const showPwd = ref(false)
const saving = ref(false)

/* ── 筛选与勾选 ──────────────────────────────────────────────── */

const groups = computed(() => {
  const counts = new Map<string, number>()
  for (const a of props.accounts) {
    const g = (a.group || '').trim()
    if (g) counts.set(g, (counts.get(g) ?? 0) + 1)
  }
  return [...counts.entries()]
    .map(([name, count]) => ({ name, count }))
    .sort((x, y) => x.name.localeCompare(y.name, 'zh-Hans-CN'))
})

const visibleAccounts = computed(() => {
  const q = search.value.trim().toLowerCase()
  const g = groupFilter.value
  return props.accounts.filter((a) => {
    if (g && a.group !== g) return false
    if (!q) return true
    return [a.issuer, a.name, a.group, a.note].some((v) => v && v.toLowerCase().includes(q))
  })
})

const selectedAccounts = computed(() => props.accounts.filter((a) => selectedIds.value.has(a.id)))
const selectedCount = computed(() => selectedAccounts.value.length)
const allVisibleChecked = computed(
  () => visibleAccounts.value.length > 0 && visibleAccounts.value.every((a) => selectedIds.value.has(a.id)),
)

function toggleOne(id: string) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function toggleVisible() {
  const next = new Set(selectedIds.value)
  if (allVisibleChecked.value) {
    for (const a of visibleAccounts.value) next.delete(a.id)
  } else {
    for (const a of visibleAccounts.value) next.add(a.id)
  }
  selectedIds.value = next
}

function invertVisible() {
  const next = new Set(selectedIds.value)
  for (const a of visibleAccounts.value) {
    if (next.has(a.id)) next.delete(a.id)
    else next.add(a.id)
  }
  selectedIds.value = next
}

function clearSelection() {
  selectedIds.value = new Set()
}

/* ── 迁移二维码 & 单码预览 ────────────────────────────────────── */

const batchIndex = ref(0)
const qrLoading = ref(false)
const qrError = ref('')
const currentQr = ref<GeneratedQr | null>(null)
let qrRenderSeq = 0

const migration = computed<MigrationExportResult>(() => encodeMigrationUris(selectedAccounts.value))
const currentBatch = computed(() => migration.value.batches[batchIndex.value] ?? null)

const otpAuthLines = computed(() => buildOtpAuthLines(selectedAccounts.value))
const singleOtpAuthUri = computed(() =>
  selectedAccounts.value.length === 1 ? buildOtpAuthUri(selectedAccounts.value[0]) : '',
)

const activeQrUri = computed(() => {
  if (!selectedCount.value) return ''
  if (mode.value === 'migration') return currentBatch.value?.uri ?? ''
  if (mode.value === 'otpauth' && selectedAccounts.value.length === 1) return singleOtpAuthUri.value
  return ''
})

watch(
  () => migration.value.batches.length,
  (len) => {
    if (batchIndex.value >= len) batchIndex.value = Math.max(0, len - 1)
  },
)

async function refreshQr() {
  const uri = activeQrUri.value
  const seq = ++qrRenderSeq
  if (!uri) {
    currentQr.value = null
    qrError.value = ''
    qrLoading.value = false
    return
  }
  qrLoading.value = true
  qrError.value = ''
  try {
    const generated = await generateQrCode(uri, 512)
    if (seq !== qrRenderSeq) return
    currentQr.value = generated
  } catch (err) {
    if (seq !== qrRenderSeq) return
    currentQr.value = null
    qrError.value = err instanceof Error ? err.message : '生成二维码失败'
  } finally {
    if (seq === qrRenderSeq) qrLoading.value = false
  }
}

watch(activeQrUri, () => void refreshQr())
onMounted(() => void refreshQr())

/* ── 加密 JSON 校验与强度条 ──────────────────────────────────── */

const pwdHint = computed(() => (password.value ? passwordHint(password.value) : '至少 8 位'))
const pwdMismatch = computed(() => Boolean(password2.value && password.value !== password2.value))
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

const canExportJson = computed(() => {
  if (!selectedCount.value || saving.value) return false
  if (!encryptExport.value) return true
  return password.value.length >= 8 && password.value === password2.value
})

/* ── 导出动作 ────────────────────────────────────────────────── */

function todayStamp(): string {
  return new Date().toISOString().slice(0, 10)
}

function safeSlug(text: string): string {
  const cleaned = text.replace(/[^a-zA-Z0-9\u4e00-\u9fa5_-]+/g, '-').replace(/^-+|-+$/g, '')
  return cleaned.slice(0, 24) || 'account'
}

async function copyString(text: string, label: string) {
  if (!text) return
  const ok = await copyText(text)
  if (ok) toast.ok(label)
  else toast.err('复制失败，请重试')
}

async function saveQrPng() {
  if (!currentQr.value || saving.value) return
  saving.value = true
  try {
    const bytes = new Uint8Array(await currentQr.value.pngBlob.arrayBuffer())
    let suggestedName = `totp-migration-${todayStamp()}.png`
    if (mode.value === 'migration' && migration.value.batches.length > 1) {
      suggestedName = `totp-migration-${todayStamp()}-part${batchIndex.value + 1}.png`
    } else if (mode.value === 'otpauth' && selectedAccounts.value.length === 1) {
      const a = selectedAccounts.value[0]
      suggestedName = `totp-${safeSlug(a.issuer || a.name)}-${todayStamp()}.png`
    }
    const res = await saveExportFile({
      bytes,
      suggestedName,
      mime: 'image/png',
      ext: 'png',
      title: '保存二维码图片',
    })
    if (res.canceled) return
    toast.ok(res.path ? `已保存二维码到 ${suggestedName}` : '已导出二维码图片')
  } catch (err) {
    toast.err(`保存失败：${err instanceof Error ? err.message : String(err)}`)
  } finally {
    saving.value = false
  }
}

async function saveOtpAuthTxt() {
  if (!selectedCount.value || saving.value) return
  saving.value = true
  try {
    const bytes = new TextEncoder().encode(`${otpAuthLines.value}\n`)
    const suggestedName = `totp-uris-${todayStamp()}.txt`
    const res = await saveExportFile({
      bytes,
      suggestedName,
      mime: 'text/plain;charset=utf-8',
      ext: 'txt',
      title: '保存 otpauth 链接清单',
    })
    if (res.canceled) return
    toast.ok(`已导出 ${selectedCount.value} 个账户的标准链接`)
  } catch (err) {
    toast.err(`保存失败：${err instanceof Error ? err.message : String(err)}`)
  } finally {
    saving.value = false
  }
}

async function buildJsonOutput(): Promise<string> {
  if (encryptExport.value) {
    return buildEncryptedBackupJson(selectedAccounts.value, password.value)
  }
  return buildPlainBackupJson(selectedAccounts.value)
}

async function copyJsonBackup() {
  if (!canExportJson.value) return
  saving.value = true
  try {
    const json = await buildJsonOutput()
    await copyString(json, encryptExport.value ? '已复制加密 JSON 备份' : '已复制 JSON 备份')
  } catch (err) {
    toast.err(`生成失败：${err instanceof Error ? err.message : String(err)}`)
  } finally {
    saving.value = false
  }
}

async function saveJsonBackup() {
  if (!canExportJson.value) return
  saving.value = true
  try {
    const json = await buildJsonOutput()
    const bytes = new TextEncoder().encode(json)
    const suggestedName = encryptExport.value
      ? `totp-backup-encrypted-${todayStamp()}.json`
      : `totp-backup-${todayStamp()}.json`
    const res = await saveExportFile({
      bytes,
      suggestedName,
      mime: 'application/json;charset=utf-8',
      ext: 'json',
      title: encryptExport.value ? '保存加密备份' : '保存明文备份',
    })
    if (res.canceled) return
    toast.ok(
      encryptExport.value
        ? `已导出 ${selectedCount.value} 个账户的加密备份`
        : `已导出 ${selectedCount.value} 个账户的明文备份`,
    )
  } catch (err) {
    toast.err(`保存失败：${err instanceof Error ? err.message : String(err)}`)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <UiDialog
    title="导出账户"
    subtitle="按需勾选单个或多个账户，离线生成迁移二维码、标准链接或加密备份"
    size="wide"
    @close="emit('close')"
  >
    <div class="totp-export-grid">
      <!-- ── 左栏：可选账户清单 ────────────────────────────────── -->
      <section class="totp-group-card flex flex-col">
        <div class="space-y-2 border-b border-line p-3">
          <div class="totp-search totp-search-compact">
            <UiIcon name="search" :size="13" class="text-faint" />
            <input
              v-model="search"
              class="totp-search-input"
              placeholder="筛选账户…"
              spellcheck="false"
            />
            <button
              v-if="search"
              type="button"
              class="totp-search-clear"
              aria-label="清空筛选"
              @click="search = ''"
            >
              <UiIcon name="x" :size="11" />
            </button>
          </div>

          <div class="flex items-center justify-between gap-2 text-caption text-muted">
            <span class="tabular-nums">
              已选 <strong class="font-semibold text-fg">{{ selectedCount }}</strong> / {{ accounts.length }}
            </span>
            <div class="flex items-center gap-1">
              <button type="button" class="totp-pill !h-6 !px-2" @click="toggleVisible">
                {{ allVisibleChecked ? '全不选' : '全选' }}
              </button>
              <button type="button" class="totp-pill !h-6 !px-2" @click="invertVisible">反选</button>
              <button v-if="selectedCount" type="button" class="totp-pill !h-6 !px-2" @click="clearSelection">
                清空
              </button>
            </div>
          </div>
        </div>

        <div
          v-if="groups.length"
          class="launcher-noscroll flex items-center gap-1 overflow-x-auto border-b border-line px-3 py-1"
        >
          <button
            type="button"
            class="launcher-tab shrink-0 !h-6 !px-1.5 !text-caption"
            :class="{ 'is-active': !groupFilter }"
            @click="groupFilter = ''"
          >
            全部<span class="launcher-tab-n">{{ accounts.length }}</span>
          </button>
          <button
            v-for="g in groups"
            :key="g.name"
            type="button"
            class="launcher-tab shrink-0 !h-6 !px-1.5 !text-caption"
            :class="{ 'is-active': groupFilter === g.name }"
            @click="groupFilter = g.name"
          >
            {{ g.name }}<span class="launcher-tab-n">{{ g.count }}</span>
          </button>
        </div>

        <div v-if="visibleAccounts.length" class="launcher-scroll totp-export-list">
          <label
            v-for="a in visibleAccounts"
            :key="a.id"
            class="launcher-row flex cursor-pointer items-center gap-2 border-b border-line px-3 py-2 last:border-0 hover:bg-hover"
            :class="{ 'is-checked': selectedIds.has(a.id) }"
          >
            <input type="checkbox" :checked="selectedIds.has(a.id)" @change="toggleOne(a.id)" />
            <span class="totp-avatar-sm launcher-tile" :data-tone="accountTone(a)">
              {{ accountInitial(a) }}
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-ui font-medium text-fg">{{ a.issuer || '未命名服务' }}</span>
              <span class="block truncate text-caption text-muted">
                {{ a.name || '未填写账号' }}
                <template v-if="a.type === 'hotp'"> · HOTP</template>
                <template v-else-if="a.digits === 8"> · 8 位</template>
              </span>
            </span>
          </label>
        </div>
        <div v-else class="px-4 py-8 text-center text-caption text-muted">没有匹配的账户</div>
      </section>

      <!-- ── 右栏：格式切换与实时导出舞台 ──────────────────────── -->
      <div class="min-w-0 space-y-3">
        <div class="totp-seg totp-seg-full" role="tablist" aria-label="导出格式">
          <button
            type="button"
            role="tab"
            class="totp-seg-btn"
            :class="{ 'is-active': mode === 'migration' }"
            :aria-selected="mode === 'migration'"
            @click="mode = 'migration'"
          >
            <UiIcon name="qr-code" :size="14" />迁移二维码
          </button>
          <button
            type="button"
            role="tab"
            class="totp-seg-btn"
            :class="{ 'is-active': mode === 'otpauth' }"
            :aria-selected="mode === 'otpauth'"
            @click="mode = 'otpauth'"
          >
            <UiIcon name="link" :size="14" />标准链接
          </button>
          <button
            type="button"
            role="tab"
            class="totp-seg-btn"
            :class="{ 'is-active': mode === 'json' }"
            :aria-selected="mode === 'json'"
            @click="mode = 'json'"
          >
            <UiIcon name="file-code" :size="14" />JSON 备份
          </button>
        </div>

        <div v-if="!selectedCount" class="totp-banner justify-center py-8">
          <UiIcon name="info" :size="15" class="shrink-0" />
          <span>请先在左侧勾选至少 1 个要导出的账户</span>
        </div>

        <!-- ── 方式 A：Google Authenticator 迁移二维码 ────────── -->
        <section v-else-if="mode === 'migration'" class="rounded-lg border border-line bg-panel p-4">
          <div class="flex flex-col items-center gap-3 text-center">
            <div class="totp-qr-frame">
              <span v-if="qrLoading" class="text-caption text-muted">生成中…</span>
              <span v-else-if="qrError" class="px-2 text-center text-caption text-danger">{{ qrError }}</span>
              <!-- eslint-disable-next-line vue/no-v-html -->
              <div v-else-if="currentQr?.svg" class="h-full w-full" v-html="currentQr.svg" />
            </div>

            <div
              v-if="migration.batches.length > 1"
              class="inline-flex items-center gap-1 rounded-full border border-line bg-panel2 px-2 py-1"
            >
              <button
                type="button"
                class="totp-icon-btn totp-icon-btn-sm"
                :disabled="batchIndex === 0"
                aria-label="上一张二维码"
                @click="batchIndex--"
              >
                <UiIcon name="chevron-left" :size="13" />
              </button>
              <span class="px-1 text-caption tabular-nums text-muted">
                第 {{ batchIndex + 1 }} / {{ migration.batches.length }} 张
              </span>
              <button
                type="button"
                class="totp-icon-btn totp-icon-btn-sm"
                :disabled="batchIndex >= migration.batches.length - 1"
                aria-label="下一张二维码"
                @click="batchIndex++"
              >
                <UiIcon name="chevron-right" :size="13" />
              </button>
            </div>

            <div>
              <p class="text-body font-semibold text-fg">
                手机扫码迁移（含 <span class="tabular-nums">{{ currentBatch?.accounts.length ?? 0 }}</span> 个账户）
              </p>
              <p class="mt-1 text-caption text-muted">
                兼容 Google Authenticator / Aegis / 2FAS / Chassis，每张最多 10 个
              </p>
            </div>

            <div v-if="migration.customPeriodAccounts.length" class="totp-banner is-warn w-full text-left">
              <UiIcon name="alert" :size="14" class="shrink-0" />
              <span>
                {{ migration.customPeriodAccounts.map((a) => a.issuer || a.name).join('、') }} 非 30 秒周期，
                Google 迁移格式默认按 30 秒导入；如需保留周期请改用「标准链接」或「JSON 备份」。
              </span>
            </div>

            <div class="flex flex-wrap items-center justify-center gap-2 pt-1">
              <button
                type="button"
                class="launcher-btn primary"
                :disabled="!currentQr || saving"
                @click="saveQrPng"
              >
                <UiIcon name="download" :size="14" />{{ saving ? '保存中…' : '保存二维码 PNG' }}
              </button>
              <button
                type="button"
                class="launcher-btn"
                :disabled="!currentBatch"
                @click="copyString(currentBatch?.uri ?? '', '已复制迁移链接')"
              >
                <UiIcon name="copy" :size="14" />复制迁移链接
              </button>
            </div>
          </div>
        </section>

        <!-- ── 方式 B：标准 otpauth:// 链接 ───────────────────── -->
        <section v-else-if="mode === 'otpauth'" class="space-y-3 rounded-lg border border-line bg-panel p-4">
          <div v-if="selectedAccounts.length === 1" class="flex items-center gap-4">
            <div class="totp-qr-frame shrink-0">
              <span v-if="qrLoading" class="text-caption text-muted">生成中…</span>
              <span v-else-if="qrError" class="px-2 text-center text-caption text-danger">{{ qrError }}</span>
              <!-- eslint-disable-next-line vue/no-v-html -->
              <div v-else-if="currentQr?.svg" class="h-full w-full" v-html="currentQr.svg" />
            </div>
            <div class="min-w-0 flex-1 space-y-2">
              <p class="truncate text-body font-semibold text-fg">
                {{ selectedAccounts[0].issuer || '未命名服务' }}
              </p>
              <p class="text-caption text-muted">
                任意验证器可直接扫码，完整保留自定义周期与算法。
              </p>
              <div class="flex flex-wrap items-center gap-2 pt-1">
                <button type="button" class="launcher-btn primary" :disabled="!currentQr || saving" @click="saveQrPng">
                  <UiIcon name="download" :size="14" />{{ saving ? '保存中…' : '保存 PNG' }}
                </button>
                <button type="button" class="launcher-btn" @click="copyString(singleOtpAuthUri, '已复制 otpauth 链接')">
                  <UiIcon name="copy" :size="14" />复制
                </button>
              </div>
            </div>
          </div>

          <div class="space-y-2">
            <div class="flex items-center justify-between">
              <span class="text-caption font-medium text-muted">标准 URI 清单</span>
              <span class="text-caption tabular-nums text-muted">共 {{ selectedCount }} 条</span>
            </div>
            <textarea
              :value="otpAuthLines"
              readonly
              class="launcher-input launcher-scroll h-32 resize-none font-mono !text-caption"
              spellcheck="false"
            />
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              class="launcher-btn primary"
              :disabled="saving"
              @click="saveOtpAuthTxt"
            >
              <UiIcon name="download" :size="14" />{{ saving ? '保存中…' : '保存为 .txt' }}
            </button>
            <button
              type="button"
              class="launcher-btn"
              @click="copyString(otpAuthLines, `已复制 ${selectedCount} 条 otpauth 链接`)"
            >
              <UiIcon name="copy" :size="14" />复制全部链接
            </button>
          </div>
          <p class="text-caption text-muted">每行一条，支持导入 1Password / Bitwarden / KeePass / Chassis</p>
        </section>

        <!-- ── 方式 C：JSON 备份（明文或口令加密） ────────────── -->
        <section v-else class="totp-group-card">
          <div class="totp-group-row totp-group-row-compact">
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-2">
                <UiIcon :name="encryptExport ? 'lock' : 'unlock'" :size="14" class="text-muted" />
                <span class="text-body font-medium text-fg">口令加密导出</span>
                <span v-if="encryptExport" class="launcher-chip totp-badge-ok">AES-GCM</span>
              </div>
              <p class="mt-1 text-caption text-muted">
                PBKDF2(250k) 派生密钥加密，导入时需验证口令
              </p>
            </div>
            <button
              type="button"
              role="switch"
              class="totp-switch"
              :class="{ 'is-on': encryptExport }"
              :aria-checked="encryptExport"
              aria-label="使用口令加密导出"
              @click="encryptExport = !encryptExport"
            >
              <span class="totp-switch-thumb" />
            </button>
          </div>

          <div class="space-y-3 border-t border-line p-4">
            <div v-if="encryptExport" class="space-y-2">
              <div class="totp-input-wrap">
                <input
                  v-model="password"
                  class="launcher-input"
                  :type="showPwd ? 'text' : 'password'"
                  placeholder="设置导出加密口令（至少 8 位）"
                  autocomplete="new-password"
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
                v-model="password2"
                class="launcher-input"
                :type="showPwd ? 'text' : 'password'"
                placeholder="再次输入确认口令"
                autocomplete="new-password"
              />

              <div v-if="password" class="flex items-center gap-2 pt-1">
                <div class="flex flex-1 gap-1">
                  <span
                    v-for="n in 4"
                    :key="n"
                    class="totp-meter-seg"
                    :class="n <= pwdScore ? pwdTone : ''"
                  />
                </div>
                <span class="text-caption" :class="pwdMismatch ? 'text-danger' : pwdHint ? 'text-warn' : 'text-success'">
                  {{ pwdMismatch ? '两次口令不一致' : pwdHint || '强度良好' }}
                </span>
              </div>
            </div>

            <div v-else class="totp-banner is-warn">
              <UiIcon name="alert" :size="14" class="shrink-0" />
              <span>明文 JSON 包含完整密钥、分组与备注信息，转移后请及时妥善清理。</span>
            </div>

            <div class="flex flex-wrap items-center gap-2 pt-1">
              <button type="button" class="launcher-btn primary" :disabled="!canExportJson" @click="saveJsonBackup">
                <UiIcon name="download" :size="14" />
                {{ saving ? '保存中…' : encryptExport ? '保存加密 .json' : '保存明文 .json' }}
              </button>
              <button type="button" class="launcher-btn" :disabled="!canExportJson" @click="copyJsonBackup">
                <UiIcon name="copy" :size="14" />复制 JSON
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>

    <template #footer>
      <span class="launcher-hint text-caption text-muted">
        <UiIcon name="lock" :size="12" />全部离线生成，密钥不会离开本机
      </span>
      <button type="button" class="launcher-btn ml-auto" @click="emit('close')">完成</button>
    </template>
  </UiDialog>
</template>
