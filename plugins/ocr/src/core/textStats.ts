export interface TextStats {
  /** 按 Unicode 码点统计的字符数（不含换行符）。 */
  chars: number
  lines: number
  nonEmptyLines: number
}

export function computeStats(text: string): TextStats {
  if (!text) return { chars: 0, lines: 0, nonEmptyLines: 0 }
  let chars = 0
  let lines = 1
  let nonEmptyLines = 0
  let lineHasContent = false
  for (const ch of text) {
    if (ch === '\n') {
      if (lineHasContent) nonEmptyLines += 1
      lineHasContent = false
      lines += 1
      continue
    }
    if (ch !== '\r') {
      chars += 1
      if (ch.trim()) lineHasContent = true
    }
  }
  if (lineHasContent) nonEmptyLines += 1
  return { chars, lines, nonEmptyLines }
}
