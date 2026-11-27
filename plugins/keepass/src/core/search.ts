/**
 * 搜索语法（KeePassXC 风格的字段前缀 + 正则）：
 *   `title: github` / `user: alice` / `url: npm` / `tag: 工作` / `group: 开发` /
 *   `notes: 恢复码` / `field: PIN` / `re: ^git`，引号支持带空格的词；未知前缀按普通词处理。
 * 多个条件之间是 AND；没有字段前缀的词在整个可搜索文本里匹配。
 */

export interface SearchableEntry {
  title: string
  username: string
  url: string
  groupPath: string
  notes: string
  tags: string[]
  custom: Array<{ key: string; value: string; secret: boolean }>
}

export type SearchField = 'title' | 'user' | 'url' | 'tag' | 'group' | 'notes' | 'field'

export interface SearchFilter {
  field: SearchField
  value: string
}

export interface ParsedQuery {
  terms: string[]
  filters: SearchFilter[]
  regex: RegExp | null
}

const FIELDS: Record<string, SearchField> = {
  title: 'title',
  user: 'user',
  username: 'user',
  url: 'url',
  tag: 'tag',
  tags: 'tag',
  group: 'group',
  notes: 'notes',
  field: 'field',
}

/** 按空白切词；双引号内的空白不切，`\"` 转义引号。 */
export function tokenizeQuery(query: string): string[] {
  const out: string[] = []
  let current = ''
  let quoted = false
  for (let index = 0; index < query.length; index += 1) {
    const char = query[index]
    if (char === '\\' && quoted && index + 1 < query.length) {
      current += query[index + 1]
      index += 1
      continue
    }
    if (char === '"') {
      quoted = !quoted
      continue
    }
    if (!quoted && /\s/.test(char)) {
      if (current) out.push(current)
      current = ''
      continue
    }
    current += char
  }
  if (current) out.push(current)
  return out
}

export function parseQuery(query: string): ParsedQuery {
  const terms: string[] = []
  const filters: SearchFilter[] = []
  let regex: RegExp | null = null
  for (const token of tokenizeQuery(query.trim())) {
    const colon = token.indexOf(':')
    const prefix = colon > 0 ? token.slice(0, colon).toLowerCase() : ''
    const value = colon > 0 ? token.slice(colon + 1) : token
    if (colon > 0 && prefix === 're') {
      if (!value) continue
      try {
        regex = new RegExp(value, 'i')
      } catch {
        terms.push(token.toLowerCase())
      }
      continue
    }
    const field = colon > 0 ? FIELDS[prefix] : undefined
    if (field && value) {
      filters.push({ field, value: value.toLowerCase() })
      continue
    }
    if (token) terms.push(token.toLowerCase())
  }
  return { terms, filters, regex }
}

export function isQueryEmpty(parsed: ParsedQuery): boolean {
  return parsed.terms.length === 0 && parsed.filters.length === 0 && !parsed.regex
}

function haystack(entry: SearchableEntry): string[] {
  return [
    entry.title,
    entry.username,
    entry.url,
    entry.groupPath,
    entry.notes,
    entry.tags.join(' '),
    ...entry.custom.filter((field) => !field.secret).map((field) => field.key + ' ' + field.value),
  ]
}

function fieldText(entry: SearchableEntry, field: SearchField): string[] {
  switch (field) {
    case 'title':
      return [entry.title]
    case 'user':
      return [entry.username]
    case 'url':
      return [entry.url]
    case 'tag':
      return entry.tags
    case 'group':
      return [entry.groupPath]
    case 'notes':
      return [entry.notes]
    case 'field':
      return entry.custom.filter((item) => !item.secret).flatMap((item) => [item.key, item.value])
    default:
      return []
  }
}

export function matchesQuery(entry: SearchableEntry, parsed: ParsedQuery): boolean {
  for (const term of parsed.terms) {
    if (!haystack(entry).some((text) => text.toLowerCase().includes(term))) return false
  }
  for (const filter of parsed.filters) {
    if (!fieldText(entry, filter.field).some((text) => text.toLowerCase().includes(filter.value))) return false
  }
  if (parsed.regex && !parsed.regex.test(haystack(entry).join('\n'))) return false
  return true
}

export function searchEntries<T extends SearchableEntry>(entries: T[], query: string): T[] {
  const parsed = parseQuery(query)
  if (isQueryEmpty(parsed)) return []
  return entries.filter((entry) => matchesQuery(entry, parsed))
}
