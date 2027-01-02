import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import fs from 'node:fs'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { lab, root } from './windowsEnv.mjs'

function read(file) {
  return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : ''
}

export async function until(label, probe, timeout = 45000) {
  const end = Date.now() + timeout
  do {
    const result = await probe()
    if (result) return result
    await sleep(300)
  } while (Date.now() < end)
  throw new Error(label + '超时')
}

export async function request(base, url, payload) {
  const res = await fetch(base + '/api/' + url, {
    method: payload ? 'POST' : 'GET',
    headers: { 'Content-Type': 'application/json' },
    body: payload ? JSON.stringify(payload) : undefined,
    signal: AbortSignal.timeout(5000),
    redirect: 'error',
  })
  if (!res.ok) throw new Error(url + ' HTTP ' + res.status)
  const body = await res.json()
  if (!body.ok) throw new Error(body.error?.message ?? url + ' 失败')
  return body
}

const shellLog = data => path.join(data, 'logs', 'shell.log')
export async function ready(data, offset, child) {
  return until('等待桌面壳就绪，查看 ' + shellLog(data), async () => {
    if (child?.exitCode != null) throw new Error('调试壳已退出，请先关闭同一调试实例。退出码 ' + child.exitCode)
    const log = read(shellLog(data)).slice(offset)
    const port = [...log.matchAll(/\[shell\] 内核就绪：UI 端口 (\d+)/g)].at(-1)?.[1]
    if (!port) return
    const base = 'http://127.0.0.1:' + port
    const boot = await request(base, 'bootstrap').catch(() => null)
    if (!boot) return
    assert.equal(path.relative(data, boot.dataRoot), '', '数据目录与预期不符，已停止操作')
    return base
  })
}

function launch(exe, env) {
  // 模拟从安装目录双击，覆盖更新助手继承工作目录导致换包失败的回归。
  const child = spawn(exe, [], { cwd: path.dirname(exe), env, windowsHide: true, detached: true, stdio: 'ignore' })
  child.unref()
  return child
}

export async function startInstance(exe, data, overrides = {}) {
  fs.mkdirSync(data, { recursive: true })
  const config = path.join(data, 'config.json')
  const env = { ...process.env, ...overrides, LAUNCHER_DATA_ROOT: data }
  if (!fs.existsSync(config)) {
    const accelerator = overrides.LAUNCHER_KERNEL_ENTRY ? 'Ctrl+Alt+Shift+F9' : 'Ctrl+Alt+Shift+F10'
    fs.writeFileSync(config, JSON.stringify({ hotkey: { accelerator }, autoUpdateCheck: false, hideOnBlur: false }))
  }
  const offset = read(shellLog(data)).length
  const child = launch(exe, env)
  const base = await ready(data, offset, child)
  return { base, env }
}

export async function sessionBridge(base, command) {
  const view = await request(base, 'invoke', { id: command })
  if (!view.result?.ok || !view.result.data?.url) throw new Error('无法打开会话：' + command)
  const url = new URL(view.result.data.url)
  let id = 0
  return async (method, params = {}) => {
    const answer = await request(base, 'bridge', {
      sid: url.searchParams.get('sid'), token: url.searchParams.get('token'), id: ++id,
      method, params,
    })
    return answer.result
  }
}

export async function management(base, install) {
  const bridge = await sessionBridge(base, 'internal-settings:settings')
  const call = (action, payload = {}) => bridge('ctx.settings.pluginAction', { action, payload })
  const info = await call('shellInfo')
  assert.equal(info.canSelfUpdate, true, '安装目录不支持整包自更新')
  assert.equal(path.relative(install, info.bundlePath), '', '运行中的安装位置与预期不符')
  return call
}

async function quit(base, data) {
  const state = await request(base, 'bootstrap')
  assert.equal(path.relative(data, state.dataRoot), '')
  await request(base, 'app/quit', {})
  await until('等待测试实例退出', async () => {
    try {
      await request(base, 'health')
      return false
    } catch {
      return true
    }
  }, 12000)
  await sleep(1200)
}

// 只占用测试副本。stdin 关闭（包括测试进程意外退出）时 PowerShell 自动释放句柄。
async function withInstallLock(current, lockIcon, check) {
  const hold = lockIcon
    ? "$file = [IO.File]::OpenRead((Join-Path $PWD 'icon.ico'))"
    : ''
  const child = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
    "$ErrorActionPreference = 'Stop'; " + hold + "; [Console]::WriteLine('locked'); [void][Console]::ReadLine()",
  ], { cwd: current, windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'] })
  const done = once(child, 'exit')
  try {
    const [signal] = await Promise.race([
      once(child.stdout, 'data', { signal: AbortSignal.timeout(8000) }),
      done.then(([code]) => { throw new Error('目录占用进程提前退出：' + code) }),
    ])
    assert.equal(signal.toString().trim(), 'locked')
    await check()
    assert.equal(child.exitCode, null, '测试期间目录占用必须持续存在')
  } finally {
    child.stdin.end()
    await done
  }
}

// 入口不接受用户安装路径。所有可替换目录均在本次创建的空目录下。
export async function runUpdateTest({ shell, kernel, ui, prepareOnly }) {
  fs.mkdirSync(lab, { recursive: true })
  const session = fs.mkdtempSync(path.join(lab, 'update-'))
  if (['[', ']', '*', '?'].some(c => session.includes(c))) throw new Error('更新测试目录不支持 PowerShell 通配符')
  console.log('本地更新测试目录', session)
  const data = path.join(session, 'data')
  const current = path.join(session, 'current')
  const backup = current + '.chassis-backup'
  const candidate = path.join(session, 'candidate')
  const exe = path.join(current, 'Chassis.exe')
  const pending = path.join(data, 'hot/shell/pending.json')
  const swapLog = path.join(data, 'hot/shell/swap.log')
  const mark = dir => path.join(dir, 'resources/build-marker.txt')
  const icon = dir => path.join(dir, 'icon.ico')
  const res = path.join(current, 'resources')
  fs.mkdirSync(path.join(res, 'kernel'), { recursive: true })
  fs.copyFileSync(shell, exe)
  fs.copyFileSync(kernel, path.join(res, 'kernel/launcher-kernel.exe'))
  fs.cpSync(ui, path.join(res, 'ui'), { recursive: true })
  fs.cpSync(path.join(root, 'plugins/internal-settings/dist'), path.join(res, 'builtin-plugins/internal-settings'), { recursive: true })
  fs.writeFileSync(mark(current), 'original')
  fs.writeFileSync(icon(current), 'original')
  fs.cpSync(current, candidate, { recursive: true })
  fs.writeFileSync(mark(candidate), 'candidate')
  fs.writeFileSync(icon(candidate), 'candidate')
  for (const name of ['Uninstall.exe', 'user-note.txt']) fs.writeFileSync(path.join(current, name), 'keep')
  for (const dir of [current, candidate]) {
    for (const name of ['Chassis.exe', 'resources/kernel/launcher-kernel.exe', 'resources/ui/index.html', 'resources/builtin-plugins/internal-settings/package.json']) {
      assert(fs.statSync(path.join(dir, name)).size > 0, name + ' 缺失或为空')
    }
  }
  if (prepareOnly) return console.log('已验证两份测试包布局，未启动或替换任何程序')
  const probe = JSON.parse(execFileSync(path.join(candidate, 'Chassis.exe'), ['--hot-probe'], {
    encoding: 'utf8', windowsHide: true, timeout: 8000,
  }))
  assert.equal(probe.platform, 'windows')
  assert.equal(path.relative(candidate, probe.bundle), '')
  console.log('✓ 候选包自检通过，使用同版本隔离副本', probe.version)

  const instance = await startInstance(exe, data)
  let active = instance.base
  function verifyComponents(dir, expected) {
    assert.equal(read(mark(dir)), expected, '资源版本不符：' + dir)
    assert.equal(read(icon(dir)), expected, '图标版本不符：' + dir)
    assert(fs.statSync(path.join(dir, 'Chassis.exe')).size > 0)
  }

  async function restart(action, expected, logMessage) {
    const before = read(shellLog(data)).length
    const logOffset = read(swapLog).length
    await action()
    active = null
    active = await ready(data, before)
    const call = await management(active, current)
    const info = await call('shellInfo')
    assert.equal(info.version, probe.version)
    if (expected === 'candidate') {
      assert.equal(info.updateFailure, null)
      const receipt = JSON.parse(read(path.join(data, 'hot/shell/ready.json')))
      assert.equal(receipt.version, probe.version)
      assert.equal(path.relative(receipt.target, current), '')
      assert(receipt.pid > 0 && receipt.requestedAt > 0)
    } else {
      assert.match(info.updateFailure, /已撤销|已换回/)
    }
    const lines = () => read(swapLog).slice(logOffset)
    await until('等待更新助手确认：' + logMessage, () => lines().includes(logMessage))
    assert(!fs.existsSync(pending), '重启后仍有未确认的更新')
    verifyComponents(current, expected)
    for (const name of ['Uninstall.exe', 'user-note.txt']) assert.equal(read(path.join(current, name)), 'keep', name)
    return lines()
  }

  async function replace(staged, expectFailure = false) {
    const call = await management(active, current)
    const messages = await restart(async () => {
      const result = await call('applyShellUpdate', { appPath: staged, version: probe.version })
      assert(result.ok && result.restarting)
    }, expectFailure ? 'original' : 'candidate', expectFailure ? '已恢复 v' : '新实例已就绪')
    if (!expectFailure) verifyComponents(backup, 'original')
    return messages
  }

  async function rollback() {
    await quit(active, data)
    active = null
    fs.writeFileSync(pending, JSON.stringify({
      fromVersion: probe.version, toVersion: probe.version, attempts: 1, requestedAt: Date.now(),
      target: current, backup,
    }), { flag: 'wx' })
    await restart(() => launch(exe, instance.env), 'original', '新实例已就绪')
  }

  try {
    const call = await management(active, current)
    const wrong = probe.version === '9.9.9' ? '9.9.10' : '9.9.9'
    await assert.rejects(call('applyShellUpdate', { appPath: candidate, version: wrong }), /版本|version/i)
    assert(!fs.existsSync(pending) && !fs.existsSync(backup))
    assert.equal((await call('shellInfo')).version, probe.version)
    console.log('✓ 候选版本与预期不一致时拒绝更新，当前实例未退出')

    const incomplete = path.join(session, 'candidate-incomplete')
    fs.cpSync(candidate, incomplete, { recursive: true })
    fs.renameSync(path.join(incomplete, 'resources/builtin-plugins'), path.join(incomplete, 'omitted'))
    fs.mkdirSync(path.join(incomplete, 'resources/builtin-plugins'))
    await assert.rejects(call('applyShellUpdate', { appPath: incomplete, version: probe.version }), /插件目录为空/)
    assert(!fs.existsSync(pending))
    console.log('✓ 拒绝仅内核就绪但插件目录为空的候选包')

    const locked = path.join(session, 'candidate-locked')
    const blocked = path.join(session, 'candidate-blocked')
    fs.cpSync(candidate, locked, { recursive: true })
    fs.cpSync(candidate, blocked, { recursive: true })
    await replace(candidate)
    await rollback()
    console.log('✓ 整包替换、启动保护回滚、重启版本与用户文件均已核对')

    await withInstallLock(current, false, async () => {
      assert.match(await replace(locked), /组件替换/)
      await rollback()
    })
    console.log('✓ 安装目录持续被占用，组件替换和启动保护回滚成功')

    await withInstallLock(current, true, async () => {
      assert.match(await replace(blocked, true), /组件替换/)
    })
    console.log('✓ 图标被锁导致中途失败，已撤销资源替换并重新启动旧版')

    const broken = path.join(session, 'candidate-broken')
    fs.mkdirSync(broken)
    fs.cpSync(path.join(candidate, 'resources'), path.join(broken, 'resources'), { recursive: true })
    fs.copyFileSync(icon(candidate), icon(broken))
    execFileSync('rustc.exe', [
      path.join(root, 'scripts/fixtures/windowsUpdateCandidate.rs'),
      '--crate-name', 'update_fixture', '-o', path.join(broken, 'Chassis.exe'),
    ], { cwd: session, env: { ...process.env, TEST_PACKAGE_VERSION: probe.version }, windowsHide: true })
    const wrongVersion = path.join(broken, 'resources/wrong-version')
    fs.writeFileSync(wrongVersion, 'invalid')
    assert.match(await replace(broken, true), /安装版本校验失败/)
    console.log('✓ 落位后版本不一致，已恢复原程序及资源')
    fs.unlinkSync(wrongVersion)
    assert.match(await replace(broken, true), /提前退出/)
    console.log('✓ 候选通过自检但启动即退出，已恢复原版本，未误判其他同名进程')
  } finally {
    if (active) await quit(active, data)
    console.log('更新日志', swapLog)
  }
}
