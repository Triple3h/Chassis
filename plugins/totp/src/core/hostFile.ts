/**
 * 跨平台文件读写桥（macOS + Windows 宿主原生对话框 + Rust `read-image` 分块读写，浏览器 dev 态优雅降级）。
 *
 * 为什么要走原生 `dialog.pickFile` / `dialog.saveFile` + 分块读写：
 *  1. 在启动台无边框窗口里直接点 `<input type="file">` 不会触发壳的 `dialog::is_open()`，
 *     系统文件框抢走焦点后主窗口会在 120ms 后自动隐藏（Windows 上表现尤为明显）；
 *  2. 宿主脚本 stdout NDJSON 单行上限 1 MB，旧版一次性把整图转 base64 回传导致 >730 KB 的截图静默超时；
 *     改为 512 KB 分块读取后，20 MB 以内的图片与备份文件全部稳定无损；
 *  3. WKWebView 下 `<a download>` 静默失效，且 Windows 命令行参数上限 32767 字符；
 *     保存导出文件改走 `dialog.saveFile` + 12 KB 分块原子写入，全平台一致可靠。
 */

import { dialog, exec, host } from '@launcher/api'
import { downloadBlob, pickFile } from '@launcher/ui/clipboard'

const READ_CHUNK = 512 * 1024
/** 12 KB 原始字节 = 16 KB Base64，远低于 Windows 32767 字符 argv 上限 */
const WRITE_CHUNK = 12 * 1024
const MAX_IMPORT_BYTES = 20 * 1024 * 1024

export interface LoadedImportFile {
  name: string
  path?: string
  size: number
  mime: string
  kind: 'image' | 'backup'
  blob: Blob
}

export interface SaveExportOutcome {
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
  kind?: 'image' | 'backup'
  error?: string
}

interface ReadResp {
  ok: boolean
  path?: string
  name?: string
  size?: number
  mime?: string
  kind?: 'image' | 'backup'
  data?: string
  error?: string
}

function base64ToBytes(base64: string): Uint8Array {
  const binary = atob(base64)
  const out = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i)
  return out
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = ''
  for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i])
  return btoa(binary)
}

function inferKind(name: string, mime: string): 'image' | 'backup' {
  const lower = name.toLowerCase()
  if (lower.endsWith('.json') || lower.endsWith('.txt') || mime === 'application/json' || mime.startsWith('text/plain')) {
    return 'backup'
  }
  return 'image'
}

/** 按本地绝对路径分块读取图片或备份文件（突破 1 MB NDJSON 单行上限） */
export async function readLocalImportFile(filePath: string): Promise<LoadedImportFile> {
  if (!host.isLauncher()) {
    throw new Error('浏览器调试模式读不了本地路径，请改用「选择文件」或粘贴')
  }

  const stat = (await exec.run({
    command: 'read-image',
    args: { op: 'stat', path: filePath },
    timeoutMs: 15_000,
  })) as StatResp

  if (!stat?.ok || !stat.size || !stat.path) {
    throw new Error(stat?.error || '读取文件信息失败')
  }
  if (stat.size > MAX_IMPORT_BYTES) {
    throw new Error(`文件超过 20 MB 上限（${(stat.size / 1_048_576).toFixed(1)} MB）`)
  }

  const total = stat.size
  const assembled = new Uint8Array(total)
  let offset = 0
  let mime = stat.mime || 'application/octet-stream'
  const kind = stat.kind ?? inferKind(stat.name || filePath, mime)

  while (offset < total) {
    const length = Math.min(READ_CHUNK, total - offset)
    const res = (await exec.run({
      command: 'read-image',
      args: { op: 'read', path: stat.path, offset, length },
      timeoutMs: 20_000,
    })) as ReadResp

    if (!res?.ok || typeof res.data !== 'string') {
      throw new Error(res?.error || '读取文件分块失败')
    }
    if (offset === 0 && res.mime) mime = res.mime
    const chunk = base64ToBytes(res.data)
    if (!chunk.length) break
    assembled.set(chunk, offset)
    offset += chunk.length
  }

  const name = stat.name || filePath.split(/[/\\]/).pop() || 'file'
  return {
    name,
    path: stat.path,
    size: total,
    mime,
    kind,
    blob: new Blob([assembled], { type: mime }),
  }
}

/** 弹出文件选择器读取二维码图片或 JSON/TXT 备份（宿主走原生面板，避免失焦藏窗） */
export async function pickImportFile(): Promise<LoadedImportFile | null> {
  if (host.isLauncher()) {
    try {
      const chosen = await dialog.pickFile({
        title: '选择二维码图片或备份文件',
        extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'heic', 'heif', 'avif', 'svg', 'json', 'txt'],
      })
      if (!chosen) return null
      return await readLocalImportFile(chosen)
    } catch (err) {
      const code = (err as { code?: string })?.code
      // 仅在旧壳或能力未授权时降级到 <input type="file">；真实读盘错误直接上报
      if (code !== 'CAPABILITY_DENIED' && code !== 'NOT_FOUND') {
        throw err
      }
    }
  }

  const file = await pickFile('image/*,.json,.txt,application/json,text/plain')
  if (!file) return null
  if (file.size === 0) throw new Error('文件为空（0 字节）')
  if (file.size > MAX_IMPORT_BYTES) {
    throw new Error(`文件超过 20 MB 上限（${(file.size / 1_048_576).toFixed(1)} MB）`)
  }
  const mime = file.type || 'application/octet-stream'
  return {
    name: file.name,
    size: file.size,
    mime,
    kind: inferKind(file.name, mime),
    blob: file,
  }
}

/** 保存导出文件（宿主走原生保存对话框 + 分块原子写入；浏览器 dev 或能力未授权降级为下载） */
export async function saveExportFile(options: {
  bytes: Uint8Array
  suggestedName: string
  mime: string
  ext: string
  title?: string
}): Promise<SaveExportOutcome> {
  const { bytes, suggestedName, mime, ext, title = '保存导出文件' } = options

  if (host.isLauncher()) {
    try {
      const targetPath = await dialog.saveFile({
        title,
        fileName: suggestedName,
        extensions: [ext],
      })
      if (!targetPath) return { saved: false, canceled: true, via: 'native' }

      const begin = (await exec.run({
        command: 'read-image',
        args: { op: 'write-begin', path: targetPath },
        timeoutMs: 15_000,
      })) as { ok: boolean; uploadId?: string; error?: string }

      if (!begin?.ok || !begin.uploadId) {
        throw new Error(begin?.error || '无法创建目标文件')
      }

      const uploadId = begin.uploadId
      try {
        let written = 0
        const total = bytes.length
        while (written < total) {
          const end = Math.min(written + WRITE_CHUNK, total)
          const chunkB64 = bytesToBase64(bytes.subarray(written, end))
          const step = (await exec.run({
            command: 'read-image',
            args: { op: 'write-chunk', path: targetPath, uploadId, data: chunkB64 },
            timeoutMs: 20_000,
          })) as { ok: boolean; error?: string }

          if (!step?.ok) throw new Error(step?.error || '写入文件分块失败')
          written = end
        }

        const commit = (await exec.run({
          command: 'read-image',
          args: { op: 'write-commit', path: targetPath, uploadId, size: total },
          timeoutMs: 15_000,
        })) as { ok: boolean; path?: string; error?: string }

        if (!commit?.ok) throw new Error(commit?.error || '提交保存失败')
        return { saved: true, path: commit.path || targetPath, via: 'native' }
      } catch (err) {
        await exec
          .run({
            command: 'read-image',
            args: { op: 'write-abort', path: targetPath, uploadId },
            timeoutMs: 5_000,
          })
          .catch(() => undefined)
        throw err
      }
    } catch (err) {
      const code = (err as { code?: string })?.code
      if (code !== 'CAPABILITY_DENIED' && code !== 'NOT_FOUND') {
        throw err
      }
    }
  }

  downloadBlob(suggestedName, new Blob([bytes.slice()], { type: mime }), mime)
  return { saved: true, via: 'download' }
}
