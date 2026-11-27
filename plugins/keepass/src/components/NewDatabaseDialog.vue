<script setup lang="ts">
import { computed, ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { dialog as dialogApi } from '@launcher/api'
import { describeVaultError, newKeyFileBytes } from '../core/kdbx'
import { readAnyFile, writeNewFile } from '../core/vaultFile'

const emit = defineEmits<{
  (
    e: 'create',
    payload: { path: string; name: string; password: string; keyFile: Uint8Array | null; kdf: 'argon2' | 'aes' },
  ): void
  (e: 'close'): void
}>()

const name = ref('我的密码库')
const path = ref('')
const password = ref('')
const confirm = ref('')
const kdf = ref<'argon2' | 'aes'>('argon2')
const keyMode = ref<'none' | 'new' | 'existing'>('none')
const keyPath = ref('')
const keyBytes = ref<Uint8Array | null>(null)
const busy = ref(false)
const error = ref('')

const canSubmit = computed(
  () => !busy.value && path.value.trim() !== '' && (password.value.length > 0 || keyMode.value !== 'none'),
)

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
    if (keyMode.value === 'new') {
      const target = await dialogApi.saveFile({
        title: '保存密钥文件',
        fileName: (name.value.trim() || '密码库') + '.keyx',
        extensions: ['keyx', 'key'],
      })
      if (!target) return
      keyFile = await newKeyFileBytes(2)
      await writeNewFile(target, keyFile, { kind: 'any', overwrite: true })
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
    <div class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-x-2 gap-y-2">
      <label class="text-[11.5px] text-muted">名称</label>
      <input v-model="name" class="launcher-input" placeholder="我的密码库" spellcheck="false" />

      <label class="text-[11.5px] text-muted">保存到</label>
      <div class="flex items-center gap-1.5">
        <input v-model="path" class="launcher-input min-w-0 flex-1" placeholder="选择 .kdbx 的保存位置" spellcheck="false" />
        <button class="launcher-btn shrink-0" :disabled="busy" @click="pickPath">选择…</button>
      </div>

      <label class="text-[11.5px] text-muted">主密码</label>
      <input v-model="password" type="password" class="launcher-input" placeholder="至少留空时需配密钥文件" autocomplete="new-password" />

      <label class="text-[11.5px] text-muted">确认密码</label>
      <input v-model="confirm" type="password" class="launcher-input" placeholder="再输一次" autocomplete="new-password" />

      <label class="text-[11.5px] text-muted">加密参数</label>
      <div class="flex flex-wrap items-center gap-1.5 text-[11.5px]">
        <button
          class="launcher-btn ghost"
          :class="kdf === 'argon2' ? 'bg-active text-fg' : ''"
          @click="kdf = 'argon2'"
        >
          Argon2d（推荐）
        </button>
        <button class="launcher-btn ghost" :class="kdf === 'aes' ? 'bg-active text-fg' : ''" @click="kdf = 'aes'">
          AES-KDF（兼容旧工具）
        </button>
        <span class="block w-full text-[11px] text-faint">
          Argon2d 使用 kdbxweb 默认参数（约 1 GiB 内存、1–2 秒）；AES-KDF 兼容只认 KDBX 3.x 的旧客户端。
        </span>
      </div>

      <label class="text-[11.5px] text-muted">密钥文件</label>
      <div class="flex flex-col gap-1.5 text-[11.5px]">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            class="launcher-btn ghost"
            :class="keyMode === 'none' ? 'bg-active text-fg' : ''"
            @click="chooseKeyMode('none')"
          >
            不用
          </button>
          <button
            class="launcher-btn ghost"
            :class="keyMode === 'new' ? 'bg-active text-fg' : ''"
            @click="chooseKeyMode('new')"
          >
            新建密钥文件
          </button>
          <button
            class="launcher-btn ghost"
            :class="keyMode === 'existing' ? 'bg-active text-fg' : ''"
            @click="chooseKeyMode('existing')"
          >
            使用现有…
          </button>
        </div>
        <div v-if="keyMode === 'existing'" class="flex items-center gap-1.5">
          <span class="min-w-0 flex-1 truncate text-[11px] text-muted">{{ keyPath || '还没选择' }}</span>
          <button class="launcher-btn ghost" @click="pickExistingKey">
            <UiIcon name="folder" :size="12" />
            重新选择
          </button>
        </div>
        <span v-if="keyMode === 'new'" class="text-[11px] text-faint">提交时会让你选密钥文件的保存位置（.keyx）。</span>
      </div>
    </div>

    <p v-if="error" class="mt-2 text-[11.5px] text-danger">{{ error }}</p>

    <template #footer>
      <button class="launcher-btn ghost" @click="emit('close')">取消</button>
      <button class="launcher-btn primary ml-auto" :disabled="!canSubmit" @click="submit">
        <UiIcon v-if="busy" name="loader" :size="13" class="animate-spin" />
        创建
      </button>
    </template>
  </UiDialog>
</template>
