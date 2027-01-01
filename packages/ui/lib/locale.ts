import { ref } from 'vue'

export type Language = 'zh-CN' | 'en-US'
export const language = ref<Language>('zh-CN')

export function setLanguage(value: unknown): void {
  language.value = value === 'en-US' ? 'en-US' : 'zh-CN'
  document.documentElement.lang = language.value
}

export function t(zh: string, en: string): string {
  return language.value === 'en-US' ? en : zh
}

const entryNames = new Map([
  ['app-launcher', 'Local Apps'],
  ['base64-tools', 'Base64 Tools'],
  ['calc-pad', 'Calculator'],
  ['clipboard-history', 'Clipboard History'],
  ['file-search', 'File Search'],
  ['host-manager', 'Hosts Manager'],
  ['internal-settings', 'Settings'],
  ['internal-store', 'Updates'],
  ['json-tools', 'JSON Tools'],
  ['keepass', 'Password Vault'],
  ['markdown-notes', 'Markdown Notes'],
  ['ocr', 'OCR'],
  ['process-manager', 'Processes & Ports'],
  ['screen-recorder', 'Screen Recorder'],
  ['snips', 'Snippets'],
  ['text-diff', 'Text Diff'],
  ['todo', 'To-do'],
  ['totp', 'Authenticator'],
  ['translate', 'Translate'],
  ['web-open', 'Open URL'],
])

export function pluginName(id: string, original: string): string {
  return t(original, entryNames.get(id) ?? original)
}
