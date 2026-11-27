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
}>()

const pathDraft = ref(props.path)
const keyDraft = ref(props.keyFilePath)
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
  },
)

onMounted(() => {
  void nextTick(() => passwordEl.value?.focus())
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
    <div class="w-full max-w-[420px]">
      <div class="mb-4 flex flex-col items-center gap-2 text-center">
        <span class="grid h-11 w-11 place-items-center rounded-xl border border-line bg-panel2 text-accentink">
          <UiIcon name="key" :size="20" />
        </span>
        <div class="text-[14px] font-semibold">解锁密码库</div>
        <p class="max-w-[320px] text-[11.5px] leading-4 text-muted">
          主密码只在本机内存里用于解密，不会被保存。支持 KDBX 3.1 / 4.x。
        </p>
      </div>

      <form class="flex flex-col gap-2" @submit.prevent="submit">
        <label class="text-[11.5px] text-muted" for="vault-path">密码库文件</label>
        <div class="flex items-center gap-1.5">
          <input
            id="vault-path"
            v-model="pathDraft"
            class="launcher-input min-w-0 flex-1"
            placeholder="粘贴 .kdbx 文件的绝对路径"
            spellcheck="false"
            autocomplete="off"
          />
          <button type="button" class="launcher-btn shrink-0" :disabled="busy" @click="emit('pick')">
            选择…
          </button>
          <button
            type="button"
            class="launcher-btn ghost shrink-0"
            title="在访达 / 资源管理器中显示"
            :disabled="!pathDraft.trim()"
            @click="emit('reveal', pathDraft.trim())"
          >
            <UiIcon name="external" :size="13" />
          </button>
        </div>

        <label class="mt-1 text-[11.5px] text-muted" for="master-password">主密码</label>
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
            class="launcher-btn ghost absolute right-1 top-1/2 -translate-y-1/2"
            :title="showPassword ? '隐藏' : '显示'"
            @click="showPassword = !showPassword"
          >
            <UiIcon :name="showPassword ? 'eye-off' : 'eye'" :size="13" />
          </button>
        </div>

        <label class="mt-1 text-[11.5px] text-muted" for="key-file">密钥文件</label>
        <div class="flex items-center gap-1.5">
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
            v-if="keyDraft"
            type="button"
            class="launcher-btn ghost shrink-0"
            title="不使用密钥文件"
            :disabled="busy"
            @click="keyDraft = '' ; emit('clear-key')"
          >
            <UiIcon name="close" :size="13" />
          </button>
        </div>

        <button
          type="submit"
          class="launcher-btn primary mt-2 justify-center"
          :disabled="busy || !pathDraft.trim() || (!password && !keyDraft.trim())"
        >
          <UiIcon v-if="busy" name="loader" :size="13" class="animate-spin" />
          {{ busy ? phase : '解锁' }}
        </button>
      </form>

      <p v-if="error" class="mt-2 rounded-md border border-line bg-panel2 px-2.5 py-1.5 text-[11.5px] leading-4 text-danger">
        {{ error }}
      </p>
      <p class="mt-3 text-center text-[11px] text-faint">路径只保存在本机插件数据里；换库时直接改上面的路径</p>
    </div>
  </div>
</template>
