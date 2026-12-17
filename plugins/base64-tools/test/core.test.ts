import assert from 'node:assert/strict'
import {
  bytesToHex,
  decodeText,
  decodeToBytes,
  encodeBytes,
  encodeText,
  extractBase64Payload,
  formatByteSize,
  formatHexDump,
  hexToBytes,
} from '../src/core/base64'
import { buildSnippet, detectFileType, sniffMagicMime, suggestFilename } from '../src/core/sniff'
import { classifySeed, decodeBasicAuth, encodeBasicAuth, parseJwt } from '../src/core/inspect'

let passed = 0
let failed = 0

function test(name: string, fn: () => void) {
  try {
    fn()
    passed++
    console.log(`  ✓ ${name}`)
  } catch (err) {
    failed++
    console.error(`  ✗ ${name}`)
    console.error('   ', err instanceof Error ? err.message : err)
  }
}

console.log('base64-tools 核心逻辑测试')

test('字节数组标准编码与解码往返（含空/1/2/3字节边界与大数据）', () => {
  assert.equal(encodeBytes(new Uint8Array(0)), '')

  for (const text of ['a', 'ab', 'abc', 'hello world', '你好，Chassis 🚀']) {
    const raw = new TextEncoder().encode(text)
    const encoded = encodeBytes(raw)
    const decoded = decodeToBytes(encoded)
    assert.equal(decoded.ok, true)
    if (decoded.ok) {
      assert.deepEqual(decoded.bytes, raw)
      assert.equal(decoded.variant, 'standard')
    }
  }

  // 128 KB 随机模式字节：覆盖多分块拼接边界
  const big = new Uint8Array(128 * 1024 + 5)
  for (let i = 0; i < big.length; i++) big[i] = (i * 31 + 17) & 0xff
  const b64 = encodeBytes(big)
  const back = decodeToBytes(b64)
  assert.equal(back.ok, true)
  if (back.ok) assert.deepEqual(back.bytes, big)
})

test('URL-Safe、去填充与 MIME 76 字符折行', () => {
  const bytes = new Uint8Array([0xfb, 0xff, 0xfe, 0x01])
  const std = encodeBytes(bytes, { urlSafe: false, padding: true })
  assert.equal(std, '+//+AQ==')

  const url = encodeBytes(bytes, { urlSafe: true, padding: false })
  assert.equal(url, '-__-AQ')
  assert.equal(url.includes('+'), false)
  assert.equal(url.includes('/'), false)
  assert.equal(url.includes('='), false)

  const dec = decodeToBytes(url)
  assert.equal(dec.ok, true)
  if (dec.ok) {
    assert.deepEqual(dec.bytes, bytes)
    assert.equal(dec.variant, 'url-safe')
    assert.equal(dec.hadPadding, false)
  }

  const wrapped = encodeBytes(new Uint8Array(120).fill(0x41), { lineWrap: true })
  const lines = wrapped.split('\n')
  assert.equal(lines[0]!.length, 76)
  assert.equal(lines.length, 3)
  const decWrapped = decodeToBytes(wrapped)
  assert.equal(decWrapped.ok, true)
  if (decWrapped.ok) assert.equal(decWrapped.bytes.length, 120)
})

test('智能剥离 Data URI、HTML、CSS、Markdown、JSON 与 PEM 包裹', () => {
  const pngB64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='

  const d1 = extractBase64Payload(`data:image/png;base64,${pngB64}`)
  assert.equal(d1.declaredMime, 'image/png')
  assert.equal(d1.payload, pngB64)

  const d2 = extractBase64Payload(`<img src="data:image/png;base64,${pngB64}" alt="x" />`)
  assert.equal(d2.declaredMime, 'image/png')
  assert.equal(d2.payload, pngB64)

  const d3 = extractBase64Payload(`background-image: url("data:image/png;base64,${pngB64}");`)
  assert.equal(d3.declaredMime, 'image/png')
  assert.equal(d3.payload, pngB64)

  const d4 = extractBase64Payload(`![pixel](data:image/png;base64,${pngB64})`)
  assert.equal(d4.declaredMime, 'image/png')
  assert.equal(d4.payload, pngB64)

  const d5 = extractBase64Payload(`-----BEGIN CERTIFICATE-----\nSGVsbG8=\n-----END CERTIFICATE-----`)
  assert.equal(d5.isPem, true)
  const dec5 = decodeToBytes(d5.payload)
  assert.equal(dec5.ok, true)
  if (dec5.ok) assert.equal(new TextDecoder().decode(dec5.bytes), 'Hello')
})

test('非法 Base64 精准定位错误字符与截断长度', () => {
  const badChar = decodeToBytes('SGVs@G8=')
  assert.equal(badChar.ok, false)
  if (!badChar.ok) {
    assert.equal(badChar.offset, 4)
    assert.equal(badChar.char, '@')
  }

  const badLen = decodeToBytes('ABCDE')
  assert.equal(badLen.ok, false)

  const badPad = decodeToBytes('SGVs=bG8=')
  assert.equal(badPad.ok, false)
})

test('文本 / Hex / 按行批处理编解码', () => {
  const enc = encodeText('第一行\n第二行', { lineByLine: true })
  assert.equal(enc.ok, true)
  if (enc.ok) {
    const lines = enc.output.split('\n')
    assert.equal(lines.length, 2)
    const dec = decodeText(enc.output, { lineByLine: true })
    assert.equal(dec.ok, true)
    assert.equal(dec.output, '第一行\n第二行')
  }

  const hexEnc = encodeText('89 50 4e 47', { sourceMode: 'hex' })
  assert.equal(hexEnc.ok, true)
  if (hexEnc.ok) {
    assert.equal(hexEnc.output, 'iVBORw==')
    const hexDec = decodeText(hexEnc.output, { sourceMode: 'hex' })
    assert.equal(hexDec.ok, true)
    assert.equal(hexDec.output, '89 50 4e 47')
  }

  // 二进制 PNG 进 UTF-8 文本解码应标记 isBinary
  const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00])
  const binDec = decodeText(encodeBytes(pngBytes), { sourceMode: 'utf8' })
  assert.equal(binDec.ok, false)
  assert.equal(binDec.isBinary, true)

  const h = hexToBytes('0xde, 0xad:be-ef')
  assert.equal(h.ok, true)
  if (h.ok) assert.equal(bytesToHex(h.bytes, false), 'deadbeef')
})

test('文件头魔数嗅探与片段生成', () => {
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13])
  assert.equal(sniffMagicMime(png), 'image/png')

  const pdf = new TextEncoder().encode('%PDF-1.7\n')
  assert.equal(sniffMagicMime(pdf), 'application/pdf')

  const svg = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"></svg>')
  const svgInfo = detectFileType(svg)
  assert.equal(svgInfo.mime, 'image/svg+xml')
  assert.equal(svgInfo.previewableImage, true)
  assert.equal(svgInfo.previewableText, true)
  assert.equal(suggestFilename(svgInfo, 'icon'), 'icon.svg')

  const html = buildSnippet('html', 'AAA=', 'image/png', { name: 'a.png', width: 32, height: 32 })
  assert.equal(html, '<img src="data:image/png;base64,AAA=" alt="a.png" width="32" height="32" />')
  assert.equal(buildSnippet('css', 'AAA=', 'image/png'), 'background-image: url("data:image/png;base64,AAA=");')
  assert.equal(buildSnippet('markdown', 'AAA=', 'image/png', { name: 'logo' }), '![logo](data:image/png;base64,AAA=)')
})

test('JWT 解析、过期状态与 Basic Auth 互转', () => {
  const jwt =
    'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkFsaWNlIiwiaWF0IjoxNzAwMDAwMDAwLCJleHAiOjE4MDAwMDAwMDB9.dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk'
  const valid = parseJwt(`Bearer ${jwt}`, 1750000000 * 1000)
  assert.equal(valid.ok, true)
  if (valid.ok) {
    assert.equal(valid.alg, 'HS256')
    assert.equal(valid.status, 'valid')
    assert.equal(valid.payload.name, 'Alice')
    assert.equal(valid.times.length, 2)
  }

  const expired = parseJwt(jwt, 1900000000 * 1000)
  assert.equal(expired.ok, true)
  if (expired.ok) assert.equal(expired.status, 'expired')

  const auth = encodeBasicAuth('admin', 's3cr:et')
  assert.equal(auth.header, `Authorization: Basic ${auth.token}`)
  const back = decodeBasicAuth(auth.header)
  assert.equal(back.ok, true)
  if (back.ok) {
    assert.equal(back.username, 'admin')
    assert.equal(back.password, 's3cr:et')
  }
})

test('启动台搜索词智能分流与 Hex Dump', () => {
  assert.equal(classifySeed('data:image/png;base64,iVBORw==')?.tab, 'b64-to-file')
  assert.equal(
    classifySeed('eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc')?.tab,
    'inspector',
  )
  assert.equal(classifySeed('/Users/demo/pic.png')?.tab, 'file-to-b64')
  assert.equal(classifySeed('C:\\Users\\demo\\pic.png')?.tab, 'file-to-b64')
  assert.deepEqual(classifySeed('b64 hello'), { tab: 'text', direction: 'encode', payload: 'hello' })
  assert.deepEqual(classifySeed('b64d aGVsbG8='), { tab: 'text', direction: 'decode', payload: 'aGVsbG8=' })
  assert.equal(classifySeed('base64'), null)

  const dump = formatHexDump(new Uint8Array([0x48, 0x69, 0x00, 0x21]), 16)
  assert.equal(dump.includes('48 69 00 21'), true)
  assert.equal(dump.includes('|Hi.!'), true)
  assert.equal(formatByteSize(1536), '1.5 KB')
})

console.log(`结果：通过 ${passed}，失败 ${failed}`)
if (failed > 0) process.exit(1)
