/** 会话 / 任务标识生成（不依赖额外包）。 */

/** 16 位十六进制会话标识：用于临时图按会话隔离（匹配后端 `[a-z0-9]{6,32}`）。 */
export function createSessionId(): string {
  const bytes = new Uint8Array(8)
  try {
    if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
      crypto.getRandomValues(bytes)
    } else {
      for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256)
    }
  } catch {
    for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256)
  }
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')
}
