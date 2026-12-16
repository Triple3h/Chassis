import { storage } from '@launcher/api'
import { DEFAULT_PASSPHRASE_OPTIONS, type PassphraseOptions } from './passphrase'
import { DEFAULT_PASSWORD_OPTIONS, type PasswordOptions } from './password'

export interface Prefs {
  /** 0 = 关闭；否则为闲置多少秒后锁定 */
  autoLockSeconds: number
  /** 0 = 关闭；否则为复制口令后多少秒清空剪贴板 */
  clipboardClearSeconds: number
}

export const DEFAULT_PREFS: Prefs = {
  autoLockSeconds: 120,
  clipboardClearSeconds: 30,
}

const PREFS_KEY = 'prefs'
const GENERATOR_PREFS_KEY = 'generatorPrefs'
const VAULT_PATH_KEY = 'vaultPath'
const KEY_FILE_PATH_KEY = 'keyFilePath'

export interface GeneratorPrefs {
  mode: 'password' | 'passphrase'
  password: PasswordOptions
  passphrase: PassphraseOptions
}

export const DEFAULT_GENERATOR_PREFS: GeneratorPrefs = {
  mode: 'password',
  password: { ...DEFAULT_PASSWORD_OPTIONS },
  passphrase: { ...DEFAULT_PASSPHRASE_OPTIONS },
}

export async function loadGeneratorPrefs(): Promise<GeneratorPrefs> {
  const stored = await storage.get<Partial<GeneratorPrefs>>(GENERATOR_PREFS_KEY)
  return {
    mode: stored?.mode === 'passphrase' ? 'passphrase' : 'password',
    password: { ...DEFAULT_PASSWORD_OPTIONS, ...(stored?.password ?? {}) },
    passphrase: { ...DEFAULT_PASSPHRASE_OPTIONS, ...(stored?.passphrase ?? {}) },
  }
}

export async function saveGeneratorPrefs(next: GeneratorPrefs): Promise<GeneratorPrefs> {
  const merged: GeneratorPrefs = {
    mode: next.mode === 'passphrase' ? 'passphrase' : 'password',
    password: { ...DEFAULT_PASSWORD_OPTIONS, ...next.password },
    passphrase: { ...DEFAULT_PASSPHRASE_OPTIONS, ...next.passphrase },
  }
  await storage.set(GENERATOR_PREFS_KEY, merged)
  return merged
}

export async function loadPrefs(): Promise<Prefs> {
  const stored = await storage.get<Partial<Prefs>>(PREFS_KEY)
  return { ...DEFAULT_PREFS, ...(stored ?? {}) }
}

export async function savePrefs(patch: Partial<Prefs>): Promise<Prefs> {
  const next: Prefs = { ...(await loadPrefs()), ...patch }
  await storage.set(PREFS_KEY, next)
  return next
}

export async function loadVaultPath(): Promise<string> {
  return (await storage.get<string>(VAULT_PATH_KEY)) ?? ''
}

export async function saveVaultPath(path: string): Promise<void> {
  await storage.set(VAULT_PATH_KEY, path)
}

/** 密钥文件路径（不是密钥本身；记住路径只为了少点一次选择）。 */
export async function loadKeyFilePath(): Promise<string> {
  return (await storage.get<string>(KEY_FILE_PATH_KEY)) ?? ''
}

export async function saveKeyFilePath(path: string): Promise<void> {
  await storage.set(KEY_FILE_PATH_KEY, path)
}
