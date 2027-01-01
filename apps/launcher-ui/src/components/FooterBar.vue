<script setup lang="ts">
import { t } from '../lib/locale'
import IconGlyph from './IconGlyph.vue'
import ResetSizeButton from './ResetSizeButton.vue'
import SaveSizeButton from './SaveSizeButton.vue'
import { formatKeys } from '../lib/keys'
import type { FooterButtonView } from '../stores/ui'

/**
 * `back` 是宿主自有的退出入口，只看插件视图用得到。
 *
 * 为什么非得有一个真按钮：插件页占满整个窗口，而它是**插件自己的**顶栏（各插件都画了），
 * 宿主不能再叠一条标题栏上去。于是窗口上没有任何"关闭"的视觉线索，
 * 只能靠 `Esc` / `⌘W` —— 对不知道这两个键的人来说，插件页就是一间隔绝的屋子。
 * 放在 footer 而不是浮在右上角：右上角会被插件自己的顶栏内容压住。
 *
 * `canResetSize` 同理是宿主的东西（插件页改过窗口大小后要能一键回到默认），
 * 而插件页里没有搜索栏可挂 —— 只有这条 footer 是宿主画的地方。
 */
defineProps<{
  buttons: FooterButtonView[]
  defaultHints: Array<{ keys: string[]; label: string }>
  back?: boolean
  detached?: boolean
  canResetSize?: boolean
  canSaveSize?: boolean
  resetDisabled?: boolean
  saveDisabled?: boolean
}>()

/** 两个等价的退出键（App.vue 的键盘处理里它们走同一条分支）：Esc 与 ⌘W */
const backKeys = formatKeys(['Escape', 'Mod+W'])

const emit = defineEmits<{
  (e: 'action', button: FooterButtonView, itemId?: string): void
  (e: 'back'): void
  (e: 'reset-size'): void
  (e: 'save-size'): void
  (e: 'detach'): void
}>()
</script>

<template>
  <div class="footer-bar flex flex-nowrap items-center gap-2" :class="{ 'is-plugin': back || detached }">
    <div v-if="back" class="footer-group flex shrink-0 items-center gap-2">
      <button type="button" class="footer-back" :title="t('返回启动台', 'Back to launcher')" @click="emit('back')">
        <IconGlyph name="chevron-left" :size="13" />
        <span>{{ t('返回', 'Back') }}</span>
      </button>
      <span v-for="key in backKeys" :key="key" class="kbd">{{ key }}</span>
      <button type="button" class="footer-back" :title="t('移到独立窗口（可自由拖动 / 缩放）', 'Open a movable, resizable window')" @click="emit('detach')">
        <IconGlyph name="external" :size="12" />
        <span>{{ t('独立窗口', 'Pop out') }}</span>
      </button>
    </div>

    <!-- 插件按钮区：窄窗口时横向滚动（不换行）；键位提示在空间不足时先隐藏 -->
    <div class="footer-actions flex min-w-0 flex-1 items-center gap-3">
      <slot name="leading" />
      <div v-for="button in buttons" :key="button.id" class="flex shrink-0 items-center gap-2">
        <button type="button" class="footer-btn" @click="emit('action', button)">
          <IconGlyph v-if="button.icon" :name="button.icon" :size="12" />
          <span>{{ button.label }}</span>
        </button>
        <span v-for="key in formatKeys(button.keys)" :key="key" class="kbd footer-kbd">{{ key }}</span>
      </div>
      <span v-for="button in buttons" :key="'items-' + button.id" class="hidden">
        <span v-for="item in button.items ?? []" :key="item.id" class="hidden" />
      </span>
    </div>

    <div class="footer-group flex shrink-0 items-center gap-3">
      <SaveSizeButton v-if="canSaveSize" :disabled="saveDisabled" label @save="emit('save-size')" />
      <ResetSizeButton v-if="canResetSize" :disabled="resetDisabled" label @reset="emit('reset-size')" />
      <span v-for="hint in defaultHints" :key="hint.label" class="flex items-center gap-1">
        <span v-for="key in hint.keys" :key="key" class="kbd">{{ key }}</span>
        <span>{{ hint.label }}</span>
      </span>
      <slot name="trailing" />
    </div>
  </div>
</template>

<style scoped>
/* 底栏是面板的下边缘：一条发丝线，不铺底（DESIGN §7.6） */
.footer-bar {
  flex: none;
  height: var(--cx-footer-height, 32px);
  padding: 0 20px;
  border-top: 1px solid var(--cx-border-soft);
  font-size: var(--cx-text-section, 11px);
  font-weight: 500;
  color: var(--cx-text-tertiary);
  white-space: nowrap;
  /* 容器查询：窄窗口先收插件按钮的键位提示，保证永远是单行 */
  container-type: inline-size;
}

.footer-bar.is-plugin {
  padding-inline: var(--cx-space-4);
  border-top: none;
  background: var(--cx-panel);
  color: var(--cx-text-secondary);
}

.is-plugin .kbd {
  border: none;
  background: var(--cx-control);
}

.is-plugin .footer-actions {
  margin-inline: var(--cx-space-2);
}

/* 插件按钮区：空间不足时横向滚动，不换行、不挤压宿主按钮 */
.footer-actions {
  overflow-x: auto;
  scrollbar-width: none;
}

.footer-actions::-webkit-scrollbar {
  display: none;
}

@container (max-width: 940px) {
  .footer-kbd {
    display: none;
  }
}

@container (max-width: 780px) {
  /* 插件页再窄时把宿主的按键提示也收掉（按钮本身永远保留）；宿主搜索态的提示不动 */
  .footer-bar.is-plugin .footer-group .kbd {
    display: none;
  }
}

.footer-btn {
  display: flex;
  align-items: center;
  gap: 8px;
  white-space: nowrap;
  border-radius: var(--radius-sm);
  padding: 2px 8px;
  transition:
    background-color var(--motion-hover-out) var(--motion-ease-move),
    color var(--motion-hover-out) var(--motion-ease-move),
    transform var(--motion-hover-out) var(--motion-ease-move);
}

.footer-btn:hover {
  background: var(--hover);
  color: var(--fg);
  transition-duration: var(--motion-hover-in);
}

.footer-btn:active {
  background: var(--sel);
  transform: scale(0.97);
  transition-duration: var(--motion-press);
}

.footer-btn:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

/* 返回是宿主自己的入口：平面文字 + hover 底，不抢插件动作的重量 */
.footer-back {
  flex: none;
  display: flex;
  align-items: center;
  gap: 6px;
  border-radius: var(--radius-sm);
  padding: 2px 6px;
  color: var(--cx-text-secondary);
  transition:
    background-color var(--motion-hover-out) var(--cx-ease-standard),
    color var(--motion-hover-out) var(--cx-ease-standard),
    transform var(--motion-hover-out) var(--cx-ease-emphasized);
}

.footer-back:hover {
  color: var(--cx-text-primary);
  background: var(--cx-control-hover);
  transition-duration: var(--motion-hover-in);
}

.footer-back:active {
  background: var(--cx-control-active);
  transform: scale(0.97);
  transition-duration: var(--motion-press);
}

.footer-back:focus-visible {
  outline: var(--cx-focus-width, 2px) solid var(--cx-accent);
  outline-offset: var(--cx-focus-offset, 2px);
}

@media (prefers-reduced-motion: reduce) {
  .footer-btn:active,
  .footer-back:active {
    transform: none;
  }
}
</style>
