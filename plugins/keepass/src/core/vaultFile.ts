import { exec } from '@launcher/api'
import { base64ToBytes, bytesToBase64, concatBytes } from './bytes'

/** 宿主把命令参数塞进一个 argv 字符串：Windows 32KB 上限，所以写入按 12KB 分块。 */
const WRITE_CHUNK = 12 * 1024
/** 宿主单行 NDJSON 上限 1MB：base64 后约 683KB，读取按 256KB 分块。 */
const READ_CHUNK = 256 * 1024

export class VaultFileError extends Error {
  readonly code: string

  constructor(code: string, message: string) {
    super(message)
    this.name = 'VaultFileError'
    this.code = code
  }
}

export interface VaultFileMeta {
  path: string
  size: number
  mtimeMs: number
  sha256: string
}

interface RawResult {
  ok?: boolean
  code?: string
  error?: string
  path?: string
  size?: number
  mtimeMs?: number
  sha256?: string
  data?: string
  uploadId?: string
  backupPath?: string
}

async function call(args: Record<string, unknown>): Promise<RawResult> {
  const result = (await exec.run({ command: 'vault-file', args, timeoutMs: 60_000 })) as RawResult | null
  if (!result || result.ok !== true) {
    throw new VaultFileError(result?.code ?? 'IO', result?.error ?? '密码库文件读写失败')
  }
  return result
}

export type FileKind = 'kdbx' | 'any'

/** 读取任意文件（密钥文件 / CSV / XML）；`maxBytes` 由调用方按用途收紧。 */
export async function readAnyFile(path: string, maxBytes = 8 * 1024 * 1024): Promise<{ meta: VaultFileMeta; bytes: Uint8Array }> {
  return readBytes(path, 'any', maxBytes)
}

async function readBytes(
  path: string,
  kind: FileKind,
  maxBytes: number,
): Promise<{ meta: VaultFileMeta; bytes: Uint8Array }> {
  const first = await call({ op: 'read', path, offset: 0, length: READ_CHUNK, kind })
  const meta = metaOf(first, path)
  if (meta.size > maxBytes) {
    throw new VaultFileError('TOO_LARGE', '文件太大（上限 ' + Math.round(maxBytes / 1024 / 1024) + ' MB）')
  }
  const parts: Uint8Array[] = [base64ToBytes(first.data ?? '')]
  let offset = parts[0]?.length ?? 0
  while (offset < meta.size) {
    const next = await call({ op: 'read', path, offset, length: READ_CHUNK, kind })
    const chunk = base64ToBytes(next.data ?? '')
    if (chunk.length === 0) break
    parts.push(chunk)
    offset += chunk.length
  }
  return { meta, bytes: concatBytes(parts) }
}

function metaOf(raw: RawResult, fallbackPath: string): VaultFileMeta {
  return {
    path: raw.path ?? fallbackPath,
    size: raw.size ?? 0,
    mtimeMs: raw.mtimeMs ?? 0,
    sha256: raw.sha256 ?? '',
  }
}

export async function statVaultFile(path: string): Promise<VaultFileMeta> {
  return metaOf(await call({ op: 'stat', path }), path)
}

export async function readVaultFile(path: string): Promise<{ meta: VaultFileMeta; bytes: Uint8Array }> {
  return readBytes(path, 'kdbx', 64 * 1024 * 1024)
}

async function writeBytes(
  path: string,
  bytes: Uint8Array,
  options: { kind: FileKind; create: boolean; overwrite?: boolean; expectedSha256?: string },
  onProgress?: (written: number) => void,
): Promise<{ meta: VaultFileMeta; backupPath?: string }> {
  if (bytes.length === 0) throw new VaultFileError('BAD_ARGS', '没有可写入的内容')
  const begun = await call({
    op: 'write-begin',
    path,
    kind: options.kind,
    create: options.create,
    overwrite: options.overwrite === true,
    expectedSha256: options.expectedSha256 ?? '',
  })
  const uploadId = begun.uploadId ?? ''
  try {
    for (let offset = 0; offset < bytes.length; offset += WRITE_CHUNK) {
      const chunk = bytes.subarray(offset, Math.min(offset + WRITE_CHUNK, bytes.length))
      await call({ op: 'write-chunk', path, uploadId, data: bytesToBase64(chunk) })
      onProgress?.(Math.min(offset + chunk.length, bytes.length))
    }
    const saved = await call({ op: 'write-commit', path, uploadId, size: bytes.length, kind: options.kind })
    return { meta: metaOf(saved, path), backupPath: saved.backupPath }
  } catch (err) {
    await call({ op: 'write-abort', path, uploadId }).catch(() => undefined)
    throw err
  }
}

export async function writeVaultFile(
  path: string,
  bytes: Uint8Array,
  expectedSha256: string,
  onProgress?: (written: number) => void,
): Promise<{ meta: VaultFileMeta; backupPath?: string }> {
  return writeBytes(path, bytes, { kind: 'kdbx', create: false, expectedSha256 }, onProgress)
}

/** 新建 / 导出：目标不存在直接写；已存在需显式 `overwrite`（会先备份 `.bak`）。 */
export async function writeNewFile(
  path: string,
  bytes: Uint8Array,
  options: { kind?: FileKind; overwrite?: boolean; expectedSha256?: string } = {},
  onProgress?: (written: number) => void,
): Promise<{ meta: VaultFileMeta; backupPath?: string }> {
  return writeBytes(
    path,
    bytes,
    { kind: options.kind ?? 'any', create: true, overwrite: options.overwrite, expectedSha256: options.expectedSha256 },
    onProgress,
  )
}
