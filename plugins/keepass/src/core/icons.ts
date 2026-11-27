/**
 * 条目图标：KDBX 内置图标（`Consts.Icons` 的数字 id）到 `@launcher/ui` 图标的映射。
 * 只挑启动台图标集里语义接近的 20 个做调色板；没映射到的 id 回落到首字母方块。
 */
export interface EntryIconChoice {
  id: number
  name: string
  label: string
}

export const ENTRY_ICONS: readonly EntryIconChoice[] = [
  { id: 0, name: 'key', label: '钥匙' },
  { id: 1, name: 'globe', label: '网站' },
  { id: 2, name: 'alert', label: '警告' },
  { id: 3, name: 'server', label: '服务器' },
  { id: 4, name: 'folder', label: '文件夹' },
  { id: 7, name: 'file-text', label: '笔记' },
  { id: 9, name: 'shield', label: '身份' },
  { id: 11, name: 'camera', label: '相机' },
  { id: 14, name: 'zap', label: '能源' },
  { id: 18, name: 'app-window', label: '电脑' },
  { id: 19, name: 'bell', label: '邮件' },
  { id: 21, name: 'clipboard', label: '剪贴板' },
  { id: 22, name: 'file', label: '文档' },
  { id: 26, name: 'cpu', label: '磁盘' },
  { id: 29, name: 'terminal', label: '终端' },
  { id: 32, name: 'puzzle', label: '程序' },
  { id: 34, name: 'settings', label: '设置' },
  { id: 39, name: 'timer', label: '时钟' },
  { id: 43, name: 'trash', label: '删除' },
  { id: 46, name: 'info', label: '信息' },
  { id: 58, name: 'key', label: '用户密钥' },
  { id: 60, name: 'pin', label: '家' },
] as const

const BY_ID = new Map<number, string>(ENTRY_ICONS.map((choice) => [choice.id, choice.name]))

export function iconNameById(id: number | undefined): string | null {
  if (id === undefined) return null
  return BY_ID.get(id) ?? null
}
