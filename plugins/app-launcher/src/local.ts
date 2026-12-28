export interface Item {
  name: string
  path: string
  aliases: string[]
  enabled: boolean
  source: string
  arguments: string[]
  workingDirectory: string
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

export function cleanPath(value: string): string {
  const path = value.trim().replace(/^"(.+)"$/, '$1')
  if (/^[a-z]:[\\/]/i.test(path)) {
    return path.replaceAll('/', '\\').replace(/([^\\:])\\+$/, '$1')
  }
  return path.length > 1 ? path.replace(/\/+$/, '') : path
}

export function key(value: string): string {
  const path = cleanPath(value)
  return /^[a-z]:\\/i.test(path) || path.startsWith('\\\\') ? path.toLowerCase() : path
}

export function draft(path = ''): Item {
  const name = path.split(/[\\/]/).pop()?.replace(/\.(exe|lnk|app)$/i, '') || path
  return { name, path, enabled: true, aliases: [], source: '', arguments: [], workingDirectory: '' }
}

export function upsert(config: Config, item: Item, previous?: Item): Config {
  const id = key(item.path)
  if (config.items.some(other => other.path !== previous?.path && key(other.path) === id)) {
    throw new Error('该路径已经添加')
  }
  if (!previous && config.items.length >= 500) throw new Error('最多支持 500 个启动项')
  const moved = previous && key(previous.path) !== id
  const ignored = config.ignored.filter(path => key(path) !== id)
  if (moved && previous.source) ignored.push(previous.path)
  const next = { ...item, source: moved ? '' : item.source }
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
