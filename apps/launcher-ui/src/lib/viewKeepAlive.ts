export const KEEP_ALIVE_RESUME_MS = 120_000

export function viewKey(pluginId: string, command: string): string {
  return `${pluginId}:${command}`
}

export function shouldResumePluginView(input: {
  view: { keepAlive?: boolean } | null
  hiddenAtMs: number
  nowMs: number
  windowMs?: number
}): boolean {
  if (!input.view?.keepAlive) return false
  if (input.hiddenAtMs <= 0 || input.nowMs < input.hiddenAtMs) return false
  const limit = input.windowMs ?? KEEP_ALIVE_RESUME_MS
  return input.nowMs - input.hiddenAtMs < limit
}
