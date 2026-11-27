import type { EntryView } from './model'

/** 长期未改的阈值：一年。 */
export const STALE_MS = 365 * 24 * 60 * 60 * 1000

export interface DuplicateGroup {
  password: string
  entries: EntryView[]
}

export interface VaultReport {
  total: number
  /** 密码太弱（长度 < 10 / 字符类 < 2 / 重复或顺序片段） */
  weak: EntryView[]
  /** 同一个密码被多个条目共用 */
  duplicates: DuplicateGroup[]
  expired: EntryView[]
  stale: EntryView[]
  /** 有网址却没有 TOTP 的条目（两步验证缺口） */
  noTotp: EntryView[]
}

/** 弱口令：短、字符类单一、或明显的重复 / 顺序片段。 */
export function isWeakPassword(password: string): boolean {
  if (!password) return false
  if (password.length < 10) return true
  const classes = [/[a-z]/, /[A-Z]/, /\d/, /[^A-Za-z0-9]/].filter((pattern) => pattern.test(password)).length
  if (classes < 2) return true
  if (/(.)\1{2,}/.test(password)) return true
  const lower = password.toLowerCase()
  for (let index = 0; index + 3 <= lower.length; index += 1) {
    const slice = lower.slice(index, index + 4)
    const codes = [...slice].map((char) => char.charCodeAt(0))
    if (codes.every((code, at) => at === 0 || code === codes[at - 1] + 1)) return true
  }
  return false
}

export function buildReport(entries: EntryView[], now: number): VaultReport {
  const byPassword = new Map<string, EntryView[]>()
  for (const entry of entries) {
    if (!entry.password) continue
    const bucket = byPassword.get(entry.password)
    if (bucket) bucket.push(entry)
    else byPassword.set(entry.password, [entry])
  }

  const duplicates: DuplicateGroup[] = [...byPassword.entries()]
    .filter(([, list]) => list.length > 1)
    .map(([password, list]) => ({
      password,
      entries: [...list].sort((a, b) => a.title.localeCompare(b.title, 'zh-Hans-CN')),
    }))
    .sort((a, b) => b.entries.length - a.entries.length)

  return {
    total: entries.length,
    weak: entries.filter((entry) => isWeakPassword(entry.password)),
    duplicates,
    expired: entries.filter((entry) => entry.expires && entry.expiryTime > 0 && entry.expiryTime < now),
    stale: entries.filter((entry) => entry.updatedAt > 0 && now - entry.updatedAt > STALE_MS),
    noTotp: entries.filter((entry) => entry.url.length > 0 && !entry.otp),
  }
}
