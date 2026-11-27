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
  const buffer = new Uint32Array(1)
  crypto.getRandomValues(buffer)
  return (buffer[0] ?? 0) % max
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
