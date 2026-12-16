import { storage } from '@launcher/api'
import { GROUP_COLOR_COUNT, type GroupColorMap } from './groupColor'
import { DEFAULT_PASSPHRASE_OPTIONS, type PassphraseOptions } from './passphrase'
import { DEFAULT_PASSWORD_OPTIONS, type PasswordOptions } from './password'
import { emptyVaultUsage, type UsageRecord, type VaultUsage } from './usage'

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
const USAGE_KEY = 'vaultUsage'
const GROUP_COLORS_KEY = 'groupColors'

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

let usageWriteQueue: Promise<void> = Promise.resolve()
let colorsWriteQueue: Promise<void> = Promise.resolve()

function sanitizeUsage(raw: unknown): VaultUsage {
  if (!raw || typeof raw !== 'object') return emptyVaultUsage()
  const rawEntries = (raw as { entries?: unknown }).entries
  if (!rawEntries || typeof rawEntries !== 'object') return emptyVaultUsage()
  const entries: Record<string, UsageRecord> = {}
  for (const [uuid, value] of Object.entries(rawEntries)) {
    if (!value || typeof value !== 'object') continue
    const rec = value as { count?: unknown; lastUsedAt?: unknown }
    const count = typeof rec.count === 'number' && Number.isFinite(rec.count) && rec.count > 0 ? Math.floor(rec.count) : 0
    const lastUsedAt =
      typeof rec.lastUsedAt === 'number' && Number.isFinite(rec.lastUsedAt) && rec.lastUsedAt > 0
        ? Math.floor(rec.lastUsedAt)
        : 0
    if (count > 0 || lastUsedAt > 0) entries[uuid] = { count, lastUsedAt }
  }
  return { entries }
}

function sanitizeColors(raw: unknown): GroupColorMap {
  if (!raw || typeof raw !== 'object') return {}
  const out: GroupColorMap = {}
  for (const [uuid, value] of Object.entries(raw)) {
    if (typeof value === 'number' && Number.isInteger(value) && value >= 0 && value < GROUP_COLOR_COUNT) {
      out[uuid] = value
    }
  }
  return out
}

export async function loadVaultUsage(rootUuid: string): Promise<VaultUsage> {
  if (!rootUuid) return emptyVaultUsage()
  try {
    const all = await storage.get<Record<string, unknown>>(USAGE_KEY)
    return sanitizeUsage(all?.[rootUuid])
  } catch {
    return emptyVaultUsage()
  }
}

export function saveVaultUsage(rootUuid: string, usage: VaultUsage): Promise<void> {
  if (!rootUuid) return Promise.resolve()
  const next = sanitizeUsage(usage)
  usageWriteQueue = usageWriteQueue
    .then(async () => {
      const all = (await storage.get<Record<string, unknown>>(USAGE_KEY)) ?? {}
      await storage.set(USAGE_KEY, { ...all, [rootUuid]: next })
    })
    .catch(() => undefined)
  return usageWriteQueue
}

export async function loadGroupColors(rootUuid: string): Promise<GroupColorMap> {
  if (!rootUuid) return {}
  try {
    const all = await storage.get<Record<string, unknown>>(GROUP_COLORS_KEY)
    return sanitizeColors(all?.[rootUuid])
  } catch {
    return {}
  }
}

export function saveGroupColors(rootUuid: string, colors: GroupColorMap): Promise<void> {
  if (!rootUuid) return Promise.resolve()
  const next = sanitizeColors(colors)
  colorsWriteQueue = colorsWriteQueue
    .then(async () => {
      const all = (await storage.get<Record<string, unknown>>(GROUP_COLORS_KEY)) ?? {}
      await storage.set(GROUP_COLORS_KEY, { ...all, [rootUuid]: next })
    })
    .catch(() => undefined)
  return colorsWriteQueue
}
