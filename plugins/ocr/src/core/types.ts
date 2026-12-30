/** OCR 统一契约（与 Rust `build_response` / `BackendStatus` 对应）。 */

export type OcrEngine = 'vision' | 'winrt' | 'unsupported'
export type SourceKind = 'file' | 'clipboard' | 'screenshot'

export interface OcrBoundingBox {
  x: number
  y: number
  width: number
  height: number
}

export interface OcrLine {
  text: string
  confidence?: number
  boundingBox?: OcrBoundingBox
}

export interface OcrImageMeta {
  width: number
  height: number
  bytes: number
  source: 'file' | 'clipboard'
}

export interface OcrMetadata {
  rawText?: string
  elapsedMs?: number
  confidence?: number | null
  truncated?: boolean
  preview?: string
  tempPath?: string
  image?: OcrImageMeta
  fallback?: boolean
  recognitionLanguages?: string[]
  engineLanguage?: string
  ocrWidth?: number
  ocrHeight?: number
  [key: string]: unknown
}

export interface OcrResult {
  ok: true
  engine: 'vision' | 'winrt'
  language?: string
  text: string
  lines: OcrLine[]
  metadata?: OcrMetadata
}

export interface LanguageOption {
  tag: string
  name: string
  canonical: string
}

export interface ScreenPermission {
  supported: boolean
  granted: boolean | null
  hint?: string
}

export interface ScriptFailure {
  ok: false
  code: string
  message: string
  hint?: string
}

export interface StatusResult {
  clipboardRead: boolean
  screenshotAllowed: boolean
  ok: boolean
  engine: OcrEngine
  available: boolean
  languages: LanguageOption[]
  screenPermission: ScreenPermission
  error?: ScriptFailure
}

export interface GrabResult {
  ok: true
  token: number
  path: string
  width: number
  height: number
  bytes: number
  preview?: string
}

export type ExecOutcome = ScriptFailure | Record<string, unknown>

export interface Prefs {
  autoClipboard: boolean
  language: string
  saveHistory: boolean
}

export interface HistoryEntry {
  id: string
  createdAt: number
  text: string
  language?: string
  engine: 'vision' | 'winrt'
  source: SourceKind
  elapsedMs?: number
}

export interface CurrentResult {
  text: string
  originalText: string
  engine: 'vision' | 'winrt'
  language?: string
  lines: OcrLine[]
  metadata: OcrMetadata
  sourceKind: SourceKind
  /** 可重新识别的来源路径；历史记录不带原图，故为空串。 */
  sourcePath: string
  preview: string
  fromHistory: boolean
  recognizedAt: number
}

export type BusyKind = '' | 'status' | 'screenshot' | 'pick' | 'clipboard' | 'recognize'

export type RetryTarget =
  | { kind: 'status' }
  | { kind: 'screenshot' }
  | { kind: 'pick' }
  | { kind: 'clipboard' }
  /** 仅用于用户主动选择的原文件：禁止指向会随识别失败/清理而删除的会话临时图。 */
  | { kind: 'file'; path: string }

export interface CleanupReport {
  removed: number
  failed: number
}
