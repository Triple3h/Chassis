<script setup lang="ts">
import { ref } from 'vue'
import UiDialog from '@launcher/ui/UiDialog.vue'
import UiSelect from '@launcher/ui/UiSelect.vue'
import type { Prefs } from '../core/prefs'

const props = defineProps<{ prefs: Prefs }>()
const emit = defineEmits<{ (e: 'save', prefs: Prefs): void; (e: 'close'): void }>()

const AUTO_LOCK_OPTIONS = [
  { value: '0', label: '关闭' },
  { value: '60', label: '1 分钟' },
  { value: '120', label: '2 分钟' },
  { value: '300', label: '5 分钟' },
  { value: '900', label: '15 分钟' },
  { value: '1800', label: '30 分钟' },
]

const CLIPBOARD_OPTIONS = [
  { value: '0', label: '关闭' },
  { value: '15', label: '15 秒' },
  { value: '30', label: '30 秒' },
  { value: '60', label: '60 秒' },
  { value: '120', label: '2 分钟' },
]

const autoLock = ref(String(props.prefs.autoLockSeconds))
const clipboardClear = ref(String(props.prefs.clipboardClearSeconds))

function submit(): void {
  emit('save', {
    autoLockSeconds: Number(autoLock.value) || 0,
    clipboardClearSeconds: Number(clipboardClear.value) || 0,
  })
}
</script>

<template>
  <UiDialog title="偏好设置" size="sm" subtitle="只影响本插件，不写进密码库" @close="emit('close')">
    <div class="flex flex-col gap-3">
      <div class="flex items-center gap-2">
        <div class="min-w-0 flex-1">
          <div class="text-ui">免密时长</div>
          <div class="text-caption text-muted">解锁后这段时间内重新打开都免密（前台后台合计），到点自动锁定</div>
        </div>
        <UiSelect v-model="autoLock" :options="AUTO_LOCK_OPTIONS" class="w-28 shrink-0" />
      </div>
      <div class="flex items-center gap-2">
        <div class="min-w-0 flex-1">
          <div class="text-ui">剪贴板自动清空</div>
          <div class="text-caption text-muted">复制口令后，内容没被替换就清掉</div>
        </div>
        <UiSelect v-model="clipboardClear" :options="CLIPBOARD_OPTIONS" class="w-28 shrink-0" />
      </div>
    </div>
    <template #footer>
      <button class="launcher-btn ghost ml-auto" @click="emit('close')">取消</button>
      <button class="launcher-btn primary" @click="submit">保存</button>
    </template>
  </UiDialog>
</template>
