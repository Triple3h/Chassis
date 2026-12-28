import { exec } from '@launcher/api'
import type {
  GrabResult,
  LanguageOption,
  OcrEngine,
  OcrLine,
  OcrMetadata,
  OcrResult,
  ScreenPermission,
  ScriptFailure,
  StatusResult,
} from './types'

const STATUS_TIMEOUT = 15_000
const RECOGNIZE_TIMEOUT = 60_000
const GRAB_TOKEN_TIMEOUT = 10_000
const CLEAN_TIMEOUT = 10_000

export function isScriptFailure(value: unknown): value is ScriptFailure {
  return Boolean(value && typeof value === 'object' && (value as { ok?: unknown }).ok === false)
}

function asFailure(value: unknown, fallbackCode = 'OCR_FAILED'): ScriptFailure {
  const raw = (value && typeof value === 'object' ? value : {}) as Record<string, unknown>
  const code = typeof raw.code === 'string' && raw.code ? raw.code : fallbackCode
  const message = typeof raw.message === 'string' ? raw.message : ''
  const hint = typeof raw.hint === 'string' && raw.hint ? raw.hint : undefined
  return hint ? { ok: false, code, message, hint } : { ok: false, code, message }
}

function hostFailure(error: unknown): ScriptFailure {
  const raw = (error && typeof error === 'object' ? error : {}) as { code?: unknown }
  if (raw.code === 'CAPABILITY_DENIED') return { ok: false, code: 'CAPABILITY_DENIED', message: '' }
  if (raw.code === 'TIMEOUT') return { ok: false, code: 'TIMEOUT', message: '' }
  return { ok: false, code: 'HOST_ERROR', message: '' }
}

async function call(
  command: 'recognize' | 'grab-clip',
  args: Record<string, unknown>,
  timeoutMs: number,
): Promise<Record<string, unknown> | ScriptFailure> {
  try {
    const result = await exec.run({ command, args, timeoutMs })
    if (!result || typeof result !== 'object' || Array.isArray(result)) return hostFailure(null)
    const record = result as Record<string, unknown>
    if (record.ok === false) return asFailure(record)
    return record
  } catch (error) {
    return hostFailure(error)
  }
}

function asEngine(value: unknown): OcrEngine {
  return value === 'vision' || value === 'winrt' ? value : 'unsupported'
}

function asLanguages(value: unknown): LanguageOption[] {
  if (!Array.isArray(value)) return []
  const out: LanguageOption[] = []
  for (const item of value) {
    if (!item || typeof item !== 'object') continue
    const raw = item as Record<string, unknown>
    if (typeof raw.tag !== 'string' || !raw.tag) continue
    if (out.some((existing) => existing.tag.toLowerCase() === raw.tag!.toString().toLowerCase())) continue
    out.push({
      tag: raw.tag,
      name: typeof raw.name === 'string' && raw.name ? raw.name : raw.tag,
      canonical: typeof raw.canonical === 'string' && raw.canonical ? raw.canonical : raw.tag,
    })
  }
  return out
}

function asScreenPermission(value: unknown): ScreenPermission {
  if (!value || typeof value !== 'object') return { supported: false, granted: null }
  const raw = value as Record<string, unknown>
  const supported = raw.supported === true
  const granted = typeof raw.granted === 'boolean' ? raw.granted : null
  const hint = typeof raw.hint === 'string' && raw.hint ? raw.hint : undefined
  return hint ? { supported, granted, hint } : { supported, granted }
}

function asLines(value: unknown): OcrLine[] {
  if (!Array.isArray(value)) return []
  const out: OcrLine[] = []
  for (const item of value) {
    if (!item || typeof item !== 'object') continue
    const raw = item as Record<string, unknown>
    if (typeof raw.text !== 'string') continue
    const line: OcrLine = { text: raw.text }
    if (typeof raw.confidence === 'number' && Number.isFinite(raw.confidence)) line.confidence = raw.confidence
    if (raw.boundingBox && typeof raw.boundingBox === 'object') {
      const box = raw.boundingBox as Record<string, unknown>
      if ([box.x, box.y, box.width, box.height].every((n) => typeof n === 'number' && Number.isFinite(n))) {
        line.boundingBox = {
          x: box.x as number,
          y: box.y as number,
          width: box.width as number,
          height: box.height as number,
        }
      }
    }
    out.push(line)
  }
  return out
}

/** `recognize { op: "status" }`：即使失败也返回完整状态结构，页面不白屏。 */
export async function fetchStatus(): Promise<StatusResult> {
  const result = await call('recognize', { op: 'status' }, STATUS_TIMEOUT)
  if (isScriptFailure(result)) {
    return {
      ok: false,
      engine: 'unsupported',
      available: false,
      languages: [],
      screenPermission: { supported: false, granted: null },
      error: result,
    }
  }
  const error = result.error && typeof result.error === 'object' ? asFailure(result.error) : undefined
  const status: StatusResult = {
    ok: true,
    engine: asEngine(result.engine),
    available: result.available === true,
    languages: asLanguages(result.languages),
    screenPermission: asScreenPermission(result.screenPermission),
  }
  if (error) status.error = error
  return status
}

async function recognize(args: Record<string, unknown>): Promise<OcrResult | ScriptFailure> {
  const result = await call('recognize', { op: 'recognize', ...args }, RECOGNIZE_TIMEOUT)
  if (isScriptFailure(result)) return result
  if (result.engine !== 'vision' && result.engine !== 'winrt') {
    return { ok: false, code: 'OCR_FAILED', message: '' }
  }
  if (typeof result.text !== 'string') return { ok: false, code: 'OCR_FAILED', message: '' }
  const metadata =
    result.metadata && typeof result.metadata === 'object' && !Array.isArray(result.metadata)
      ? (result.metadata as OcrMetadata)
      : {}
  const ocr: OcrResult = {
    ok: true,
    engine: result.engine,
    text: result.text,
    lines: asLines(result.lines),
    metadata,
  }
  if (typeof result.language === 'string' && result.language) ocr.language = result.language
  return ocr
}

export function recognizeFile(path: string, language: string): Promise<OcrResult | ScriptFailure> {
  const args: Record<string, unknown> = { source: 'file', path }
  if (language) args.language = language
  return recognize(args)
}

export function recognizeClipboard(language: string): Promise<OcrResult | ScriptFailure> {
  const args: Record<string, unknown> = { source: 'clipboard' }
  if (language) args.language = language
  return recognize(args)
}

/** 取当前剪贴板变化计数（截图前基线）。 */
export async function grabToken(): Promise<number | ScriptFailure> {
  const result = await call('grab-clip', { op: 'token' }, GRAB_TOKEN_TIMEOUT)
  if (isScriptFailure(result)) return result
  return typeof result.token === 'number' && Number.isFinite(result.token)
    ? result.token
    : { ok: false, code: 'OCR_FAILED', message: '' }
}

/** 读取剪贴板 / 等待新截图落盘；`since` 为空表示立即读取当前剪贴板。 */
export async function grabClipboard(since: number | null, waitMs: number): Promise<GrabResult | ScriptFailure> {
  const args: Record<string, unknown> = { op: 'grab', waitMs }
  if (since != null) args.since = since
  const result = await call('grab-clip', args, Math.max(10_000, waitMs + 10_000))
  if (isScriptFailure(result)) return result
  if (
    typeof result.path !== 'string' ||
    !result.path ||
    typeof result.token !== 'number' ||
    typeof result.width !== 'number' ||
    typeof result.height !== 'number' ||
    typeof result.bytes !== 'number'
  ) {
    return { ok: false, code: 'OCR_FAILED', message: '' }
  }
  const grab: GrabResult = {
    ok: true,
    token: result.token,
    path: result.path,
    width: result.width,
    height: result.height,
    bytes: result.bytes,
  }
  if (typeof result.preview === 'string' && result.preview) grab.preview = result.preview
  return grab
}

export async function cleanTempFiles(): Promise<{ removed: number } | ScriptFailure> {
  const result = await call('grab-clip', { op: 'clean' }, CLEAN_TIMEOUT)
  if (isScriptFailure(result)) return result
  return { removed: typeof result.removed === 'number' ? result.removed : 0 }
}
