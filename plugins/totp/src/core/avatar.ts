import type { TileTone } from '@launcher/ui/icons'
import type { Account } from './types'

const TONES: readonly TileTone[] = [
  'blue',
  'teal',
  'indigo',
  'emerald',
  'violet',
  'sky',
  'amber',
  'rose',
  'cyan',
  'purple',
  'orange',
  'green',
]

/** 服务名稳定映射到 Chassis 精密陶瓷磁贴色系（明暗双主题由 theme.css 统一承接） */
export function accountTone(account: Pick<Account, 'issuer' | 'name'>): TileTone {
  const text = (account.issuer || account.name || '').trim().toLowerCase()
  if (!text) return 'slate'
  let hash = 2166136261
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i)
    hash = Math.imul(hash, 16777619)
  }
  return TONES[Math.abs(hash) % TONES.length]
}

/** 头像文字：中文/单字取首字，英文多词取首字母缩写（如 Google Cloud → GC），单词取首字母 */
export function accountInitial(account: Pick<Account, 'issuer' | 'name'>): string {
  const raw = (account.issuer || account.name || '?').trim()
  if (!raw) return '?'
  const first = raw[0] ?? '?'
  if (/[^\x00-\x7F]/.test(first)) return first
  const parts = raw.split(/[\s._-]+/).filter(Boolean)
  if (parts.length >= 2 && /^[a-zA-Z0-9]/.test(parts[1])) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase()
  }
  return first.toUpperCase()
}
