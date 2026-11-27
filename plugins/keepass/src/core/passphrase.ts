import { WORDS } from './wordlist'

export interface PassphraseOptions {
  words: number
  separator: string
  capitalize: boolean
  includeNumber: boolean
}

export const DEFAULT_PASSPHRASE_OPTIONS: PassphraseOptions = {
  words: 5,
  separator: '-',
  capitalize: true,
  includeNumber: false,
}

/** 无模偏差的 [0, max) 随机下标（crypto 源）。 */
function randomIndex(max: number): number {
  const limit = Math.floor(0x1_0000_0000 / max) * max
  const buffer = new Uint32Array(1)
  for (;;) {
    crypto.getRandomValues(buffer)
    if (buffer[0] < limit) return buffer[0] % max
  }
}

/** 生成密码短语：词数钳制 3–12，可选首字母大写与随机尾随数字。 */
export function generatePassphrase(options: PassphraseOptions, words: readonly string[] = WORDS): string {
  if (!words.length) return ''
  const count = Math.min(12, Math.max(3, Math.floor(options.words) || 3))
  const picked: string[] = []
  for (let index = 0; index < count; index += 1) {
    const word = words[randomIndex(words.length)] ?? ''
    picked.push(options.capitalize ? word.charAt(0).toUpperCase() + word.slice(1) : word)
  }
  if (options.includeNumber) {
    const at = randomIndex(picked.length)
    picked[at] = picked[at] + String(10 + randomIndex(90))
  }
  return picked.join(options.separator)
}
