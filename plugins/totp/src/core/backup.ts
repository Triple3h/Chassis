import { isMigrationUri, isOtpAuthUri, buildOtpAuthUri, parseAccountInput, parseOtpAuthUri } from './otpauth'
import { parseMigrationUri } from './migration'
import { normalizeAccount, type Account } from './types'
import { decryptJson, encryptJson, isVaultBlob, type VaultBlob } from './vault'

/**
 * 账户导出与备份编解码（支持明文 JSON、口令加密 JSON、标准 otpauth:// 链接清单）。
 */

export interface PlainBackupPayload {
  format: 'totp'
  version: 1
  exportedAt: string
  encrypted: false
  accounts: Account[]
}

export interface EncryptedBackupPayload {
  format: 'totp'
  version: 1
  exportedAt: string
  encrypted: true
  count: number
  vault: VaultBlob
}

export function buildPlainBackupJson(accounts: Account[]): string {
  const payload: PlainBackupPayload = {
    format: 'totp',
    version: 1,
    exportedAt: new Date().toISOString(),
    encrypted: false,
    accounts,
  }
  return JSON.stringify(payload, null, 2)
}

export async function buildEncryptedBackupJson(accounts: Account[], password: string): Promise<string> {
  const vault = await encryptJson(password, accounts)
  const payload: EncryptedBackupPayload = {
    format: 'totp',
    version: 1,
    exportedAt: new Date().toISOString(),
    encrypted: true,
    count: accounts.length,
    vault,
  }
  return JSON.stringify(payload, null, 2)
}

export function buildOtpAuthLines(accounts: Account[]): string {
  return accounts.map((a) => buildOtpAuthUri(a)).join('\n')
}

export type ParsedBackup =
  | { kind: 'accounts'; accounts: Account[]; skipped: number }
  | { kind: 'encrypted'; vault: VaultBlob; count?: number; exportedAt?: string }
  | { kind: 'invalid'; error: string }

function extractAccountsArray(raw: unknown[]): Account[] {
  const out: Account[] = []
  for (const item of raw) {
    if (!item || typeof item !== 'object') continue
    const candidate = normalizeAccount(item as Partial<Account>)
    if (candidate.secret) out.push(candidate)
  }
  return out
}

/** 解析文本备份：兼容明文 JSON、加密 JSON、裸数组 JSON 以及多行 otpauth:// / otpauth-migration:// / Base32 密钥 */
export function parseBackupText(text: string): ParsedBackup {
  const trimmed = text.replace(/^\uFEFF/, '').trim()
  if (!trimmed) return { kind: 'invalid', error: '文件内容为空' }

  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    try {
      const parsed = JSON.parse(trimmed) as Record<string, unknown> | unknown[]
      if (Array.isArray(parsed)) {
        const accounts = extractAccountsArray(parsed)
        return accounts.length
          ? { kind: 'accounts', accounts, skipped: parsed.length - accounts.length }
          : { kind: 'invalid', error: 'JSON 数组里没有包含有效的账户密钥' }
      }
      if (parsed && typeof parsed === 'object') {
        if (isVaultBlob(parsed.vault)) {
          return {
            kind: 'encrypted',
            vault: parsed.vault,
            count: typeof parsed.count === 'number' ? parsed.count : undefined,
            exportedAt: typeof parsed.exportedAt === 'string' ? parsed.exportedAt : undefined,
          }
        }
        if (Array.isArray(parsed.accounts)) {
          const accounts = extractAccountsArray(parsed.accounts)
          return accounts.length
            ? { kind: 'accounts', accounts, skipped: parsed.accounts.length - accounts.length }
            : { kind: 'invalid', error: '备份文件里没有有效的账户记录' }
        }
      }
      return { kind: 'invalid', error: '无法识别的 JSON 备份结构' }
    } catch {
      return { kind: 'invalid', error: 'JSON 格式有误，无法解析' }
    }
  }

  // 纯文本逐行解析（otpauth://、otpauth-migration:// 或纯 Base32 密钥）
  const lines = trimmed.split(/\r?\n/).map((line) => line.trim()).filter((line) => line && !line.startsWith('#'))
  const accounts: Account[] = []
  let skipped = 0
  for (const line of lines) {
    try {
      if (isMigrationUri(line)) {
        const res = parseMigrationUri(line)
        skipped += res.skipped
        for (const item of res.accounts) {
          const acc = normalizeAccount(item)
          if (acc.secret) accounts.push(acc)
        }
      } else if (isOtpAuthUri(line)) {
        const acc = normalizeAccount(parseOtpAuthUri(line))
        if (acc.secret) accounts.push(acc)
      } else {
        const parsed = parseAccountInput(line)
        if (parsed?.secret) accounts.push(normalizeAccount(parsed))
        else skipped++
      }
    } catch {
      skipped++
    }
  }
  if (!accounts.length) {
    return { kind: 'invalid', error: '未在文本中找到有效的 otpauth 链接、迁移链接或 Base32 密钥' }
  }
  return { kind: 'accounts', accounts, skipped }
}

/** 使用口令解密加密备份 */
export async function decryptBackup(vault: VaultBlob, password: string): Promise<Account[]> {
  const raw = await decryptJson<unknown>(password, vault)
  if (!Array.isArray(raw)) throw new Error('备份内容格式异常')
  return extractAccountsArray(raw)
}
