import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { configure, lab, root } from './lib/windowsEnv.mjs'
import { startInstance, runUpdateTest } from './lib/windowsUpdateTest.mjs'
import { deploy } from './lib/windowsDeploy.mjs'

const [command, ...flags] = process.argv.slice(2)
const devDir = path.join(lab, 'dev')
const data = path.join(devDir, 'data')
const debug = path.join(root, 'target', 'debug')
const shellTarget = path.join(lab, 'target')
const shell = path.join(shellTarget, 'debug', 'launcher-shell.exe')
const prepareOnly = flags.includes('--prepare-only')
const ui = path.join(root, 'apps', 'launcher-ui', 'dist')

function run(exe, ...args) {
  execFileSync(exe, args, { cwd: root, windowsHide: true, stdio: 'inherit' })
}

function pnpm(...args) {
  if (!process.env.npm_execpath) throw new Error('请在仓库根使用 pnpm win:* 入口')
  run(process.execPath, process.env.npm_execpath, ...args)
}

function buildShell(id) {
  const config = { identifier: id, productName: 'Chassis Dev', bundle: { resources: [] } }
  process.env.TAURI_CONFIG = JSON.stringify(config)
  run('cargo.exe', 'build', '--locked', '--manifest-path', 'apps/shell/Cargo.toml', '--target-dir', shellTarget)
  // 单实例锁取决于编译时标识。若构建缓存未失效，不启动，以免唤起日常版。
  if (!fs.readFileSync(shell).includes(id)) throw new Error('调试壳标识不匹配，请检查 Tauri 构建缓存')
}

function buildLocal(test) {
  run('cargo.exe', 'build', '--locked', '-p', 'launcher-kernel')
  pnpm('build:ui')
  pnpm('--filter', 'internal-settings', 'run', 'build:view')
  if (!test) pnpm('--filter', 'app-launcher', 'run', 'build')
}

function buildDev(local) {
  if (local) buildLocal(false)
  else pnpm('build')
  buildShell('app.launcher.desktop.dev')
  const plugins = path.join(root, 'plugins')
  const builtin = path.join(devDir, local ? 'local' : 'builtin')
  fs.mkdirSync(builtin, { recursive: true })
  const names = local ? ['internal-settings', 'app-launcher'] : fs.readdirSync(plugins)
  for (const name of names) {
    const dir = path.join(plugins, name, 'dist')
    if (!fs.existsSync(path.join(plugins, name, 'package.json'))) continue
    if (!fs.existsSync(path.join(dir, 'package.json'))) throw new Error(name + ' 缺少构建产物')
    fs.cpSync(dir, path.join(builtin, name), { recursive: true })
  }
  const exe = path.join(devDir, 'ChassisDev.exe')
  fs.copyFileSync(shell, exe)
  // Windows 会锁定正在运行的 EXE。使用独立副本，避免阻塞日常 cargo build 和测试。
  const kernel = path.join(devDir, 'launcher-kernel.exe')
  fs.copyFileSync(path.join(root, 'target', local ? 'debug' : 'release', 'launcher-kernel.exe'), kernel)
  return { exe, builtin, kernel }
}

async function dev() {
  const { exe, builtin, kernel } = buildDev(flags.includes('--local'))
  if (prepareOnly) return console.log('调试壳已构建，未启动', exe)
  const env = { LAUNCHER_KERNEL_ENTRY: kernel, LAUNCHER_UI_DIST: ui, LAUNCHER_BUILTIN_PLUGINS: builtin }
  const instance = await startInstance(exe, data, env)
  // 第二个实例仅负责唤出刚启动的调试窗口。
  spawn(exe, [], { cwd: devDir, env: instance.env, windowsHide: true, detached: true, stdio: 'ignore' }).unref()
  console.log('调试窗口已就绪，数据目录', data)
  console.log('主界面', instance.base, '，从调试版托盘退出后可重新构建')
}

function logs() {
  console.log('调试数据目录', data)
  const files = ['logs/shell.log', 'logs/kernel.log'].map(name => path.join(data, name))
  if (fs.existsSync(lab)) {
    const swaps = fs.readdirSync(lab).filter(name => name.startsWith('update-'))
      .map(name => path.join(lab, name, 'data/hot/shell/swap.log')).filter(fs.existsSync)
    const latest = swaps.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0]
    if (latest) files.push(latest)
  }
  for (const file of files) {
    if (fs.existsSync(file)) console.log(file, '\n' + fs.readFileSync(file, 'utf8').trimEnd().split(/\r?\n/).slice(-30).join('\n'))
  }
}

async function main() {
  const allowed = {
    dev: ['--local', '--prepare-only'],
    'update-test': ['--prepare-only'],
    deploy: ['--skip-build', '--migrate-local'],
  }[command] ?? []
  if (flags.some(flag => !allowed.includes(flag))) throw new Error('不支持的参数：' + flags.join(' '))
  if (command === 'logs') return logs()
  configure()
  if (command === 'doctor') return
  if (command === 'build') return run(process.execPath, 'scripts/pack-win.mjs')
  if (command === 'deploy') {
    if (!flags.includes('--skip-build')) run(process.execPath, 'scripts/pack-win.mjs')
    return deploy({ migrate: flags.includes('--migrate-local') })
  }
  if (command === 'dev') return dev()
  if (command === 'update-test') {
    buildLocal(true)
    buildShell('app.launcher.desktop.update-lab')
    return runUpdateTest({ shell, kernel: path.join(debug, 'launcher-kernel.exe'), ui, prepareOnly })
  }
  throw new Error('用法：pnpm win:doctor / win:dev [--local] / win:logs / win:build / win:deploy [--migrate-local] / win:update-test')
}

main().catch(error => {
  console.error('✗', error.message)
  process.exitCode = 1
})
