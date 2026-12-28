import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { lab, root } from './windowsEnv.mjs'

function read(file) {
  return fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : ''
}

async function until(label, probe, timeout = 45000) {
  const end = Date.now() + timeout
  do {
    const result = await probe()
    if (result) return result
    await sleep(300)
  } while (Date.now() < end)
  throw new Error(label + '超时')
}

async function request(base, url, payload) {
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
async function ready(data, offset, child) {
  return until('启动调试壳，查看 ' + shellLog(data), async () => {
    if (child?.exitCode != null) throw new Error('调试壳已退出，请先关闭同一调试实例。退出码 ' + child.exitCode)
    const log = read(shellLog(data)).slice(offset)
    const port = [...log.matchAll(/\[shell\] 内核就绪：UI 端口 (\d+)/g)].at(-1)?.[1]
    if (!port) return
    const base = 'http://127.0.0.1:' + port
    const boot = await request(base, 'bootstrap').catch(() => null)
    if (!boot) return
    assert.equal(path.relative(data, boot.dataRoot), '', '数据目录不属于本次测试，已停止操作')
    return base
  })
}

function launch(exe, env) {
  const child = spawn(exe, [], { cwd: path.dirname(env.LAUNCHER_DATA_ROOT), env, windowsHide: true, detached: true, stdio: 'ignore' })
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

async function management(base, install) {
  const view = await request(base, 'invoke', { id: 'internal-settings:settings' })
  const url = new URL(view.result.data.url)
  let id = 0
  const call = async (action, payload = {}) => {
    const answer = await request(base, 'bridge', {
      sid: url.searchParams.get('sid'), token: url.searchParams.get('token'), id: ++id,
      method: 'ctx.settings.pluginAction', params: { action, payload },
    })
    return answer.result
  }
  const info = await call('shellInfo')
  assert.equal(info.canSelfUpdate, true, '测试目录不支持整包自更新')
  assert.equal(path.relative(install, info.bundlePath), '', '拒绝修改测试目录以外的安装')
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
  const mark = dir => path.join(dir, 'build-marker.txt')
  const res = path.join(current, 'resources')
  fs.mkdirSync(path.join(res, 'kernel'), { recursive: true })
  fs.copyFileSync(shell, exe)
  fs.copyFileSync(kernel, path.join(res, 'kernel/launcher-kernel.exe'))
  fs.cpSync(ui, path.join(res, 'ui'), { recursive: true })
  fs.cpSync(path.join(root, 'plugins/internal-settings/dist'), path.join(res, 'builtin-plugins/internal-settings'), { recursive: true })
  fs.writeFileSync(mark(current), 'original')
  fs.cpSync(current, candidate, { recursive: true })
  fs.writeFileSync(mark(candidate), 'candidate')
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
  try {
    const call = await management(active, current)
    const offset = read(shellLog(data)).length
    const result = await call('applyShellUpdate', { appPath: candidate })
    assert.equal(result.ok, true)
    active = null
    active = await ready(data, offset)
    await management(active, current)
    await until('等待整包替换完成', () => read(swapLog).includes('新实例已就绪'))
    assert.equal(read(mark(current)), 'candidate')
    assert.equal(read(mark(backup)), 'original')
    assert(!fs.existsSync(pending), '内核就绪后应清理更新台账')
    console.log('✓ 真实更新助手已备份、换包并重启，内核就绪')

    await quit(active, data)
    active = null
    const before = read(shellLog(data)).length
    const firstSwap = read(swapLog).length
    fs.writeFileSync(pending, JSON.stringify({
      fromVersion: probe.version, toVersion: probe.version, attempts: 1, requestedAt: Date.now(),
      target: current, backup,
    }), { flag: 'wx' })
    launch(exe, instance.env)
    active = await ready(data, before)
    await management(active, current)
    await until('等待回滚完成', () => read(swapLog).slice(firstSwap).includes('新实例已就绪'))
    assert.equal(read(mark(current)), 'original')
    assert(!fs.existsSync(backup) && !fs.existsSync(pending), '旧版恢复后应清理备份和台账')
    console.log('✓ 启动保护已恢复原目录，旧版内核就绪')
  } finally {
    if (active) await quit(active, data)
    console.log('更新日志', swapLog)
  }
}
