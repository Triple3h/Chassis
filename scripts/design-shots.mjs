#!/usr/bin/env node
/**
 * 设计走查截图：真实内核 + 真实 UI，从托盘入口「检查更新…」打开更新页（internal-store:updates）。
 *
 * 为什么不是搜索「更新」：该命令在清单里是 `hidden: true` —— 首页不占格、搜索也搜不到，
 * 固定入口只有托盘 / 齿轮。浏览器里没有托盘，所以本脚本起一个**带假壳的内核**
 * （stdio JSON-RPC），发壳同款的 `tray/menu {id:"app-update"}`，让内核走它自己的真实链路
 * 去 invoke、去广播 `ui/openView`。插件页仍在启动台的 iframe 里打开，`isLauncher()` 不是绕过的。
 *
 * 零依赖：Node 22 自带 fetch + WebSocket，直接说 CDP 给系统 Edge（不下载 Chromium）。
 *
 *   pnpm dev                          # 只要 UI dev server（3333）；内核由脚本自起
 *   pnpm design:shots                 # 浅/深两套，输出 design/shots/*-after.png
 *   pnpm design:shots -- --tag before
 *   pnpm design:shots -- --entry search --query 密码库 --title 密码库 --prefix keepass \
 *     --data-root /tmp/chassis-keepass-shots/data --unlock-password demo-pass
 */
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')

function arg(name, fallback) {
  const index = process.argv.indexOf(`--${name}`)
  return index >= 0 ? process.argv[index + 1] : fallback
}

const tag = arg('tag', 'after')
const outDir = path.resolve(repoRoot, arg('out', 'design/shots'))
const uiBase = arg('ui', 'http://127.0.0.1:3333')
const kernelBin = path.join(repoRoot, 'target', process.platform === 'win32' ? 'release/launcher-kernel.exe' : 'release/launcher-kernel')
const edgeBin = process.env.EDGE_BIN ?? '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge'
const debugPort = Number(arg('port', '9333'))
/** 入口：tray = 托盘「检查更新…」；search = 在启动台搜索并点开（可搜索插件用） */
const entryMode = arg('entry', 'tray')
const query = arg('query', '更新')
const title = arg('title', '更新')
const prefix = arg('prefix', '')
/** 固定数据根：需要预热密码库等状态时传它；不传则用一次性的临时目录 */
const fixedDataRoot = arg('data-root', '')
const unlockPassword = arg('unlock-password', '')
const themes = arg('themes', 'light,dark').split(',')
/** hosts = Hosts 管家这类只读页：截主界面即可 */
const scene = arg('scene', '')

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

let kernelProc = null

/** 假壳：应答内核发来的原语请求；app.info 给真实形状（开发态不可自更新）。 */
function startKernel() {
  const dataRoot = fixedDataRoot || fs.mkdtempSync(path.join(os.tmpdir(), 'chassis-shots-data-'))
  const proc = spawn(
    kernelBin,
    ['--data-root', dataRoot, '--builtin-plugins', path.join(repoRoot, 'plugins'), '--ui-dev', uiBase],
    { stdio: ['pipe', 'pipe', 'pipe'] },
  )
  let ready = null
  let stderr = ''
  proc.stderr.setEncoding('utf8')
  proc.stderr.on('data', (chunk) => {
    stderr += chunk
    const match = /内核就绪：UI http:\/\/127\.0\.0\.1:(\d+)/.exec(chunk)
    if (match && ready) ready(`http://127.0.0.1:${match[1]}`)
  })

  let buffer = ''
  proc.stdout.setEncoding('utf8')
  proc.stdout.on('data', (chunk) => {
    buffer += chunk
    let index
    while ((index = buffer.indexOf('\n')) >= 0) {
      const line = buffer.slice(0, index)
      buffer = buffer.slice(index + 1)
      let message = null
      try {
        message = JSON.parse(line)
      } catch {
        continue
      }
      if (!message?.id) continue
      const method = String(message.method ?? '')
      const result =
        method === 'app.info'
          ? { shellVersion: '0.1.23', shellHotVersion: '0.1.0', platform: 'macos', arch: 'arm64', bundlePath: null, canSelfUpdate: false, kernelSwap: true }
          : method === 'window.isVisible'
            ? { ok: true, visible: true }
            : method === 'window.bounds'
              ? { ok: true, x: 0, y: 0, width: 1000, height: 720 }
              : { ok: true }
      proc.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: message.id, result })}\n`)
    }
  })

  const url = new Promise((resolve, reject) => {
    ready = resolve
    proc.on('exit', (code) => reject(new Error(`内核实例退出（code ${code}）：${stderr.slice(-400)}`)))
    setTimeout(() => reject(new Error('内核实例 20s 未就绪')), 20000)
  })

  return {
    url,
    tray(id) {
      proc.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'tray/menu', params: { id } })}\n`)
    },
    stop() {
      proc.kill('SIGTERM')
      setTimeout(() => proc.kill('SIGKILL'), 3500).unref()
      if (!fixedDataRoot) fs.rmSync(dataRoot, { recursive: true, force: true })
    },
  }
}

class CDP {
  constructor(url) {
    this.url = url
    this.id = 0
    this.pending = new Map()
    this.listeners = new Map()
  }

  async open() {
    this.ws = new WebSocket(this.url)
    await new Promise((resolve, reject) => {
      this.ws.addEventListener('open', resolve, { once: true })
      this.ws.addEventListener('error', reject, { once: true })
    })
    this.ws.addEventListener('message', (event) => {
      const message = JSON.parse(event.data)
      if (message.id) {
        const pending = this.pending.get(message.id)
        if (!pending) return
        this.pending.delete(message.id)
        if (message.error) pending.reject(new Error(`${pending.method}: ${message.error.message}`))
        else pending.resolve(message.result)
        return
      }
      for (const handler of this.listeners.get(message.method) ?? []) handler(message.params)
    })
  }

  send(method, params = {}) {
    const id = ++this.id
    this.ws.send(JSON.stringify({ id, method, params }))
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject, method }))
  }

  close() {
    this.ws?.close()
  }
}

async function edgeTargets(port) {
  for (let i = 0; i < 100; i += 1) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`)
      if (res.ok) return await res.json()
    } catch {
      /* 等调试端口 */
    }
    await sleep(100)
  }
  throw new Error(`Edge 调试端口 ${port} 未就绪`)
}

async function patchTheme(kernel, theme) {
  const res = await fetch(`${kernel}/api/config`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ theme }),
  })
  if (!res.ok) throw new Error(`切换主题失败：${res.status}`)
}

async function evaluate(cdp, expression, contextId) {
  const result = await cdp.send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
    ...(contextId ? { contextId } : {}),
  })
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? 'evaluate 失败')
  return result.result.value
}

async function waitFor(cdp, expression, { timeout = 20000, interval = 100, contextId } = {}) {
  const deadline = Date.now() + timeout
  while (Date.now() < deadline) {
    try {
      const value = await evaluate(cdp, expression, contextId)
      if (value) return value
    } catch {
      /* 文档切换期可以失败 */
    }
    await sleep(interval)
  }
  return null
}

function flattenFrames(node, out = []) {
  out.push(node.frame)
  for (const child of node.childFrames ?? []) flattenFrames(child, out)
  return out
}

async function pluginFrame(cdp) {
  for (let i = 0; i < 200; i += 1) {
    const tree = await cdp.send('Page.getFrameTree')
    const frame = flattenFrames(tree.frameTree).find((item) => /sid=/.test(item.url) && item.parentId)
    if (frame) return frame
    await sleep(100)
  }
  throw new Error('没有等到插件 iframe（托盘入口没走通？）')
}

async function shot(cdp, file, rect) {
  const { data } = await cdp.send('Page.captureScreenshot', {
    format: 'png',
    fromSurface: true,
    captureBeyondViewport: false,
    clip: { x: rect.x, y: rect.y, width: rect.width, height: rect.height, scale: 1 },
  })
  fs.writeFileSync(file, Buffer.from(data, 'base64'))
}

function shotName(theme, state) {
  const middle = prefix ? `${prefix}-` : ''
  return path.join(outDir, `${theme}-${middle}${state}-${tag}.png`)
}

async function openEntry(cdp) {
  if (entryMode === 'tray') {
    kernelProc.tray(arg('tray-id', 'app-update'))
    return
  }
  await evaluate(cdp, `document.querySelector('.search-input').focus()`)
  await cdp.send('Input.insertText', { text: query })
  await sleep(800)
  const clicked = await evaluate(
    cdp,
    `(() => {
      const hit = [...document.querySelectorAll('.grid-item')].find((el) => (el.querySelector('.grid-name')?.textContent ?? '').includes(${JSON.stringify(title)}))
      if (!hit) return false
      hit.click()
      return true
    })()`,
  )
  if (!clicked) {
    const names = await evaluate(cdp, `[...document.querySelectorAll('.grid-name')].map((el) => el.textContent).slice(0, 12)`)
    throw new Error(`搜索结果里没有「${title}」：${JSON.stringify(names)}`)
  }
}

async function unlockVault(cdp, context) {
  if (!unlockPassword) return false
  const filled = await evaluate(
    cdp,
    `(() => {
      const el = document.querySelector('#master-password')
      if (!el) return false
      el.value = ${JSON.stringify(unlockPassword)}
      el.dispatchEvent(new Event('input', { bubbles: true }))
      return true
    })()`,
    context,
  )
  if (!filled) return false
  await sleep(200)
  await evaluate(cdp, `document.querySelector('form button[type=submit]')?.click()`, context)
  const ok = await waitFor(
    cdp,
    `(() => { const t = document.body.innerText; return !t.includes('解锁密码库') && (t.includes('新建条目') || t.includes('条')) })()`,
    { timeout: 45000, contextId: context },
  )
  if (!ok) {
    const text = await evaluate(cdp, 'document.body.innerText.slice(0, 600)', context)
    console.warn('· 解锁未完成：' + String(text).replace(/\s+/g, ' ').slice(0, 300))
  }
  return !!ok
}

async function capture(cdp, kernel, theme) {
  await patchTheme(kernel, theme)
  await cdp.send('Page.navigate', { url: `${uiBase}/?kernel=${kernel}` })
  const hasInput = await waitFor(cdp, `!!document.querySelector('.search-input')`, { timeout: 15000 })
  if (!hasInput) throw new Error('启动台 UI 没有加载出来（先跑 pnpm dev:ui / pnpm dev）')
  await sleep(500)
  await openEntry(cdp)

  const frame = await pluginFrame(cdp)
  const { executionContextId: context } = await cdp.send('Page.createIsolatedWorld', {
    frameId: frame.id,
    worldName: 'design-shots',
    grantUniveralAccess: true,
  })

  const mode = await waitFor(
    cdp,
    `(() => {
      const t = document.body.innerText
      if (t.includes('请在启动台中打开此页')) return 'outside'
      if (${JSON.stringify(scene)} === 'page' && t.trim().length > 4) return 'page'
      if (t.includes('解锁密码库')) return 'locked'
      if (t.includes('正在检查更新')) return ''
      if (t.includes('插件 · 共') || t.includes('没有可展示') || t.includes('无法检查更新')) return 'update'
      if (t.includes('双重验证器')) return 'totp'
      if (t.includes('新建条目') || t.includes('条')) return 'unlocked'
      return ''
    })()`,
    { timeout: 30000, contextId: context },
  )
  if (!mode) throw new Error('插件页没有进入可截图状态')
  if (mode === 'outside') throw new Error('页面在宿主外打开：检查入口链路')

  const probe = () =>
    evaluate(
      cdp,
      `(() => {
        const text = document.body.innerText
        return {
          text: text.slice(0, 1200),
          updates: text.includes('有新版本'),
          notes: !!document.querySelector('ul li ul'),
          error: text.includes('无法检查更新'),
          rows: document.querySelectorAll('.kdbx-row, li').length,
          fontSizes: [...new Set([...document.querySelectorAll('h1, h2, p, span, button, input, label')].map((el) => getComputedStyle(el).fontSize))].sort(),
        }
      })()`,
      context,
    )

  const rect = async () => {
    const value = await evaluate(
      cdp,
      `(() => { const f = document.querySelector('iframe.plugin-frame'); if (!f) return null; const r = f.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height }; })()`,
    )
    if (!value || value.width < 50 || value.height < 50) throw new Error('iframe 尺寸异常')
    return value
  }

  const results = []
  const save = async (state) => {
    const file = shotName(theme, state)
    await shot(cdp, file, await rect())
    results.push({ theme, state, file, probe: await probe() })
  }

  const selectDemo = () =>
    evaluate(
      cdp,
      `(() => { const row = [...document.querySelectorAll('.kdbx-row')].find((el) => el.textContent.includes('GitHub')); row?.click(); return !!row })()`,
      context,
    )

  if (mode === 'locked') {
    await save('locked')
    if (await unlockVault(cdp, context)) {
      await sleep(800)
      await save('vault')
      if (await selectDemo()) {
        await sleep(600)
        await save('detail')
      }
    }
    return results
  }

  if (mode === 'page') {
    await sleep(1200)
    await save('main')
    return results
  }

  if (mode === 'totp') {
    await waitFor(
      cdp,
      `(() => { const t = document.body.innerText; return !t.includes('加载中') && (t.includes('个账户') || t.includes('还没有账户')) })()`,
      { timeout: 20000, contextId: context },
    )
    await sleep(700)
    await save('main')
    return results
  }

  if (mode === 'unlocked' && scene === 'hosts') {
    // 启动台会把查询词透传成插件过滤条件；截图要完整列表：先清宿主搜索框（停止透传），再清插件过滤
    await evaluate(
      cdp,
      `(() => { const el = document.querySelector('.search-input'); if (!el) return false; el.value = ''; el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`,
    )
    for (let attempt = 0; attempt < 6; attempt += 1) {
      await evaluate(
        cdp,
        `(() => { const el = document.querySelector('input.launcher-input'); if (!el) return false; el.value = ''; el.dispatchEvent(new Event('input', { bubbles: true })); return true })()`,
        context,
      )
      await sleep(400)
      const filtered = await evaluate(
        cdp,
        `(() => { const el = document.querySelector('input.launcher-input'); return (el?.value ?? '') !== '' || document.body.innerText.includes('正在过滤') })()`,
        context,
      )
      if (!filtered) break
    }
    await waitFor(
      cdp,
      `(() => { const t = document.body.innerText; return !t.includes('正在读取') && (t.includes('块 ·') || t.includes('与磁盘一致')) })()`,
      { timeout: 20000, contextId: context },
    )
    await sleep(600)
    await save('main')
    return results
  }

  if (mode === 'unlocked') {
    await sleep(500)
    await save('vault')
    if (await selectDemo()) {
      await sleep(600)
      await save('detail')
    }
    return results
  }

  await waitFor(
    cdp,
    `(() => { const t = document.body.innerText; return !t.includes('检查中…') && (t.includes('已是最新') || t.includes('没查到最新版本') || t.includes('有新版本') || t.includes('开发态')); })()`,
    { timeout: 25000, contextId: context },
  )
  const state = await probe()
  await save('ready')
  if (state.updates) await save('updates')
  return results
}

async function main() {
  fs.mkdirSync(outDir, { recursive: true })
  if (!fs.existsSync(edgeBin)) throw new Error(`找不到 Edge：${edgeBin}（可用 EDGE_BIN 覆盖）`)
  if (!fs.existsSync(kernelBin)) throw new Error(`找不到内核二进制：${kernelBin}（先 pnpm build:kernel）`)

  kernelProc = startKernel()
  const kernel = await kernelProc.url

  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'chassis-shots-'))
  const edge = spawn(
    edgeBin,
    [
      '--headless=new',
      `--remote-debugging-port=${debugPort}`,
      `--user-data-dir=${profile}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-extensions',
      '--hide-scrollbars',
      '--force-device-scale-factor=2',
      '--window-size=1000,720',
      'about:blank',
    ],
    { stdio: 'ignore' },
  )

  let cdp = null
  try {
    const targets = await edgeTargets(debugPort)
    const page = targets.find((target) => target.type === 'page')
    if (!page) throw new Error('没有可用的页面目标')
    cdp = new CDP(page.webSocketDebuggerUrl)
    await cdp.open()
    await cdp.send('Page.enable')
    await cdp.send('Runtime.enable')
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1000, height: 720, deviceScaleFactor: 2, mobile: false })

    const all = []
    for (const theme of themes) all.push(...(await capture(cdp, kernel, theme)))

    for (const item of all) {
      console.log(
        `✓ ${path.relative(repoRoot, item.file)}  rows=${item.probe.rows} updates=${item.probe.updates} notes=${item.probe.notes} error=${item.probe.error} sizes=${item.probe.fontSizes.join('/')}`,
      )
    }
    if (entryMode === 'tray') {
      if (!all.some((item) => item.probe.updates)) console.log('· 可更新项状态不可达（索引没有比已装更新的版本），未伪造')
      if (!all.some((item) => item.probe.notes)) console.log('· 长 notes 状态不可达（没有可更新项携带 notes），未伪造')
      console.log('· idle / checking 是瞬时过渡态（onMounted 立即 check），不单独截图')
    } else if (scene === 'page') {
      console.log('· 已截：插件主界面（空数据根，无本机数据）')
    } else if (scene === 'totp') {
      console.log('· 已截：账户列表主界面；对话框 / 解锁页 / 过滤态未截')
    } else {
      console.log('· 已截：锁定页 / 解锁后主界面 / 选中条目详情；对话框与报警页未触发')
    }
  } finally {
    cdp?.close()
    edge.kill('SIGTERM')
    kernelProc.stop()
    await sleep(300)
    fs.rmSync(profile, { recursive: true, force: true })
  }
}

main().catch((error) => {
  console.error(`✗ ${error.message}`)
  kernelProc?.stop()
  process.exit(1)
})
