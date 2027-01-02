/**
 * 设置 + 插件管理（管理面 view 插件）。
 * 用原生 DOM 渲染（体积小、无需框架），所有数据来自 `ctx.settings`（仅 internal 插件可用）。
 */
import { english } from './english'
import { host, settings } from '@launcher/api'
import type { LogExportResult } from '@launcher/api'
import { changelogHtml } from '@launcher/ui/changelog'
import { brandMarkSvg, iconSvg, iconTone } from '@launcher/ui/icons'

interface ConfigLike {
  hotkey: { accelerator: string }
  autostart: boolean
  hideOnBlur: boolean
  keepQuery: boolean
  autoUpdateCheck?: boolean
  language: string
  theme: 'system' | 'light' | 'dark'
  accent: string
  density: 'comfortable' | 'compact'
  /** 搜索行右侧固定的插件快捷入口（插件 id，按显示顺序；0–4 个） */
  pinnedShortcuts: string[]
  historyLimit: number
  historyInSearch: boolean
  extendedSearch: boolean
}

interface CommandLike {
  name: string
  title: string
  mode: string
  searchable: boolean
  contributes: boolean
  hidden: boolean
  /** 命令**自己**的别名（实际参与搜索 = 插件级 ∪ 命令级） */
  keywords: string[]
  /** 被用户覆盖层改过（显示「恢复默认」） */
  keywordsCustomized: boolean
  error?: string
}

/** 插件设置项（清单声明 + 生效值；渲染成通用表单） */
interface SettingLike {
  key: string
  type: 'select' | 'switch' | 'text'
  title: string
  description?: string
  default?: string | boolean
  options?: Array<{ value: string; label: string }>
  value?: string | boolean
  /** 被用户改过（显示「恢复默认」） */
  customized: boolean
}

interface PluginLike {
  id: string
  title: string
  version: string
  description?: string
  author?: string
  /** 清单 `icon`：内置图标字典名（兼容 lucide 命名）/ `data:image/...` */
  icon?: string
  state: string
  error?: string
  builtin: boolean
  /** 底座基础能力：不可禁用（列表里带「基础」标记、不渲染开关） */
  essential: boolean
  dir: string
  capabilities: string[]
  deniedCapabilities: string[]
  apiVersion: string
  /** 插件级别名：兜底给全部入口命令 */
  keywords: string[]
  keywordsCustomized: boolean
  /** 插件设置（清单未声明时为空数组） */
  settings: SettingLike[]
  commands: CommandLike[]
}

interface AuditLike {
  ts: number
  pluginId: string
  method: string
  ok: boolean
  ms: number
  capability: string
  error?: { code: string; message: string }
}

type TabId = 'general' | 'appearance' | 'shortcuts' | 'history' | 'plugins' | 'diagnostics' | 'about'

interface NavItem {
  id: TabId
  label: string
  icon: string
  subtitle: string
}

function t(text: keyof typeof english, ...values: Array<string | number>): string {
  const message = config?.language === 'en-US' ? english[text] : text
  return message.replace(/\{(\d+)\}/g, (_, index) => String(values[Number(index)]))
}

const navGroups = (): Array<{ title: string; items: NavItem[] }> => [
  {
    title: t('偏好设置'),
    items: [
      { id: 'general', label: t('常规'), icon: 'sliders-horizontal', subtitle: t('全局热键、窗口唤出行为与系统偏好') },
      { id: 'appearance', label: t('外观'), icon: 'sun', subtitle: t('主题外观、强调色与结果网格密度') },
      { id: 'shortcuts', label: t('快捷入口'), icon: 'zap', subtitle: t('配置搜索栏右侧的插件圆钮与显示顺序') },
      { id: 'history', label: t('搜索与历史'), icon: 'history', subtitle: t('管理最近使用记录、本地启动入口与数据目录') },
    ],
  },
  {
    title: t('扩展与系统'),
    items: [
      { id: 'plugins', label: t('插件管理'), icon: 'puzzle', subtitle: t('管理已安装插件的启停、设置、别名与能力权限') },
      { id: 'diagnostics', label: t('审计与诊断'), icon: 'shield-check', subtitle: t('导出排错日志并查看插件 API 权限调用记录') },
      { id: 'about', label: t('关于与更新'), icon: 'info', subtitle: t('版本信息、应用自更新与底座安全原则') },
    ],
  },
]

function navItemOf(id: TabId): NavItem {
  const items = navGroups().flatMap(group => group.items)
  return items.find(item => item.id === id) ?? items[0]!
}

const tabsEl = document.getElementById('tabs') as HTMLElement
const panelEl = document.getElementById('panel') as HTMLElement
const sidebarFootEl = document.getElementById('sidebar-foot') as HTMLElement
const pageIconEl = document.getElementById('page-icon') as HTMLElement
const pageTitleEl = document.getElementById('page-title') as HTMLElement
const pageSepEl = document.getElementById('page-sep') as HTMLElement
const pageSubEl = document.getElementById('page-sub') as HTMLElement
const quickNavBtn = document.getElementById('quick-nav-btn') as HTMLButtonElement

let config: ConfigLike | null = null
let plugins: PluginLike[] = []
let audit: AuditLike[] = []
let activeTab: TabId = 'general'
/** 从偏好页点「插件管理」后记住原分类，方便一键返回 */
let lastPreferenceTab: TabId = 'general'
/** 会话 URL 带来的宿主主题，`config` 还没拉回来时先用它兜底 */
let urlTheme: string | null = null

// ── 审计筛选状态 ───────────────────────────────────────────────
type AuditFilter = 'all' | 'error'
let auditFilter: AuditFilter = 'all'
let auditQuery = ''

// ── 插件页（主从两栏）状态 ──────────────────────────────────────
type PluginFilter = 'all' | 'active' | 'disabled' | 'error'

const MAX_KEYWORDS = 10

let pluginQuery = ''
let pluginFilter: PluginFilter = 'all'

// ── 快捷入口（搜索行圆钮；DESIGN §15.4）─────────────────────────
const MAX_SHORTCUTS = 4
const RECOMMENDED_SHORTCUTS = ['app-launcher', 'file-search', 'snips']
let shortcutsAddOpen = false
let shortcutQuery = ''
let selectedPluginId: string | null = null
let installOpen = false
/** 未落盘的别名编辑（key = `${pluginId}:${command ?? '*'}`） */
const keywordEdits = new Map<string, string[]>()
const keywordTimers = new Map<string, number>()
/** 列表摘要：轮询只在真的变了的时候重渲染 */
let pluginsDigest = ''

function escapeHtml(input: unknown): string {
  return String(input ?? '').replace(/[&<>"']/g, (ch) => {
    switch (ch) {
      case '&':
        return '&amp;'
      case '<':
        return '&lt;'
      case '>':
        return '&gt;'
      case '"':
        return '&quot;'
      default:
        return '&#39;'
    }
  })
}

function toast(message: string): void {
  const el = document.createElement('div')
  el.className = 'toast'
  el.textContent = message
  document.body.appendChild(el)
  window.setTimeout(() => el.remove(), 1800)
}

async function copyText(text: string, label = t('已复制')): Promise<void> {
  if (!text) return
  try {
    await navigator.clipboard.writeText(text)
    toast(label)
  } catch {
    toast(t('复制失败，请手动选中复制'))
  }
}

async function guard<T>(fn: () => Promise<T>, fallback: T): Promise<T> {
  try {
    return await fn()
  } catch (err) {
    toast(err instanceof Error ? err.message : t('操作失败'))
    return fallback
  }
}

function prefersDark(): boolean {
  try {
    return window.matchMedia('(prefers-color-scheme: dark)').matches
  } catch {
    return false
  }
}

/**
 * 外观就地生效：主题 / 主题色都是在本页改的，改完不反映到本页就会被当成「没生效」。
 */
function applyAppearance(): void {
  const wanted = config?.theme && config.theme !== 'system' ? config.theme : urlTheme
  document.documentElement.dataset.theme = wanted === 'light' || wanted === 'dark' ? wanted : prefersDark() ? 'dark' : 'light'
  if (config?.accent) document.documentElement.style.setProperty('--accent', config.accent)
}

window.addEventListener('message', (event) => {
  if (window.parent === window || event.source !== window.parent) return
  const data = event.data
  if (data?.__launcher !== 1) return
  if (data.event === 'language/changed') {
    const language = data.payload?.language
    if (!config || config.language === language || (language !== 'zh-CN' && language !== 'en-US')) return
    config.language = language
    renderLanguage()
    return
  }
  if (data.event !== 'theme/changed') return
  const theme = data.payload?.theme
  if (theme !== 'light' && theme !== 'dark') return
  urlTheme = theme
  document.documentElement.dataset.theme = theme
})

function stateBadge(plugin: PluginLike): string {
  const map: Record<string, [string, string]> = {
    active: [t('已启用'), 'ok'],
    degraded: [t('降级'), 'warn'],
    disabled: [t('已禁用'), ''],
    error: [t('加载失败'), 'err'],
    crashed: [t('已崩溃'), 'err'],
    discovered: [t('待加载'), ''],
  }
  const [label, cls] = map[plugin.state] ?? [plugin.state, '']
  return `<span class="badge ${cls}">${label}</span>`
}

function renderPageIntro(item: NavItem): string {
  return `
    <div class="page-intro">
      <h2>${escapeHtml(item.label)}</h2>
      <p>${escapeHtml(item.subtitle)}</p>
    </div>
  `
}

// ── 通用控件渲染 ───────────────────────────────────────────────
interface SelectOption {
  value: string
  label: string
}

/**
 * 自绘下拉的 HTML（与 @launcher/ui 的 UiSelect.vue 同款设计）。
 */
function selectHtml(id: string, value: string, options: SelectOption[]): string {
  const current = options.find((option) => option.value === value) ?? options[0]
  const items = options
    .map((option) => {
      const on = option.value === current?.value
      return `<button type="button" class="lselect-option${on ? ' is-on' : ''}" role="option" aria-selected="${on}" data-value="${escapeHtml(option.value)}"><span>${escapeHtml(option.label)}</span><span class="lselect-check">✓</span></button>`
    })
    .join('')
  return `
    <div class="lselect" data-lselect="${id}">
      <button type="button" class="lselect-trigger" aria-haspopup="listbox" aria-expanded="false">
        <span class="lselect-value">${escapeHtml(current?.label ?? '')}</span>
        <span class="lselect-caret"></span>
      </button>
      <div class="lselect-menu" role="listbox" hidden>${items}</div>
    </div>`
}

/** 分段控件（DESIGN §7.15）：28px 胶囊，一次只选一个 */
function segmentedHtml(key: string, current: string, options: Array<{ value: string; label: string }>): string {
  return `<div class="segmented" role="group">${options
    .map(
      (option) =>
        `<button type="button" data-seg="${escapeHtml(key)}" data-seg-value="${escapeHtml(option.value)}" aria-pressed="${
          option.value === current
        }">${escapeHtml(option.label)}</button>`,
    )
    .join('')}</div>`
}

// ── 1. 常规页 ──────────────────────────────────────────────────
function renderGeneral(): string {
  const c = config
  if (!c) return `<div class="panel-inner"><p class="muted">${t('加载中…')}</p></div>`
  return `
    <div class="panel-inner">
      ${renderPageIntro(navItemOf('general'))}

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('唤出与窗口')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('全局热键')}</div>
              <div class="hint">${t('形如 Alt+Space、Cmd+Shift+Space（回车或点应用生效；被占用时会提示换键）')}</div>
            </div>
            <div class="row-control">
              <input id="hotkey" class="mono" type="text" value="${escapeHtml(c.hotkey.accelerator)}" spellcheck="false" />
              <button type="button" class="btn primary" id="apply-hotkey">${t('应用')}</button>
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('失焦自动隐藏')}</div>
              <div class="hint">${t('点击其他应用或桌面空白处时自动收起启动台窗口')}</div>
            </div>
            <div class="row-control">
              <input id="hideOnBlur" type="checkbox" ${c.hideOnBlur ? 'checked' : ''} />
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('唤出时保留上次输入')}</div>
              <div class="hint">${t('再次唤出启动台时保留并选中上一次的搜索词，关闭则每次清空')}</div>
            </div>
            <div class="row-control">
              <input id="keepQuery" type="checkbox" ${c.keepQuery ? 'checked' : ''} />
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('系统与语言')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('开机自启')}</div>
              <div class="hint">${t('登录系统后自动在后台启动 Chassis')}</div>
            </div>
            <div class="row-control">
              <input id="autostart" type="checkbox" ${c.autostart ? 'checked' : ''} />
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('界面语言')}</div>
              <div class="hint">${t('控制启动台主界面与内置页面的显示语言')}</div>
            </div>
            <div class="row-control">
              ${selectHtml('language', c.language, [
                { value: 'zh-CN', label: '简体中文' },
                { value: 'en-US', label: 'English' },
              ])}
            </div>
          </div>
        </div>
      </section>
    </div>
  `
}

// ── 2. 外观页 ──────────────────────────────────────────────────
/** 色板数值在 index.html 的 :root 里（--preset-*），这里只按令牌名取，避免两处各存一份 */
function cssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim()
}

const accentPresets = (): Array<{ value: string; label: string }> => [
  { value: cssVar('--preset-blue'), label: t('系统蓝') },
  { value: cssVar('--preset-graphite'), label: t('石墨') },
  { value: cssVar('--preset-green'), label: t('青绿') },
  { value: cssVar('--preset-pink'), label: t('莓红') },
  { value: cssVar('--preset-orange'), label: t('琥珀') },
]

const CHECK_ICON = iconSvg('check', 12, 2.4) ?? ''

/** 主题色板：5 个预设 + 一个自定义取色器（当前值不在预设里时落在自定义上） */
function renderAccentSwatches(current: string): string {
  const value = current.toUpperCase()
  const colors = accentPresets()
  const preset = colors.some((item) => item.value.toUpperCase() === value)
  const presets = colors.map(
    (item) => `<div class="swatch-item">
      <button type="button" class="swatch" role="radio" aria-checked="${
        item.value.toUpperCase() === value
      }" aria-label="${escapeHtml(item.label)}" data-accent="${escapeHtml(item.value)}" style="background:${escapeHtml(
        item.value,
      )}"><span class="swatch-check">${CHECK_ICON}</span></button>
      <span class="swatch-name">${escapeHtml(item.label)}</span>
    </div>`,
  ).join('')
  return `<div class="swatches" role="radiogroup" aria-label="${t('主题色')}">${presets}
    <div class="swatch-item">
      <label class="swatch swatch--custom" aria-checked="${!preset}" title="${t('自定义颜色')}" style="${
        !preset ? `background:${escapeHtml(current)}` : ''
      }">
        <span class="swatch-plus" ${!preset ? 'hidden' : ''}>+</span>
        <span class="swatch-check">${CHECK_ICON}</span>
        <input id="accent" type="color" value="${escapeHtml(current)}" aria-label="${t('自定义主题色')}" />
      </label>
      <span class="swatch-name">${t('自定义')}</span>
    </div>
  </div>`
}

function renderAppearance(): string {
  const c = config
  if (!c) return `<div class="panel-inner"><p class="muted">${t('加载中…')}</p></div>`
  return `
    <div class="panel-inner">
      ${renderPageIntro(navItemOf('appearance'))}

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('主题与色彩')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('外观模式')}</div>
              <div class="hint">${t('跟随系统自动切换明暗，或固定使用浅色 / 深色界面')}</div>
            </div>
            <div class="row-control">
              ${segmentedHtml('theme', c.theme, [
                { value: 'system', label: t('跟随系统') },
                { value: 'light', label: t('浅色') },
                { value: 'dark', label: t('深色') },
              ])}
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('主题色')}</div>
              <div class="hint">${t('用于键盘焦点环、开关、选中描边与主要操作按钮')}</div>
            </div>
            <div class="row-control">
              ${renderAccentSwatches(c.accent)}
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('布局密度')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('结果网格密度')}</div>
              <div class="hint">${t('宽松模式保留更大图标与呼吸留白，紧凑模式同屏展示更多条目')}</div>
            </div>
            <div class="row-control">
              ${segmentedHtml('density', c.density, [
                { value: 'comfortable', label: t('宽松') },
                { value: 'compact', label: t('紧凑') },
              ])}
            </div>
          </div>
        </div>
      </section>
    </div>
  `
}

// ── 3. 快捷入口页（搜索行右侧圆钮）─────────────────────────────
function shortcutIds(): string[] {
  return config?.pinnedShortcuts ?? []
}

function normalizeShortcuts(ids: string[]): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const raw of ids) {
    const id = raw.trim()
    if (!id || seen.has(id)) continue
    seen.add(id)
    out.push(id)
    if (out.length >= MAX_SHORTCUTS) break
  }
  return out
}

function saveShortcuts(ids: string[], message = t('快捷入口已更新')): void {
  void patch({ pinnedShortcuts: normalizeShortcuts(ids) }, message)
}

const SLOT_HANDLE_ICON = `<svg width="10" height="16" viewBox="0 0 10 16" fill="currentColor" aria-hidden="true"><circle cx="3" cy="3" r="1.2"/><circle cx="7" cy="3" r="1.2"/><circle cx="3" cy="8" r="1.2"/><circle cx="7" cy="8" r="1.2"/><circle cx="3" cy="13" r="1.2"/><circle cx="7" cy="13" r="1.2"/></svg>`
const SLOT_REMOVE_ICON = iconSvg('x', 14, 1.65) ?? ''
const SHORTCUT_ADD_ICON = iconSvg('plus', 14, 1.75) ?? ''

function shortcutLogo(plugin: PluginLike | undefined, size: number): string {
  if (plugin) return pluginLogo(plugin, size)
  return `<span class="plogo letter" style="width:${size}px;height:${size}px;border-radius:${Math.round(size * 0.225 * 10) / 10}px;font-size:${Math.round(size * 0.42)}px">?</span>`
}

function previewGlyph(plugin: PluginLike | undefined, id: string): string {
  if (!plugin) return `<span>?</span>`
  if (plugin.icon && /^(https?:|data:)/.test(plugin.icon)) {
    return `<img src="${escapeHtml(plugin.icon)}" alt="" draggable="false" />`
  }
  const svg = iconSvg(plugin.icon, 16, 1.65)
  if (svg) return svg
  const initial = (plugin.title || id).replace(/[^a-zA-Z0-9\u4e00-\u9fa5]/g, '').slice(0, 1).toUpperCase() || '·'
  return `<span style="font-size:12px;font-weight:600">${escapeHtml(initial)}</span>`
}

function renderShortcutPreview(ids: string[]): string {
  const circles = ids
    .map((id) => {
      const plugin = plugins.find((item) => item.id === id)
      const muted = !plugin || plugin.state === 'disabled' ? ' is-muted' : ''
      const title = plugin?.title ?? id
      return `<span class="preview-circle${muted}" title="${escapeHtml(title)}">${previewGlyph(plugin, id)}</span>`
    })
    .join('')
  return `
    <div class="shortcut-preview" aria-label="${t('搜索栏快捷入口预览')}">
      <div class="preview-head">
        <span class="preview-label">${t('搜索栏实时预览')}</span>
        <span class="preview-meta">${ids.length} / ${MAX_SHORTCUTS} ${t('个插件入口')}</span>
      </div>
      <div class="preview-stage">
        <div class="preview-search">
          ${iconSvg('search', 15, 1.65) ?? ''}
          <span>${t('聚焦搜索')}</span>
        </div>
        ${circles}
        <span class="preview-circle is-settings" title="${t('设置')}">${iconSvg('settings', 15, 1.65) ?? ''}</span>
      </div>
    </div>
  `
}

function renderShortcutSlots(): string {
  const ids = shortcutIds()
  if (ids.length === 0) {
    return `<p class="slot-empty">${t('还没有默认插件快捷入口；没有固定项时搜索框将占满整行。')}</p>`
  }
  return ids
    .map((id, index) => {
      const plugin = plugins.find((item) => item.id === id)
      const title = plugin?.title ?? id
      const note = !plugin ? t('已卸载（槽位保留）') : plugin.state === 'disabled' ? t('已禁用（槽位保留）') : plugin.description ?? ''
      return `<div class="slot-row" role="listitem" data-slot-id="${escapeHtml(id)}" data-slot-index="${index}">
        <span class="slot-handle" role="button" tabindex="0" aria-label="${t('拖动或按上下方向键调整{0}的顺序', escapeHtml(title))}" data-slot-handle="${escapeHtml(id)}">${SLOT_HANDLE_ICON}</span>
        ${shortcutLogo(plugin, 26)}
        <span class="slot-text">
          <span class="slot-name">${escapeHtml(title)}</span>
          ${note ? `<span class="slot-sub">${escapeHtml(note)}</span>` : ''}
        </span>
        <button type="button" class="slot-remove" data-slot-remove="${escapeHtml(id)}" aria-label="${t('移除{0}', escapeHtml(title))}">${SLOT_REMOVE_ICON}</button>
      </div>`
    })
    .join('')
}

function renderShortcutAddList(): string {
  const ids = shortcutIds()
  const query = shortcutQuery.trim().toLowerCase()
  const addable = plugins.filter((plugin) => {
    if (plugin.state !== 'active' && plugin.state !== 'degraded') return false
    if (ids.includes(plugin.id)) return false
    if (!query) return true
    return `${plugin.title} ${plugin.id} ${plugin.description ?? ''}`.toLowerCase().includes(query)
  })
  if (addable.length === 0) return `<p class="muted shortcut-empty">${t('没有可添加的已启用插件')}</p>`
  return addable
    .map(
      (plugin) =>
        `<button type="button" class="shortcut-add-item" data-shortcut-add="${escapeHtml(plugin.id)}">${pluginLogo(plugin, 22)}<span>${escapeHtml(plugin.title)}</span>${
          plugin.description ? `<span class="shortcut-add-desc">${escapeHtml(plugin.description)}</span>` : ''
        }</button>`,
    )
    .join('')
}

function renderShortcutAdd(): string {
  return `<div class="shortcut-add">
    <input id="shortcut-add-search" type="text" placeholder="${t('搜索已启用插件…')}" value="${escapeHtml(shortcutQuery)}" />
    <div class="shortcut-add-list">${renderShortcutAddList()}</div>
  </div>`
}

function renderShortcutsPage(): string {
  const c = config
  if (!c) return `<div class="panel-inner"><p class="muted">${t('加载中…')}</p></div>`
  const ids = shortcutIds()
  const atMax = ids.length >= MAX_SHORTCUTS
  return `
    <div class="panel-inner">
      ${renderPageIntro(navItemOf('shortcuts'))}
      ${renderShortcutPreview(ids)}

      <section class="section">
        <div class="section-head">
          <h3 class="section-title">${t('默认插件圆钮')}</h3>
          <div class="section-actions">
            <button type="button" class="btn-text" id="shortcuts-reset">${t('恢复推荐')}</button>
          </div>
        </div>
        <div class="section-card">
          <div class="section-note">
            ${t('面板里「已固定」的结果项会自动成为搜索栏圆钮（最多 {0} 个，按固定顺序，点击直接执行）。这里配置的插件入口仅在还没有任何固定项时作为默认回退显示；支持拖动左侧把手或使用 ↑ / ↓ 键排序。', MAX_SHORTCUTS)}
          </div>
          <div class="slot-list" role="list" aria-label="${t('插件快捷入口')}">${renderShortcutSlots()}</div>
          <div class="slot-footer">
            <button type="button" class="btn" id="addShortcut" ${atMax ? 'disabled' : ''}>${SHORTCUT_ADD_ICON}<span>${t('添加插件')}</span></button>
            <span class="slot-limit">${atMax ? t('已达上限（最多 {0} 个）', MAX_SHORTCUTS) : t('已选 {0} / {1}', ids.length, MAX_SHORTCUTS)}</span>
          </div>
          ${shortcutsAddOpen && !atMax ? renderShortcutAdd() : ''}
        </div>
      </section>
    </div>
  `
}

function addShortcut(id: string): void {
  const ids = shortcutIds()
  if (ids.includes(id)) {
    toast(t('该插件已在快捷入口中'))
    return
  }
  if (ids.length >= MAX_SHORTCUTS) {
    toast(t('最多 {0} 个快捷入口', MAX_SHORTCUTS))
    return
  }
  shortcutsAddOpen = false
  shortcutQuery = ''
  saveShortcuts([...ids, id])
}

function removeShortcut(id: string): void {
  saveShortcuts(shortcutIds().filter((item) => item !== id))
}

// 拖拽排序：HTML5 DnD 在 WebView 里不可靠，改用指针事件
interface SlotDrag {
  id: string
  startX: number
  startY: number
  active: boolean
  overId: string | null
}

let slotDrag: SlotDrag | null = null

function onSlotPointerDown(event: PointerEvent): void {
  const handle = (event.target as HTMLElement | null)?.closest<HTMLElement>('[data-slot-handle]')
  if (!handle) return
  const row = handle.closest<HTMLElement>('[data-slot-id]')
  const id = row?.dataset.slotId
  if (!id) return
  event.preventDefault()
  slotDrag = { id, startX: event.clientX, startY: event.clientY, active: false, overId: null }
  window.addEventListener('pointermove', onSlotPointerMove)
  window.addEventListener('pointerup', onSlotPointerUp)
}

function onSlotPointerMove(event: PointerEvent): void {
  const drag = slotDrag
  if (!drag) return
  if (!drag.active) {
    if (Math.abs(event.clientX - drag.startX) < 4 && Math.abs(event.clientY - drag.startY) < 4) return
    drag.active = true
    document.body.style.userSelect = 'none'
  }
  const hit = document.elementFromPoint(event.clientX, event.clientY)
  const row = hit instanceof HTMLElement ? hit.closest<HTMLElement>('[data-slot-id]') : null
  const overId = row?.dataset.slotId ?? null
  drag.overId = overId && overId !== drag.id ? overId : null
  for (const el of panelEl.querySelectorAll<HTMLElement>('[data-slot-id]')) {
    el.classList.toggle('is-dragging', el.dataset.slotId === drag.id)
    el.classList.toggle('drop-before', el.dataset.slotId === drag.overId)
  }
}

function stopSlotDrag(): void {
  slotDrag = null
  document.body.style.userSelect = ''
  window.removeEventListener('pointermove', onSlotPointerMove)
  window.removeEventListener('pointerup', onSlotPointerUp)
  for (const el of panelEl.querySelectorAll<HTMLElement>('[data-slot-id]')) {
    el.classList.remove('is-dragging', 'drop-before')
  }
}

function onSlotPointerUp(): void {
  const drag = slotDrag
  stopSlotDrag()
  if (!drag?.active || !drag.overId) return
  const ids = shortcutIds()
  const from = ids.indexOf(drag.id)
  const to = ids.indexOf(drag.overId)
  if (from < 0 || to < 0 || from === to) return
  const next = [...ids]
  next.splice(from, 1)
  next.splice(to, 0, drag.id)
  saveShortcuts(next, t('顺序已更新'))
}

function moveShortcut(id: string, delta: number): void {
  const ids = shortcutIds()
  const from = ids.indexOf(id)
  const to = from + delta
  if (from < 0 || to < 0 || to >= ids.length) return
  const next = [...ids]
  next.splice(from, 1)
  next.splice(to, 0, id)
  saveShortcuts(next, t('顺序已更新'))
}

// ── 4. 搜索与历史页 ────────────────────────────────────────────
const HISTORY_MIN = 100
const HISTORY_MAX = 2000

function historyFillPercent(value: number): string {
  const clamped = Math.min(HISTORY_MAX, Math.max(HISTORY_MIN, value))
  const pct = ((clamped - HISTORY_MIN) / (HISTORY_MAX - HISTORY_MIN)) * 100
  return `${pct.toFixed(1)}%`
}

function renderHistoryPage(): string {
  const c = config
  if (!c) return `<div class="panel-inner"><p class="muted">${t('加载中…')}</p></div>`
  const limit = Math.min(HISTORY_MAX, Math.max(HISTORY_MIN, c.historyLimit ?? 500))
  const dataRoot = aboutInfo.dataRoot || '—'
  return `
    <div class="panel-inner">
      ${renderPageIntro(navItemOf('history'))}

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('主搜索范围')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('扩展搜索')}</div>
              <div class="hint">${t('默认只搜应用和插件。开启后加入网页、翻译、计算和剪贴板等建议。文件和文件夹请在「文件搜索」中查找。')}</div>
            </div>
            <div class="row-control">
              <input id="extendedSearch" type="checkbox" ${c.extendedSearch ? 'checked' : ''} />
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('最近使用参与搜索')}</div>
              <div class="hint">${t('仅在扩展搜索中显示最近使用的匹配项')}</div>
            </div>
            <div class="row-control">
              <input id="historyInSearch" type="checkbox" ${c.extendedSearch && c.historyInSearch ? 'checked' : ''} ${c.extendedSearch ? '' : 'disabled'} />
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('历史条数上限')}</div>
              <div class="hint">${t('本地保留的最大最近使用记录数（100–2000 条）')}</div>
            </div>
            <div class="row-control">
              <div class="range-wrap">
                <input
                  id="historyLimit"
                  type="range"
                  min="${HISTORY_MIN}"
                  max="${HISTORY_MAX}"
                  step="50"
                  value="${limit}"
                  style="--fill:${historyFillPercent(limit)}"
                  aria-label="${t('历史条数上限')}"
                />
                <output class="range-value" id="historyLimitVal" for="historyLimit">${limit} ${t('条')}</output>
              </div>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('本地启动')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('自定义本地启动项')}</div>
              <div class="hint">${t('添加免安装程序、快捷方式、文件和文件夹，支持别名搜索与目录扫描')}</div>
            </div>
            <div class="row-control">
              <button type="button" class="btn" id="open-local-launch">${t('打开管理页')} ${iconSvg('external-link', 13, 1.7) ?? ''}</button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('本地存储与清理')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('数据目录')}</div>
              <div class="hint path" id="dataRoot">${escapeHtml(dataRoot)}</div>
            </div>
            <div class="row-control">
              <button type="button" class="icon-btn" id="copy-data-dir" title="${t('复制路径')}" aria-label="${t('复制数据目录路径')}">${iconSvg('copy', 14, 1.65) ?? ''}</button>
              <button type="button" class="btn" id="open-data">${t('打开目录')}</button>
            </div>
          </div>
          <div class="row">
            <div class="label">
              <div class="label-title">${t('清空最近使用')}</div>
              <div class="hint">${t('清除全部搜索历史与最近使用记录，已固定的项目会完整保留')}</div>
            </div>
            <div class="row-control">
              <button type="button" class="btn danger" id="clear-history">${t('清空历史')}</button>
            </div>
          </div>
        </div>
      </section>
    </div>
  `
}

// ── 5. 插件管理页：主从两栏（左列表 / 右详情，别名就地编辑）───────
function editKey(pluginId: string, command?: string): string {
  return `${pluginId}:${command ?? '*'}`
}

function parseEditKey(key: string): { pluginId: string; command?: string } {
  const index = key.lastIndexOf(':')
  if (index < 0) return { pluginId: key }
  const command = key.slice(index + 1)
  const pluginId = key.slice(0, index)
  return command && command !== '*' ? { pluginId, command } : { pluginId }
}

function pluginById(id: string | null): PluginLike | null {
  return id ? (plugins.find((plugin) => plugin.id === id) ?? null) : null
}

/** 别名现值：编辑中的用未落盘的编辑态，其余用内核回传的权威值 */
function keywordsOf(plugin: PluginLike, command?: string): string[] {
  const edited = keywordEdits.get(editKey(plugin.id, command))
  if (edited) return edited
  if (command) return plugin.commands.find((item) => item.name === command)?.keywords ?? []
  return plugin.keywords ?? []
}

function customizedOf(plugin: PluginLike, command?: string): boolean {
  if (keywordEdits.has(editKey(plugin.id, command))) return true
  if (command) return plugin.commands.find((item) => item.name === command)?.keywordsCustomized ?? false
  return plugin.keywordsCustomized
}

/** 列表摘要：轮询只在真的变了的时候重渲染（否则会打断正在输入的用户） */
function digestOf(list: PluginLike[]): string {
  return JSON.stringify(
    list.map((plugin) => [
      plugin.id,
      plugin.state,
      plugin.error ?? '',
      plugin.capabilities,
      plugin.deniedCapabilities,
      plugin.keywords ?? [],
      plugin.settings.map((setting) => [setting.key, setting.value ?? null, setting.customized]),
      plugin.commands.map((command) => [command.name, command.keywords ?? [], command.error ?? '']),
      plugin.icon ?? '',
    ]),
  )
}

function stateDot(state: string): string {
  const cls = state === 'active' || state === 'degraded' ? 'ok' : state === 'disabled' ? '' : 'err'
  return `<span class="dot ${cls}"></span>`
}

function pluginLogo(plugin: PluginLike, size: number): string {
  const box = `width:${size}px;height:${size}px;border-radius:${Math.round(size * 0.225 * 10) / 10}px`
  const icon = plugin.icon
  if (icon && /^(https?:|data:)/.test(icon)) {
    return `<span class="plogo" style="${box}"><img src="${escapeHtml(icon)}" alt="" draggable="false" /></span>`
  }
  const svg = iconSvg(icon, Math.round(size * 0.56), 'duotone')
  if (svg) return `<span class="plogo" data-tone="${iconTone(icon)}" style="${box}">${svg}</span>`
  const initial = (plugin.title || plugin.id).replace(/[^a-zA-Z0-9\u4e00-\u9fa5]/g, '').slice(0, 1).toUpperCase() || '·'
  return `<span class="plogo letter" style="${box};font-size:${Math.round(size * 0.42)}px">${escapeHtml(initial)}</span>`
}

function pluginLogoWithState(plugin: PluginLike, size: number): string {
  return `<span class="plogo-wrap" style="width:${size}px;height:${size}px">${pluginLogo(plugin, size)}${stateDot(plugin.state)}</span>`
}

function pluginBucket(plugin: PluginLike): Exclude<PluginFilter, 'all'> {
  if (plugin.state === 'active' || plugin.state === 'degraded') return 'active'
  if (plugin.state === 'disabled') return 'disabled'
  return 'error'
}

function matchQuery(plugin: PluginLike): boolean {
  if (pluginFilter !== 'all' && pluginBucket(plugin) !== pluginFilter) return false
  const query = pluginQuery.trim().toLowerCase()
  if (!query) return true
  const haystack = [
    plugin.id,
    plugin.title,
    plugin.description ?? '',
    ...plugin.commands.map((command) => `${command.name} ${command.title}`),
  ]
    .join(' ')
    .toLowerCase()
  return haystack.includes(query)
}

function filteredPlugins(): PluginLike[] {
  return plugins.filter(matchQuery).sort((a, b) => Number(b.essential) - Number(a.essential))
}

function renderPluginList(): string {
  return (
    filteredPlugins()
      .map((plugin) => {
        const active = plugin.id === selectedPluginId ? ' active' : ''
        const custom =
          plugin.keywordsCustomized || plugin.commands.some((command) => command.keywordsCustomized)
        const enabled = plugin.state !== 'disabled'
        const toggle = plugin.essential
          ? ''
          : `<span class="mtoggle${enabled ? ' on' : ''}" data-toggle="${escapeHtml(plugin.id)}" role="switch" aria-checked="${enabled}" tabindex="0" title="${
              enabled ? t('禁用') : t('启用')
            }"></span>`
        return `
        <button type="button" class="mitem${active}" data-select="${escapeHtml(plugin.id)}">
          ${pluginLogoWithState(plugin, 22)}
          <span class="mname">${escapeHtml(plugin.title)}</span>
          ${plugin.essential ? `<span class="tag">${t('基础')}</span>` : ''}
          ${custom ? `<span class="mdot" title="${t('别名被改过')}"></span>` : ''}
          ${toggle}
          <span class="mmeta">${plugin.commands.length}</span>
        </button>
      `
      })
      .join('') || `<p class="muted" style="padding:16px;text-align:center;font-size:12px">${t('没有匹配的插件')}</p>`
  )
}

function renderSettingRows(plugin: PluginLike): string {
  return plugin.settings
    .map((setting) => {
      const value = setting.value ?? setting.default
      const id = escapeHtml(settingEditId(plugin.id, setting.key))
      let control: string
      if (setting.type === 'select') {
        control = selectHtml(`setting:${settingEditId(plugin.id, setting.key)}`, String(value ?? ''), setting.options ?? [])
      } else if (setting.type === 'switch') {
        control = `<input type="checkbox" data-setting="${id}" ${value === true ? 'checked' : ''} />`
      } else {
        control = `<input type="text" data-setting="${id}" value="${escapeHtml(value ?? '')}" />`
      }
      const reset = setting.customized
        ? `<button type="button" class="btn tiny" data-setting-reset="${id}">${t('恢复默认')}</button>`
        : ''
      return `
        <div class="srow">
          <div class="slabel">
            <div>${escapeHtml(setting.title)}</div>
            ${setting.description ? `<div class="hint">${escapeHtml(setting.description)}</div>` : ''}
          </div>
          <div class="scontrol">${control}${reset}</div>
        </div>`
    })
    .join('')
}

function renderChips(plugin: PluginLike, command?: string): string {
  const key = editKey(plugin.id, command)
  return `<div class="kwords" data-chips="${escapeHtml(key)}">${chipsInnerHtml(plugin, command)}</div>`
}

// ── 插件详情分页（TAB）─────────────────────────────────────────
type DetailTab = 'overview' | 'settings' | 'keywords' | 'commands'

let detailTab: DetailTab = 'overview'

function detailTabsOf(plugin: PluginLike): Array<{ id: DetailTab; label: string; dot: boolean }> {
  const tabs: Array<{ id: DetailTab; label: string; dot: boolean }> = [{ id: 'overview', label: t('概览'), dot: false }]
  if (plugin.settings.length > 0) {
    tabs.push({ id: 'settings', label: t('设置'), dot: plugin.settings.some((setting) => setting.customized) })
  }
  tabs.push({
    id: 'keywords',
    label: t('别名'),
    dot: plugin.keywordsCustomized || plugin.commands.some((command) => command.keywordsCustomized),
  })
  tabs.push({ id: 'commands', label: `${t('命令')} ${plugin.commands.length}`, dot: false })
  return tabs
}

function renderDetailHead(plugin: PluginLike): string {
  return `
    <div class="dhead">
      <div class="dhead-main">
        ${pluginLogo(plugin, 38)}
        <div class="dhead-text">
          <div class="dtitle">
            <strong>${escapeHtml(plugin.title)}</strong>
            <span class="badge mono">v${escapeHtml(plugin.version)}</span>
            ${stateBadge(plugin)}
            ${
              plugin.essential
                ? `<span class="badge accent">${t('基础能力')}</span>`
                : plugin.builtin
                  ? `<span class="badge">${t('出厂自带')}</span>`
                  : ''
            }
          </div>
          ${plugin.description ? `<div class="hint">${escapeHtml(plugin.description)}</div>` : ''}
          ${plugin.error ? `<div class="hint danger-text">${escapeHtml(plugin.error)}</div>` : ''}
        </div>
      </div>
    </div>
  `
}

function renderOverviewTab(plugin: PluginLike): string {
  const capabilities = plugin.capabilities
    .map((cap) => `<button type="button" class="cap" data-cap="${escapeHtml(cap)}" title="${t('点击拒绝该能力')}">${escapeHtml(cap)}</button>`)
    .join('')
  const denied = plugin.deniedCapabilities
    .map(
      (cap) =>
        `<button type="button" class="cap denied" data-cap="${escapeHtml(cap)}" title="${t('点击恢复该能力')}">${escapeHtml(cap)}${t('（已拒绝）')}</button>`,
    )
    .join('')
  const capabilityHtml = capabilities || denied ? `${capabilities}${denied}` : `<span class="muted">${t('无')}</span>`

  const actions = [
    plugin.essential
      ? ''
      : plugin.state === 'disabled'
        ? `<button type="button" class="btn primary" data-action="enable" data-id="${escapeHtml(plugin.id)}">${t('启用')}</button>`
        : `<button type="button" class="btn" data-action="disable" data-id="${escapeHtml(plugin.id)}">${t('禁用')}</button>`,
    `<button type="button" class="btn" data-action="reload" data-id="${escapeHtml(plugin.id)}">${t('重载')}</button>`,
    `<button type="button" class="btn" data-action="reveal" data-id="${escapeHtml(plugin.id)}">${t('安装目录')}</button>`,
    `<button type="button" class="btn" data-action="openData" data-id="${escapeHtml(plugin.id)}">${t('数据目录')}</button>`,
    plugin.builtin
      ? ''
      : `<button type="button" class="btn danger" data-action="uninstall" data-id="${escapeHtml(plugin.id)}">${t('卸载')}</button>`,
  ].join('')

  return `
    <section class="dcard">
      <h3>${t('插件信息')}</h3>
      <div class="kv">
        <div class="k">${t('插件 ID')}</div>
        <div class="v mono">${escapeHtml(plugin.id)}</div>
        <div class="k">${t('API 版本')}</div>
        <div class="v mono">${escapeHtml(plugin.apiVersion)}</div>
        ${plugin.author ? `<div class="k">${t('作者')}</div><div class="v">${escapeHtml(plugin.author)}</div>` : ''}
        <div class="k">${t('安装目录')}</div>
        <div class="v mono path">${escapeHtml(plugin.dir)}</div>
      </div>
    </section>

    <section class="dcard">
      <h3>${t('能力权限')} <span class="hint">${t('点击任意能力即可拒绝 / 恢复（会重载该插件）')}</span></h3>
      <div class="caps">${capabilityHtml}</div>
    </section>

    <section class="dcard">
      <h3>${t('管理操作')}</h3>
      ${
        plugin.essential
          ? `<div class="hint" style="margin-bottom:8px;color:var(--muted);font-size:11.5px">${t('底座基础能力不可禁用或卸载，以保障启动台核心运行与设置可恢复。')}</div>`
          : ''
      }
      <div class="dactions">${actions}</div>
    </section>
  `
}

function renderSettingsTab(plugin: PluginLike): string {
  return `
    <section class="dcard">
      <h3>${t('插件设置')} <span class="hint">${t('改完立即保存并重载插件')}</span></h3>
      ${renderSettingRows(plugin)}
    </section>
  `
}

function renderKeywordsTab(plugin: PluginLike): string {
  return `
    <section class="dcard">
      <h3>${t('插件别名')} <span class="hint">${t('兜底给该插件的全部入口命令；单条命令别名请在「命令」页配置')}</span></h3>
      ${renderChips(plugin)}
    </section>
  `
}

function renderCommandsTab(plugin: PluginLike): string {
  const commands =
    plugin.commands
      .map((command) => {
        const badges = [`<span class="badge mono">${escapeHtml(command.mode)}</span>`]
        if (command.searchable) badges.push(`<span class="badge ok">${t('可搜索')}</span>`)
        if (command.contributes) badges.push(`<span class="badge ok">${t('贡献结果')}</span>`)
        if (command.hidden) badges.push(`<span class="badge">${t('隐藏')}</span>`)
        const editable = command.searchable || command.contributes
        return `
        <div class="cmd">
          <div class="cmd-head">
            <code>${escapeHtml(command.name)}</code>
            <span>${escapeHtml(command.title)}</span>
            ${badges.join(' ')}
          </div>
          ${
            editable
              ? renderChips(plugin, command.name)
              : `<div class="hint" style="font-size:11.5px;color:var(--muted)">${t('该命令不参与搜索，不需要别名')}</div>`
          }
          ${command.error ? `<div class="hint danger-text" style="font-size:11.5px;margin-top:4px">${escapeHtml(command.error)}</div>` : ''}
        </div>
      `
      })
      .join('') || `<p class="muted">${t('没有命令')}</p>`
  return `
    <section class="dcard">
      <h3>${t('命令列表')} <span class="hint">${t('共 {0} 条', plugin.commands.length)}</span></h3>
      ${commands}
    </section>
  `
}

function renderDetailTab(plugin: PluginLike, tab: DetailTab): string {
  if (tab === 'settings') return renderSettingsTab(plugin)
  if (tab === 'keywords') return renderKeywordsTab(plugin)
  if (tab === 'commands') return renderCommandsTab(plugin)
  return renderOverviewTab(plugin)
}

function renderPluginDetail(): string {
  const plugin = pluginById(selectedPluginId)
  if (!plugin) return `<div class="dempty muted">${t('选择左侧的插件查看详情')}</div>`
  const tabs = detailTabsOf(plugin)
  const active = tabs.some((tab) => tab.id === detailTab) ? detailTab : 'overview'

  return `
    ${renderDetailHead(plugin)}
    <nav class="dtabs" role="tablist">
      ${tabs
        .map(
          (tab) =>
            `<button type="button" class="dtab${tab.id === active ? ' active' : ''}" role="tab" aria-selected="${
              tab.id === active
            }" data-dtab="${tab.id}">${escapeHtml(tab.label)}${tab.dot ? `<i title="${t('有改动过的项')}"></i>` : ''}</button>`,
        )
        .join('')}
    </nav>
    <div class="dbody">${renderDetailTab(plugin, active)}</div>
  `
}

function renderPlugins(): string {
  if (plugins.length === 0) return `<div class="dempty muted">${t('没有已安装的插件')}</div>`
  const counts: Record<PluginFilter, number> = {
    all: plugins.length,
    active: plugins.filter((plugin) => pluginBucket(plugin) === 'active').length,
    disabled: plugins.filter((plugin) => pluginBucket(plugin) === 'disabled').length,
    error: plugins.filter((plugin) => pluginBucket(plugin) === 'error').length,
  }
  const filters = (
    [
      ['all', t('全部')],
      ['active', t('已启用')],
      ['disabled', t('已禁用')],
      ['error', t('异常')],
    ] as Array<[PluginFilter, string]>
  )
    .map(
      ([id, label]) =>
        `<button type="button" class="filter${pluginFilter === id ? ' active' : ''}" data-filter="${id}">${label} ${counts[id]}</button>`,
    )
    .join('')

  return `
    <div class="manage">
      <aside class="mlist">
        <div class="msearch">
          <input id="plugin-search" type="text" placeholder="${t('搜索插件 / 命令…')}" value="${escapeHtml(pluginQuery)}" />
          <div class="filters">${filters}</div>
        </div>
        <div class="mitems">${renderPluginList()}</div>
        <div class="mfoot">
          <div class="mfoot-row">
            <button type="button" class="btn" id="installToggle">${installOpen ? t('收起安装') : t('+ 安装插件')}</button>
            <button type="button" class="btn" id="reloadAll">${t('全部重载')}</button>
          </div>
          <button type="button" class="btn" id="open-updates-from-plugins">${iconSvg('refresh', 13, 1.75) ?? ''}<span>${t('检查插件与底座更新')}</span></button>
          ${
            installOpen
              ? `<div class="install-box">
                   <input id="installPath" type="text" placeholder="/Users/me/Downloads/my-plugin.zip" />
                   <button type="button" class="btn primary" id="install">${t('安装')}</button>
                   <span class="hint">${t('支持 zip 与目录；也可把 zip 直接拖进启动台窗口')}</span>
                 </div>`
              : ''
          }
        </div>
      </aside>
      <section class="mdetail">${renderPluginDetail()}</section>
    </div>
  `
}

// ── 6. 审计与诊断页 ────────────────────────────────────────────
/** method 第二段（如 ctx.clipboard.writeText 的 clipboard）的中文注解 */
const domainLabels = (): Record<string, string> => ({
  settings: t('管理设置'),
  host: t('宿主信息'),
  hostUi: t('宿主界面'),
  storage: t('插件数据'),
  clipboard: t('剪贴板'),
  shell: t('系统打开'),
  exec: t('执行命令'),
  notify: t('系统通知'),
  screenshot: t('屏幕截图'),
  quicklink: t('快捷链接'),
  log: t('插件日志'),
})

function splitMethod(method: string): { domain: string; sep: string; rest: string } | null {
  const match = /^ctx\.([A-Za-z][\w-]*)([.:])?([\s\S]*)$/.exec(method)
  if (!match) return null
  return { domain: match[1] ?? '', sep: match[2] ?? '', rest: match[3] ?? '' }
}

function filteredAudit(): AuditLike[] {
  const q = auditQuery.trim().toLowerCase()
  return audit.filter((record) => {
    if (auditFilter === 'error' && record.ok) return false
    if (!q) return true
    const plugin = pluginById(record.pluginId)
    const haystack = `${plugin?.title ?? ''} ${record.pluginId} ${record.method} ${record.capability} ${record.error?.message ?? ''}`.toLowerCase()
    return haystack.includes(q)
  })
}

function renderAuditRow(record: AuditLike): string {
  const plugin = pluginById(record.pluginId)
  const label = plugin?.title || record.pluginId
  const parts = splitMethod(record.method)
  const domainLabel = parts ? (domainLabels()[parts.domain] ?? parts.domain) : ''
  return `
    <div class="audit-row">
      <div class="audit-main">
        <div class="audit-head">
          <span class="badge plugin" title="${escapeHtml(record.pluginId)}">${escapeHtml(label)}</span>
          <span class="audit-arrow">→</span>
          ${
            parts
              ? `<code class="audit-method"><span class="am-prefix">ctx.</span><span class="am-domain">${escapeHtml(parts.domain)}</span><span class="am-rest">${escapeHtml(parts.sep + parts.rest)}</span></code>`
              : `<code class="audit-method plain">${escapeHtml(record.method)}</code>`
          }
          ${
            record.capability
              ? `<span class="badge cap" title="${t('调用该 API 需要声明的能力')}">${escapeHtml(record.capability)}</span>`
              : ''
          }
          ${record.ok ? '<span class="badge ok">ok</span>' : `<span class="badge err">${escapeHtml(record.error?.code ?? 'ERR')}</span>`}
        </div>
        <div class="audit-meta">
          ${domainLabel ? `<span>${escapeHtml(domainLabel)}</span>` : ''}
          ${record.error ? `<span class="danger-text">${escapeHtml(record.error.message)}</span>` : ''}
        </div>
      </div>
      <div class="audit-time">${new Date(record.ts).toLocaleTimeString()} · ${record.ms}ms</div>
    </div>
  `
}

function renderAuditListInner(): string {
  const list = filteredAudit().slice(0, 80)
  if (list.length === 0) {
    return `<div class="audit-empty">${audit.length === 0 ? t('暂无 API 调用审计记录') : t('没有符合当前筛选条件的审计记录')}</div>`
  }
  return list.map(renderAuditRow).join('')
}

function renderDiagnosticsPage(): string {
  const errorCount = audit.filter((item) => !item.ok).length
  const exported = lastExport
    ? `<div class="export-result">
         <div>${t('上次导出：')}${escapeHtml(lastExport.summary)}</div>
         <div class="path">${escapeHtml(lastExport.path)}</div>
       </div>`
    : ''

  return `
    <div class="panel-inner">
      ${renderPageIntro(navItemOf('diagnostics'))}

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('诊断日志导出')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label">
              <div class="label-title">${t('导出诊断包')}</div>
              <div class="hint">${t('汇总插件加载状态、内核运行日志、错误与审计摘要，导出后会在文件管理器中自动显示')}</div>
            </div>
            <div class="row-control">
              <button type="button" class="btn" id="export-logs-session" title="${t('本次内核运行期（内存缓冲，最多 2000 条）')}">${t('最近一次会话')}</button>
              <button type="button" class="btn primary" id="export-logs-all" title="${t('kernel.log 全量（跨运行）+ 审计文件（滚动 7 天）')}">${t('全部日志')}</button>
            </div>
          </div>
          ${exported}
        </div>
        <div class="section-foot-note">${t('日志文件可能包含本机目录路径与插件运行输出，请仅发送给可信的开发者或排错助手。')}</div>
      </section>

      <section class="section">
        <div class="section-head">
          <h3 class="section-title">
            ${t('API 权限审计')}
            <span class="section-title-count">${audit.length} ${t('条')}</span>
          </h3>
          <div class="section-actions">
            <button type="button" class="btn-text" id="refresh-audit">${t('刷新')}</button>
            <button type="button" class="btn-text danger" id="clear-audit">${t('清空审计')}</button>
          </div>
        </div>
        <div class="section-card clipped">
          <div class="audit-toolbar">
            <input id="audit-search" type="text" placeholder="${t('过滤插件、方法或能力…')}" value="${escapeHtml(auditQuery)}" />
            <div class="segmented" role="group" aria-label="${t('审计状态筛选')}">
              <button type="button" data-audit-filter="all" aria-pressed="${auditFilter === 'all'}">${t('全部')} ${audit.length}</button>
              <button type="button" data-audit-filter="error" aria-pressed="${auditFilter === 'error'}">${t('失败')} ${errorCount}</button>
            </div>
          </div>
          <div class="audit-list" id="audit-list">${renderAuditListInner()}</div>
        </div>
      </section>
    </div>
  `
}

// ── 7. 关于与更新页 ────────────────────────────────────────────
async function openUpdateCenter(): Promise<void> {
  const result = await guard(() => settings.pluginAction('openView', { command: 'internal-store:updates' }), null)
  if (!result) toast(t('无法打开更新中心，请确认内置更新插件已启用'))
}

function formatCheckedTime(ts?: number): string {
  if (!ts) return t('尚未检查')
  const diffMin = Math.max(0, Math.floor((Date.now() - ts) / 60_000))
  if (diffMin < 1) return t('刚刚检查')
  if (diffMin < 60) return `${diffMin} ${t('分钟前')}`
  const diffHour = Math.floor(diffMin / 60)
  if (diffHour < 24) return `${diffHour} ${t('小时前')}`
  return new Date(ts).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' })
}

function renderAboutUpdate(): string {
  const summary = updateSummary
  const totalCount = summary?.totalCount ?? (aboutUpdate?.available ? 1 : 0)
  const appAvail = aboutUpdate?.available ? aboutUpdate : summary?.app ? { available: true, ...summary.app } : null
  const kernelNew = summary?.kernel ?? null
  const pluginUpdates = summary?.plugins ?? []
  const autoCheckOn = config?.autoUpdateCheck !== false
  const checkedLabel = formatCheckedTime(summary?.checkedAt || aboutUpdate?.checkedAt)

  const breakdownParts: string[] = []
  if (appAvail?.latest) breakdownParts.push(`${t('应用 v')}${escapeHtml(appAvail.latest)}`)
  if (kernelNew?.latest) breakdownParts.push(`${t('内核 v')}${escapeHtml(kernelNew.latest)}`)
  if (pluginUpdates.length > 0) breakdownParts.push(t('{0} 个插件', pluginUpdates.length))

  const summaryBox = (() => {
    if (totalCount > 0) {
      const notes = appAvail?.notes ? `<div class="cl-notes">${changelogHtml(appAvail.notes)}</div>` : ''
      const blocked =
        appAvail && appAvail.hotOk === false
          ? `<div class="hint" style="margin-top:8px;color:var(--warn)">${t('当前壳的自更新机制版本过低，请手动下载安装包升级（App 通道 v*）。')}</div>`
          : ''
      const busy = aboutUpdate?.busy === true || summary?.busy === true
      const canApplyApp = Boolean(aboutInfo.canSelfUpdate && appAvail && appAvail.hotOk !== false)
      return `
        <div class="update-box is-available">
          <div class="update-head">
            <div>
              <div class="update-title">${t('发现 {0} 项可用更新', totalCount)}</div>
              <div class="update-sub">${breakdownParts.join(' · ')} ${t('· 点击进入更新中心查看详情并按需更新')}</div>
            </div>
            <div class="update-actions">
              ${
                canApplyApp
                  ? `<button type="button" class="btn" id="about-apply-update" ${busy ? 'disabled' : ''}>${busy ? t('更新中…') : t('立即更新应用')}</button>`
                  : ''
              }
              <button type="button" class="btn primary" id="about-open-updates">${iconSvg('refresh', 13, 1.75) ?? ''}<span>${t('打开更新中心')}</span></button>
            </div>
          </div>
          ${notes}${blocked}
        </div>`
    }
    const subText = !aboutInfo.canSelfUpdate
      ? t('可在更新中心统一检查内核与全部出厂插件；当前为开发态或只读安装位置，应用壳需手动换包。')
      : t('应用、内核与出厂插件均为最新；也可随时进入更新中心手动检查。')
    return `
      <div class="update-box">
        <div class="update-head">
          <div>
            <div class="update-title">${t('所有组件已是最新')}</div>
            <div class="update-sub">${subText}</div>
          </div>
          <div class="update-actions">
            ${aboutInfo.canSelfUpdate ? `<button type="button" class="btn" id="about-check-update">${t('仅检查应用')}</button>` : ''}
            <button type="button" class="btn primary" id="about-open-updates">${iconSvg('refresh', 13, 1.75) ?? ''}<span>${t('打开更新中心')}</span></button>
          </div>
        </div>
      </div>`
  })()

  return `
    <section class="section">
      <div class="section-head">
        <h3 class="section-title">${t('软件与扩展更新')}</h3>
        <span class="section-meta">${escapeHtml(checkedLabel)}</span>
      </div>
      ${summaryBox}
      <div class="section-card" style="margin-top:10px">
        <div class="row">
          <div class="label">
            <div class="label-title">${t('自动检查更新')}</div>
            <div class="hint">${t('每 12 小时后台静默检查应用、内核与出厂插件；仅提示不自动下载或重启')}</div>
          </div>
          <div class="row-control">
            <label class="switch">
              <input type="checkbox" id="autoUpdateCheck" ${autoCheckOn ? 'checked' : ''} />
              <span class="track"></span>
            </label>
          </div>
        </div>
      </div>
    </section>`
}

function renderAbout(): string {
  const info = aboutInfo
  // 「应用」与「内核」是两个独立版本，严格分开展示。
  return `
    <div class="panel-inner">
      <div class="about-hero">
        <div class="about-mark" aria-hidden="true">${brandMarkSvg(26)}</div>
        <div class="about-meta">
          <h2 class="about-name">Chassis</h2>
          <p class="about-desc">${t('跨平台插件化启动台 · 运行时零 Node 依赖')}</p>
        </div>
        <div class="about-versions">
          <span class="badge mono accent">${t('应用 v')}${escapeHtml(info.version || t('未知'))}</span>
          <span class="badge mono">${t('内核 v')}${escapeHtml(info.kernelVersion || t('未知'))}</span>
        </div>
      </div>

      ${renderAboutUpdate()}

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('环境信息')}</h3></div>
        <div class="section-card">
          <div class="row">
            <div class="label"><div class="label-title">${t('应用版本')}</div></div>
            <div class="row-control">
              <span class="row-value">v${escapeHtml(info.version || t('未知'))}${info.canSelfUpdate ? '' : ` ${t('· 手动更新')}`}</span>
            </div>
          </div>
          <div class="row">
            <div class="label"><div class="label-title">${t('内核版本')}</div></div>
            <div class="row-control">
              <span class="row-value">Rust · v${escapeHtml(info.kernelVersion || t('未知'))}</span>
            </div>
          </div>
          <div class="row">
            <div class="label"><div class="label-title">${t('运行平台')}</div></div>
            <div class="row-control">
              <span class="row-value">${escapeHtml(info.platform || t('未知'))}</span>
            </div>
          </div>
          ${
            info.bundlePath
              ? `<div class="row">
                   <div class="label"><div class="label-title">${t('安装位置')}</div></div>
                   <div class="row-control">
                     <span class="row-value truncate" title="${escapeHtml(info.bundlePath)}">${escapeHtml(info.bundlePath)}</span>
                   </div>
                 </div>`
              : ''
          }
          <div class="row">
            <div class="label">
              <div class="label-title">${t('数据目录')}</div>
              <div class="hint path">${escapeHtml(info.dataRoot || '—')}</div>
            </div>
            <div class="row-control">
              <button type="button" class="icon-btn" id="copy-data-dir" title="${t('复制路径')}" aria-label="${t('复制数据目录路径')}">${iconSvg('copy', 14, 1.65) ?? ''}</button>
              <button type="button" class="btn" id="open-data">${t('打开目录')}</button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h3 class="section-title">${t('底座原则与许可')}</h3></div>
        <div class="section-card principle-list">
          <div class="principle-item">
            <div class="principle-title">${t('底座零能力')}</div>
            <div class="principle-desc">${t('内核不内置任何具体业务能力，应用启动、文件搜索、剪贴板等全部以插件形式解耦集成。')}</div>
          </div>
          <div class="principle-item">
            <div class="principle-title">${t('能力即权限')}</div>
            <div class="principle-desc">${t('未在插件清单声明的能力在装配期直接裁剪，所有敏感 API 调用均受审计记录追踪。')}</div>
          </div>
          <div class="principle-item">
            <div class="principle-title">${t('开源许可')}</div>
            <div class="principle-desc">${t('本项目采用 MIT 许可证发布；第三方组件与许可证清单详见 docs/THIRD-PARTY.md。')}</div>
          </div>
        </div>
      </section>
    </div>
  `
}

/** 「检查更新」：手动触发一次内核检查（结果同时刷新托盘菜单的提示）。 */
async function checkAppUpdate(): Promise<void> {
  toast(t('正在检查更新…'))
  const status = (await guard(() => settings.pluginAction('checkAppUpdate', {}, { timeoutMs: 35000 }), null)) as AppUpdateHint | null
  if (status) aboutUpdate = status
  updateSummary = (await guard(() => settings.pluginAction('updateSummary', {}), null)) as UpdateSummaryLike | null
  toast(status?.available ? `${t('发现新版本 v')}${status.latest}` : t('已是最新版本'))
  render()
}

/** 「立即更新」：下载 → 交壳替换 → 重启整个应用；失败留在当前版本，可再试。 */
async function applyAppUpdate(): Promise<void> {
  if (!window.confirm(t('更新会重启整个应用（含内核），现在执行？'))) return
  toast(t('正在下载更新…完成后应用会自动重启'))
  const selected = aboutUpdate?.available ? aboutUpdate : updateSummary?.app
  const result = (await guard(() => settings.pluginAction('applyAppUpdate', {
    expectedVersion: selected?.latest, expectedSha256: selected?.sha256 ?? undefined,
  }, { timeoutMs: 220000 }), null)) as
    | { ok?: boolean }
    | null
  if (result) {
    aboutUpdate = (await guard(() => settings.pluginAction('appUpdateStatus', {}), null)) as AppUpdateHint | null
    updateSummary = (await guard(() => settings.pluginAction('updateSummary', {}), null)) as UpdateSummaryLike | null
    render()
  }
}

let aboutInfo = {
  /** 应用（壳）版本（`shellInfo` 口径），不是内核版本 */
  version: '',
  /** 内核版本（`settings.info()` 口径）：与应用版本是两个来源，各显示各的 */
  kernelVersion: '',
  platform: '',
  node: '',
  dataRoot: '',
  /** 应用安装位置（`/Applications/Chassis.app`；开发态为空） */
  bundlePath: '',
  /** 打包态 + 安装位置可写才为 true：false 时关于页标注「手动更新」 */
  canSelfUpdate: false,
}
/** 上次导出的日志（路径 + 摘要）：留在「审计与诊断」页，方便用户回头再找到那个文件 */
let lastExport: { path: string; summary: string } | null = null

interface AppUpdateHint {
  sha256?: string
  available: boolean
  busy?: boolean
  current?: string
  latest?: string
  notes?: string | null
  hotOk?: boolean
  checkedAt?: number
  reason?: string
}

interface UpdateSummaryLike {
  checkedAt: number
  busy: boolean
  totalCount: number
  signature: string
  app: { current?: string; latest?: string; sha256?: string; notes?: string | null; hotOk?: boolean; checkedAt?: number } | null
  kernel: { current?: string; latest?: string; notes?: string | null; hotOk?: boolean } | null
  plugins: Array<{ id: string; title?: string; current?: string; latest?: string; minKernelOk?: boolean }>
}

let aboutUpdate: AppUpdateHint | null = null
let updateSummary: UpdateSummaryLike | null = null

// ── 诊断日志导出 ───────────────────────────────────────────────
function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  if (bytes >= 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`
  return `${bytes} B`
}

async function exportLogs(scope: 'session' | 'all'): Promise<void> {
  const buttons = ['export-logs-session', 'export-logs-all']
    .map((id) => document.getElementById(id))
    .filter((el): el is HTMLButtonElement => el instanceof HTMLButtonElement)
  for (const button of buttons) button.disabled = true
  toast(t('正在导出日志…'))
  try {
    const result: LogExportResult = await settings.exportLogs(scope)
    lastExport = {
      path: result.path,
      summary: `${result.filename} · ${formatBytes(result.bytes)} ${t('· 内核日志')} ${result.entries} ${t('条 · 审计')} ${result.auditEntries} ${t('条')}${
        result.truncated ? t('（有截断）') : ''
      }`,
    }
    toast(result.revealed ? t('已导出，并已在文件管理器中显示') : `${t('已导出：')}${result.filename}`)
    render()
  } catch (err) {
    toast(err instanceof Error ? err.message : t('导出失败'))
  } finally {
    for (const button of buttons) if (button.isConnected) button.disabled = false
  }
}

// ── 顶栏 + 侧边栏 + 主面板统一渲染 ─────────────────────────────
function renderHeader(): void {
  const item = navItemOf(activeTab)
  pageIconEl.innerHTML = iconSvg(activeTab === 'plugins' ? 'puzzle' : 'settings', 16, 1.65) ?? ''
  if (activeTab === 'plugins') {
    pageTitleEl.textContent = t('插件管理')
    pageSepEl.hidden = false
    const activeCount = plugins.filter((plugin) => pluginBucket(plugin) === 'active').length
    pageSubEl.textContent = t('已启用 {0} / 共 {1} 个', activeCount, plugins.length)
    quickNavBtn.innerHTML = `${iconSvg('sliders-horizontal', 13, 1.75) ?? ''}<span>${t('偏好设置')}</span>`
    quickNavBtn.dataset.quick = lastPreferenceTab
  } else {
    pageTitleEl.textContent = t('设置')
    pageSepEl.hidden = false
    pageSubEl.textContent = item.label
    quickNavBtn.innerHTML = `${iconSvg('puzzle', 13, 1.75) ?? ''}<span>${t('插件管理')}</span>`
    quickNavBtn.dataset.quick = 'plugins'
  }
}

function navBadgeHtml(id: TabId): string {
  if (id === 'plugins') {
    const errCount = plugins.filter((plugin) => pluginBucket(plugin) === 'error').length
    if (errCount > 0) return `<span class="tab-pill danger" title="${t('{0} 个插件异常', errCount)}">${errCount}</span>`
    const pluginUpdatable = updateSummary?.plugins.length ?? 0
    if (pluginUpdatable > 0) return `<span class="tab-pill accent" title="${t('{0} 个插件可更新', pluginUpdatable)}">${pluginUpdatable}</span>`
    if (plugins.length > 0) return `<span class="tab-count">${plugins.length}</span>`
  }
  if (id === 'about') {
    const total = updateSummary?.totalCount ?? (aboutUpdate?.available ? 1 : 0)
    if (total > 0) return `<span class="tab-pill accent" title="${t('发现 {0} 项可用更新', total)}">${total}</span>`
  }
  return ''
}

function renderSidebar(): void {
  tabsEl.innerHTML = navGroups().map(
    (group) => `
      <div class="nav-group" role="group" aria-label="${escapeHtml(group.title)}">
        <div class="nav-group-title">${escapeHtml(group.title)}</div>
        ${group.items
          .map(
            (item) => `
              <button
                type="button"
                class="tab${item.id === activeTab ? ' active' : ''}"
                data-tab="${item.id}"
                aria-current="${item.id === activeTab ? 'page' : 'false'}"
              >
                <span class="tab-icon">${iconSvg(item.icon, 15, item.id === activeTab ? 'duotone' : 'regular') ?? ''}</span>
                <span class="tab-label">${escapeHtml(item.label)}</span>
                ${navBadgeHtml(item.id)}
              </button>`,
          )
          .join('')}
      </div>
    `,
  ).join('')

  if (aboutInfo.version) {
    sidebarFootEl.hidden = false
    sidebarFootEl.innerHTML = `<span>Chassis</span><span>v${escapeHtml(aboutInfo.version)}</span>`
  } else {
    sidebarFootEl.hidden = true
  }
}

function switchTab(next: TabId): void {
  if (activeTab !== 'plugins') lastPreferenceTab = activeTab
  if (next !== 'plugins') lastPreferenceTab = next
  activeTab = next
  render()
  panelEl.scrollTop = 0
  if (activeTab === 'diagnostics') void refreshAudit()
}

/** 只切换界面文案，不提交或丢弃正在编辑的别名、路径和插件配置。 */
function renderLanguage(): void {
  const fields = () => Array.from(panelEl.querySelectorAll<HTMLInputElement>('input[type="text"], input.chip-input'))
  const drafts = fields().map(input => ({
    value: input.value,
    focused: document.activeElement === input,
    start: input.selectionStart,
    end: input.selectionEnd,
  }))
  closeSelect()
  panelEl.removeEventListener('focusout', onPanelFocusOut)
  try {
    render()
  } finally {
    panelEl.addEventListener('focusout', onPanelFocusOut)
  }
  fields().forEach((input, index) => {
    const draft = drafts[index]
    if (!draft) return
    input.value = draft.value
    if (draft.focused) {
      input.focus({ preventScroll: true })
      input.setSelectionRange(draft.start, draft.end)
    }
  })
}

function render(): void {
  document.documentElement.lang = config?.language === 'en-US' ? 'en-US' : 'zh-CN'
  document.title = activeTab === 'plugins' ? t('插件管理') : t('设置')
  tabsEl.setAttribute('aria-label', t('设置分类'))
  renderHeader()
  renderSidebar()

  panelEl.classList.toggle('flush', activeTab === 'plugins')

  switch (activeTab) {
    case 'general':
      panelEl.innerHTML = renderGeneral()
      break
    case 'appearance':
      panelEl.innerHTML = renderAppearance()
      break
    case 'shortcuts':
      panelEl.innerHTML = renderShortcutsPage()
      break
    case 'history':
      panelEl.innerHTML = renderHistoryPage()
      break
    case 'plugins':
      panelEl.innerHTML = renderPlugins()
      break
    case 'diagnostics':
      panelEl.innerHTML = renderDiagnosticsPage()
      break
    case 'about':
      panelEl.innerHTML = renderAbout()
      break
  }

  bind()
}

// ── 事件绑定 ───────────────────────────────────────────────────
function on<K extends keyof HTMLElementEventMap>(
  id: string,
  event: K,
  handler: (el: HTMLElement, ev: HTMLElementEventMap[K]) => void,
): void {
  const el = document.getElementById(id)
  if (el) el.addEventListener(event, (ev) => handler(el, ev))
}

async function patch(patchValue: Record<string, unknown>, message?: string): Promise<void> {
  const result = await guard(() => settings.patch(patchValue), null)
  if (!result) {
    if ('language' in patchValue) renderLanguage()
    return
  }
  config = result.config as ConfigLike
  applyAppearance()
  if (result.hotkey && !result.hotkey.ok) toast(`${t('热键注册失败：')}${result.hotkey.reason ?? t('可能被占用')}`)
  else toast(message ?? t('已保存'))
  if ('language' in patchValue) renderLanguage()
  else render()
}

function applyHotkeyInput(): void {
  const value = (document.getElementById('hotkey') as HTMLInputElement | null)?.value?.trim()
  if (!value) return
  void patch({ hotkey: { accelerator: value } }, t('热键已更新'))
}

function bind(): void {
  // 应用更新 & 更新中心跳转
  on('about-open-updates', 'click', () => void openUpdateCenter())
  on('about-check-update', 'click', () => void checkAppUpdate())
  on('about-apply-update', 'click', () => void applyAppUpdate())
  on('autoUpdateCheck', 'change', (el) => void patch({ autoUpdateCheck: (el as HTMLInputElement).checked }))

  // 常规页
  on('apply-hotkey', 'click', () => applyHotkeyInput())
  on('hotkey', 'keydown', (_el, ev) => {
    if (ev.key === 'Enter') {
      ev.preventDefault()
      applyHotkeyInput()
    }
  })
  on('autostart', 'change', (el) => void patch({ autostart: (el as HTMLInputElement).checked }))
  on('hideOnBlur', 'change', (el) => void patch({ hideOnBlur: (el as HTMLInputElement).checked }))
  on('keepQuery', 'change', (el) => void patch({ keepQuery: (el as HTMLInputElement).checked }))

  // 外观页：取色器拖动只做预览，松手 change 才写配置
  on('accent', 'input', (el) => {
    const val = (el as HTMLInputElement).value
    document.documentElement.style.setProperty('--accent', val)
    const label = el.closest<HTMLElement>('.swatch--custom')
    if (label) label.style.background = val
  })
  on('accent', 'change', (el) => void patch({ accent: (el as HTMLInputElement).value }))

  // 搜索与历史页
  on('extendedSearch', 'change', (el) => void patch({ extendedSearch: (el as HTMLInputElement).checked }))
  on('historyInSearch', 'change', (el) => void patch({ historyInSearch: (el as HTMLInputElement).checked }))
  on('historyLimit', 'input', (el) => {
    const input = el as HTMLInputElement
    const value = Number(input.value)
    if (!Number.isFinite(value)) return
    input.style.setProperty('--fill', historyFillPercent(value))
    const out = document.getElementById('historyLimitVal')
    if (out) out.textContent = `${value} ${t('条')}`
  })
  on('historyLimit', 'change', (el) => {
    const value = Number((el as HTMLInputElement).value)
    if (!Number.isFinite(value)) return
    void patch({ historyLimit: value }, t('历史上限已更新'))
  })
  on('clear-history', 'click', async () => {
    if (!window.confirm(t('确定清空所有最近使用记录？已固定的项目会保留。'))) return
    await guard(() => settings.clearHistory(), undefined)
    toast(t('最近使用已清空'))
  })
  on('open-local-launch', 'click', () => {
    void guard(() => settings.pluginAction('openView', { command: 'app-launcher:local' }), null)
      .then(result => { if (!result) toast(t('本地启动暂时不可用，请检查应用启动器')) })
  })
  on('open-data', 'click', () => void guard(() => settings.openDataDir(), undefined))
  on('copy-data-dir', 'click', () => void copyText(aboutInfo.dataRoot, t('数据目录路径已复制')))

  // 审计与诊断页
  on('refresh-audit', 'click', () => {
    void refreshAudit().then(() => toast(t('审计记录已刷新')))
  })
  on('clear-audit', 'click', async () => {
    if (!window.confirm(t('确定清空所有审计日志记录？'))) return
    await guard(() => settings.clearAudit(), undefined)
    audit = []
    toast(t('审计日志已清空'))
    render()
  })
  on('export-logs-session', 'click', () => void exportLogs('session'))
  on('export-logs-all', 'click', () => void exportLogs('all'))
}

// ── 插件页交互 ─────────────────────────────────────────────────
function chipsContainer(key: string): HTMLElement | null {
  for (const element of panelEl.querySelectorAll<HTMLElement>('[data-chips]')) {
    if (element.dataset.chips === key) return element
  }
  return null
}

function chipsInnerHtml(plugin: PluginLike, command?: string): string {
  const key = editKey(plugin.id, command)
  const chips = keywordsOf(plugin, command)
    .map(
      (word) =>
        `<span class="chip" data-word="${escapeHtml(word)}">${escapeHtml(word)}<button type="button" class="chip-x" data-chip-del title="${t('删除')}">×</button></span>`,
    )
    .join('')
  const reset = customizedOf(plugin, command)
    ? `<button type="button" class="btn tiny" data-reset="${escapeHtml(key)}">${t('恢复默认')}</button>`
    : ''
  return `
    <div class="chips">
      ${chips}
      <input class="chip-input" data-chip-input="${escapeHtml(key)}" placeholder="${t('+ 添加别名')}" />
    </div>
    <div class="chips-bar">
      <span class="hint">${t('回车或逗号添加；改动自动保存，搜索立即生效')}</span>
      ${reset}
    </div>
  `
}

function rerenderChips(pluginId: string, command?: string, focus = false): void {
  const plugin = pluginById(pluginId)
  const container = chipsContainer(editKey(pluginId, command))
  if (!plugin || !container) return
  container.innerHTML = chipsInnerHtml(plugin, command)
  if (focus) container.querySelector<HTMLInputElement>('.chip-input')?.focus()
}

function scheduleKeywordSave(pluginId: string, command?: string): void {
  const key = editKey(pluginId, command)
  const timer = keywordTimers.get(key)
  if (timer) window.clearTimeout(timer)
  keywordTimers.set(
    key,
    window.setTimeout(() => void saveKeywords(pluginId, command), 600),
  )
}

async function saveKeywords(pluginId: string, command?: string): Promise<void> {
  const key = editKey(pluginId, command)
  const timer = keywordTimers.get(key)
  if (timer) {
    window.clearTimeout(timer)
    keywordTimers.delete(key)
  }
  const words = keywordEdits.get(key)
  if (!words) return
  const payload: Record<string, unknown> = { id: pluginId, keywords: words }
  if (command) payload.command = command
  const result = await guard(
    () => settings.pluginAction('setKeywords', payload) as Promise<{ plugins?: PluginLike[] }>,
    null,
  )
  if (!result) return
  keywordEdits.delete(key)
  if (result.plugins) {
    plugins = result.plugins
    pluginsDigest = digestOf(plugins)
  }
  toast(t('已保存，搜索立即生效'))
}

async function resetKeywords(pluginId: string, command?: string): Promise<void> {
  const key = editKey(pluginId, command)
  const timer = keywordTimers.get(key)
  if (timer) {
    window.clearTimeout(timer)
    keywordTimers.delete(key)
  }
  keywordEdits.delete(key)
  const payload: Record<string, unknown> = { id: pluginId }
  if (command) payload.command = command
  const result = await guard(
    () => settings.pluginAction('resetKeywords', payload) as Promise<{ plugins?: PluginLike[] }>,
    null,
  )
  if (!result) return
  if (result.plugins) {
    plugins = result.plugins
    pluginsDigest = digestOf(plugins)
  }
  toast(t('已恢复默认'))
  render()
}

// ── 插件设置（清单声明 → 通用表单）──────────────────────────────
function settingEditId(pluginId: string, key: string): string {
  return `${pluginId}:${key}`
}

function parseSettingEditId(id: string): { pluginId: string; key: string } {
  const index = id.indexOf(':')
  if (index <= 0) return { pluginId: '', key: '' }
  return { pluginId: id.slice(0, index), key: id.slice(index + 1) }
}

function settingValueOf(pluginId: string, key: string): string | boolean | undefined {
  const setting = pluginById(pluginId)?.settings.find((item) => item.key === key)
  return setting ? (setting.value ?? setting.default) : undefined
}

function applyPluginsSnapshot(result: { plugins?: PluginLike[] }): void {
  if (!Array.isArray(result.plugins)) return
  plugins = result.plugins
  pluginsDigest = digestOf(plugins)
}

function rerenderPluginDetail(): void {
  const detail = panelEl.querySelector<HTMLElement>('.mdetail')
  if (!detail) return
  const active = document.activeElement as HTMLElement | null
  let restore = ''
  if (active && detail.contains(active)) {
    if (active.dataset.setting) restore = `[data-setting="${active.dataset.setting}"]`
    else if (active.dataset.lselect) restore = `[data-lselect="${active.dataset.lselect}"] .lselect-trigger`
    else if (active.dataset.dtab) restore = `[data-dtab="${active.dataset.dtab}"]`
  }
  detail.innerHTML = renderPluginDetail()
  if (restore) detail.querySelector<HTMLElement>(restore)?.focus()
}

async function savePluginSetting(id: string, value: string | boolean): Promise<void> {
  const { pluginId, key } = parseSettingEditId(id)
  if (!pluginId || !key) return
  if (settingValueOf(pluginId, key) === value) return
  const result = await guard(
    () => settings.pluginAction('setSetting', { id: pluginId, key, value }) as Promise<{ plugins?: PluginLike[] }>,
    null,
  )
  if (!result) return
  applyPluginsSnapshot(result)
  toast(t('已保存'))
  rerenderPluginDetail()
}

async function resetPluginSetting(id: string): Promise<void> {
  const { pluginId, key } = parseSettingEditId(id)
  if (!pluginId || !key) return
  const result = await guard(
    () => settings.pluginAction('resetSetting', { id: pluginId, key }) as Promise<{ plugins?: PluginLike[] }>,
    null,
  )
  if (!result) return
  applyPluginsSnapshot(result)
  toast(t('已恢复默认'))
  rerenderPluginDetail()
}

function commitKeywordInput(input: HTMLInputElement): void {
  const key = input.dataset.chipInput
  if (!key) return
  const { pluginId, command } = parseEditKey(key)
  const plugin = pluginById(pluginId)
  if (!plugin) return
  const additions = input.value
    .split(/[,，\s]+/)
    .map((word) => word.trim())
    .filter(Boolean)
  if (additions.length === 0) return

  const next: string[] = []
  const seen = new Set<string>()
  for (const word of [...keywordsOf(plugin, command), ...additions]) {
    const lower = word.toLowerCase()
    if (seen.has(lower)) continue
    seen.add(lower)
    next.push(word)
  }
  if (next.length > MAX_KEYWORDS) {
    toast(t('最多 {0} 个别名', MAX_KEYWORDS))
    next.length = MAX_KEYWORDS
  }
  keywordEdits.set(key, next)
  input.value = ''
  rerenderChips(pluginId, command, true)
  scheduleKeywordSave(pluginId, command)
}

function removeKeyword(key: string, word: string): void {
  const { pluginId, command } = parseEditKey(key)
  const plugin = pluginById(pluginId)
  if (!plugin) return
  keywordEdits.set(
    key,
    keywordsOf(plugin, command).filter((item) => item !== word),
  )
  rerenderChips(pluginId, command)
  scheduleKeywordSave(pluginId, command)
}

async function toggleCapability(pluginId: string, capability: string): Promise<void> {
  const plugin = pluginById(pluginId)
  if (!plugin) return
  const denied = plugin.deniedCapabilities.includes(capability)
  const verb = denied ? t('恢复') : t('拒绝')
  if (!window.confirm(t('{0}能力「{1}」？插件会立即重载，正在打开的插件页会重开。', verb, capability))) return
  const result = await guard(
    () => settings.pluginAction('setCapability', { id: pluginId, capability, denied: !denied }),
    null,
  )
  if (!result) return
  toast(t('已{0}：{1}', verb, capability))
  await loadPlugins()
  render()
}

async function runPluginAction(action: string, id: string): Promise<void> {
  if (action === 'uninstall' && !window.confirm(t('确定卸载插件「{0}」？其数据目录会保留。', id))) return
  const result = await guard(() => settings.pluginAction(action, { id }), null)
  if (!result) return
  toast(action === 'disable' ? t('已禁用') : action === 'enable' ? t('已启用') : t('已执行'))
  await loadPlugins()
  render()
}

function selectPlugin(id: string): void {
  if (selectedPluginId === id) return
  selectedPluginId = id
  const list = panelEl.querySelector('.mitems')
  if (list) list.innerHTML = renderPluginList()
  const detail = panelEl.querySelector<HTMLElement>('.mdetail')
  if (detail) {
    detail.innerHTML = renderPluginDetail()
    detail.scrollTop = 0
  }
}

function setPluginFilter(filter: PluginFilter): void {
  pluginFilter = filter
  for (const button of panelEl.querySelectorAll<HTMLElement>('[data-filter]')) {
    button.classList.toggle('active', button.dataset.filter === filter)
  }
  const list = panelEl.querySelector('.mitems')
  if (list) list.innerHTML = renderPluginList()
}

async function installPlugin(): Promise<void> {
  const target = (document.getElementById('installPath') as HTMLInputElement | null)?.value?.trim()
  if (!target) return
  const action = target.toLowerCase().endsWith('.zip') ? 'installZip' : 'installDir'
  const result = await guard(() => settings.pluginAction(action, { path: target, overwrite: false }), null)
  if (!result) return
  toast(t('安装完成'))
  installOpen = false
  await loadPlugins()
  render()
}

async function reloadAllPlugins(): Promise<void> {
  const result = await guard(() => settings.pluginAction('reloadAll'), null)
  if (!result) return
  toast(t('已重载全部插件'))
  await loadPlugins()
  render()
}

function isEditing(): boolean {
  const active = document.activeElement
  if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) return true
  return keywordEdits.size > 0 || keywordTimers.size > 0
}

// ── 自绘下拉：开合 / 键盘 / 落值 ────────────────────────────────
const SELECT_PATCH: Record<string, (value: string) => void> = {
  language: (value) => void patch({ language: value }),
  theme: (value) => void patch({ theme: value }),
  density: (value) => void patch({ density: value }),
}

let openSelect: HTMLElement | null = null

function closeSelect(focusTrigger = false): void {
  const root = openSelect
  if (!root) return
  openSelect = null
  root.classList.remove('open')
  root.querySelector('.lselect-menu')?.setAttribute('hidden', '')
  root.querySelector('.lselect-trigger')?.setAttribute('aria-expanded', 'false')
  if (focusTrigger) root.querySelector<HTMLElement>('.lselect-trigger')?.focus()
}

function openSelectMenu(root: HTMLElement): void {
  closeSelect()
  const menu = root.querySelector<HTMLElement>('.lselect-menu')
  if (!menu) return
  openSelect = root
  root.classList.add('open')
  root.querySelector('.lselect-trigger')?.setAttribute('aria-expanded', 'true')
  menu.removeAttribute('hidden')
  const rect = root.getBoundingClientRect()
  const need = menu.offsetHeight + 8
  menu.classList.toggle('up', rect.bottom + need > window.innerHeight && rect.top > need)
  const active =
    menu.querySelector<HTMLElement>('.lselect-option.is-on') ?? menu.querySelector<HTMLElement>('.lselect-option')
  active?.focus()
}

function pickSelectOption(root: HTMLElement, option: HTMLElement): void {
  const label = option.querySelector('span')?.textContent ?? ''
  for (const item of root.querySelectorAll<HTMLElement>('.lselect-option')) {
    const on = item === option
    item.classList.toggle('is-on', on)
    item.setAttribute('aria-selected', String(on))
  }
  const valueEl = root.querySelector('.lselect-value')
  if (valueEl) valueEl.textContent = label
  const id = root.dataset.lselect ?? ''
  const value = option.dataset.value ?? ''
  closeSelect(true)
  applySelectValue(id, value)
}

function applySelectValue(id: string, value: string): void {
  if (id.startsWith('setting:')) {
    void savePluginSetting(id.slice('setting:'.length), value)
    return
  }
  SELECT_PATCH[id]?.(value)
}

function onSelectMenuKey(event: KeyboardEvent, menu: HTMLElement): void {
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    const items = [...menu.querySelectorAll<HTMLElement>('.lselect-option')]
    if (items.length === 0) return
    const index = items.findIndex((item) => item === document.activeElement)
    const delta = event.key === 'ArrowDown' ? 1 : -1
    const next = index < 0 ? (delta > 0 ? 0 : items.length - 1) : (index + delta + items.length) % items.length
    items[next]?.focus()
    return
  }
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    closeSelect(true)
    return
  }
  if (event.key === 'Tab') closeSelect()
}

// ── 面板事件委托 ───────────────────────────────────────────────
function onPanelClick(event: Event): void {
  const node = event.target as HTMLElement

  // 外观：分段控件与主题色板
  const seg = node.closest<HTMLElement>('[data-seg]')
  if (seg?.dataset.seg && seg.dataset.segValue) {
    const value = seg.dataset.segValue
    if (seg.dataset.seg === 'theme') void patch({ theme: value })
    else if (seg.dataset.seg === 'density') void patch({ density: value })
    return
  }
  const accent = node.closest<HTMLElement>('[data-accent]')
  if (accent?.dataset.accent) {
    document.documentElement.style.setProperty('--accent', accent.dataset.accent)
    void patch({ accent: accent.dataset.accent })
    return
  }

  // 审计状态筛选（全部 / 失败）
  const auditFilterBtn = node.closest<HTMLElement>('[data-audit-filter]')
  if (auditFilterBtn?.dataset.auditFilter) {
    auditFilter = auditFilterBtn.dataset.auditFilter as AuditFilter
    for (const btn of panelEl.querySelectorAll<HTMLElement>('[data-audit-filter]')) {
      btn.setAttribute('aria-pressed', String(btn.dataset.auditFilter === auditFilter))
    }
    const list = panelEl.querySelector('#audit-list')
    if (list) list.innerHTML = renderAuditListInner()
    return
  }

  // 自绘下拉的开合与落值
  const lselectTrigger = node.closest<HTMLElement>('.lselect-trigger')
  if (lselectTrigger) {
    const root = lselectTrigger.closest<HTMLElement>('.lselect')
    if (root) {
      if (openSelect === root) closeSelect()
      else openSelectMenu(root)
    }
    return
  }
  const lselectOption = node.closest<HTMLElement>('.lselect-option')
  if (lselectOption) {
    const root = lselectOption.closest<HTMLElement>('.lselect')
    if (root) pickSelectOption(root, lselectOption)
    return
  }

  // 快捷入口：恢复推荐 / 添加面板 / 增删
  if (node.closest('#shortcuts-reset')) {
    shortcutsAddOpen = false
    shortcutQuery = ''
    saveShortcuts([...RECOMMENDED_SHORTCUTS], t('已恢复推荐快捷入口'))
    return
  }
  if (node.closest('#addShortcut')) {
    shortcutsAddOpen = !shortcutsAddOpen
    shortcutQuery = ''
    render()
    if (shortcutsAddOpen) panelEl.querySelector<HTMLInputElement>('#shortcut-add-search')?.focus()
    return
  }
  const addShortcutItem = node.closest<HTMLElement>('[data-shortcut-add]')
  if (addShortcutItem?.dataset.shortcutAdd) {
    addShortcut(addShortcutItem.dataset.shortcutAdd)
    return
  }
  const shortcutRemove = node.closest<HTMLElement>('[data-slot-remove]')
  if (shortcutRemove?.dataset.slotRemove) {
    removeShortcut(shortcutRemove.dataset.slotRemove)
    return
  }

  // 插件详情分页
  const dtab = node.closest<HTMLElement>('[data-dtab]')
  if (dtab?.dataset.dtab) {
    detailTab = dtab.dataset.dtab as DetailTab
    const detail = panelEl.querySelector<HTMLElement>('.mdetail')
    if (detail) {
      detail.innerHTML = renderPluginDetail()
      detail.scrollTop = 0
    }
    return
  }

  // 插件设置
  const settingReset = node.closest<HTMLElement>('[data-setting-reset]')
  if (settingReset?.dataset.settingReset) {
    void resetPluginSetting(settingReset.dataset.settingReset)
    return
  }
  const settingInput = node.closest<HTMLInputElement>('input[data-setting]')
  if (settingInput?.dataset.setting) {
    if (settingInput.type === 'checkbox') void savePluginSetting(settingInput.dataset.setting, settingInput.checked)
    return
  }

  // 插件列表开关（排在选中之前）
  const toggle = node.closest<HTMLElement>('[data-toggle]')
  if (toggle?.dataset.toggle) {
    const plugin = pluginById(toggle.dataset.toggle)
    if (plugin) void runPluginAction(plugin.state === 'disabled' ? 'enable' : 'disable', plugin.id)
    return
  }
  const select = node.closest<HTMLElement>('[data-select]')
  if (select?.dataset.select) {
    selectPlugin(select.dataset.select)
    return
  }
  const filter = node.closest<HTMLElement>('[data-filter]')
  if (filter?.dataset.filter) {
    setPluginFilter(filter.dataset.filter as PluginFilter)
    return
  }
  const chipDel = node.closest<HTMLElement>('[data-chip-del]')
  if (chipDel) {
    const key = chipDel.closest<HTMLElement>('[data-chips]')?.dataset.chips
    const word = chipDel.closest<HTMLElement>('.chip')?.dataset.word
    if (key && word) removeKeyword(key, word)
    return
  }
  const reset = node.closest<HTMLElement>('[data-reset]')
  if (reset?.dataset.reset) {
    const { pluginId, command } = parseEditKey(reset.dataset.reset)
    void resetKeywords(pluginId, command)
    return
  }
  const capability = node.closest<HTMLElement>('[data-cap]')
  if (capability?.dataset.cap && selectedPluginId) {
    void toggleCapability(selectedPluginId, capability.dataset.cap)
    return
  }
  const action = node.closest<HTMLElement>('[data-action]')
  if (action?.dataset.action && action.dataset.id) {
    void runPluginAction(action.dataset.action, action.dataset.id)
    return
  }
  if (node.closest('#installToggle')) {
    installOpen = !installOpen
    render()
    return
  }
  if (node.closest('#install')) {
    void installPlugin()
    return
  }
  if (node.closest('#open-updates-from-plugins')) {
    void openUpdateCenter()
    return
  }
  if (node.closest('#reloadAll')) void reloadAllPlugins()
}

function onPanelKeydown(event: KeyboardEvent): void {
  const target = event.target as HTMLElement

  const slotHandle = target.closest<HTMLElement>('[data-slot-handle]')
  if (slotHandle?.dataset.slotHandle && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
    event.preventDefault()
    const id = slotHandle.dataset.slotHandle
    moveShortcut(id, event.key === 'ArrowUp' ? -1 : 1)
    window.requestAnimationFrame(() => {
      panelEl.querySelector<HTMLElement>(`[data-slot-handle="${id}"]`)?.focus()
    })
    return
  }

  const menu = target.closest<HTMLElement>('.lselect-menu')
  if (menu) {
    onSelectMenuKey(event, menu)
    return
  }
  const lselectTrigger = target.closest<HTMLElement>('.lselect-trigger')
  if (
    lselectTrigger &&
    (event.key === 'ArrowDown' || event.key === 'ArrowUp' || event.key === 'Enter' || event.key === ' ')
  ) {
    event.preventDefault()
    const root = lselectTrigger.closest<HTMLElement>('.lselect')
    if (root) openSelectMenu(root)
    return
  }

  const dtabEl = target.closest<HTMLElement>('[data-dtab]')
  if (dtabEl && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
    event.preventDefault()
    const tabs = [...panelEl.querySelectorAll<HTMLElement>('[data-dtab]')]
    const index = tabs.findIndex((item) => item === dtabEl)
    if (index >= 0) {
      const delta = event.key === 'ArrowRight' ? 1 : -1
      tabs[(index + delta + tabs.length) % tabs.length]?.click()
    }
    return
  }

  const switchEl = target.closest<HTMLElement>('[data-toggle]')
  if (switchEl) {
    if (event.key !== 'Enter' && event.key !== ' ') return
    event.preventDefault()
    const plugin = pluginById(switchEl.dataset.toggle ?? '')
    if (plugin) void runPluginAction(plugin.state === 'disabled' ? 'enable' : 'disable', plugin.id)
    return
  }

  const settingInput = target.closest<HTMLInputElement>('input[data-setting]')
  if (settingInput?.dataset.setting && settingInput.type === 'text' && event.key === 'Enter') {
    event.preventDefault()
    settingInput.blur()
    return
  }

  const input = target.closest<HTMLInputElement>('.chip-input')
  if (!input) return
  if (event.key === 'Enter' || event.key === ',' || event.key === '，') {
    event.preventDefault()
    commitKeywordInput(input)
    return
  }
  if (event.key === 'Backspace' && input.value === '') {
    const key = input.dataset.chipInput
    const chips = key ? chipsContainer(key)?.querySelectorAll<HTMLElement>('.chip') : undefined
    const last = chips?.[chips.length - 1]
    if (key && last?.dataset.word) removeKeyword(key, last.dataset.word)
  }
}

function onPanelInput(event: Event): void {
  const target = event.target as HTMLElement
  if (target.id === 'shortcut-add-search') {
    shortcutQuery = (target as HTMLInputElement).value
    const list = panelEl.querySelector('.shortcut-add-list')
    if (list) list.innerHTML = renderShortcutAddList()
    return
  }
  if (target.id === 'audit-search') {
    auditQuery = (target as HTMLInputElement).value
    const list = panelEl.querySelector('#audit-list')
    if (list) list.innerHTML = renderAuditListInner()
    return
  }
  if (target.id !== 'plugin-search') return
  pluginQuery = (target as HTMLInputElement).value
  const list = panelEl.querySelector('.mitems')
  if (list) list.innerHTML = renderPluginList()
}

function onPanelFocusOut(event: Event): void {
  const target = event.target as HTMLElement
  const settingInput = target.closest<HTMLInputElement>('input[data-setting]')
  if (settingInput?.dataset.setting && settingInput.type === 'text') {
    void savePluginSetting(settingInput.dataset.setting, settingInput.value)
    return
  }
  const input = target.closest<HTMLInputElement>('.chip-input')
  if (input) commitKeywordInput(input)
}

// ── 数据加载与启动 ─────────────────────────────────────────────
async function loadPlugins(): Promise<void> {
  try {
    plugins = (await settings.plugins()) as PluginLike[]
    pluginsDigest = digestOf(plugins)
    if (selectedPluginId && !plugins.some((plugin) => plugin.id === selectedPluginId)) {
      selectedPluginId = null
    }
    if (!selectedPluginId && plugins.length > 0) selectedPluginId = plugins[0]?.id ?? null
  } catch {
    /* 保留上一次列表 */
  }
}

async function loadAudit(): Promise<void> {
  try {
    audit = (await settings.audit(120)) as AuditLike[]
  } catch {
    /* 保留上一次列表 */
  }
}

async function refreshAudit(): Promise<void> {
  await loadAudit()
  if (activeTab === 'diagnostics') render()
}

async function boot(): Promise<void> {
  const params = new URLSearchParams(location.search)
  urlTheme = params.get('theme')
  document.documentElement.dataset.theme = urlTheme === 'light' ? 'light' : 'dark'
  activeTab = params.get('cmd') === 'manage' ? 'plugins' : 'general'

  const info = await guard(() => host.info(), null)
  aboutInfo = {
    version: info?.version ?? '',
    kernelVersion: '',
    platform: info?.platform ?? '',
    node: '—',
    dataRoot: info?.dataRoot ?? '',
    bundlePath: '',
    canSelfUpdate: false,
  }
  const cfg = await guard(() => settings.get(), null)
  config = cfg as ConfigLike | null
  applyAppearance()

  const hostInfo = (await guard(() => settings.info(), null)) as {
    version?: string
    platform?: string
    dataRoot?: string
  } | null
  if (hostInfo) {
    aboutInfo = {
      ...aboutInfo,
      kernelVersion: hostInfo.version ?? '',
      platform: hostInfo.platform || aboutInfo.platform,
      dataRoot: hostInfo.dataRoot || aboutInfo.dataRoot,
    }
  }

  const shell = (await guard(() => settings.pluginAction('shellInfo', {}), null)) as {
    available?: boolean
    version?: string
    bundlePath?: string | null
    canSelfUpdate?: boolean
  } | null
  if (shell?.available) {
    aboutInfo = {
      ...aboutInfo,
      version: shell.version || aboutInfo.version,
      bundlePath: shell.bundlePath ?? '',
      canSelfUpdate: shell.canSelfUpdate === true,
    }
  }

  aboutUpdate = (await guard(() => settings.pluginAction('appUpdateStatus', {}), null)) as AppUpdateHint | null
  updateSummary = (await guard(() => settings.pluginAction('updateSummary', {}), null)) as UpdateSummaryLike | null

  await loadPlugins()
  await loadAudit()
  render()

  window.setInterval(() => {
    if (activeTab !== 'plugins') return
    void (async () => {
      const before = pluginsDigest
      await loadPlugins()
      if (activeTab !== 'plugins' || pluginsDigest === before || isEditing()) return
      render()
    })()
  }, 4000)
}

// ── 全局常驻事件委托 ───────────────────────────────────────────
tabsEl.addEventListener('click', (event) => {
  const btn = (event.target as HTMLElement).closest<HTMLElement>('[data-tab]')
  if (!btn?.dataset.tab) return
  switchTab(btn.dataset.tab as TabId)
})

tabsEl.addEventListener('keydown', (event) => {
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
  const current = (event.target as HTMLElement).closest<HTMLElement>('[data-tab]')
  if (!current) return
  event.preventDefault()
  const buttons = [...tabsEl.querySelectorAll<HTMLElement>('[data-tab]')]
  const index = buttons.indexOf(current)
  if (index < 0) return
  const delta = event.key === 'ArrowDown' ? 1 : -1
  const next = buttons[(index + delta + buttons.length) % buttons.length]
  const id = next?.dataset.tab as TabId | undefined
  if (!id) return
  switchTab(id)
  tabsEl.querySelector<HTMLElement>(`[data-tab="${id}"]`)?.focus()
})

quickNavBtn.addEventListener('click', () => {
  const quick = quickNavBtn.dataset.quick as TabId | undefined
  if (quick) switchTab(quick)
})

panelEl.addEventListener('click', onPanelClick)
panelEl.addEventListener('keydown', onPanelKeydown)
panelEl.addEventListener('input', onPanelInput)
panelEl.addEventListener('focusout', onPanelFocusOut)
panelEl.addEventListener('pointerdown', onSlotPointerDown)

document.addEventListener('click', (event) => {
  if (!openSelect) return
  if (openSelect.contains(event.target as Node)) return
  closeSelect()
})
document.addEventListener('scroll', () => closeSelect(), true)

void boot()
