/**
 * 文件头魔数嗅探、MIME / 扩展名映射与多格式输出片段生成。
 */

export type FileCategory = 'image' | 'text' | 'audio' | 'video' | 'document' | 'archive' | 'font' | 'binary'

export interface DetectedFileInfo {
  mime: string
  ext: string
  label: string
  category: FileCategory
  previewableImage: boolean
  previewableText: boolean
  fromMagic: boolean
}

export type OutputFormat = 'raw' | 'data-uri' | 'html' | 'css' | 'markdown' | 'json'

interface FormatDef {
  mime: string
  ext: string
  label: string
  category: FileCategory
  previewableImage?: boolean
  previewableText?: boolean
}

const MIME_DEFS: Record<string, FormatDef> = {
  'image/png': { mime: 'image/png', ext: 'png', label: 'PNG 图片', category: 'image', previewableImage: true },
  'image/jpeg': { mime: 'image/jpeg', ext: 'jpg', label: 'JPEG 图片', category: 'image', previewableImage: true },
  'image/gif': { mime: 'image/gif', ext: 'gif', label: 'GIF 动图', category: 'image', previewableImage: true },
  'image/webp': { mime: 'image/webp', ext: 'webp', label: 'WebP 图片', category: 'image', previewableImage: true },
  'image/svg+xml': {
    mime: 'image/svg+xml',
    ext: 'svg',
    label: 'SVG 矢量图',
    category: 'image',
    previewableImage: true,
    previewableText: true,
  },
  'image/bmp': { mime: 'image/bmp', ext: 'bmp', label: 'BMP 位图', category: 'image', previewableImage: true },
  'image/x-icon': { mime: 'image/x-icon', ext: 'ico', label: 'ICO 图标', category: 'image', previewableImage: true },
  'image/vnd.microsoft.icon': {
    mime: 'image/x-icon',
    ext: 'ico',
    label: 'ICO 图标',
    category: 'image',
    previewableImage: true,
  },
  'image/tiff': { mime: 'image/tiff', ext: 'tiff', label: 'TIFF 图片', category: 'image', previewableImage: false },
  'image/avif': { mime: 'image/avif', ext: 'avif', label: 'AVIF 图片', category: 'image', previewableImage: true },
  'image/heic': { mime: 'image/heic', ext: 'heic', label: 'HEIC 图片', category: 'image', previewableImage: false },
  'application/pdf': { mime: 'application/pdf', ext: 'pdf', label: 'PDF 文档', category: 'document' },
  'application/zip': { mime: 'application/zip', ext: 'zip', label: 'ZIP 压缩包', category: 'archive' },
  'application/gzip': { mime: 'application/gzip', ext: 'gz', label: 'GZIP 压缩包', category: 'archive' },
  'application/x-7z-compressed': { mime: 'application/x-7z-compressed', ext: '7z', label: '7-Zip 压缩包', category: 'archive' },
  'application/vnd.rar': { mime: 'application/vnd.rar', ext: 'rar', label: 'RAR 压缩包', category: 'archive' },
  'application/zstd': { mime: 'application/zstd', ext: 'zst', label: 'Zstd 压缩包', category: 'archive' },
  'application/wasm': { mime: 'application/wasm', ext: 'wasm', label: 'WebAssembly 模块', category: 'binary' },
  'application/vnd.sqlite3': { mime: 'application/vnd.sqlite3', ext: 'sqlite', label: 'SQLite 数据库', category: 'binary' },
  'audio/mpeg': { mime: 'audio/mpeg', ext: 'mp3', label: 'MP3 音频', category: 'audio' },
  'audio/wav': { mime: 'audio/wav', ext: 'wav', label: 'WAV 音频', category: 'audio' },
  'audio/ogg': { mime: 'audio/ogg', ext: 'ogg', label: 'OGG 音频', category: 'audio' },
  'audio/flac': { mime: 'audio/flac', ext: 'flac', label: 'FLAC 无损音频', category: 'audio' },
  'video/mp4': { mime: 'video/mp4', ext: 'mp4', label: 'MP4 视频', category: 'video' },
  'video/webm': { mime: 'video/webm', ext: 'webm', label: 'WebM 视频', category: 'video' },
  'font/woff': { mime: 'font/woff', ext: 'woff', label: 'WOFF 字体', category: 'font' },
  'font/woff2': { mime: 'font/woff2', ext: 'woff2', label: 'WOFF2 字体', category: 'font' },
  'font/ttf': { mime: 'font/ttf', ext: 'ttf', label: 'TrueType 字体', category: 'font' },
  'font/otf': { mime: 'font/otf', ext: 'otf', label: 'OpenType 字体', category: 'font' },
  'application/json': { mime: 'application/json', ext: 'json', label: 'JSON 数据', category: 'text', previewableText: true },
  'application/xml': { mime: 'application/xml', ext: 'xml', label: 'XML 文档', category: 'text', previewableText: true },
  'text/html': { mime: 'text/html', ext: 'html', label: 'HTML 文档', category: 'text', previewableText: true },
  'text/css': { mime: 'text/css', ext: 'css', label: 'CSS 样式表', category: 'text', previewableText: true },
  'text/javascript': { mime: 'text/javascript', ext: 'js', label: 'JavaScript', category: 'text', previewableText: true },
  'text/markdown': { mime: 'text/markdown', ext: 'md', label: 'Markdown 文档', category: 'text', previewableText: true },
  'text/csv': { mime: 'text/csv', ext: 'csv', label: 'CSV 表格', category: 'text', previewableText: true },
  'text/plain': { mime: 'text/plain', ext: 'txt', label: '纯文本', category: 'text', previewableText: true },
}

const EXT_TO_MIME: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  svg: 'image/svg+xml',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  tif: 'image/tiff',
  tiff: 'image/tiff',
  avif: 'image/avif',
  heic: 'image/heic',
  heif: 'image/heic',
  pdf: 'application/pdf',
  zip: 'application/zip',
  gz: 'application/gzip',
  gzip: 'application/gzip',
  '7z': 'application/x-7z-compressed',
  rar: 'application/vnd.rar',
  zst: 'application/zstd',
  wasm: 'application/wasm',
  sqlite: 'application/vnd.sqlite3',
  db: 'application/vnd.sqlite3',
  mp3: 'audio/mpeg',
  wav: 'audio/wav',
  ogg: 'audio/ogg',
  flac: 'audio/flac',
  mp4: 'video/mp4',
  m4v: 'video/mp4',
  webm: 'video/webm',
  woff: 'font/woff',
  woff2: 'font/woff2',
  ttf: 'font/ttf',
  otf: 'font/otf',
  json: 'application/json',
  xml: 'application/xml',
  html: 'text/html',
  htm: 'text/html',
  css: 'text/css',
  js: 'text/javascript',
  mjs: 'text/javascript',
  md: 'text/markdown',
  csv: 'text/csv',
  txt: 'text/plain',
  log: 'text/plain',
}

function matchBytes(bytes: Uint8Array, sig: number[], offset = 0): boolean {
  if (bytes.length < offset + sig.length) return false
  for (let i = 0; i < sig.length; i++) {
    if (bytes[offset + i] !== sig[i]) return false
  }
  return true
}

function asciiAt(bytes: Uint8Array, offset: number, len: number): string {
  if (bytes.length < offset + len) return ''
  let out = ''
  for (let i = 0; i < len; i++) {
    out += String.fromCharCode(bytes[offset + i]!)
  }
  return out
}

export function sniffMagicMime(bytes: Uint8Array): string | null {
  if (matchBytes(bytes, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return 'image/png'
  if (matchBytes(bytes, [0xff, 0xd8, 0xff])) return 'image/jpeg'
  if (bytes.length >= 6 && (asciiAt(bytes, 0, 6) === 'GIF87a' || asciiAt(bytes, 0, 6) === 'GIF89a')) return 'image/gif'
  if (bytes.length >= 12 && asciiAt(bytes, 0, 4) === 'RIFF' && asciiAt(bytes, 8, 4) === 'WEBP') return 'image/webp'
  if (matchBytes(bytes, [0x42, 0x4d])) return 'image/bmp'
  if (matchBytes(bytes, [0x00, 0x00, 0x01, 0x00])) return 'image/x-icon'
  if (matchBytes(bytes, [0x49, 0x49, 0x2a, 0x00]) || matchBytes(bytes, [0x4d, 0x4d, 0x00, 0x2a])) return 'image/tiff'
  if (bytes.length >= 12 && asciiAt(bytes, 4, 4) === 'ftyp') {
    const brand = asciiAt(bytes, 8, 4)
    if (brand === 'avif' || brand === 'avis') return 'image/avif'
    if (brand === 'heic' || brand === 'heix' || brand === 'mif1') return 'image/heic'
    return 'video/mp4'
  }
  if (bytes.length >= 5 && asciiAt(bytes, 0, 5) === '%PDF-') return 'application/pdf'
  if (matchBytes(bytes, [0x50, 0x4b, 0x03, 0x04])) return 'application/zip'
  if (matchBytes(bytes, [0x1f, 0x8b])) return 'application/gzip'
  if (matchBytes(bytes, [0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c])) return 'application/x-7z-compressed'
  if (matchBytes(bytes, [0x52, 0x61, 0x72, 0x21, 0x1a, 0x07])) return 'application/vnd.rar'
  if (matchBytes(bytes, [0x28, 0xb5, 0x2f, 0xfd])) return 'application/zstd'
  if (matchBytes(bytes, [0x00, 0x61, 0x73, 0x6d])) return 'application/wasm'
  if (bytes.length >= 16 && asciiAt(bytes, 0, 15) === 'SQLite format 3') return 'application/vnd.sqlite3'
  if (bytes.length >= 12 && asciiAt(bytes, 0, 4) === 'RIFF' && asciiAt(bytes, 8, 4) === 'WAVE') return 'audio/wav'
  if (bytes.length >= 4 && asciiAt(bytes, 0, 4) === 'OggS') return 'audio/ogg'
  if (bytes.length >= 4 && asciiAt(bytes, 0, 4) === 'fLaC') return 'audio/flac'
  if (bytes.length >= 4 && asciiAt(bytes, 0, 4) === 'wOF2') return 'font/woff2'
  if (bytes.length >= 4 && asciiAt(bytes, 0, 4) === 'wOFF') return 'font/woff'
  if (matchBytes(bytes, [0x00, 0x01, 0x00, 0x00])) return 'font/ttf'
  if (bytes.length >= 4 && asciiAt(bytes, 0, 4) === 'OTTO') return 'font/otf'
  if (matchBytes(bytes, [0x49, 0x44, 0x33]) || (bytes.length >= 2 && bytes[0] === 0xff && (bytes[1]! & 0xe0) === 0xe0)) {
    return 'audio/mpeg'
  }
  if (matchBytes(bytes, [0x1a, 0x45, 0xdf, 0xa3])) return 'video/webm'

  // 文本结构嗅探（检查前 4KB 是否为有效 UTF-8 且无 NUL 字节）
  const sample = bytes.subarray(0, Math.min(bytes.length, 4096))
  for (let i = 0; i < sample.length; i++) {
    if (sample[i] === 0) return null
  }
  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(sample).replace(/^\ufeff/, '').trimStart()
    if (!text) return null
    if (text.startsWith('<svg') || (text.startsWith('<?xml') && text.includes('<svg'))) return 'image/svg+xml'
    if (/^<!doctype\s+html/i.test(text) || /^<html\b/i.test(text)) return 'text/html'
    if (text.startsWith('<?xml')) return 'application/xml'
    if ((text.startsWith('{') || text.startsWith('[')) && bytes.length <= 512 * 1024) {
      try {
        JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
        return 'application/json'
      } catch {
        /* 继续按普通文本判断 */
      }
    }
    // 若绝大多数字符是可打印文本/空白，判为纯文本
    let ctrl = 0
    for (let i = 0; i < sample.length; i++) {
      const b = sample[i]!
      if (b < 32 && b !== 9 && b !== 10 && b !== 13) ctrl++
    }
    if (ctrl / sample.length < 0.02) return 'text/plain'
  } catch {
    return null
  }

  return null
}

function extFromFileName(name: string | null | undefined): string {
  if (!name) return ''
  const base = name.split(/[/\\]/).pop() ?? name
  const dot = base.lastIndexOf('.')
  if (dot <= 0) return ''
  return base.slice(dot + 1).toLowerCase()
}

export function detectFileType(
  bytes: Uint8Array,
  declaredMime?: string | null,
  fileName?: string | null,
): DetectedFileInfo {
  const magic = sniffMagicMime(bytes)
  const cleanDeclared = declaredMime?.split(';')[0]?.trim().toLowerCase() || null
  const ext = extFromFileName(fileName)
  const extMime = ext ? EXT_TO_MIME[ext] ?? null : null

  let chosenMime: string | null = null
  let fromMagic = false

  if (magic && magic !== 'text/plain' && magic !== 'application/zip') {
    chosenMime = magic
    fromMagic = true
  } else if (cleanDeclared && cleanDeclared !== 'application/octet-stream') {
    chosenMime = cleanDeclared
  } else if (extMime) {
    chosenMime = extMime
  } else if (magic) {
    chosenMime = magic
    fromMagic = true
  }

  if (chosenMime && MIME_DEFS[chosenMime]) {
    const def = MIME_DEFS[chosenMime]!
    return {
      mime: def.mime,
      ext: ext || def.ext,
      label: def.label,
      category: def.category,
      previewableImage: Boolean(def.previewableImage),
      previewableText: Boolean(def.previewableText),
      fromMagic,
    }
  }

  if (chosenMime) {
    const isImage = chosenMime.startsWith('image/')
    const isText = chosenMime.startsWith('text/')
    return {
      mime: chosenMime,
      ext: ext || (isText ? 'txt' : 'bin'),
      label: chosenMime,
      category: isImage ? 'image' : isText ? 'text' : 'binary',
      previewableImage: isImage,
      previewableText: isText,
      fromMagic,
    }
  }

  return {
    mime: 'application/octet-stream',
    ext: ext || 'bin',
    label: '二进制文件',
    category: 'binary',
    previewableImage: false,
    previewableText: false,
    fromMagic: false,
  }
}

export function suggestFilename(info: DetectedFileInfo, customBase = 'decoded'): string {
  const safeBase = customBase.trim().replace(/[/\\:*?"<>|]+/g, '_') || 'decoded'
  const suffix = info.ext ? `.${info.ext}` : '.bin'
  if (safeBase.toLowerCase().endsWith(suffix.toLowerCase())) return safeBase
  return `${safeBase}${suffix}`
}

export function buildSnippet(
  format: OutputFormat,
  base64: string,
  mime: string,
  meta?: { name?: string; width?: number; height?: number },
): string {
  if (!base64) return ''
  const cleanMime = mime || 'application/octet-stream'
  const dataUri = `data:${cleanMime};base64,${base64}`
  const safeName = (meta?.name ?? 'file').replace(/["<>]/g, '')

  switch (format) {
    case 'raw':
      return base64
    case 'data-uri':
      return dataUri
    case 'html': {
      if (cleanMime.startsWith('image/')) {
        const dims =
          meta?.width && meta?.height ? ` width="${meta.width}" height="${meta.height}"` : ''
        return `<img src="${dataUri}" alt="${safeName}"${dims} />`
      }
      return `<a href="${dataUri}" download="${safeName}">${safeName}</a>`
    }
    case 'css':
      return `background-image: url("${dataUri}");`
    case 'markdown':
      return cleanMime.startsWith('image/') ? `![${safeName}](${dataUri})` : `[${safeName}](${dataUri})`
    case 'json':
      return JSON.stringify(dataUri)
  }
}
