/**
 * 跨平台文件读写桥（macOS + Windows 宿主原生路径 + 浏览器开发态降级）。
 *
 * - 在启动台宿主中：保存走 `dialog.saveFile` + Rust `file-io` 分块原子写入（解决 WKWebView
 *   下 `<a download>` 失效问题，并按 12 KB 分块规避 Windows 32 KB argv 上限）；
 *   按本地路径读取走 `file-io` 512 KB 分块读取（低于 1 MB NDJSON 单行上限）。
 * - 在浏览器 dev 模式或未授权能力时：平滑降级为 `<input type="file">` 与 `downloadBlob`。
 */

import { clipboard, dialog, exec, host } from '@launcher/api'
import { copyText, downloadBlob, pickFile, readClipboardText } from '@launcher/ui/clipboard'
import { decodeToBytes, encodeBytes } from './base64'

export const MAX_FILE_BYTES = 25 * 1024 * 1024
/** 读块：512 KB 原始字节 ≈ 683 KB Base64（低于 1 MB NDJSON 行上限） */
const READ_CHUNK = 512 * 1024
/** 写块：12 KB 原始字节 = 16 KB Base64（远低于 Windows 32767 字符命令行上限） */
const WRITE_CHUNK = 12 * 1024

export interface LoadedFile {
  name: string
  path?: string
  mime: string
  size: number
  bytes: Uint8Array
}

export interface SaveOutcome {
  saved: boolean
  canceled?: boolean
  path?: string
  via: 'native' | 'download'
}

interface StatResp {
  ok: boolean
  path?: string
  name?: string
  size?: number
  mime?: string
  error?: string
}

interface ReadResp {
  ok: boolean
  path?: string
  name?: string
  size?: number
  mime?: string
  offset?: number
  data?: string
  error?: string
}

interface BeginResp {
  ok: boolean
  uploadId?: string
  error?: string
}

interface CommitResp {
  ok: boolean
  path?: string
  name?: string
  size?: number
  error?: string
}

/** 按本地绝对路径（或 ~/...）读取文件，经 Rust `file-io` 分块拉取 */
export async function readLocalFileByPath(
  filePath: string,
  onProgress?: (ratio: number) => void,
): Promise<LoadedFile> {
  if (!host.isLauncher()) {
    throw new Error('浏览器开发态不支持按本地路径读取，请直接拖拽或点击选择文件')
  }

  const stat = (await exec.run({
    command: 'file-io',
    args: { op: 'stat', path: filePath },
    timeoutMs: 15_000,
  })) as StatResp

  if (!stat?.ok || !stat.size || !stat.path) {
    throw new Error(stat?.error || '读取文件信息失败')
  }
  if (stat.size > MAX_FILE_BYTES) {
    throw new Error(`文件超过上限（${MAX_FILE_BYTES / 1024 / 1024} MB）`)
  }

  const total = stat.size
  const out = new Uint8Array(total)
  let offset = 0
  let detectedMime = stat.mime || 'application/octet-stream'

  while (offset < total) {
    const length = Math.min(READ_CHUNK, total - offset)
    const res = (await exec.run({
      command: 'file-io',
      args: { op: 'read', path: stat.path, offset, length },
      timeoutMs: 20_000,
    })) as ReadResp

    if (!res?.ok || typeof res.data !== 'string') {
      throw new Error(res?.error || '读取文件分块失败')
    }
    if (offset === 0 && res.mime) detectedMime = res.mime

    const dec = decodeToBytes(res.data)
    if (!dec.ok) throw new Error(`分块数据解码失败：${dec.error}`)
    out.set(dec.bytes, offset)
    offset += dec.bytes.length
    onProgress?.(Math.min(1, offset / total))
    if (dec.bytes.length === 0) break
  }

  return {
    name: stat.name || filePath.split(/[/\\]/).pop() || 'file',
    path: stat.path,
    mime: detectedMime,
    size: total,
    bytes: out,
  }
}

/** 选择文件并读入字节：优先走浏览器 File 控件（零分块 IPC、瞬时完成），失败时兜底宿主系统选择器 */
export async function pickAndLoadFile(accept = '*/*'): Promise<LoadedFile | null> {
  if (host.isLauncher()) {
    try {
      const chosen = await dialog.pickFile({ title: '选择要转为 Base64 的图片或文件' })
      if (!chosen) return null
      return await readLocalFileByPath(chosen)
    } catch {
      /* 能力被拒或旧宿主：回退到标准 <input type="file"> */
    }
  }

  const file = await pickFile(accept)
  if (!file) return null
  if (file.size === 0) throw new Error('文件为空（0 字节）')
  if (file.size > MAX_FILE_BYTES) {
    throw new Error(`文件超过上限（${MAX_FILE_BYTES / 1024 / 1024} MB）`)
  }
  const buf = await file.arrayBuffer()
  return {
    name: file.name,
    mime: file.type || 'application/octet-stream',
    size: file.size,
    bytes: new Uint8Array(buf),
  }
}

/** 将字节数组保存为本地文件（宿主走原生保存对话框 + 分块原子写入，浏览器 dev 走 downloadBlob） */
export async function saveBytesToDisk(
  bytes: Uint8Array,
  suggestedName: string,
  mime: string,
  ext?: string,
  onProgress?: (ratio: number) => void,
): Promise<SaveOutcome> {
  if (host.isLauncher()) {
    try {
      const targetPath = await dialog.saveFile({
        title: '保存解码后的文件',
        fileName: suggestedName,
        extensions: ext ? [ext] : undefined,
      })
      if (!targetPath) return { saved: false, canceled: true, via: 'native' }

      const begin = (await exec.run({
        command: 'file-io',
        args: { op: 'write-begin', path: targetPath },
        timeoutMs: 15_000,
      })) as BeginResp

      if (!begin?.ok || !begin.uploadId) {
        throw new Error(begin?.error || '无法创建目标文件')
      }

      const uploadId = begin.uploadId
      try {
        let written = 0
        const total = bytes.length
        while (written < total) {
          const end = Math.min(written + WRITE_CHUNK, total)
          const chunkB64 = encodeBytes(bytes.subarray(written, end))
          const step = (await exec.run({
            command: 'file-io',
            args: { op: 'write-chunk', path: targetPath, uploadId, data: chunkB64 },
            timeoutMs: 20_000,
          })) as { ok: boolean; error?: string }

          if (!step?.ok) throw new Error(step?.error || '写入文件分块失败')
          written = end
          onProgress?.(total === 0 ? 1 : written / total)
        }

        const commit = (await exec.run({
          command: 'file-io',
          args: { op: 'write-commit', path: targetPath, uploadId, size: total },
          timeoutMs: 15_000,
        })) as CommitResp

        if (!commit?.ok) throw new Error(commit?.error || '提交保存失败')
        return { saved: true, path: commit.path || targetPath, via: 'native' }
      } catch (err) {
        await exec
          .run({
            command: 'file-io',
            args: { op: 'write-abort', path: targetPath, uploadId },
            timeoutMs: 5_000,
          })
          .catch(() => undefined)
        throw err
      }
    } catch (err) {
      // 如果是能力被拒（CAPABILITY_DENIED / NOT_FOUND），优雅降级为浏览器下载；真实 I/O 错误直接抛给用户
      const code = (err as { code?: string })?.code
      if (code !== 'CAPABILITY_DENIED' && code !== 'NOT_FOUND') {
        throw err
      }
    }
  }

  downloadBlob(suggestedName, new Blob([bytes.slice()], { type: mime || 'application/octet-stream' }), mime)
  return { saved: true, via: 'download' }
}

/** 将纯文本（如超长 Base64）保存为文本文件 */
export async function saveTextToDisk(text: string, suggestedName: string): Promise<SaveOutcome> {
  const bytes = new TextEncoder().encode(text)
  const ext = suggestedName.includes('.') ? suggestedName.split('.').pop() : 'txt'
  return saveBytesToDisk(bytes, suggestedName, 'text/plain;charset=utf-8', ext)
}

/** 跨平台读取剪贴板文本：宿主内优先走原生 clipboard 能力，降级浏览器 API */
export async function readClipboardTextSmart(): Promise<string | null> {
  if (host.isLauncher()) {
    try {
      return await clipboard.readText()
    } catch {
      /* 未授权或失败时降级浏览器 API */
    }
  }
  return readClipboardText()
}

/** 跨平台写入剪贴板文本：优先浏览器 API，失败时宿主原生兜底 */
export async function copyTextSmart(text: string): Promise<boolean> {
  if (!text) return false
  if (host.isLauncher()) {
    try {
      await clipboard.writeText(text)
      return true
    } catch {
      /* 未授权时降级浏览器复制 */
    }
  }
  return copyText(text)
}
