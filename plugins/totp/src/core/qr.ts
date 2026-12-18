import { prepareZXingModule, readBarcodes } from 'zxing-wasm/reader'
import readerWasmUrl from 'zxing-wasm/reader/zxing_reader.wasm?url'
import { prepareZXingModule as prepareWriterModule, writeBarcode } from 'zxing-wasm/writer'
import writerWasmUrl from 'zxing-wasm/writer/zxing_writer.wasm?url'

/**
 * 二维码识别与生成（zxing-cpp 编译成 wasm，全部离线随包）。
 *
 * 为什么不是 jsQR：Google Authenticator 的迁移二维码装了整张账户表，
 * 版本通常在 20 以上、码点密集，jsQR 这类纯 JS 实现在这种码上翻车率明显偏高；
 * zxing-wasm 是 C++ 实现，同一张图通常 50~150ms 出结果。
 *
 * 离线要求：zxing-wasm 默认会去 jsDelivr 拉 wasm，插件必须自带，
 * 因此这里用 `?url` 让 Vite 把 reader / writer wasm 作为独立资源打进 dist，
 * 再以 ArrayBuffer 形式喂给 Emscripten（顺带绕开 instantiateStreaming 的 MIME 坑）。
 * writer 仅在打开导出二维码时按需初始化，不拖慢插件启动。
 */

type ReaderOverrides = NonNullable<Parameters<typeof prepareZXingModule>[0]>['overrides']
type WriterOverrides = NonNullable<Parameters<typeof prepareWriterModule>[0]>['overrides']

let readerInitPromise: Promise<void> | null = null
let writerInitPromise: Promise<void> | null = null

/** 预热解码引擎（进页面就可以调，等真正截图时已经热好） */
export function warmupQr(): Promise<void> {
  readerInitPromise ??= (async () => {
    const res = await fetch(readerWasmUrl)
    if (!res.ok) throw new Error(`解码引擎资源缺失：HTTP ${res.status}`)
    const wasmBinary = await res.arrayBuffer()
    await prepareZXingModule({
      overrides: { wasmBinary, locateFile: () => readerWasmUrl } as ReaderOverrides,
      fireImmediately: true,
    })
  })().catch((err) => {
    readerInitPromise = null
    throw err
  })
  return readerInitPromise
}

/** 按需预热二维码生成引擎（导出迁移/单账户二维码时调用） */
export function warmupQrWriter(): Promise<void> {
  writerInitPromise ??= (async () => {
    const res = await fetch(writerWasmUrl)
    if (!res.ok) throw new Error(`二维码生成引擎资源缺失：HTTP ${res.status}`)
    const wasmBinary = await res.arrayBuffer()
    await prepareWriterModule({
      overrides: { wasmBinary, locateFile: () => writerWasmUrl } as WriterOverrides,
      fireImmediately: true,
    })
  })().catch((err) => {
    writerInitPromise = null
    throw err
  })
  return writerInitPromise
}

export interface QrHit {
  text: string
  /** 码在图片中的大致位置，多码时用来排序 */
  x: number
  y: number
}

const READ_OPTIONS = {
  formats: ['QRCode'] as const,
  tryHarder: true,
  tryRotate: true,
  tryInvert: true,
  tryDownscale: true,
  maxNumberOfSymbols: 8,
}

async function readAll(input: Blob | ImageData): Promise<QrHit[]> {
  const results = await readBarcodes(input as Blob, READ_OPTIONS as never)
  const hits: QrHit[] = []
  const seen = new Set<string>()
  for (const r of results) {
    if (!r.text) continue
    if ('isValid' in r && r.isValid === false) continue
    if (seen.has(r.text)) continue
    seen.add(r.text)
    const pos = (r as { position?: { topLeft?: { x: number; y: number } } }).position
    hits.push({ text: r.text, x: pos?.topLeft?.x ?? 0, y: pos?.topLeft?.y ?? 0 })
  }
  hits.sort((a, b) => a.y - b.y || a.x - b.x)
  return hits
}

interface LoadedImage {
  source: CanvasImageSource
  width: number
  height: number
  dispose: () => void
}

/** 跨浏览器/WebView 解码图片：优先 createImageBitmap，失败时降级 HTMLImageElement（兼容 SVG / 部分 BMP 与 WebP） */
async function loadImage(blob: Blob): Promise<LoadedImage> {
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(blob)
      if (bitmap.width > 0 && bitmap.height > 0) {
        return {
          source: bitmap,
          width: bitmap.width,
          height: bitmap.height,
          dispose: () => bitmap.close?.(),
        }
      }
      bitmap.close?.()
    } catch {
      /* 继续走 <img> 兜底 */
    }
  }

  return await new Promise<LoadedImage>((resolve, reject) => {
    const url = URL.createObjectURL(blob)
    const img = new Image()
    img.onload = () => {
      URL.revokeObjectURL(url)
      const width = img.naturalWidth || img.width
      const height = img.naturalHeight || img.height
      if (!width || !height) {
        reject(new Error('无法读取图片尺寸，请确认文件未损坏'))
        return
      }
      resolve({ source: img, width, height, dispose: () => undefined })
    }
    img.onerror = () => {
      URL.revokeObjectURL(url)
      reject(new Error('无法解析这张图片（格式不受当前系统支持或文件已损坏）'))
    }
    img.src = url
  })
}

/**
 * 将图片画到纯白底 + 白色静区留白的 canvas 上：
 *  1. 解决透明底 PNG 二维码（黑码 + 透明背景）在未填充 canvas 上全黑无法识别的经典坑；
 *  2. 解决紧贴码边缘截图缺少 quiet zone（静区）导致定位失败的问题。
 */
function drawPaddedImageData(
  img: LoadedImage,
  targetW: number,
  targetH: number,
  pad: number,
  smooth: boolean,
): ImageData {
  const w = Math.max(1, Math.round(targetW))
  const h = Math.max(1, Math.round(targetH))
  const canvas = document.createElement('canvas')
  canvas.width = w + pad * 2
  canvas.height = h + pad * 2
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  if (!ctx) throw new Error('无法创建绘图上下文')
  ctx.fillStyle = 'white'
  ctx.fillRect(0, 0, canvas.width, canvas.height)
  ctx.imageSmoothingEnabled = smooth
  ctx.drawImage(img.source, pad, pad, w, h)
  return ctx.getImageData(0, 0, canvas.width, canvas.height)
}

/** 把图片按最长边缩放后绘制到白底 canvas，返回 ImageData */
export async function blobToImageData(blob: Blob, maxSide = 2400, pad = 32): Promise<ImageData> {
  const img = await loadImage(blob)
  try {
    const scale = Math.min(1, maxSide / Math.max(img.width, img.height))
    return drawPaddedImageData(img, img.width * scale, img.height * scale, pad, true)
  } finally {
    img.dispose()
  }
}

/** 放大一版：小截图里的二维码用邻近插值放大并补白边后再识别，命中率更高 */
export async function blobToImageDataScaled(blob: Blob, side: number, pad = 48): Promise<ImageData> {
  const img = await loadImage(blob)
  try {
    const scale = side / Math.max(img.width, img.height)
    return drawPaddedImageData(img, img.width * scale, img.height * scale, pad, false)
  } finally {
    img.dispose()
  }
}

export interface DecodeOutcome {
  hits: QrHit[]
  /** 尝试次数，用于 UI 反馈 */
  attempts: number
  /** 图片尺寸，用于提示 */
  size: string
}

/**
 * 多轮识别：
 *  1. 原始 Blob 直传 zxing（失败不中断，兼容 BMP / WebP / SVG / 透明 PNG）；
 *  2. 白底 + 留白静区（≤ 2000px）—— 救透明 PNG、无白边紧裁图与各种系统截图；
 *  3. 小图（< 900px）无锯齿放大到 1400px；大图（> 1200px）降采样到 1000px 救高分屏截屏。
 */
export async function decodeQrFromBlob(blob: Blob): Promise<DecodeOutcome> {
  await warmupQr()
  let attempts = 0
  let size = ''

  const tryOnce = async (input: Blob | ImageData): Promise<QrHit[]> => {
    attempts++
    try {
      return await readAll(input)
    } catch {
      return []
    }
  }

  // 第一轮：原始文件直接交给 zxing（内部解码器失败时静默转下一轮）
  let hits = await tryOnce(blob)
  if (hits.length) return { hits, attempts, size }

  const img = await loadImage(blob)
  try {
    size = `${img.width}×${img.height}`
    const maxDim = Math.max(img.width, img.height)

    // 第二轮：白底 + 静区留白（<= 2000px）
    const s2 = Math.min(1, 2000 / maxDim)
    hits = await tryOnce(drawPaddedImageData(img, img.width * s2, img.height * s2, 32, true))
    if (hits.length) return { hits, attempts, size }

    // 第三轮：小图放大（邻近采样保留锐利模块边缘）
    if (maxDim < 900) {
      const s3 = 1400 / maxDim
      hits = await tryOnce(drawPaddedImageData(img, img.width * s3, img.height * s3, 48, false))
      if (hits.length) return { hits, attempts, size }
    }

    // 第四轮：高分屏大图降采样（救 4K 整屏截图里的小码）
    if (maxDim > 1200) {
      const s4 = 1000 / maxDim
      hits = await tryOnce(drawPaddedImageData(img, img.width * s4, img.height * s4, 32, true))
      if (hits.length) return { hits, attempts, size }
    }

    return { hits: [], attempts, size }
  } finally {
    img.dispose()
  }
}

/** 摄像头取帧识别 */
export async function decodeQrFromVideo(video: HTMLVideoElement): Promise<QrHit[]> {
  await warmupQr()
  const w = video.videoWidth
  const h = video.videoHeight
  if (!w || !h) return []
  const canvas = document.createElement('canvas')
  canvas.width = w
  canvas.height = h
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  if (!ctx) return []
  ctx.fillStyle = 'white'
  ctx.fillRect(0, 0, w, h)
  ctx.drawImage(video, 0, 0, w, h)
  return readAll(ctx.getImageData(0, 0, w, h))
}

/* --------------------------------------------------------------- 二维码生成 */

export interface GeneratedQr {
  svg: string
  pngBlob: Blob
}

async function svgToPngBlob(svg: string, size: number): Promise<Blob> {
  const svgBlob = new Blob([svg], { type: 'image/svg+xml;charset=utf-8' })
  const img = await loadImage(svgBlob)
  try {
    const canvas = document.createElement('canvas')
    canvas.width = size
    canvas.height = size
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('无法创建绘图上下文')
    ctx.fillStyle = 'white'
    ctx.fillRect(0, 0, size, size)
    ctx.imageSmoothingEnabled = false
    ctx.drawImage(img.source, 0, 0, size, size)
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('PNG 编码失败'))), 'image/png')
    })
  } finally {
    img.dispose()
  }
}

/**
 * zxing-wasm/writer 输出的 SVG 只有 width/height 属性而没有 viewBox，
 * 放进固定尺寸容器做 CSS width:100% 缩放时会直接裁成左上角 1/4。
 * 自动补齐 viewBox 确保任意容器下都完整缩放、锐利可扫。
 */
export function normalizeQrSvg(svg: string): string {
  if (!svg || /\bviewBox=/i.test(svg)) return svg
  return svg.replace(/<svg\b([^>]*)>/i, (full, attrs: string) => {
    const w = /\bwidth=["']?(\d+(?:\.\d+)?)/i.exec(attrs)?.[1]
    const h = /\bheight=["']?(\d+(?:\.\d+)?)/i.exec(attrs)?.[1]
    if (!w || !h) return full
    const cleaned = attrs
      .replace(/\s+\bwidth=["'][^"']*["']/gi, '')
      .replace(/\s+\bheight=["'][^"']*["']/gi, '')
    return `<svg${cleaned} viewBox="0 0 ${w} ${h}" shape-rendering="crispEdges">`
  })
}

/** 离线生成二维码（同时返回用于高清预览的 SVG 与用于保存的 PNG Blob） */
export async function generateQrCode(text: string, size = 512): Promise<GeneratedQr> {
  await warmupQrWriter()
  const out = await writeBarcode(text, {
    format: 'QRCode',
    options: 'ecLevel=M',
    scale: -Math.max(256, Math.min(1024, Math.round(size))),
    addQuietZones: true,
  })
  if (out.error) throw new Error(`生成二维码失败：${out.error}`)
  if (!out.svg && !out.image) throw new Error('生成二维码失败：输出为空')
  const svg = normalizeQrSvg(out.svg)
  const pngBlob = out.image ?? (await svgToPngBlob(svg, size))
  return { svg, pngBlob }
}
