import type { KdbxEntryField } from 'kdbxweb'

export type TotpAlgorithm = 'SHA-1' | 'SHA-256' | 'SHA-512'

export interface TotpParams {
  secret: Uint8Array
  digits: number
  period: number
  algorithm: TotpAlgorithm
}

function textOf(value: KdbxEntryField): string {
  return typeof value === 'string' ? value : value.getText()
}

/**
 * KeePassXC 把 TOTP 存在条目字段 otp 里（otpauth:// 链接）；也兼容直接写 Base32 的旧习惯。
 * 找不到 otp 字段时，退回扫描任意字段里的 otpauth:// 值。
 */
export function otpStringFromFields(fields: Map<string, KdbxEntryField>): string {
  let named = ''
  let fallback = ''
  for (const [key, value] of fields.entries()) {
    const text = textOf(value).trim()
    if (!text) continue
    if (key.toLowerCase() === 'otp') named = text
    else if (!fallback && text.toLowerCase().startsWith('otpauth://')) fallback = text
  }
  return named || fallback
}

const BASE32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'

export function decodeBase32(input: string): Uint8Array | null {
  const clean = input.replace(/[\s-]/g, '').replace(/=+$/, '').toUpperCase()
  if (!clean) return null
  let buffer = 0
  let bits = 0
  const out: number[] = []
  for (const char of clean) {
    const index = BASE32.indexOf(char)
    if (index < 0) return null
    buffer = (buffer << 5) | index
    bits += 5
    if (bits >= 8) {
      bits -= 8
      out.push((buffer >>> bits) & 0xff)
      buffer &= (1 << bits) - 1
    }
  }
  return out.length > 0 ? Uint8Array.from(out) : null
}

function normalizeAlgorithm(value: string | null): TotpAlgorithm {
  const text = (value ?? '').toUpperCase().replace(/-/g, '')
  if (text === 'SHA256') return 'SHA-256'
  if (text === 'SHA512') return 'SHA-512'
  return 'SHA-1'
}

export function parseOtp(value: string): TotpParams | null {
  const text = value.trim()
  if (!text) return null

  if (text.toLowerCase().startsWith('otpauth://')) {
    let url: URL
    try {
      url = new URL(text)
    } catch {
      return null
    }
    if (url.host.toLowerCase() !== 'totp') return null
    const secret = decodeBase32(url.searchParams.get('secret') ?? '')
    if (!secret) return null
    const digits = Number(url.searchParams.get('digits') ?? '6')
    const period = Number(url.searchParams.get('period') ?? '30')
    return {
      secret,
      digits: digits === 8 ? 8 : 6,
      period: Number.isFinite(period) && period > 0 ? Math.min(Math.floor(period), 300) : 30,
      algorithm: normalizeAlgorithm(url.searchParams.get('algorithm')),
    }
  }

  const secret = decodeBase32(text)
  return secret ? { secret, digits: 6, period: 30, algorithm: 'SHA-1' } : null
}

export async function totpCode(params: TotpParams, atMs: number): Promise<string> {
  const counter = Math.floor(atMs / 1000 / params.period)
  const key = await crypto.subtle.importKey(
    'raw',
    new Uint8Array(params.secret),
    { name: 'HMAC', hash: params.algorithm },
    false,
    ['sign'],
  )
  const message = new Uint8Array(8)
  new DataView(message.buffer).setBigUint64(0, BigInt(counter))
  const mac = new Uint8Array(await crypto.subtle.sign('HMAC', key, message))
  const offset = (mac[mac.length - 1] ?? 0) & 0x0f
  const binary =
    (((mac[offset] ?? 0) & 0x7f) << 24) |
    ((mac[offset + 1] ?? 0) << 16) |
    ((mac[offset + 2] ?? 0) << 8) |
    (mac[offset + 3] ?? 0)
  return String(binary % 10 ** params.digits).padStart(params.digits, '0')
}

export function totpSecondsLeft(params: TotpParams, atMs: number): number {
  return params.period - (Math.floor(atMs / 1000) % params.period)
}
