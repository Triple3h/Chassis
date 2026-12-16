<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { generatePassphrase } from '../core/passphrase'
import {
  evaluatePasswordStrength,
  generatePassword,
  tokenizePassword,
  type PasswordOptions,
} from '../core/password'
import type { GeneratorPrefs } from '../core/prefs'

const props = withDefaults(
  defineProps<{
    modelValue: GeneratorPrefs
    mode?: 'inline' | 'standalone'
    autoSync?: boolean
  }>(),
  {
    mode: 'standalone',
    autoSync: false,
  },
)

const emit = defineEmits<{
  (e: 'update:modelValue', value: GeneratorPrefs): void
  (e: 'generated', value: string): void
  (e: 'apply', value: string): void
  (e: 'keep'): void
  (e: 'copy', value: string): void
}>()

const candidate = ref('')
const history = ref<string[]>([])
const copied = ref(false)
let copyTimer = 0

const LENGTH_PRESETS = [12, 16, 20, 32] as const
const SEPARATORS = [
  { value: '-', label: '-' },
  { value: '.', label: '.' },
  { value: '_', label: '_' },
  { value: ' ', label: '空格' },
] as const

const CHARSET_KEYS: Array<{ key: keyof Pick<PasswordOptions, 'uppercase' | 'lowercase' | 'digits' | 'symbols'>; label: string }> = [
  { key: 'uppercase', label: 'A-Z 大写' },
  { key: 'lowercase', label: 'a-z 小写' },
  { key: 'digits', label: '0-9 数字' },
  { key: 'symbols', label: '!@# 符号' },
]

const activeCharsetCount = computed(() => {
  const p = props.modelValue.password
  return [p.uppercase, p.lowercase, p.digits, p.symbols].filter(Boolean).length
})

const tokens = computed(() => tokenizePassword(candidate.value))
const strength = computed(() => evaluatePasswordStrength(candidate.value))

const strengthTextClass = computed(() => {
  if (strength.value.tone === 'danger') return 'text-danger'
  if (strength.value.tone === 'warn') return 'text-warn'
  if (strength.value.tone === 'success') return 'text-success'
  return 'text-muted'
})

const strengthSegClass = computed(() => {
  if (strength.value.tone === 'danger') return 'is-danger'
  if (strength.value.tone === 'warn') return 'is-warn'
  if (strength.value.tone === 'success') return 'is-success'
  return ''
})

function computeValue(prefs: GeneratorPrefs): string {
  if (prefs.mode === 'passphrase') {
    return generatePassphrase(prefs.passphrase)
  }
  return generatePassword(prefs.password)
}

function recordHistory(prev: string, next: string): void {
  if (props.mode !== 'standalone') return
  if (!prev || prev === next) return
  history.value = [prev, ...history.value.filter((item) => item !== prev && item !== next)].slice(0, 5)
}

function regenerate(prefs: GeneratorPrefs = props.modelValue, pushHistory = true): void {
  const prev = candidate.value
  const next = computeValue(prefs)
  if (!next) return
  if (pushHistory) recordHistory(prev, next)
  candidate.value = next
  if (props.autoSync) emit('generated', next)
}

function updatePrefs(next: GeneratorPrefs): void {
  emit('update:modelValue', next)
  regenerate(next, false)
}

function setMode(mode: 'password' | 'passphrase'): void {
  if (props.modelValue.mode === mode) return
  updatePrefs({ ...props.modelValue, mode })
}

function setPasswordLength(length: number): void {
  const clamped = Math.min(64, Math.max(8, Math.round(length) || 20))
  updatePrefs({
    ...props.modelValue,
    password: { ...props.modelValue.password, length: clamped },
  })
}

function toggleCharset(key: 'uppercase' | 'lowercase' | 'digits' | 'symbols'): void {
  const current = props.modelValue.password[key]
  if (current && activeCharsetCount.value <= 1) return
  updatePrefs({
    ...props.modelValue,
    password: { ...props.modelValue.password, [key]: !current },
  })
}

function toggleAvoidAmbiguous(): void {
  updatePrefs({
    ...props.modelValue,
    password: { ...props.modelValue.password, avoidAmbiguous: !props.modelValue.password.avoidAmbiguous },
  })
}

function setWords(words: number): void {
  const clamped = Math.min(10, Math.max(3, Math.round(words) || 5))
  updatePrefs({
    ...props.modelValue,
    passphrase: { ...props.modelValue.passphrase, words: clamped },
  })
}

function setSeparator(separator: string): void {
  updatePrefs({
    ...props.modelValue,
    passphrase: { ...props.modelValue.passphrase, separator },
  })
}

function togglePassphraseOption(key: 'capitalize' | 'includeNumber'): void {
  updatePrefs({
    ...props.modelValue,
    passphrase: { ...props.modelValue.passphrase, [key]: !props.modelValue.passphrase[key] },
  })
}

function copyValue(value: string): void {
  if (!value) return
  emit('copy', value)
  copied.value = true
  window.clearTimeout(copyTimer)
  copyTimer = window.setTimeout(() => {
    copied.value = false
  }, 1500)
}

onMounted(() => {
  regenerate(props.modelValue, false)
})

onUnmounted(() => {
  window.clearTimeout(copyTimer)
})

defineExpose({
  regenerate: () => regenerate(props.modelValue, true),
  currentValue: () => candidate.value,
})
</script>

<template>
  <div class="kdbx-card flex flex-col gap-3 p-3">
    <div class="flex flex-wrap items-center gap-2">
      <div class="kdbx-seg" role="tablist" aria-label="生成模式">
        <button
          type="button"
          role="tab"
          :aria-selected="modelValue.mode === 'password'"
          class="kdbx-seg-btn"
          :class="modelValue.mode === 'password' ? 'is-active' : ''"
          @click="setMode('password')"
        >
          随机密码
        </button>
        <button
          type="button"
          role="tab"
          :aria-selected="modelValue.mode === 'passphrase'"
          class="kdbx-seg-btn"
          :class="modelValue.mode === 'passphrase' ? 'is-active' : ''"
          @click="setMode('passphrase')"
        >
          密码短语
        </button>
      </div>

      <div class="ml-auto flex items-center gap-1">
        <button
          type="button"
          class="kdbx-icon-btn"
          title="重新生成"
          aria-label="重新生成"
          @click="regenerate(modelValue, true)"
        >
          <UiIcon name="refresh" :size="13" />
        </button>
        <button
          type="button"
          class="kdbx-icon-btn"
          :class="copied ? 'is-success' : ''"
          :title="copied ? '已复制' : '复制'"
          aria-label="复制生成结果"
          @click="copyValue(candidate)"
        >
          <UiIcon :name="copied ? 'check' : 'copy'" :size="13" />
        </button>
      </div>
    </div>

    <div
      v-if="mode === 'standalone' || !autoSync"
      class="rounded-md border border-line bg-panelstrong px-3 py-2"
    >
      <div class="select-all break-all font-mono text-body leading-5">
        <span
          v-for="(tok, idx) in tokens"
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
    </div>

    <div class="flex items-center gap-2">
      <div class="flex flex-1 items-center gap-1" aria-hidden="true">
        <span
          v-for="seg in 4"
          :key="seg"
          class="kdbx-meter-seg"
          :class="seg <= strength.score ? strengthSegClass : ''"
        />
      </div>
      <span class="shrink-0 text-caption font-medium tabular-nums" :class="strengthTextClass">
        {{ strength.label }} · ~{{ strength.entropyBits }} bit
      </span>
    </div>

    <template v-if="modelValue.mode === 'password'">
      <div class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <span class="w-12 shrink-0 text-caption text-muted">长度</span>
          <input
            type="range"
            min="8"
            max="64"
            :value="modelValue.password.length"
            class="kdbx-range min-w-0 flex-1"
            aria-label="密码长度"
            @input="setPasswordLength(Number(($event.target as HTMLInputElement).value))"
          />
          <span class="w-11 shrink-0 text-right font-mono text-ui font-medium tabular-nums">
            {{ modelValue.password.length }} 位
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-1">
          <span class="mr-1 text-caption text-faint">常用</span>
          <button
            v-for="preset in LENGTH_PRESETS"
            :key="preset"
            type="button"
            class="kdbx-chip-toggle tabular-nums"
            :class="modelValue.password.length === preset ? 'is-on' : ''"
            @click="setPasswordLength(preset)"
          >
            {{ preset }}
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-2 pt-1">
          <button
            v-for="item in CHARSET_KEYS"
            :key="item.key"
            type="button"
            class="kdbx-chip-toggle"
            :class="modelValue.password[item.key] ? 'is-on' : ''"
            :disabled="activeCharsetCount <= 1 && modelValue.password[item.key]"
            @click="toggleCharset(item.key)"
          >
            {{ item.label }}
          </button>
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="modelValue.password.avoidAmbiguous ? 'is-on' : ''"
            title="排除 Il1O0o 等易混淆字符"
            @click="toggleAvoidAmbiguous"
          >
            排除易混
          </button>
        </div>
      </div>
    </template>

    <template v-else>
      <div class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <span class="w-12 shrink-0 text-caption text-muted">词数</span>
          <input
            type="range"
            min="3"
            max="10"
            :value="modelValue.passphrase.words"
            class="kdbx-range min-w-0 flex-1"
            aria-label="词数"
            @input="setWords(Number(($event.target as HTMLInputElement).value))"
          />
          <span class="w-11 shrink-0 text-right font-mono text-ui font-medium tabular-nums">
            {{ modelValue.passphrase.words }} 词
          </span>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <span class="text-caption text-muted">分隔符</span>
          <div class="kdbx-seg">
            <button
              v-for="sep in SEPARATORS"
              :key="sep.value"
              type="button"
              class="kdbx-seg-btn"
              :class="modelValue.passphrase.separator === sep.value ? 'is-active' : ''"
              @click="setSeparator(sep.value)"
            >
              {{ sep.label }}
            </button>
          </div>
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="modelValue.passphrase.capitalize ? 'is-on' : ''"
            @click="togglePassphraseOption('capitalize')"
          >
            首字母大写
          </button>
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="modelValue.passphrase.includeNumber ? 'is-on' : ''"
            @click="togglePassphraseOption('includeNumber')"
          >
            附加数字
          </button>
        </div>
      </div>
    </template>

    <div v-if="mode === 'inline' && !autoSync" class="flex items-center gap-2 border-t border-line pt-2">
      <button type="button" class="launcher-btn ghost" @click="emit('keep')">保留原密码</button>
      <button type="button" class="launcher-btn primary ml-auto" @click="emit('apply', candidate)">
        替换为新密码
      </button>
    </div>

    <div v-if="mode === 'standalone' && history.length" class="border-t border-line pt-2">
      <div class="mb-1 text-caption text-muted">本次最近生成（仅内存暂存）</div>
      <div class="flex flex-col gap-1">
        <button
          v-for="item in history"
          :key="item"
          type="button"
          class="flex items-center gap-2 rounded-sm px-2 py-1 text-left font-mono text-caption text-muted hover:bg-hover hover:text-fg"
          title="点击复制此密码"
          @click="copyValue(item)"
        >
          <span class="min-w-0 flex-1 truncate">{{ item }}</span>
          <UiIcon name="copy" :size="11" class="shrink-0 text-faint" />
        </button>
      </div>
    </div>
  </div>
</template>
