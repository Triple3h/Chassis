/**
 * Base64 周边开发速查：JWT 解析、HTTP Basic Auth 互转、启动台搜索词智能分流。
 * 全程本地离线计算，不发任何网络请求、不落盘任何凭据。
 */

import { bytesToHex, decodeToBytes, encodeBytes } from './base64'
import { sniffMagicMime } from './sniff'

export interface JwtClaimTime {
  key: 'iat' | 'nbf' | 'exp'
  label: string
  epochSec: number
  formatted: string
  relative: string
}

export interface JwtOk {
  ok: true
  headerRaw: string
  payloadRaw: string
  header: Record<string, unknown>
  payload: Record<string, unknown>
  alg: string
  typ: string
  signatureBytes: number
  signatureHex: string
  status: 'valid' | 'expired' | 'not-yet-valid' | 'no-exp'
  times: JwtClaimTime[]
}

export interface JwtErr {
  ok: false
  error: string
}

export type JwtResult = JwtOk | JwtErr

const utf8Decoder = new TextDecoder('utf-8', { fatal: true })
const utf8Encoder = new TextEncoder()

function formatDateTime(epochSec: number): string {
  const d = new Date(epochSec * 1000)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

function formatRelative(epochSec: number, nowSec: number): string {
  const diff = Math.round(epochSec - nowSec)
  const abs = Math.abs(diff)
  const suffix = diff >= 0 ? '后' : '前'
  if (abs < 60) return `${abs} 秒${suffix}`
  if (abs < 3600) return `${Math.floor(abs / 60)} 分钟${suffix}`
  if (abs < 86400) return `${Math.floor(abs / 3600)} 小时${suffix}`
  return `${Math.floor(abs / 86400)} 天${suffix}`
}

export function parseJwt(input: string, nowMs = Date.now()): JwtResult {
  const trimmed = input.trim().replace(/^Bearer\s+/i, '').trim()
  if (!trimmed) return { ok: false, error: '请粘贴 JWT 令牌（三段式 Header.Payload.Signature）' }

  const parts = trimmed.split('.')
  if (parts.length !== 3) {
    return { ok: false, error: `JWT 必须由 3 段用 '.' 分隔组成（当前检测到 ${parts.length} 段）` }
  }

  const headerDec = decodeToBytes(parts[0]!)
  if (!headerDec.ok) return { ok: false, error: `Header Base64URL 解码失败：${headerDec.error}` }

  const payloadDec = decodeToBytes(parts[1]!)
  if (!payloadDec.ok) return { ok: false, error: `Payload Base64URL 解码失败：${payloadDec.error}` }

  let headerObj: unknown
  let payloadObj: unknown
  try {
    headerObj = JSON.parse(utf8Decoder.decode(headerDec.bytes))
  } catch {
    return { ok: false, error: 'Header 不是合法 JSON 对象' }
  }
  try {
    payloadObj = JSON.parse(utf8Decoder.decode(payloadDec.bytes))
  } catch {
    return { ok: false, error: 'Payload 不是合法 JSON 对象' }
  }

  if (!headerObj || typeof headerObj !== 'object' || Array.isArray(headerObj)) {
    return { ok: false, error: 'Header 必须是 JSON 对象' }
  }
  if (!payloadObj || typeof payloadObj !== 'object' || Array.isArray(payloadObj)) {
    return { ok: false, error: 'Payload 必须是 JSON 对象' }
  }

  const header = headerObj as Record<string, unknown>
  const payload = payloadObj as Record<string, unknown>

  let signatureBytes = 0
  let signatureHex = ''
  if (parts[2]!) {
    const sigDec = decodeToBytes(parts[2]!)
    if (sigDec.ok) {
      signatureBytes = sigDec.bytes.length
      signatureHex = bytesToHex(sigDec.bytes, false)
    }
  }

  const nowSec = Math.floor(nowMs / 1000)
  const times: JwtClaimTime[] = []
  const timeSpecs: Array<{ key: 'iat' | 'nbf' | 'exp'; label: string }> = [
    { key: 'iat', label: '签发时间 (iat)' },
    { key: 'nbf', label: '生效时间 (nbf)' },
    { key: 'exp', label: '过期时间 (exp)' },
  ]

  for (const spec of timeSpecs) {
    const val = payload[spec.key]
    if (typeof val === 'number' && Number.isFinite(val)) {
      times.push({
        key: spec.key,
        label: spec.label,
        epochSec: val,
        formatted: formatDateTime(val),
        relative: formatRelative(val, nowSec),
      })
    }
  }

  let status: JwtOk['status'] = 'no-exp'
  const nbf = typeof payload.nbf === 'number' ? payload.nbf : null
  const exp = typeof payload.exp === 'number' ? payload.exp : null
  if (exp !== null) {
    if (nowSec >= exp) status = 'expired'
    else if (nbf !== null && nowSec < nbf) status = 'not-yet-valid'
    else status = 'valid'
  } else if (nbf !== null && nowSec < nbf) {
    status = 'not-yet-valid'
  }

  return {
    ok: true,
    headerRaw: JSON.stringify(header, null, 2),
    payloadRaw: JSON.stringify(payload, null, 2),
    header,
    payload,
    alg: typeof header.alg === 'string' ? header.alg : '未声明',
    typ: typeof header.typ === 'string' ? header.typ : 'JWT',
    signatureBytes,
    signatureHex,
    status,
    times,
  }
}

export interface BasicAuthResult {
  token: string
  header: string
}

export function encodeBasicAuth(username: string, password: string): BasicAuthResult {
  const token = encodeBytes(utf8Encoder.encode(`${username}:${password}`))
  return {
    token,
    header: `Authorization: Basic ${token}`,
  }
}

export type BasicAuthDecodeResult =
  | { ok: true; username: string; password: string; token: string }
  | { ok: false; error: string }

export function decodeBasicAuth(input: string): BasicAuthDecodeResult {
  const trimmed = input
    .trim()
    .replace(/^Authorization\s*:\s*/i, '')
    .replace(/^Basic\s+/i, '')
    .trim()
  if (!trimmed) return { ok: false, error: '请输入 Basic Auth Header 或 Base64 凭据' }

  const dec = decodeToBytes(trimmed)
  if (!dec.ok) return { ok: false, error: dec.error }

  let decoded: string
  try {
    decoded = utf8Decoder.decode(dec.bytes)
  } catch {
    return { ok: false, error: '解码结果不是合法 UTF-8 文本' }
  }

  const colon = decoded.indexOf(':')
  if (colon < 0) {
    return { ok: false, error: '内容缺少冒号分隔符（应为 username:password）' }
  }
  return {
    ok: true,
    username: decoded.slice(0, colon),
    password: decoded.slice(colon + 1),
    token: dec.cleanBase64,
  }
}

export type SeedRoute =
  | { tab: 'file-to-b64'; filePath: string }
  | { tab: 'b64-to-file'; base64: string }
  | { tab: 'text'; direction: 'encode' | 'decode'; payload: string }
  | { tab: 'inspector'; sub: 'jwt'; payload: string }

/** 判断从启动台搜索框带进来的内容该落到哪个功能页 */
export function classifySeed(raw: string): SeedRoute | null {
  const text = raw.trim()
  if (!text) return null

  // 1. Data URI → 直接进「Base64 → 图片/文件」
  if (/^data:[^,]*;base64,/i.test(text)) {
    return { tab: 'b64-to-file', base64: text }
  }

  // 2. JWT → 进「速查解析」JWT
  if (/^(?:Bearer\s+)?eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*$/i.test(text)) {
    return { tab: 'inspector', sub: 'jwt', payload: text }
  }

  // 3. 显式命令前缀
  const lower = text.toLowerCase()
  for (const prefix of ['b64e ', 'b64 ', 'base64 ']) {
    if (lower.startsWith(prefix)) {
      const payload = text.slice(prefix.length)
      if (payload) return { tab: 'text', direction: 'encode', payload }
    }
  }
  for (const prefix of ['b64d ', 'unbase64 ']) {
    if (lower.startsWith(prefix)) {
      const payload = text.slice(prefix.length).trim()
      if (payload) return { tab: 'text', direction: 'decode', payload }
    }
  }

  // 4. 本地文件路径（macOS / Linux 绝对路径、~ 路径或 Windows 盘符路径）
  const unquoted = text.replace(/^["']|["']$/g, '').trim()
  if (
    /^(?:\/[^\s/]|~\/|[A-Za-z]:\\)/.test(unquoted) &&
    !unquoted.includes('\n') &&
    unquoted.length <= 512
  ) {
    return { tab: 'file-to-b64', filePath: unquoted }
  }

  // 5. 较长的纯 Base64 字符串：如果解出图片/二进制魔数则进文件页，否则进文本解码
  const compact = text.replace(/\s+/g, '')
  if (compact.length >= 16 && /^[A-Za-z0-9+/_-]+={0,2}$/.test(compact)) {
    const dec = decodeToBytes(compact)
    if (dec.ok) {
      const magic = sniffMagicMime(dec.bytes)
      if (magic && magic !== 'text/plain') {
        return { tab: 'b64-to-file', base64: text }
      }
      try {
        utf8Decoder.decode(dec.bytes)
        return { tab: 'text', direction: 'decode', payload: text }
      } catch {
        return { tab: 'b64-to-file', base64: text }
      }
    }
  }

  // 6. 其它普通文本（排除打开命令本身的关键字）
  if (['base64', 'b64', 'base64工具', 'base64 工具箱'].includes(lower)) {
    return null
  }
  return { tab: 'text', direction: 'encode', payload: text }
}
