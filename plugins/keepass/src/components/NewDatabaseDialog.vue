<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { dialog as dialogApi } from '@launcher/api'
import { describeVaultError, newKeyFileBytes } from '../core/kdbx'
import { evaluatePasswordStrength } from '../core/password'
import type { GeneratorPrefs } from '../core/prefs'
import { readAnyFile, writeNewFile } from '../core/vaultFile'
import PasswordGeneratorPanel from './PasswordGeneratorPanel.vue'

defineProps<{
  generatorPrefs: GeneratorPrefs
}>()

const emit = defineEmits<{
  (
    e: 'create',
    payload: {
      path: string
      name: string
      password: string
      keyFile: Uint8Array | null
      keyFilePath: string
      kdf: 'argon2' | 'aes'
    },
  ): void
  (e: 'update:generatorPrefs', value: GeneratorPrefs): void
  (e: 'copy', value: string, label: string, secret: boolean): void
  (e: 'close'): void
}>()

const name = ref('我的密码库')
const path = ref('')
const password = ref('')
const confirm = ref('')
const reveal = ref(false)
const generatorOpen = ref(false)
const kdf = ref<'argon2' | 'aes'>('argon2')
const keyMode = ref<'none' | 'new' | 'existing'>('none')
const keyPath = ref('')
const keyBytes = ref<Uint8Array | null>(null)
const busy = ref(false)
const error = ref('')

const canSubmit = computed(
  () => !busy.value && path.value.trim() !== '' && (password.value.length > 0 || keyMode.value !== 'none'),
)

const strength = computed(() => evaluatePasswordStrength(password.value))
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

function onGenerated(value: string): void {
  password.value = value
  confirm.value = value
  reveal.value = true
  error.value = ''
}

async function pickPath(): Promise<void> {
  try {
    const chosen = await dialogApi.saveFile({
      title: '保存新密码库',
      fileName: (name.value.trim() || '密码库') + '.kdbx',
      extensions: ['kdbx'],
    })
    if (chosen) path.value = chosen
  } catch (err) {
    error.value = '当前版本还不支持保存对话框，请更新 App（' + describeVaultError(err) + '）'
  }
}

async function pickExistingKey(): Promise<void> {
  try {
    const chosen = await dialogApi.pickFile({ title: '选择密钥文件' })
    if (!chosen) return
    const { bytes } = await readAnyFile(chosen, 1024 * 1024)
    keyBytes.value = bytes
    keyPath.value = chosen
  } catch (err) {
    error.value = describeVaultError(err)
  }
}

function chooseKeyMode(mode: 'none' | 'new' | 'existing'): void {
  keyMode.value = mode
  if (mode === 'none') {
    keyBytes.value = null
    keyPath.value = ''
  }
  if (mode === 'existing' && !keyBytes.value) void pickExistingKey()
}

async function submit(): Promise<void> {
  if (!canSubmit.value) return
  if (password.value !== confirm.value) {
    error.value = '两次输入的主密码不一致'
    return
  }
  error.value = ''
  busy.value = true
  try {
    let keyFile: Uint8Array | null = null
    let finalKeyPath = keyPath.value
    if (keyMode.value === 'new') {
      const target = await dialogApi.saveFile({
        title: '保存密钥文件',
        fileName: (name.value.trim() || '密码库') + '.keyx',
        extensions: ['keyx', 'key'],
      })
      if (!target) return
      keyFile = await newKeyFileBytes(2)
      await writeNewFile(target, keyFile, { kind: 'any', overwrite: true })
      finalKeyPath = target
    } else if (keyMode.value === 'existing') {
      keyFile = keyBytes.value
      if (!keyFile) {
        error.value = '先把密钥文件选上'
        return
      }
    }
    emit('create', {
      path: path.value.trim(),
      name: name.value.trim() || '密码库',
      password: password.value,
      keyFile,
      keyFilePath: finalKeyPath,
      kdf: kdf.value,
    })
  } catch (err) {
    error.value = describeVaultError(err)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <UiDialog title="新建密码库" size="md" subtitle="创建 KDBX4 文件；密码与密钥文件至少要有一样" @close="emit('close')">
    <div class="grid grid-cols-[68px_minmax(0,1fr)] items-center gap-x-2 gap-y-2.5">
      <label class="text-caption text-muted">名称</label>
      <input v-model="name" class="launcher-input" placeholder="我的密码库" spellcheck="false" />

      <label class="text-caption text-muted">保存到</label>
      <div class="flex items-center gap-2">
        <input v-model="path" class="launcher-input min-w-0 flex-1" placeholder="选择 .kdbx 的保存位置" spellcheck="false" />
        <button type="button" class="launcher-btn shrink-0" :disabled="busy" @click="pickPath">选择…</button>
      </div>

      <label class="self-start pt-2 text-caption text-muted">主密码</label>
      <div class="flex flex-col gap-2">
        <div class="flex items-center gap-2">
          <div class="relative min-w-0 flex-1">
            <input
              v-model="password"
              :type="reveal ? 'text' : 'password'"
              class="launcher-input w-full pr-9"
              placeholder="留空时需配密钥文件"
              autocomplete="new-password"
            />
            <button
              type="button"
              class="kdbx-icon-btn kdbx-icon-btn-sm absolute right-1.5 top-1/2 -translate-y-1/2"
              :title="reveal ? '隐藏' : '显示'"
              @click="reveal = !reveal"
            >
              <UiIcon :name="reveal ? 'eye-off' : 'eye'" :size="13" />
            </button>
          </div>
          <button
            type="button"
            class="launcher-btn shrink-0"
            :class="generatorOpen ? 'bg-active text-accentink' : ''"
            @click="generatorOpen = !generatorOpen"
          >
            <UiIcon name="wand" :size="12" />
            生成
          </button>
        </div>

        <div v-if="password" class="flex items-center gap-2">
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

        <PasswordGeneratorPanel
          v-if="generatorOpen"
          :model-value="generatorPrefs"
          mode="inline"
          :auto-sync="true"
          @update:model-value="emit('update:generatorPrefs', $event)"
          @generated="onGenerated"
          @copy="emit('copy', $event, '主密码', true)"
        />
      </div>

      <label class="text-caption text-muted">确认密码</label>
      <input
        v-model="confirm"
        :type="reveal ? 'text' : 'password'"
        class="launcher-input"
        placeholder="再输一次"
        autocomplete="new-password"
      />

      <label class="self-start pt-1.5 text-caption text-muted">加密参数</label>
      <div class="flex flex-wrap items-center gap-2 text-caption">
        <button
          type="button"
          class="kdbx-chip-toggle"
          :class="kdf === 'argon2' ? 'is-on' : ''"
          @click="kdf = 'argon2'"
        >
          Argon2d（推荐）
        </button>
        <button
          type="button"
          class="kdbx-chip-toggle"
          :class="kdf === 'aes' ? 'is-on' : ''"
          @click="kdf = 'aes'"
        >
          AES-KDF（兼容旧工具）
        </button>
        <span class="block w-full text-caption text-faint">
          Argon2d 抗暴力破解更强（约 1–2 秒）；AES-KDF 兼容只认 KDBX 3.x 的旧客户端。
        </span>
      </div>

      <label class="self-start pt-1.5 text-caption text-muted">密钥文件</label>
      <div class="flex flex-col gap-2 text-caption">
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="keyMode === 'none' ? 'is-on' : ''"
            @click="chooseKeyMode('none')"
          >
            不用
          </button>
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="keyMode === 'new' ? 'is-on' : ''"
            @click="chooseKeyMode('new')"
          >
            新建密钥文件
          </button>
          <button
            type="button"
            class="kdbx-chip-toggle"
            :class="keyMode === 'existing' ? 'is-on' : ''"
            @click="chooseKeyMode('existing')"
          >
            使用现有…
          </button>
        </div>
        <div v-if="keyMode === 'existing'" class="flex items-center gap-2">
          <span class="min-w-0 flex-1 truncate text-caption text-muted">{{ keyPath || '还没选择' }}</span>
          <button type="button" class="launcher-btn ghost" @click="pickExistingKey">
            <UiIcon name="folder" :size="12" />
            重新选择
          </button>
        </div>
        <span v-if="keyMode === 'new'" class="text-caption text-faint">提交时会让你选密钥文件的保存位置（.keyx）。</span>
      </div>
    </div>

    <p v-if="error" class="mt-2 text-caption text-danger">{{ error }}</p>

    <template #footer>
      <button type="button" class="launcher-btn ghost" @click="emit('close')">取消</button>
      <button type="button" class="launcher-btn primary ml-auto" :disabled="!canSubmit" @click="submit">
        <UiIcon v-if="busy" name="loader" :size="13" class="animate-spin" />
        创建
      </button>
    </template>
  </UiDialog>
</template>
