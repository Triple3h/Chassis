import { isWeakPassword } from './report'

export interface PasswordOptions {
  length: number
  uppercase: boolean
  lowercase: boolean
  digits: boolean
  symbols: boolean
  avoidAmbiguous: boolean
}

export const DEFAULT_PASSWORD_OPTIONS: PasswordOptions = {
  length: 20,
  uppercase: true,
  lowercase: true,
  digits: true,
  symbols: true,
  avoidAmbiguous: true,
}

const CHARSETS = {
  uppercase: 'ABCDEFGHIJKLMNOPQRSTUVWXYZ',
  lowercase: 'abcdefghijklmnopqrstuvwxyz',
  digits: '0123456789',
  symbols: '!@#$%^&*()-_=+[]{};:,.?',
} as const

const AMBIGUOUS = 'Il1O0o'

function randomInt(max: number): number {
  if (max <= 0) return 0
  const limit = Math.floor(0x1_0000_0000 / max) * max
  const buffer = new Uint32Array(1)
  for (;;) {
    globalThis.crypto.getRandomValues(buffer)
    const value = buffer[0] ?? 0
    if (value < limit) return value % max
  }
}

function pick(set: string): string {
  return set.charAt(randomInt(set.length))
}

function charsetOf(key: keyof typeof CHARSETS, avoidAmbiguous: boolean): string {
  const raw = CHARSETS[key]
  if (!avoidAmbiguous) return raw
  return [...raw].filter((char) => !AMBIGUOUS.includes(char)).join('')
}

export function generatePassword(options: PasswordOptions): string {
  const sets: string[] = []
  for (const key of ['uppercase', 'lowercase', 'digits', 'symbols'] as const) {
    if (!options[key]) continue
    const set = charsetOf(key, options.avoidAmbiguous)
    if (set) sets.push(set)
  }
  if (sets.length === 0) return ''

  const length = Math.min(64, Math.max(4, Math.floor(Number(options.length)) || DEFAULT_PASSWORD_OPTIONS.length))
  const all = sets.join('')
  const chars: string[] = []
  for (const set of sets) {
    if (chars.length >= length) break
    chars.push(pick(set))
  }
  while (chars.length < length) chars.push(pick(all))

  for (let index = chars.length - 1; index > 0; index -= 1) {
    const swap = randomInt(index + 1)
    const current = chars[index] ?? ''
    chars[index] = chars[swap] ?? ''
    chars[swap] = current
  }
  return chars.join('')
}

export interface PasswordStrength {
  score: 0 | 1 | 2 | 3 | 4
  label: string
  entropyBits: number
  tone: 'muted' | 'danger' | 'warn' | 'success'
}

/** 结合字符池熵值与弱口令规则评估密码强度。 */
export function evaluatePasswordStrength(password: string): PasswordStrength {
  if (!password) {
    return { score: 0, label: '未设置', entropyBits: 0, tone: 'muted' }
  }
  let pool = 0
  if (/[a-z]/.test(password)) pool += 26
  if (/[A-Z]/.test(password)) pool += 26
  if (/[0-9]/.test(password)) pool += 10
  if (/[\x20-\x2f\x3a-\x40\x5b-\x60\x7b-\x7e]/.test(password)) pool += 32
  if (/[^\x20-\x7e]/.test(password)) pool += 64
  if (pool === 0) pool = 1
  const entropyBits = Math.round(password.length * Math.log2(pool))

  if (isWeakPassword(password) || entropyBits < 36) {
    return { score: 1, label: '弱', entropyBits, tone: 'danger' }
  }
  if (entropyBits < 56) {
    return { score: 2, label: '一般', entropyBits, tone: 'warn' }
  }
  if (entropyBits < 80) {
    return { score: 3, label: '较强', entropyBits, tone: 'success' }
  }
  return { score: 4, label: '强', entropyBits, tone: 'success' }
}

export interface PasswordToken {
  text: string
  kind: 'letter' | 'digit' | 'symbol'
}

/** 按字符类别分段，合并相邻同类字符以便预览着色渲染。 */
export function tokenizePassword(password: string): PasswordToken[] {
  if (!password) return []
  const tokens: PasswordToken[] = []
  for (const ch of password) {
    const kind: PasswordToken['kind'] = /[A-Za-z]/.test(ch) ? 'letter' : /[0-9]/.test(ch) ? 'digit' : 'symbol'
    const prev = tokens[tokens.length - 1]
    if (prev && prev.kind === kind) prev.text += ch
    else tokens.push({ text: ch, kind })
  }
  return tokens
}
