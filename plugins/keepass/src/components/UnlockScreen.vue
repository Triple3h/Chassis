<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'
import UiIcon from '@launcher/ui/UiIcon.vue'

const props = defineProps<{ path: string; keyFilePath: string; error: string; busy: boolean; phase: string }>()
const emit = defineEmits<{
  (e: 'unlock', path: string, password: string, keyFilePath: string): void
  (e: 'reveal', path: string): void
  (e: 'pick'): void
  (e: 'pick-key'): void
  (e: 'clear-key'): void
  (e: 'new-db'): void
  (e: 'open-generator'): void
}>()

const pathDraft = ref(props.path)
const keyDraft = ref(props.keyFilePath)
const showKeyFile = ref(Boolean(props.keyFilePath))
const password = ref('')
const showPassword = ref(false)
const passwordEl = ref<HTMLInputElement | null>(null)

watch(
  () => props.path,
  (value) => {
    pathDraft.value = value
  },
)

watch(
  () => props.keyFilePath,
  (value) => {
    keyDraft.value = value
    if (value) showKeyFile.value = true
  },
)

function focusPassword(): void {
  void nextTick(() => passwordEl.value?.focus())
}

defineExpose({ focusPassword })

onMounted(() => {
  focusPassword()
})

function submit(): void {
  if (props.busy) return
  const path = pathDraft.value.trim()
  if (!path) return
  emit('unlock', path, password.value, keyDraft.value.trim())
}
</script>

<template>
  <div class="flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-6 py-5">
    <div class="w-full max-w-105 rounded-xl border border-line bg-panel p-6">
      <div class="mb-5 flex flex-col items-center gap-2 text-center">
        <span class="grid h-12 w-12 place-items-center rounded-xl border border-line bg-panel2 text-accentink">
          <UiIcon name="key" :size="22" />
        </span>
        <div class="text-title font-semibold">解锁密码库</div>
        <p class="max-w-80 text-caption leading-4 text-muted">
          主密码只在本机内存里用于解密，不会被保存。支持 KDBX 3.1 / 4.x。
        </p>
      </div>

      <form class="flex flex-col gap-2.5" @submit.prevent="submit">
        <label class="text-caption text-muted" for="vault-path">密码库文件</label>
        <div class="flex items-center gap-2">
          <input
            id="vault-path"
            v-model="pathDraft"
            class="launcher-input min-w-0 flex-1"
            placeholder="粘贴 .kdbx 文件路径或点击右侧选择"
            spellcheck="false"
            autocomplete="off"
          />
          <button type="button" class="launcher-btn shrink-0" :disabled="busy" @click="emit('pick')">
            选择…
          </button>
          <button
            type="button"
            class="kdbx-icon-btn"
            title="在访达 / 资源管理器中显示"
            :disabled="!pathDraft.trim()"
            @click="emit('reveal', pathDraft.trim())"
          >
            <UiIcon name="external" :size="14" />
          </button>
        </div>

        <label class="mt-1 text-caption text-muted" for="master-password">主密码</label>
        <div class="relative">
          <input
            id="master-password"
            ref="passwordEl"
            v-model="password"
            :type="showPassword ? 'text' : 'password'"
            class="launcher-input w-full pr-9"
            placeholder="输入主密码"
            autocomplete="current-password"
          />
          <button
            type="button"
            class="kdbx-icon-btn kdbx-icon-btn-sm absolute right-1.5 top-1/2 -translate-y-1/2"
            :title="showPassword ? '隐藏主密码' : '显示主密码'"
            @click="showPassword = !showPassword"
          >
            <UiIcon :name="showPassword ? 'eye-off' : 'eye'" :size="13" />
          </button>
        </div>

        <div v-if="!showKeyFile && !keyDraft" class="pt-0.5">
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-sm px-1 py-0.5 text-caption text-muted hover:text-fg"
            @click="showKeyFile = true"
          >
            <UiIcon name="plus" :size="12" />
            使用密钥文件（可选）
          </button>
        </div>

        <template v-else>
          <label class="mt-1 text-caption text-muted" for="key-file">密钥文件</label>
          <div class="flex items-center gap-2">
            <input
              id="key-file"
              v-model="keyDraft"
              class="launcher-input min-w-0 flex-1"
              placeholder="可选：KeePass 密钥文件（.keyx / 32 字节）"
              spellcheck="false"
              autocomplete="off"
            />
            <button type="button" class="launcher-btn shrink-0" :disabled="busy" @click="emit('pick-key')">
              选择…
            </button>
            <button
              type="button"
              class="kdbx-icon-btn"
              title="不使用密钥文件"
              :disabled="busy"
              @click="keyDraft = ''; showKeyFile = false; emit('clear-key')"
            >
              <UiIcon name="close" :size="13" />
            </button>
          </div>
        </template>

        <button
          type="submit"
          class="launcher-btn primary mt-2 justify-center"
          :disabled="busy || !pathDraft.trim() || (!password && !keyDraft.trim())"
        >
          <UiIcon v-if="busy" name="loader" :size="13" class="animate-spin" />
          {{ busy ? phase : '解锁密码库' }}
        </button>
      </form>

      <p v-if="error" class="mt-3 rounded-md border border-line bg-delbg px-3 py-2 text-caption leading-4 text-delfg">
        {{ error }}
      </p>

      <div class="mt-4 flex items-center justify-center gap-4 border-t border-line pt-3 text-caption">
        <button type="button" class="inline-flex items-center gap-1.5 text-muted hover:text-fg" @click="emit('new-db')">
          <UiIcon name="plus" :size="12" />
          新建密码库
        </button>
        <span class="text-line">|</span>
        <button type="button" class="inline-flex items-center gap-1.5 text-muted hover:text-fg" @click="emit('open-generator')">
          <UiIcon name="wand" :size="12" />
          随机密码生成器
        </button>
      </div>
    </div>
  </div>
</template>
