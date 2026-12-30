import { exec } from '@launcher/api'
import type {
  CleanupReport,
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
      clipboardRead: false,
      screenshotAllowed: false,
      available: false,
      languages: [],
      screenPermission: { supported: false, granted: null },
      error: result,
    }
  }
  const error = result.error && typeof result.error === 'object' ? asFailure(result.error) : undefined
  const status: StatusResult = {
    clipboardRead: result.clipboardRead === true,
    screenshotAllowed: result.screenshotAllowed === true,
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

export function recognizeFile(path: string, language: string, session: string): Promise<OcrResult | ScriptFailure> {
  const args: Record<string, unknown> = { source: 'file', path, session }
  if (language) args.language = language
  return recognize(args)
}

export function recognizeClipboard(language: string, session: string): Promise<OcrResult | ScriptFailure> {
  const args: Record<string, unknown> = { source: 'clipboard', session }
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
export async function grabClipboard(
  since: number | null,
  waitMs: number,
  session: string,
): Promise<GrabResult | ScriptFailure> {
  const args: Record<string, unknown> = { op: 'grab', waitMs, session }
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

async function tempReportOperation(args: Record<string, unknown>): Promise<CleanupReport | ScriptFailure> {
  const result = await call('grab-clip', args, CLEAN_TIMEOUT)
  if (isScriptFailure(result)) return result
  return {
    removed: typeof result.removed === 'number' ? result.removed : 0,
    failed: typeof result.failed === 'number' ? result.failed : 0,
  }
}

/** 只清理当前会话的临时图：不传 keep 时清理本会话全部临时图；传 keep 时保留该图（须为同会话合法临时图）。 */
export function cleanupSessionTemp(session: string, keep?: string): Promise<CleanupReport | ScriptFailure> {
  const args: Record<string, unknown> = { op: 'cleanup', session }
  if (keep) args.keep = keep
  return tempReportOperation(args)
}

/** 启动清理：清当前会话 + 过期/异常残留 + 失联会话，不误删其它活跃会话。 */
export function sweepTempFiles(session: string): Promise<CleanupReport | ScriptFailure> {
  return tempReportOperation({ op: 'sweep', session })
}

/** 手动清理：同 sweep 语义，返回成功/失败数量。 */
export function cleanTempFiles(session: string): Promise<CleanupReport | ScriptFailure> {
  return tempReportOperation({ op: 'clean', session })
}

/** 刷新会话心跳（临时图按会话保留，避免被其它会话的清理误删）。 */
export async function touchTempSession(session: string): Promise<boolean> {
  const result = await call('grab-clip', { op: 'touch', session }, CLEAN_TIMEOUT)
  return !isScriptFailure(result)
}
