/**
 * Base64 核心编解码引擎（纯函数，零依赖，可在主线程或 Web Worker 中运行）。
 *
 * 亮点：
 * - 字节级查表编解码，25 MB 二进制文件也不触发 `String.fromCharCode(...arr)` 栈溢出；
 * - 支持标准 Base64 / URL-Safe（RFC 4648 §5）、填充（=）开关、MIME 76 字符折行；
 * - 支持自动剥离 Data URI、HTML img/a、CSS url()、Markdown 图片、JSON 引号与 PEM 头尾；
 * - 精准指出非法字符位置，支持 UTF-8 文本、Hex 十六进制与按行批处理模式。
 */

export interface EncodeOptions {
  urlSafe?: boolean
  padding?: boolean
  lineWrap?: boolean
}

export type Base64Variant = 'standard' | 'url-safe' | 'mixed'

export interface ExtractedPayload {
  payload: string
  declaredMime: string | null
  strippedWrapper: string | null
  isPem: boolean
}

export interface DecodeOk {
  ok: true
  bytes: Uint8Array
  cleanBase64: string
  variant: Base64Variant
  hadPadding: boolean
  declaredMime: string | null
  strippedWrapper: string | null
  isPem: boolean
}

export interface DecodeErr {
  ok: false
  error: string
  offset?: number
  char?: string
}

export type DecodeResult = DecodeOk | DecodeErr

export type TextSourceMode = 'utf8' | 'hex'

export interface TextCodecOptions extends EncodeOptions {
  sourceMode?: TextSourceMode
  lineByLine?: boolean
}

export interface TextDecodeResult {
  ok: boolean
  output: string
  error?: string
  isBinary?: boolean
  byteLength: number
  variant?: Base64Variant
}

const STD_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
const URL_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'

const DECODE_TABLE = new Int16Array(128).fill(-1)
for (let i = 0; i < 64; i++) {
  DECODE_TABLE[STD_ALPHABET.charCodeAt(i)] = i
}
DECODE_TABLE['-'.charCodeAt(0)] = 62
DECODE_TABLE['_'.charCodeAt(0)] = 63

const utf8Encoder = new TextEncoder()
const utf8DecoderStrict = new TextDecoder('utf-8', { fatal: true })

export function encodeBytes(bytes: Uint8Array, options: EncodeOptions = {}): string {
  const { urlSafe = false, padding = true, lineWrap = false } = options
  const table = urlSafe ? URL_ALPHABET : STD_ALPHABET
  const len = bytes.length
  if (len === 0) return ''

  const chunks: string[] = []
  const chunkBytes = 24576 // 3 的倍数（24 KB 原始字节 = 32 KB Base64）

  for (let start = 0; start < len; start += chunkBytes) {
    const end = Math.min(start + chunkBytes, len)
    let out = ''
    let i = start
    const limit = end - ((end - start) % 3)

    for (; i < limit; i += 3) {
      const triple = (bytes[i]! << 16) | (bytes[i + 1]! << 8) | bytes[i + 2]!
      out +=
        table[(triple >>> 18) & 63]! +
        table[(triple >>> 12) & 63]! +
        table[(triple >>> 6) & 63]! +
        table[triple & 63]!
    }

    const rem = end - i
    if (rem === 1) {
      const b0 = bytes[i]!
      out += table[(b0 >>> 2) & 63]! + table[(b0 << 4) & 63]! + (padding ? '==' : '')
    } else if (rem === 2) {
      const pair = (bytes[i]! << 8) | bytes[i + 1]!
      out +=
        table[(pair >>> 10) & 63]! +
        table[(pair >>> 4) & 63]! +
        table[(pair << 2) & 63]! +
        (padding ? '=' : '')
    }
    chunks.push(out)
  }

  const raw = chunks.join('')
  if (!lineWrap) return raw
  return wrapBase64Lines(raw, 76)
}

export function wrapBase64Lines(text: string, width = 76): string {
  if (width <= 0 || text.length <= width) return text
  const lines: string[] = []
  for (let i = 0; i < text.length; i += width) {
    lines.push(text.slice(i, i + width))
  }
  return lines.join('\n')
}

/**
 * 智能提取输入中的 Base64 载荷：兼容 Data URI、HTML img/a、CSS url()、Markdown 图片、
 * JSON 字符串引号以及 PEM 证书/密钥块。
 */
export function extractBase64Payload(raw: string): ExtractedPayload {
  let text = raw.trim()
  let declaredMime: string | null = null
  let strippedWrapper: string | null = null
  let isPem = false

  if (!text) {
    return { payload: '', declaredMime, strippedWrapper, isPem }
  }

  // PEM 块：-----BEGIN ...----- ... -----END ...-----
  const pemMatch = text.match(/^-----BEGIN [A-Z0-9 _-]+-----\s*([\s\S]*?)\s*-----END [A-Z0-9 _-]+-----$/)
  if (pemMatch) {
    isPem = true
    strippedWrapper = 'PEM 块'
    text = pemMatch[1] ?? ''
  }

  // HTML <img src="..."> 或 <a href="...">
  const htmlMatch = text.match(/<(?:img|a|source|audio|video|iframe)\b[^>]*?\b(?:src|href)\s*=\s*["']([^"']+)["'][^>]*>/i)
  if (htmlMatch && htmlMatch[1]) {
    strippedWrapper = 'HTML 标签'
    text = htmlMatch[1].trim()
  }

  // Markdown ![alt](data:...)
  const mdMatch = text.match(/^!?\[[^\]]*\]\(\s*(data:[^)]+)\s*\)$/i)
  if (mdMatch && mdMatch[1]) {
    strippedWrapper = 'Markdown 链接'
    text = mdMatch[1].trim()
  }

  // CSS background-image: url(...) 或裸 url(...)
  const cssMatch = text.match(/url\(\s*["']?([^)"']+)["']?\s*\)/i)
  if (cssMatch && cssMatch[1]) {
    strippedWrapper = 'CSS url()'
    text = cssMatch[1].trim()
  }

  // JSON 引号包裹
  if ((text.startsWith('"') && text.endsWith('"')) || (text.startsWith("'") && text.endsWith("'"))) {
    if (text.length >= 2) {
      try {
        const parsed = text.startsWith('"') ? JSON.parse(text) : text.slice(1, -1)
        if (typeof parsed === 'string') {
          strippedWrapper = strippedWrapper ?? '字符串引号'
          text = parsed.trim()
        }
      } catch {
        text = text.slice(1, -1).trim()
        strippedWrapper = strippedWrapper ?? '字符串引号'
      }
    }
  }

  // Data URI：data:[<mediatype>][;charset=...][;base64],<data>
  const dataUriMatch = text.match(/^data:([^,;]*)(?:;[^,]*)?;base64,([\s\S]*)$/i)
  if (dataUriMatch) {
    declaredMime = dataUriMatch[1]?.trim().toLowerCase() || null
    strippedWrapper = strippedWrapper ? `${strippedWrapper} + Data URI` : 'Data URI'
    text = dataUriMatch[2] ?? ''
  }

  return { payload: text, declaredMime, strippedWrapper, isPem }
}

export function decodeToBytes(input: string): DecodeResult {
  const extracted = extractBase64Payload(input)
  const source = extracted.payload

  if (!source.trim()) {
    return { ok: false, error: '输入内容为空' }
  }

  let hasStdSpecial = false
  let hasUrlSpecial = false
  let paddingCount = 0
  let seenPadding = false

  // 第一遍：剥除空白并校验字符集与填充位置
  const cleanChars: number[] = []
  for (let i = 0; i < source.length; i++) {
    const code = source.charCodeAt(i)
    if (code === 32 || code === 9 || code === 10 || code === 13) continue

    if (code === 61) {
      // '='
      seenPadding = true
      paddingCount++
      if (paddingCount > 2) {
        return { ok: false, error: `第 ${i + 1} 个字符处出现多余的填充符 '='`, offset: i, char: '=' }
      }
      continue
    }

    if (seenPadding) {
      return {
        ok: false,
        error: `第 ${i + 1} 个字符 '${source[i]}' 出现在填充符 '=' 之后`,
        offset: i,
        char: source[i],
      }
    }

    if (code >= 128 || DECODE_TABLE[code] === -1) {
      const ch = source[i] ?? ''
      return {
        ok: false,
        error: `第 ${i + 1} 个字符 '${ch}' 不是合法 Base64 字符`,
        offset: i,
        char: ch,
      }
    }

    if (code === 43 || code === 47) hasStdSpecial = true // '+' '/'
    if (code === 45 || code === 95) hasUrlSpecial = true // '-' '_'
    cleanChars.push(code)
  }

  const dataLen = cleanChars.length
  if (dataLen === 0) {
    return { ok: false, error: '未包含有效 Base64 数据' }
  }

  const rem = dataLen % 4
  if (rem === 1) {
    return {
      ok: false,
      error: `Base64 有效长度（${dataLen}）不合法：余数为 1，可能被截断`,
    }
  }

  const outLen = Math.floor(dataLen / 4) * 3 + (rem === 2 ? 1 : rem === 3 ? 2 : 0)
  const out = new Uint8Array(outLen)
  let outIdx = 0
  const fullGroups = dataLen - rem

  for (let i = 0; i < fullGroups; i += 4) {
    const a = DECODE_TABLE[cleanChars[i]!]!
    const b = DECODE_TABLE[cleanChars[i + 1]!]!
    const c = DECODE_TABLE[cleanChars[i + 2]!]!
    const d = DECODE_TABLE[cleanChars[i + 3]!]!
    const triple = (a << 18) | (b << 12) | (c << 6) | d
    out[outIdx++] = (triple >>> 16) & 0xff
    out[outIdx++] = (triple >>> 8) & 0xff
    out[outIdx++] = triple & 0xff
  }

  if (rem === 2) {
    const a = DECODE_TABLE[cleanChars[fullGroups]!]!
    const b = DECODE_TABLE[cleanChars[fullGroups + 1]!]!
    out[outIdx++] = ((a << 2) | (b >>> 4)) & 0xff
  } else if (rem === 3) {
    const a = DECODE_TABLE[cleanChars[fullGroups]!]!
    const b = DECODE_TABLE[cleanChars[fullGroups + 1]!]!
    const c = DECODE_TABLE[cleanChars[fullGroups + 2]!]!
    out[outIdx++] = ((a << 2) | (b >>> 4)) & 0xff
    out[outIdx++] = ((b << 4) | (c >>> 2)) & 0xff
  }

  const variant: Base64Variant =
    hasStdSpecial && hasUrlSpecial ? 'mixed' : hasUrlSpecial ? 'url-safe' : 'standard'

  // 重建标准化无空白 Base64（保留原始变体与补齐状态供后续复制/导出）
  const cleanBase64 = encodeBytes(out, {
    urlSafe: variant === 'url-safe',
    padding: true,
    lineWrap: false,
  })

  return {
    ok: true,
    bytes: out,
    cleanBase64,
    variant,
    hadPadding: paddingCount > 0,
    declaredMime: extracted.declaredMime,
    strippedWrapper: extracted.strippedWrapper,
    isPem: extracted.isPem,
  }
}

export function bytesToHex(bytes: Uint8Array, spaced = true): string {
  const parts: string[] = new Array(bytes.length)
  for (let i = 0; i < bytes.length; i++) {
    parts[i] = bytes[i]!.toString(16).padStart(2, '0')
  }
  return spaced ? parts.join(' ') : parts.join('')
}

export function hexToBytes(input: string): { ok: true; bytes: Uint8Array } | { ok: false; error: string } {
  const cleaned = input.replace(/0x/gi, '').replace(/[\s,:-]+/g, '')
  if (!cleaned) return { ok: true, bytes: new Uint8Array(0) }
  if (!/^[0-9a-fA-F]+$/.test(cleaned)) {
    return { ok: false, error: 'Hex 输入包含非法字符（仅支持 0-9、a-f 及空白/分隔符）' }
  }
  if (cleaned.length % 2 !== 0) {
    return { ok: false, error: `Hex 字符数必须为偶数（当前 ${cleaned.length} 位）` }
  }
  const bytes = new Uint8Array(cleaned.length / 2)
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = parseInt(cleaned.slice(i * 2, i * 2 + 2), 16)
  }
  return { ok: true, bytes }
}

export function encodeText(text: string, options: TextCodecOptions = {}): { ok: true; output: string; byteLength: number } | { ok: false; error: string } {
  const { sourceMode = 'utf8', lineByLine = false, urlSafe = false, padding = true, lineWrap = false } = options
  if (!text) return { ok: true, output: '', byteLength: 0 }

  if (lineByLine) {
    const lines = text.split(/\r?\n/)
    let totalBytes = 0
    const out: string[] = []
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]!
      if (!line) {
        out.push('')
        continue
      }
      if (sourceMode === 'hex') {
        const parsed = hexToBytes(line)
        if (!parsed.ok) return { ok: false, error: `第 ${i + 1} 行：${parsed.error}` }
        totalBytes += parsed.bytes.length
        out.push(encodeBytes(parsed.bytes, { urlSafe, padding, lineWrap: false }))
      } else {
        const bytes = utf8Encoder.encode(line)
        totalBytes += bytes.length
        out.push(encodeBytes(bytes, { urlSafe, padding, lineWrap: false }))
      }
    }
    return { ok: true, output: out.join('\n'), byteLength: totalBytes }
  }

  if (sourceMode === 'hex') {
    const parsed = hexToBytes(text)
    if (!parsed.ok) return parsed
    return {
      ok: true,
      output: encodeBytes(parsed.bytes, { urlSafe, padding, lineWrap }),
      byteLength: parsed.bytes.length,
    }
  }

  const bytes = utf8Encoder.encode(text)
  return {
    ok: true,
    output: encodeBytes(bytes, { urlSafe, padding, lineWrap }),
    byteLength: bytes.length,
  }
}

export function decodeText(input: string, options: TextCodecOptions = {}): TextDecodeResult {
  const { sourceMode = 'utf8', lineByLine = false } = options
  if (!input.trim()) {
    return { ok: true, output: '', byteLength: 0 }
  }

  if (lineByLine) {
    const lines = input.split(/\r?\n/)
    let totalBytes = 0
    const out: string[] = []
    let lastVariant: Base64Variant = 'standard'
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]!.trim()
      if (!line) {
        out.push('')
        continue
      }
      const res = decodeToBytes(line)
      if (!res.ok) return { ok: false, output: '', error: `第 ${i + 1} 行：${res.error}`, byteLength: 0 }
      lastVariant = res.variant
      totalBytes += res.bytes.length
      if (sourceMode === 'hex') {
        out.push(bytesToHex(res.bytes, true))
      } else {
        try {
          out.push(utf8DecoderStrict.decode(res.bytes))
        } catch {
          return {
            ok: false,
            output: '',
            error: `第 ${i + 1} 行解码结果为非 UTF-8 二进制数据（${res.bytes.length} B），可切到 Hex 或「Base64 → 文件」查看`,
            isBinary: true,
            byteLength: res.bytes.length,
          }
        }
      }
    }
    return { ok: true, output: out.join('\n'), byteLength: totalBytes, variant: lastVariant }
  }

  const res = decodeToBytes(input)
  if (!res.ok) return { ok: false, output: '', error: res.error, byteLength: 0 }

  if (sourceMode === 'hex') {
    return {
      ok: true,
      output: bytesToHex(res.bytes, true),
      byteLength: res.bytes.length,
      variant: res.variant,
    }
  }

  try {
    const text = utf8DecoderStrict.decode(res.bytes)
    // 含过多 NUL 控制字符通常是二进制文件（如 PNG/PDF）
    let nulCount = 0
    for (let i = 0; i < Math.min(res.bytes.length, 512); i++) {
      if (res.bytes[i] === 0) nulCount++
    }
    if (nulCount > 0) {
      return {
        ok: false,
        output: '',
        error: `解码结果为二进制数据（${formatByteSize(res.bytes.length)}），建议前往「Base64 → 图片 / 文件」预览与保存`,
        isBinary: true,
        byteLength: res.bytes.length,
        variant: res.variant,
      }
    }
    return {
      ok: true,
      output: text,
      byteLength: res.bytes.length,
      variant: res.variant,
    }
  } catch {
    return {
      ok: false,
      output: '',
      error: `解码结果不是有效 UTF-8 文本（${formatByteSize(res.bytes.length)}），建议前往「Base64 → 图片 / 文件」预览与保存`,
      isBinary: true,
      byteLength: res.bytes.length,
      variant: res.variant,
    }
  }
}

/** 经典十六进制转储视图（offset | 16 字节 hex | ASCII） */
export function formatHexDump(bytes: Uint8Array, maxBytes = 256): string {
  const limit = Math.min(bytes.length, maxBytes)
  const lines: string[] = []
  for (let offset = 0; offset < limit; offset += 16) {
    const addr = offset.toString(16).padStart(8, '0')
    let hexLeft = ''
    let hexRight = ''
    let ascii = ''
    for (let j = 0; j < 16; j++) {
      const idx = offset + j
      if (idx < limit) {
        const b = bytes[idx]!
        const h = b.toString(16).padStart(2, '0')
        if (j < 8) hexLeft += (j > 0 ? ' ' : '') + h
        else hexRight += (j > 8 ? ' ' : '') + h
        ascii += b >= 32 && b <= 126 ? String.fromCharCode(b) : '.'
      } else {
        if (j < 8) hexLeft += (j > 0 ? ' ' : '') + '  '
        else hexRight += (j > 8 ? ' ' : '') + '  '
        ascii += ' '
      }
    }
    lines.push(`${addr}  ${hexLeft}  ${hexRight}  |${ascii}|`)
  }
  if (bytes.length > maxBytes) {
    lines.push(`… 共 ${formatByteSize(bytes.length)}，仅展示前 ${maxBytes} 字节`)
  }
  return lines.join('\n')
}

export function formatByteSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

export function countUtf8Bytes(text: string): number {
  return utf8Encoder.encode(text).length
}
