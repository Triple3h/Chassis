import { LauncherError } from '@launcher/api'
import { argon2d, argon2id } from 'hash-wasm'
import * as kdbxweb from 'kdbxweb'
import type { Kdbx } from 'kdbxweb'
import { VaultFileError } from './vaultFile'

let wired = false

/**
 * kdbxweb 不内置 Argon2：把 hash-wasm 的实现挂进去（wasm 已内联在 JS 里，符合插件 CSP）。
 * 参数由库按文件头传入，内存单位是 KiB；type 0 / 1 / 2 分别是 Argon2d / i / id。
 */
export function ensureCrypto(): void {
  if (wired) return
  wired = true
  kdbxweb.CryptoEngine.setArgon2Impl(async (password, salt, memory, iterations, length, parallelism, type, version) => {
    if (version === 0x10) {
      throw new Error('这个密码库使用旧版 Argon2 v1.0，暂不支持；请先用 KeePassXC 打开并另存一份')
    }
    if (version !== 0x13) throw new Error('不支持的 Argon2 版本：' + String(version))
    const argon2 = type === kdbxweb.CryptoEngine.Argon2TypeArgon2id ? argon2id : argon2d
    const hash = await argon2({
      password: new Uint8Array(password),
      salt: new Uint8Array(salt),
      parallelism,
      iterations,
      memorySize: memory,
      hashLength: length,
      outputType: 'binary',
    })
    return hash.buffer.slice(hash.byteOffset, hash.byteOffset + hash.byteLength) as ArrayBuffer
  })
}

/** kdbxweb 会在算完键哈希后把密钥文件缓冲区清零：所有入口都先复制一份，调用方可以安全复用。 */
function copyKeyFile(keyFile: Uint8Array | null | undefined): ArrayBuffer | null {
  if (!keyFile) return null
  return keyFile.buffer.slice(keyFile.byteOffset, keyFile.byteOffset + keyFile.byteLength) as ArrayBuffer
}

export async function openVault(bytes: Uint8Array, password: string, keyFile?: Uint8Array | null): Promise<Kdbx> {
  ensureCrypto()
  const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer
  const credentials = new kdbxweb.Credentials(
    password ? kdbxweb.ProtectedValue.fromString(password) : null,
    copyKeyFile(keyFile),
  )
  return kdbxweb.Kdbx.load(buffer, credentials)
}

/** 新建 KDBX4 密码库：密码 / 密钥文件至少给一个；KDF 选 Argon2d（库默认）或 AES-KDF（兼容 KDBX 3.x 工具）。 */
export async function createVault(options: {
  name: string
  password: string
  keyFile?: Uint8Array | null
  kdf: 'argon2' | 'aes'
}): Promise<Kdbx> {
  ensureCrypto()
  if (!options.password && !options.keyFile) {
    throw new Error('主密码和密钥文件至少要有一样')
  }
  const credentials = new kdbxweb.Credentials(
    options.password ? kdbxweb.ProtectedValue.fromString(options.password) : null,
    copyKeyFile(options.keyFile),
  )
  const db = kdbxweb.Kdbx.create(credentials, options.name || '密码库')
  db.setKdf(options.kdf === 'aes' ? kdbxweb.Consts.KdfId.Aes : kdbxweb.Consts.KdfId.Argon2)
  return db
}

/** 生成一份随机密钥文件（KeePass XML v2），返回值可直接写盘。 */
export async function newKeyFileBytes(version = 2): Promise<Uint8Array> {
  const xml = await kdbxweb.Credentials.createRandomKeyFile(version)
  return xml as Uint8Array
}

export async function saveVault(db: Kdbx): Promise<Uint8Array> {
  const saved = await db.save()
  return new Uint8Array(saved)
}

export function describeVaultError(err: unknown): string {
  if (err instanceof VaultFileError) {
    switch (err.code) {
      case 'NOT_FOUND':
        return '找不到这个密码库文件，请检查路径'
      case 'NOT_KDBX':
        return '这不是 KeePass KDBX 密码库（文件头不符）'
      case 'TOO_LARGE':
        return err.message
      case 'STALE':
        return err.message
      default:
        return err.message
    }
  }
  if (err instanceof LauncherError) {
    if (err.code === 'TIMEOUT') return '文件读写脚本超时，请重试'
    if (err.code === 'CAPABILITY_DENIED') return '插件缺少文件读写能力（exec.spawn）'
    if (err.code === 'SCRIPT_ERROR') return '文件读写脚本运行失败'
    return err.message
  }
  if (err instanceof kdbxweb.KdbxError) {
    switch (err.code) {
      case kdbxweb.Consts.ErrorCodes.InvalidKey:
        return '主密码不正确'
      case kdbxweb.Consts.ErrorCodes.BadSignature:
        return '这不是 KDBX 密码库文件'
      case kdbxweb.Consts.ErrorCodes.InvalidVersion:
        return 'KDBX 版本不受支持'
      case kdbxweb.Consts.ErrorCodes.FileCorrupt:
        return '密码库文件已损坏'
      case kdbxweb.Consts.ErrorCodes.Unsupported:
        return '密码库使用了暂不支持的加密参数'
      default:
        return '打开失败：' + err.message
    }
  }
  return err instanceof Error ? err.message : String(err)
}
