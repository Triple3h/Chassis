export interface Item {
  name: string
  path: string
  aliases: string[]
  enabled: boolean
  source: string
  arguments: string[]
  workingDirectory: string
  kind?: 'file' | 'folder'
  customized?: boolean
}

export interface Config {
  enabled: boolean
  items: Item[]
  roots: string[]
  ignored: string[]
}

export interface Detail {
  path: string
  valid: boolean
  directory: boolean
  exe: boolean
  icon?: string
}

export const defaultConfig = (): Config => ({ enabled: true, items: [], roots: [], ignored: [] })

export function normalizeItem(item: Item): Item {
  return {
    ...item,
    aliases: Array.isArray(item.aliases) ? item.aliases : [],
    source: typeof item.source === 'string' ? item.source : '',
    arguments: Array.isArray(item.arguments) ? item.arguments : [],
    workingDirectory: typeof item.workingDirectory === 'string' ? item.workingDirectory : '',
    ...(item.kind === 'file' || item.kind === 'folder' ? { kind: item.kind } : {}),
    ...(item.customized ? { customized: true } : {}),
  }
}

export function normalizeConfig(raw: Config | null | undefined): Config {
  if (!raw) return defaultConfig()
  return {
    enabled: raw.enabled ?? true,
    roots: Array.isArray(raw.roots) ? raw.roots : [],
    ignored: Array.isArray(raw.ignored) ? raw.ignored : [],
    items: Array.isArray(raw.items) ? raw.items.map(normalizeItem) : [],
  }
}

export function cleanPath(value: string): string {
  const path = value.trim().replace(/^"(.+)"$/, '$1').trim()
  if (/^[a-z]:[\\/]/i.test(path)) {
    return path.replaceAll('/', '\\').replace(/([^\\:])\\+$/, '$1')
  }
  if (/^\\\\[^\\]+\\[^\\]+/.test(path)) {
    return path.replaceAll('/', '\\').replace(/\\+$/, '')
  }
  return path.length > 1 ? path.replace(/\/+$/, '') : path
}

export function key(value: string): string {
  const path = cleanPath(value)
  return /^[a-z]:\\/i.test(path) || path.startsWith('\\\\') ? path.toLowerCase() : path
}

export function isWindowsExe(value: string, isWindows: boolean): boolean {
  return isWindows && /\.exe$/i.test(cleanPath(value))
}

export function isDriveRoot(value: string): boolean {
  const path = cleanPath(value)
  return /^(?:[a-z]:[\\/]?|\/|\\\\[^\\]+[\\/][^\\]+[\\/]?)$/i.test(path)
}

export function parseArguments(text: string): string[] {
  return text.split(/\r?\n/).filter(Boolean)
}

export function draft(path = '', kind?: 'file' | 'folder'): Item {
  const cleaned = cleanPath(path)
  const name = cleaned.split(/[\\/]/).pop()?.replace(/\.(exe|lnk|app)$/i, '') || cleaned
  return {
    name,
    path: cleaned,
    enabled: true,
    aliases: [],
    source: '',
    arguments: [],
    workingDirectory: '',
    ...(kind ? { kind } : {}),
  }
}

function sameList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i])
}

function hasManualEdits(next: Item, previous: Item): boolean {
  return next.name !== previous.name ||
    !sameList(next.aliases, previous.aliases) ||
    !sameList(next.arguments, previous.arguments) ||
    next.workingDirectory !== previous.workingDirectory
}

export function upsert(config: Config, item: Item, previous?: Item): Config {
  const cleaned = normalizeItem(item)
  const id = key(cleaned.path)
  if (config.items.some(other => other.path !== previous?.path && key(other.path) === id)) {
    throw new Error('该路径已经添加')
  }
  if (!previous && config.items.length >= 500) throw new Error('最多支持 500 个启动项')
  const moved = previous && key(previous.path) !== id
  const ignored = config.ignored.filter(path => key(path) !== id)
  if (moved && previous.source) ignored.push(previous.path)
  const customized = moved
    ? false
    : Boolean(cleaned.customized || (previous?.source && hasManualEdits(cleaned, normalizeItem(previous))))
  const next: Item = {
    ...cleaned,
    source: moved ? '' : cleaned.source,
    ...(customized ? { customized: true } : {}),
  }
  if (!customized) delete next.customized
  const items = previous
    ? config.items.map(other => other.path === previous.path ? next : other)
    : [next, ...config.items]
  return { ...config, items, ignored }
}

export function removeItems(config: Config, paths: Set<string>): Config {
  const ignored = [...config.ignored]
  for (const item of config.items) {
    if (paths.has(item.path) && item.source) ignored.push(item.path)
  }
  return { ...config, ignored, items: config.items.filter(item => !paths.has(item.path)) }
}

export function previewRemoveRoot(config: Config, root: string): { removed: number; kept: number } {
  let removed = 0
  let kept = 0
  for (const item of config.items) {
    if (item.source !== root) continue
    if (item.customized) kept += 1
    else removed += 1
  }
  return { removed, kept }
}

export function removeRootConfig(config: Config, root: string): Config {
  const roots = config.roots.filter(path => path !== root)
  const items: Item[] = []
  for (const item of config.items) {
    if (item.source !== root) {
      items.push(item)
      continue
    }
    if (item.customized) {
      const detached: Item = { ...item, source: '' }
      delete detached.customized
      items.push(detached)
    }
  }
  return { ...config, roots, items }
}
