import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { lab, root } from './windowsEnv.mjs'
import { management, ready, request, sessionBridge, until } from './windowsUpdateTest.mjs'

const key = 'local-launch-v1'
const launchFile = data => path.join(data, 'plugins', 'app-launcher', 'storage.json')
const readJson = file => JSON.parse(fs.readFileSync(file, 'utf8'))
const text = file => fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : ''
const normal = value => path.win32.normalize(value).replace(/\\+$/, '').toLowerCase()
const uninstall = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Chassis'

export function mergeManual(current, incoming) {
  const target = current ?? { enabled: true, roots: [], ignored: [], items: [] }
  assert(Array.isArray(target.items) && Array.isArray(target.ignored) && Array.isArray(incoming?.items), '启动项配置格式不正确')
  const seen = new Set([...target.items.map(item => item.path), ...target.ignored].map(normal))
  const items = [...target.items]
  for (const item of incoming.items) {
    if (item.source) continue
    assert(typeof item.path === 'string' && path.win32.isAbsolute(item.path) &&
      typeof item.name === 'string' && typeof item.enabled === 'boolean' &&
      Array.isArray(item.aliases) && item.aliases.every(value => typeof value === 'string') &&
      (item.arguments == null || (Array.isArray(item.arguments) && item.arguments.every(value => typeof value === 'string'))) &&
      (item.workingDirectory == null || typeof item.workingDirectory === 'string'), '手工启动项格式不正确')
    const id = normal(item.path)
    if (seen.has(id)) continue
    seen.add(id)
    items.push({
      ...item,
      source: '',
      arguments: item.arguments ?? [],
      workingDirectory: item.workingDirectory ?? '',
    })
  }
  const merged = { ...target, items }
  assert(items.length <= 500 && JSON.stringify(merged).length <= 220000, '合并结果超过本地启动容量，已停止')
  return { merged, added: items.length - target.items.length }
}

function location() {
  const script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-ItemProperty -LiteralPath 'HKCU:\\Software\\Chassis' -ErrorAction Stop).InstallLocation"
  const dir = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script],
    { encoding: 'utf8', windowsHide: true }).trim()
  assert(path.isAbsolute(dir) && path.dirname(dir) !== dir && !/[*?\[\]]/.test(dir), '无法确定安全的 Chassis 安装位置')
  assert.equal(path.relative(dir, fs.realpathSync.native(dir)), '', '安装路径不能包含重定向目录')
  assert(fs.statSync(path.join(dir, 'Chassis.exe')).isFile() && fs.statSync(path.join(dir, 'resources')).isDirectory(),
    '安装目录中未找到 Chassis.exe 或 resources')
  return dir
}

function probe(dir) {
  const result = JSON.parse(execFileSync(path.join(dir, 'Chassis.exe'), ['--hot-probe'],
    { windowsHide: true, timeout: 8000, encoding: 'utf8' }))
  assert.equal(result.platform, 'windows')
  assert.equal(path.relative(dir, result.bundle), '', '安装包自检路径不匹配')
  assert.match(result.version, /^\d+\.\d+\.\d+$/)
  return result
}

async function installedBase(data, install) {
  const log = text(path.join(data, 'logs/shell.log'))
  const port = [...log.matchAll(/\[shell\] 内核(?:重启)?就绪：UI 端口 (\d+)/g)].at(-1)?.[1]
  if (port) {
    const base = 'http://127.0.0.1:' + port
    const info = await request(base, 'bootstrap').catch(() => null)
    if (info) {
      assert.equal(path.relative(data, info.dataRoot), '', '当前进程数据目录不匹配')
      return base
    }
  }
  const child = spawn(path.join(install, 'Chassis.exe'), [], {
    cwd: path.dirname(install), windowsHide: true, detached: true, stdio: 'ignore',
  })
  child.unref()
  return ready(data, log.length, child)
}

async function importItems(base, data, incoming) {
  const bridge = await sessionBridge(base, 'app-launcher:local')
  const get = () => bridge('ctx.storage.get', { key })
  try {
    const { merged, added } = mergeManual(await get(), incoming)
    if (added) await bridge('ctx.storage.set', { key, value: merged })
    if (merged.items.length) {
      assert.deepEqual(await get(), merged, '启动项回读与合并结果不一致')
      await until('等待启动项持久化', () => fs.existsSync(launchFile(data)) &&
        isDeepStrictEqual(readJson(launchFile(data))[key], merged), 8000)
    }
    console.log('✓ 新增手工启动项 ' + added + ' 个，安装版现有 ' + merged.items.length + ' 个')
  } finally {
    await bridge('ctx.commands.close').catch(() => {})
  }
}

export async function deploy({ migrate }) {
  const install = location()
  const data = path.join(process.env.APPDATA, 'Chassis')
  const pkg = path.join(root, 'dist-app', 'Chassis-win')
  const version = readJson(path.join(root, 'version.json')).app
  const old = probe(install)
  const next = probe(pkg)
  assert.equal(next.version, version, '本地构建包已过期，请去掉 --skip-build 重新构建')
  assert.equal(next.arch, old.arch, '安装包架构不匹配')
  assert(version.localeCompare(old.version, 'en', { numeric: true }) >= 0, '禁止降级安装')
  assert(!fs.existsSync(path.join(data, 'hot/shell/pending.json')), '已有待确认的整包更新')
  const store = launchFile(data)
  const incoming = migrate ? readJson(launchFile(path.join(lab, 'dev/data')))[key] : null
  if (migrate) mergeManual(fs.existsSync(store) ? readJson(store)[key] : null, incoming)

  const base = await installedBase(data, install)
  const call = await management(base, install)
  const info = await call('shellInfo')
  assert.equal(info.version, old.version, '正在运行的程序与安装目录版本不符')
  const backup = install + '.chassis-backup'
  const staged = fs.mkdtempSync(install + '.deploy-')
  const stamp = path.basename(staged).slice(-6)
  const snapshots = path.join(data, 'deploy-backups', stamp)
  fs.mkdirSync(snapshots, { recursive: true })
  if (fs.existsSync(store)) fs.copyFileSync(store, path.join(snapshots, 'storage.json'), fs.constants.COPYFILE_EXCL)
  fs.cpSync(pkg, staged, { recursive: true, force: false, errorOnExist: true })
  const uninstaller = path.join(install, 'Uninstall.exe')
  if (fs.existsSync(uninstaller)) fs.copyFileSync(uninstaller, path.join(staged, 'Uninstall.exe'))
  assert.equal(probe(staged).version, version)
  console.log('部署 ' + old.version + ' → ' + version, install, '\n配置备份', snapshots)

  // 现有助手会先清理固定备份位置，旧备份必须提前移开。
  if (fs.existsSync(backup)) fs.renameSync(backup, backup + '-' + stamp)
  const state = path.join(data, 'kernel/kernel.json')
  const saved = path.join(snapshots, 'kernel.json')
  const offset = text(path.join(data, 'logs/shell.log')).length
  if (fs.existsSync(state)) {
    if (old.version === version) fs.renameSync(state, saved)
    else fs.copyFileSync(state, saved)
  }
  try {
    const result = await call('applyShellUpdate', { appPath: staged, version })
    assert(result.ok && result.restarting, '壳未接受整包更新')
  } catch (err) {
    if (!fs.existsSync(state) && fs.existsSync(saved) && !fs.existsSync(path.join(data, 'hot/shell/pending.json'))) {
      fs.copyFileSync(saved, state, fs.constants.COPYFILE_EXCL)
    }
    throw err
  }
  console.log('等待系统更新助手重启，旧程序备份', backup)
  const active = await ready(data, offset)
  const updated = await management(active, install)
  const infoAfter = await updated('shellInfo')
  assert(infoAfter.version === version && fs.existsSync(backup) && !infoAfter.updateFailure,
    '未确认安装目录已替换。请查看 hot/shell/swap.log，若目录被占用，请从托盘退出旧版后重新运行部署命令。')
  assert.equal(readJson(state).sourceAppVersion, version)
  for (const [a, b] of [
    ['Chassis.exe', path.join(install, 'Chassis.exe')],
    ['resources/kernel/launcher-kernel.exe', path.join(data, 'kernel/launcher-kernel.exe')],
    ['resources/ui/index.html', path.join(data, 'kernel/ui/index.html')],
  ]) {
    assert(fs.readFileSync(path.join(pkg, a)).equals(fs.readFileSync(b)), '安装内容未刷新：' + a)
  }
  await until('等待更新确认', () => !fs.existsSync(path.join(data, 'hot/shell/pending.json')))
  console.log('✓ 已确认安装版、外置内核和 UI 更新成功')
  if (migrate) await importItems(active, data, incoming)
  if (fs.existsSync(uninstaller)) {
    const registry = execFileSync('reg.exe', ['query', uninstall, '/v', 'InstallLocation'], { encoding: 'utf8', windowsHide: true })
    const pathValue = registry.match(/REG_SZ\s+(.+)/)?.[1]?.trim()
    if (pathValue && !path.relative(install, pathValue)) {
      execFileSync('reg.exe', ['add', uninstall, '/v', 'DisplayVersion', '/t', 'REG_SZ', '/d', version, '/f'], { windowsHide: true })
    }
  }
}
