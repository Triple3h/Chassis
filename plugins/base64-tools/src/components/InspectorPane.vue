<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { useToast } from '@launcher/ui/toast'
import { copyTextSmart, readClipboardTextSmart } from '../core/hostFile'
import { bytesToHex, decodeToBytes, formatByteSize, formatHexDump } from '../core/base64'
import { decodeBasicAuth, encodeBasicAuth, parseJwt } from '../core/inspect'
import { detectFileType } from '../core/sniff'

const SAMPLE_JWT =
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyXzEwMjQiLCJuYW1lIjoiQ2hhc3NpcyBEZXYiLCJyb2xlIjoiYWRtaW4iLCJpYXQiOjE3MzAwMDAwMDB9.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c'

const emit = defineEmits<{
  openAsFile: [base64: string]
}>()

const toast = useToast()

type SubMode = 'jwt' | 'basic' | 'diagnose'
const subMode = ref<SubMode>('jwt')

/* ── JWT ─────────────────────────────────────────────────────── */
const jwtInput = ref('')
const jwtResult = computed(() => (jwtInput.value.trim() ? parseJwt(jwtInput.value) : null))

const jwtStatusMeta = computed(() => {
  if (!jwtResult.value || !jwtResult.value.ok) return null
  switch (jwtResult.value.status) {
    case 'valid':
      return { label: '有效期内', cls: 'b64-badge-ok' }
    case 'expired':
      return { label: '已过期', cls: 'b64-badge-err' }
    case 'not-yet-valid':
      return { label: '尚未生效', cls: 'b64-badge-warn' }
    case 'no-exp':
      return { label: '未设置过期时间', cls: '' }
  }
})

async function pasteJwt(): Promise<void> {
  const txt = await readClipboardTextSmart()
  if (txt == null) {
    toast.err('读取剪贴板失败，请直接按 ⌘V / Ctrl+V 粘贴')
    return
  }
  jwtInput.value = txt
}

/* ── Basic Auth ──────────────────────────────────────────────── */
const basicUser = ref('')
const basicPass = ref('')
const showPass = ref(false)
const basicRawInput = ref('')

const basicEncoded = computed(() => {
  if (!basicUser.value && !basicPass.value) return null
  return encodeBasicAuth(basicUser.value, basicPass.value)
})

const basicDecoded = computed(() => {
  if (!basicRawInput.value.trim()) return null
  return decodeBasicAuth(basicRawInput.value)
})

function fillBasicSample(): void {
  basicUser.value = 'developer'
  basicPass.value = 'chassis-secret'
  basicRawInput.value = encodeBasicAuth(basicUser.value, basicPass.value).header
}

/* ── 结构诊断 & SHA-256 / Hex Dump ───────────────────────────── */
const diagInput = ref('')
const diagSha256 = ref('')
let shaJob = 0

const diagResult = computed(() => {
  if (!diagInput.value.trim()) return null
  const dec = decodeToBytes(diagInput.value)
  if (!dec.ok) return { ok: false as const, error: dec.error }
  const info = detectFileType(dec.bytes, dec.declaredMime)
  return {
    ok: true as const,
    dec,
    info,
    hexDump: formatHexDump(dec.bytes, 512),
  }
})

watch(diagResult, async (val) => {
  const job = ++shaJob
  diagSha256.value = ''
  if (!val || !val.ok || !globalThis.crypto?.subtle) return
  try {
    const digest = await crypto.subtle.digest('SHA-256', val.dec.bytes.slice())
    if (job !== shaJob) return
    diagSha256.value = bytesToHex(new Uint8Array(digest), false)
  } catch {
    if (job === shaJob) diagSha256.value = ''
  }
})

async function copyValue(value: string, label: string): Promise<void> {
  if (!value) return
  if (await copyTextSmart(value)) toast.ok(`已复制 ${label}`)
  else toast.err('复制失败')
}

function seedJwt(token: string): void {
  subMode.value = 'jwt'
  jwtInput.value = token
}

defineExpose({ seedJwt })
</script>

<template>
  <div class="flex flex-1 flex-col min-h-0 gap-3 p-3 overflow-hidden">
    <!-- 子模式切换 -->
    <div class="flex flex-wrap items-center justify-between gap-2 shrink-0">
      <div class="b64-seg" role="tablist" aria-label="速查工具">
        <button
          type="button"
          role="tab"
          class="b64-seg-btn"
          :class="{ 'is-active': subMode === 'jwt' }"
          :aria-selected="subMode === 'jwt'"
          @click="subMode = 'jwt'"
        >
          JWT 令牌解码
        </button>
        <button
          type="button"
          role="tab"
          class="b64-seg-btn"
          :class="{ 'is-active': subMode === 'basic' }"
          :aria-selected="subMode === 'basic'"
          @click="subMode = 'basic'"
        >
          HTTP Basic Auth
        </button>
        <button
          type="button"
          role="tab"
          class="b64-seg-btn"
          :class="{ 'is-active': subMode === 'diagnose' }"
          :aria-selected="subMode === 'diagnose'"
          @click="subMode = 'diagnose'"
        >
          结构诊断 & Hex
        </button>
      </div>

      <span class="flex items-center gap-2 text-caption text-muted">
        <UiIcon name="shield-check" :size="14" class="text-success" />
        <span>全部解析在本地离线完成，不联网、不落盘</span>
      </span>
    </div>

    <!-- 1. JWT 令牌解码 -->
    <div v-if="subMode === 'jwt'" class="flex flex-1 flex-col min-h-0 gap-3 overflow-hidden">
      <section class="b64-card flex flex-col rounded-lg shrink-0 overflow-hidden">
        <div class="flex items-center justify-between gap-2 border-b border-line px-3 py-2">
          <span class="text-ui font-medium text-fg">JWT 字符串（兼容 Bearer 前缀）</span>
          <div class="flex items-center gap-1">
            <button type="button" class="launcher-btn ghost px-2 py-1" @click="pasteJwt">
              <UiIcon name="clipboard" :size="13" />
              <span>粘贴</span>
            </button>
            <button type="button" class="launcher-btn ghost px-2 py-1" @click="jwtInput = SAMPLE_JWT">
              <UiIcon name="wand" :size="13" />
              <span>示例</span>
            </button>
            <button
              v-if="jwtInput"
              type="button"
              class="launcher-btn ghost px-2 py-1"
              @click="jwtInput = ''"
            >
              <UiIcon name="trash" :size="13" />
            </button>
          </div>
        </div>
        <textarea
          v-model="jwtInput"
          rows="3"
          spellcheck="false"
          class="b64-textarea launcher-scroll"
          placeholder="粘贴 eyJhbGciOiJIUzI1NiIs... 三段式 JWT，自动解出 Header、Payload 与过期状态"
          aria-label="JWT 输入"
        />
      </section>

      <div
        v-if="jwtResult && !jwtResult.ok"
        class="b64-card flex items-center gap-2 rounded-lg p-3 text-ui text-danger"
      >
        <UiIcon name="alert-circle" :size="16" class="shrink-0" />
        <span>{{ jwtResult.error }}</span>
      </div>

      <template v-else-if="jwtResult && jwtResult.ok">
        <div class="flex flex-wrap items-center gap-2 shrink-0">
          <span v-if="jwtStatusMeta" class="launcher-chip" :class="jwtStatusMeta.cls">
            {{ jwtStatusMeta.label }}
          </span>
          <span class="launcher-chip">算法 {{ jwtResult.alg }}</span>
          <span class="launcher-chip">类型 {{ jwtResult.typ }}</span>
          <span class="launcher-chip">签名 {{ jwtResult.signatureBytes }} B</span>
          <span v-for="t in jwtResult.times" :key="t.key" class="launcher-chip">
            {{ t.label }}：{{ t.formatted }}（{{ t.relative }}）
          </span>
        </div>

        <div class="b64-split-grid grid flex-1 min-h-0 grid-cols-2 gap-3 overflow-hidden">
          <section class="b64-card flex flex-col rounded-lg min-h-0 overflow-hidden">
            <div class="flex items-center justify-between border-b border-line px-3 py-2">
              <span class="text-ui font-medium text-fg">Header</span>
              <button
                type="button"
                class="launcher-btn ghost px-2 py-1"
                @click="copyValue(jwtResult.headerRaw, 'Header')"
              >
                <UiIcon name="copy" :size="13" />
                <span>复制</span>
              </button>
            </div>
            <pre class="b64-code-pre launcher-scroll flex-1 p-3 text-fg">{{ jwtResult.headerRaw }}</pre>
          </section>

          <section class="b64-card flex flex-col rounded-lg min-h-0 overflow-hidden">
            <div class="flex items-center justify-between border-b border-line px-3 py-2">
              <span class="text-ui font-medium text-fg">Payload</span>
              <button
                type="button"
                class="launcher-btn primary px-3 py-1"
                @click="copyValue(jwtResult.payloadRaw, 'Payload')"
              >
                <UiIcon name="copy" :size="13" />
                <span>复制 Payload</span>
              </button>
            </div>
            <pre class="b64-code-pre launcher-scroll flex-1 p-3 text-fg">{{ jwtResult.payloadRaw }}</pre>
          </section>
        </div>
      </template>

      <div v-else class="b64-card flex flex-1 flex-col items-center justify-center gap-3 rounded-lg p-4 text-center">
        <UiIcon name="key" :size="26" class="text-faint" variant="duotone" />
        <div class="text-ui text-muted">粘贴任意 JWT 即可离线拆解 Header / Payload 与签发、过期时间</div>
        <button type="button" class="launcher-btn" @click="jwtInput = SAMPLE_JWT">
          <UiIcon name="wand" :size="13" />
          <span>载入示例 JWT</span>
        </button>
      </div>
    </div>

    <!-- 2. HTTP Basic Auth -->
    <div v-else-if="subMode === 'basic'" class="b64-split-grid grid flex-1 min-h-0 grid-cols-2 gap-3 overflow-hidden">
      <!-- 生成 -->
      <section class="b64-card flex flex-col rounded-lg p-4 gap-3 overflow-auto launcher-scroll">
        <div class="flex items-center justify-between">
          <span class="text-body font-semibold text-fg">生成 Basic Auth</span>
          <button type="button" class="launcher-btn ghost px-2 py-1" @click="fillBasicSample">
            <UiIcon name="wand" :size="13" />
            <span>示例</span>
          </button>
        </div>

        <label class="space-y-1">
          <span class="text-caption text-muted">用户名</span>
          <input v-model="basicUser" type="text" class="launcher-input" placeholder="例如 admin" />
        </label>

        <label class="space-y-1">
          <span class="text-caption text-muted">密码</span>
          <div class="flex items-center gap-2">
            <input
              v-model="basicPass"
              :type="showPass ? 'text' : 'password'"
              class="launcher-input flex-1"
              placeholder="输入密码（仅内存计算，不保存）"
            />
            <button
              type="button"
              class="launcher-btn shrink-0"
              :title="showPass ? '隐藏密码' : '显示密码'"
              @click="showPass = !showPass"
            >
              <UiIcon :name="showPass ? 'eye-off' : 'eye'" :size="14" />
            </button>
          </div>
        </label>

        <div v-if="basicEncoded" class="space-y-3 pt-2 border-t border-line">
          <div class="space-y-1">
            <div class="flex items-center justify-between text-caption text-muted">
              <span>Authorization 请求头</span>
              <button
                type="button"
                class="launcher-btn primary py-1 px-3"
                @click="copyValue(basicEncoded.header, 'Authorization Header')"
              >
                <UiIcon name="copy" :size="12" />
                <span>复制 Header</span>
              </button>
            </div>
            <div class="rounded-md border border-line bg-panel2 p-3 launcher-mono text-caption break-all text-fg">
              {{ basicEncoded.header }}
            </div>
          </div>

          <div class="space-y-1">
            <div class="flex items-center justify-between text-caption text-muted">
              <span>纯 Base64 凭据</span>
              <button
                type="button"
                class="launcher-btn py-1 px-3"
                @click="copyValue(basicEncoded.token, 'Base64 凭据')"
              >
                <UiIcon name="copy" :size="12" />
                <span>复制</span>
              </button>
            </div>
            <div class="rounded-md border border-line bg-panel2 p-3 launcher-mono text-caption break-all text-fg">
              {{ basicEncoded.token }}
            </div>
          </div>
        </div>
      </section>

      <!-- 解析 -->
      <section class="b64-card flex flex-col rounded-lg p-4 gap-3 overflow-auto launcher-scroll">
        <div class="flex items-center justify-between">
          <span class="text-body font-semibold text-fg">反向解析 Basic Auth</span>
          <button
            v-if="basicRawInput"
            type="button"
            class="launcher-btn ghost px-2 py-1"
            @click="basicRawInput = ''"
          >
            <UiIcon name="trash" :size="13" />
            <span>清空</span>
          </button>
        </div>

        <label class="space-y-1">
          <span class="text-caption text-muted">粘贴 Authorization Header 或 Base64 凭据</span>
          <textarea
            v-model="basicRawInput"
            rows="3"
            spellcheck="false"
            class="launcher-input launcher-mono"
            placeholder="Authorization: Basic ZGV2ZWxvcGVyOmNoYXNzaXMtc2VjcmV0"
          />
        </label>

        <div v-if="basicDecoded && !basicDecoded.ok" class="text-caption text-danger">
          {{ basicDecoded.error }}
        </div>

        <div v-else-if="basicDecoded && basicDecoded.ok" class="space-y-3 pt-2 border-t border-line">
          <div class="flex items-center justify-between gap-2 rounded-md border border-line bg-panel2 p-3">
            <div class="min-w-0">
              <div class="text-caption text-muted">用户名</div>
              <div class="launcher-mono text-ui text-fg break-all">{{ basicDecoded.username }}</div>
            </div>
            <button
              type="button"
              class="launcher-btn shrink-0"
              @click="copyValue(basicDecoded.username, '用户名')"
            >
              复制
            </button>
          </div>
          <div class="flex items-center justify-between gap-2 rounded-md border border-line bg-panel2 p-3">
            <div class="min-w-0">
              <div class="text-caption text-muted">密码</div>
              <div class="launcher-mono text-ui text-fg break-all">{{ basicDecoded.password }}</div>
            </div>
            <button
              type="button"
              class="launcher-btn shrink-0"
              @click="copyValue(basicDecoded.password, '密码')"
            >
              复制
            </button>
          </div>
        </div>
      </section>
    </div>

    <!-- 3. 结构诊断 & Hex Dump -->
    <div v-else class="b64-split-grid grid flex-1 min-h-0 grid-cols-2 gap-3 overflow-hidden">
      <section class="b64-card flex flex-col rounded-lg min-h-0 overflow-hidden">
        <div class="flex items-center justify-between border-b border-line px-3 py-2">
          <span class="text-ui font-medium text-fg">待检测的 Base64 / Data URI / PEM</span>
          <button
            v-if="diagInput"
            type="button"
            class="launcher-btn ghost px-2 py-1"
            @click="diagInput = ''"
          >
            <UiIcon name="trash" :size="13" />
            <span>清空</span>
          </button>
        </div>
        <textarea
          v-model="diagInput"
          spellcheck="false"
          class="b64-textarea launcher-scroll flex-1"
          placeholder="粘贴任意一段 Base64、Data URI 或 PEM 证书块，检测合法性、变体、魔数、SHA-256 与十六进制内容…"
          aria-label="结构诊断输入"
        />
      </section>

      <section class="b64-card flex flex-col rounded-lg min-h-0 overflow-hidden">
        <div class="flex items-center justify-between border-b border-line px-3 py-2">
          <span class="text-ui font-medium text-fg">诊断报告</span>
          <button
            v-if="diagResult?.ok"
            type="button"
            class="launcher-btn primary py-1 px-3"
            @click="emit('openAsFile', diagInput)"
          >
            <span>转为文件预览</span>
            <UiIcon name="arrow-right" :size="12" />
          </button>
        </div>

        <div class="launcher-scroll flex-1 p-3 space-y-3">
          <div v-if="diagResult && !diagResult.ok" class="flex items-start gap-2 text-ui text-danger">
            <UiIcon name="alert-circle" :size="16" class="shrink-0 mt-1" />
            <span>{{ diagResult.error }}</span>
          </div>

          <template v-else-if="diagResult && diagResult.ok">
            <div class="space-y-2 rounded-md border border-line bg-panel2 p-3 text-caption">
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted">校验状态</span>
                <span class="launcher-chip b64-badge-ok">合法 Base64</span>
              </div>
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted">编码变体</span>
                <span class="launcher-mono text-fg">{{ diagResult.dec.variant }}</span>
              </div>
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted">原始填充符 (=)</span>
                <span class="text-fg">{{ diagResult.dec.hadPadding ? '包含' : '无填充' }}</span>
              </div>
              <div v-if="diagResult.dec.strippedWrapper" class="flex items-center justify-between gap-2">
                <span class="text-muted">检测到包裹语法</span>
                <span class="text-fg">{{ diagResult.dec.strippedWrapper }}</span>
              </div>
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted">识别类型 / MIME</span>
                <span class="launcher-mono text-fg">
                  {{ diagResult.info.label }} ({{ diagResult.info.mime }})
                </span>
              </div>
              <div class="flex items-center justify-between gap-2">
                <span class="text-muted">解码字节数</span>
                <span class="launcher-mono text-fg">
                  {{ diagResult.dec.bytes.length.toLocaleString() }} B（{{ formatByteSize(diagResult.dec.bytes.length) }}）
                </span>
              </div>
              <div v-if="diagSha256" class="space-y-1 pt-1 border-t border-line">
                <div class="flex items-center justify-between">
                  <span class="text-muted">SHA-256 指纹</span>
                  <button
                    type="button"
                    class="launcher-btn ghost px-2 py-0"
                    @click="copyValue(diagSha256, 'SHA-256')"
                  >
                    复制
                  </button>
                </div>
                <div class="launcher-mono text-fg break-all">{{ diagSha256 }}</div>
              </div>
            </div>

            <div class="rounded-md border border-line bg-panel2 p-3 space-y-2 overflow-auto">
              <div class="text-caption font-medium text-muted">十六进制转储（Hex Dump）</div>
              <pre class="b64-hexdump text-fg">{{ diagResult.hexDump }}</pre>
            </div>
          </template>

          <div v-else class="flex h-full flex-col items-center justify-center gap-2 text-center text-ui text-muted">
            <UiIcon name="file-search" :size="24" class="text-faint" variant="duotone" />
            <span>在左侧输入 Base64 字符串以查看详细结构诊断与 SHA-256 指纹</span>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>
