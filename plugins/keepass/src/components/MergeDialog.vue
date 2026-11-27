<script setup lang="ts">
import { computed, ref, shallowRef } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiIcon from '@launcher/ui/UiIcon.vue'
import { dialog as dialogApi } from '@launcher/api'
import type { Kdbx, KdbxGroup } from 'kdbxweb'
import { describeVaultError, openVault } from '../core/kdbx'
import { readAnyFile, readVaultFile } from '../core/vaultFile'

const emit = defineEmits<{
  (e: 'merge', payload: { source: Kdbx; name: string; filePath: string }): void
  (e: 'close'): void
}>()

const filePath = ref('')
const password = ref('')
const keyPath = ref('')
const source = shallowRef<Kdbx | null>(null)
const busy = ref(false)
const error = ref('')

const summary = computed(() => {
  if (!source.value) return ''
  let entries = 0
  const walk = (group: KdbxGroup): void => {
    entries += group.entries.length
    for (const child of group.groups) walk(child)
  }
  walk(source.value.getDefaultGroup())
  return entries + ' 个条目'
})

async function pickFile(): Promise<void> {
  try {
    const chosen = await dialogApi.pickFile({ title: '选择要合并的密码库', extensions: ['kdbx'] })
    if (chosen) {
      filePath.value = chosen
      source.value = null
      error.value = ''
    }
  } catch (err) {
    error.value = describeVaultError(err)
  }
}

async function pickKey(): Promise<void> {
  try {
    const chosen = await dialogApi.pickFile({ title: '选择密钥文件' })
    if (chosen) keyPath.value = chosen
  } catch (err) {
    error.value = describeVaultError(err)
  }
}

async function openSource(): Promise<void> {
  if (!filePath.value || busy.value) return
  error.value = ''
  busy.value = true
  try {
    const file = await readVaultFile(filePath.value)
    const keyFile = keyPath.value ? (await readAnyFile(keyPath.value, 1024 * 1024)).bytes : null
    source.value = await openVault(file.bytes, password.value, keyFile)
  } catch (err) {
    error.value = describeVaultError(err)
    source.value = null
  } finally {
    busy.value = false
  }
}

function apply(): void {
  if (!source.value) return
  const name = filePath.value.split(/[\\/]/).pop() || '合并来源'
  emit('merge', { source: source.value, name, filePath: filePath.value })
}
</script>

<template>
  <UiDialog title="合并密码库" size="md" subtitle="同一个库（根组相同）直接合并；不同库会导入到新分组" @close="emit('close')">
    <div class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-x-2 gap-y-2">
      <label class="text-[11.5px] text-muted">来源文件</label>
      <div class="flex items-center gap-1.5">
        <input v-model="filePath" class="launcher-input min-w-0 flex-1" placeholder="选择另一个 .kdbx" spellcheck="false" />
        <button class="launcher-btn shrink-0" :disabled="busy" @click="pickFile">选择…</button>
      </div>

      <label class="text-[11.5px] text-muted">主密码</label>
      <input v-model="password" type="password" class="launcher-input" placeholder="来源库的主密码" autocomplete="off" />

      <label class="text-[11.5px] text-muted">密钥文件</label>
      <div class="flex items-center gap-1.5">
        <input v-model="keyPath" class="launcher-input min-w-0 flex-1" placeholder="可选" spellcheck="false" />
        <button class="launcher-btn shrink-0" :disabled="busy" @click="pickKey">选择…</button>
      </div>
    </div>

    <div class="mt-2 flex items-center gap-1.5">
      <button class="launcher-btn" :disabled="busy || !filePath.trim() || (!password && !keyPath.trim())" @click="openSource">
        <UiIcon v-if="busy" name="loader" :size="12" class="animate-spin" />
        打开来源库
      </button>
      <span v-if="source" class="text-[11.5px] text-muted">已解锁 · {{ summary }}</span>
    </div>

    <p v-if="error" class="mt-2 text-[11.5px] text-danger">{{ error }}</p>

    <template #footer>
      <button class="launcher-btn ghost" @click="emit('close')">取消</button>
      <button class="launcher-btn primary ml-auto" :disabled="!source" @click="apply">合并</button>
    </template>
  </UiDialog>
</template>
