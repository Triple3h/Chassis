/**
 * CSV 解析 / 序列化（RFC 4180 子集）：支持引号包裹、引号转义（""）、CRLF 与 BOM。
 * 导入按表头自动识别列；导出字段与 KeePassXC 的通用列一致。
 */
import type { EntryView } from './model'

export const CSV_COLUMNS = ['Group', 'Title', 'Username', 'Password', 'URL', 'Notes', 'TOTP', 'Tags'] as const
export type CsvColumn = (typeof CSV_COLUMNS)[number]

/** 表格化 CSV（首行 = 表头）；空行丢弃。 */
export function parseCsv(text: string): string[][] {
  const source = text.replace(/^\uFEFF/, '')
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  let touched = false

  const pushCell = (): void => {
    row.push(cell)
    cell = ''
    touched = true
  }
  const pushRow = (): void => {
    if (touched) rows.push(row)
    row = []
    touched = false
  }

  for (let index = 0; index < source.length; index += 1) {
    const char = source[index]
    if (quoted) {
      if (char === '"') {
        if (source[index + 1] === '"') {
          cell += '"'
          index += 1
        } else {
          quoted = false
        }
      } else {
        cell += char
      }
      continue
    }
    if (char === '"') {
      quoted = true
      touched = true
      continue
    }
    if (char === ',') {
      pushCell()
      continue
    }
    if (char === '\n' || char === '\r') {
      if (char === '\r' && source[index + 1] === '\n') index += 1
      pushCell()
      pushRow()
      continue
    }
    cell += char
    touched = true
  }
  if (touched || cell) {
    pushCell()
    pushRow()
  }
  return rows.filter((line) => line.some((value) => value !== ''))
}

function escapeCell(value: string): string {
  if (!/[",\r\n]/.test(value)) return value
  return '"' + value.replace(/"/g, '""') + '"'
}

export function toCsv(rows: string[][]): string {
  return rows.map((row) => row.map(escapeCell).join(',')).join('\r\n') + '\r\n'
}

export function entriesToCsvRows(entries: EntryView[]): string[][] {
  const rows: string[][] = [[...CSV_COLUMNS]]
  for (const entry of entries) {
    rows.push([
      entry.groupPath,
      entry.title,
      entry.username,
      entry.password,
      entry.url,
      entry.notes,
      entry.otp,
      entry.tags.join('; '),
    ])
  }
  return rows
}

export function entriesToCsv(entries: EntryView[]): string {
  return toCsv(entriesToCsvRows(entries))
}

export type ColumnMap = Partial<Record<CsvColumn, number>>

/** 按表头名字识别列（大小写与空格不敏感；`UserName` / `Login` 也算用户名）。 */
export function detectColumns(header: string[]): ColumnMap {
  const map: ColumnMap = {}
  const aliases: Record<CsvColumn, string[]> = {
    Group: ['group', 'groups', 'folder', '分组'],
    Title: ['title', 'name', '标题'],
    Username: ['username', 'user', 'login', 'email', '用户名', '账号'],
    Password: ['password', 'pass', '密码'],
    URL: ['url', 'website', 'link', '网址'],
    Notes: ['notes', 'note', 'comments', '备注'],
    TOTP: ['totp', 'otp', 'otpauth', '验证码'],
    Tags: ['tags', 'tag', '标签'],
  }
  header.forEach((raw, index) => {
    const key = raw.trim().toLowerCase().replace(/[\s_-]/g, '')
    for (const [column, names] of Object.entries(aliases) as Array<[CsvColumn, string[]]>) {
      if (map[column] !== undefined) continue
      if (names.some((name) => key === name.replace(/[\s_-]/g, ''))) map[column] = index
    }
  })
  return map
}

export interface CsvDraft {
  groupPath: string
  title: string
  username: string
  password: string
  url: string
  notes: string
  otp: string
  tags: string[]
}

/** 把数据行按列映射转成草稿（未知列忽略；全空行丢弃）。 */
export function csvRowsToDrafts(rows: string[][], map: ColumnMap): CsvDraft[] {
  const out: CsvDraft[] = []
  for (const row of rows) {
    const pick = (column: CsvColumn): string => {
      const index = map[column]
      return index === undefined ? '' : (row[index] ?? '').trim()
    }
    const title = pick('Title')
    const username = pick('Username')
    const password = pick('Password')
    const url = pick('URL')
    const notes = pick('Notes')
    if (!title && !username && !password && !url && !notes) continue
    out.push({
      groupPath: pick('Group'),
      title: title || '未命名条目',
      username,
      password,
      url,
      notes,
      otp: pick('TOTP'),
      tags: pick('Tags')
        .split(/[;,]/)
        .map((tag) => tag.trim())
        .filter(Boolean),
    })
  }
  return out
}
