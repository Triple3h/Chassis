import type { HistoryEntry, Prefs, SourceKind } from './types'

export const PREFS_KEY = 'ocr:prefs'
export const HISTORY_KEY = 'ocr:history'

export const DEFAULT_PREFS: Prefs = { language: '', saveHistory: false, autoClipboard: true }

export const HISTORY_LIMIT = 100
export const HISTORY_MAX_TOTAL_CHARS = 300_000
export const HISTORY_MAX_ENTRY_CHARS = 20_000

function clipChars(text: string, max: number): string {
  if (text.length <= max) return text
  const chars = Array.from(text)
  return chars.length <= max ? text : chars.slice(0, max).join('')
}

export function parsePrefs(raw: unknown): Prefs {
  if (!raw || typeof raw !== 'object') return { ...DEFAULT_PREFS }
  const value = raw as Record<string, unknown>
  return {
    language: typeof value.language === 'string' ? value.language : '',
    saveHistory: value.saveHistory === true,
    autoClipboard: value.autoClipboard !== false,
  }
}

/** 历史记录：按新→旧裁剪，单条限 2 万字、总量限 30 万字、最多 100 条。 */
export function trimHistory(entries: HistoryEntry[]): HistoryEntry[] {
  const out: HistoryEntry[] = []
  let totalChars = 0
  for (const entry of entries) {
    if (out.length >= HISTORY_LIMIT) break
    const text = clipChars(entry.text, HISTORY_MAX_ENTRY_CHARS)
    if (!text.trim()) continue
    if (totalChars + text.length > HISTORY_MAX_TOTAL_CHARS) break
    totalChars += text.length
    out.push({ ...entry, text })
  }
  return out
}

/** 容错读取宿主 storage 里的历史（结构不合法就丢弃，不让坏数据卡住页面）。 */
export function parseHistory(raw: unknown): HistoryEntry[] {
  if (!Array.isArray(raw)) return []
  const entries: HistoryEntry[] = []
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue
    const value = item as Record<string, unknown>
    const engine = value.engine === 'vision' || value.engine === 'winrt' ? value.engine : null
    const source: SourceKind | null =
      value.source === 'file' || value.source === 'clipboard' || value.source === 'screenshot'
        ? value.source
        : value.source === 'history'
          ? 'file'
          : null
    if (!engine || !source) continue
    if (typeof value.id !== 'string' || typeof value.text !== 'string' || !value.text.trim()) continue
    const createdAt = typeof value.createdAt === 'number' && Number.isFinite(value.createdAt) ? value.createdAt : Date.now()
    const entry: HistoryEntry = { id: value.id, createdAt, text: value.text, engine, source }
    if (typeof value.language === 'string' && value.language) entry.language = value.language
    if (typeof value.elapsedMs === 'number' && Number.isFinite(value.elapsedMs)) entry.elapsedMs = value.elapsedMs
    entries.push(entry)
  }
  return trimHistory(entries)
}

export interface HistoryInput {
  text: string
  language?: string
  engine: 'vision' | 'winrt'
  source: SourceKind
  elapsedMs?: number
  now?: number
}

export function makeHistoryEntry(input: HistoryInput): HistoryEntry {
  const now = input.now ?? Date.now()
  const id = `ocr-${now.toString(36)}-${Math.random().toString(36).slice(2, 8)}`
  const entry: HistoryEntry = {
    id,
    createdAt: now,
    text: clipChars(input.text, HISTORY_MAX_ENTRY_CHARS),
    engine: input.engine,
    source: input.source,
  }
  if (input.language) entry.language = input.language
  if (typeof input.elapsedMs === 'number' && Number.isFinite(input.elapsedMs)) entry.elapsedMs = input.elapsedMs
  return entry
}
