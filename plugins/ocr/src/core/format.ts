import { ENGINE_LABELS, LANGUAGE_LABELS, SOURCE_LABELS } from '../locales/zh-CN'
import type { LanguageOption } from './types'

export function formatBytes(bytes?: number | null): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '—'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export function formatElapsed(ms?: number | null): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return '—'
  if (ms < 1000) return `${Math.round(ms)} ms`
  return `${(ms / 1000).toFixed(2)} s`
}

export function formatConfidence(value?: number | null): string {
  if (value == null || !Number.isFinite(value)) return '—'
  const clamped = Math.min(1, Math.max(0, value))
  return `${Math.round(clamped * 100)}%`
}

/** 语言归一标签/组合标签 → 展示名（如 `zh-Hans+en` → `简体中文 / English`）。 */
export function languageLabel(language?: string | null): string {
  if (!language) return ''
  return language
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => LANGUAGE_LABELS[part] ?? part)
    .join(' / ')
}

export function engineLabel(engine?: string | null): string {
  if (!engine) return '—'
  return ENGINE_LABELS[engine] ?? engine
}

export function sourceLabel(source?: string | null): string {
  if (!source) return '—'
  return SOURCE_LABELS[source] ?? source
}

export function isChineseLanguage(language?: string | null): boolean {
  if (!language) return false
  return language.split('+').some((part) => part.trim().toLowerCase().startsWith('zh'))
}

export function hasChineseLanguage(languages: LanguageOption[]): boolean {
  return languages.some((item) => item.canonical.toLowerCase().startsWith('zh'))
}

/** 列表/历史用的单行摘要：压缩空白并按字符（码点）截断。 */
export function excerpt(text: string, max = 120): string {
  const clean = text.replace(/\s+/g, ' ').trim()
  const chars = Array.from(clean)
  if (chars.length <= max) return clean
  return `${chars.slice(0, max).join('')}…`
}

export function formatClock(timestamp: number): string {
  const date = new Date(timestamp)
  if (Number.isNaN(date.getTime())) return '—'
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}
