import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

export const root = fileURLToPath(new URL('../../', import.meta.url))
export const lab = path.join(root, '.dev-data', 'windows')

function latest(dir, suffix) {
  if (!dir || !existsSync(dir)) return
  return readdirSync(dir).filter(v => /^\d+(\.\d+)+$/.test(v) && existsSync(path.join(dir, v, suffix)))
    .sort((a, b) => b.localeCompare(a, 'en', { numeric: true }))[0]
}

function read(cmd, args) {
  try {
    return execFileSync(cmd, args, { encoding: 'utf8', windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] }).trim()
  } catch {
    return ''
  }
}

function findTool(name) {
  return read('where.exe', [name]).split(/\r?\n/)[0]
}

export function findMakensis() {
  const dirs = [
    ...String(process.env.PATH ?? '').split(path.delimiter).filter(Boolean),
    ...[process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA]
      .filter(Boolean).map(dir => path.join(dir, 'NSIS')),
    path.join(root, '.dev-data', 'nsis'),
  ]
  return dirs.map(dir => path.join(dir, 'makensis.exe')).find(existsSync)
}

function prepend(...dirs) {
  process.env.PATH = [...dirs.filter(Boolean), process.env.PATH].join(path.delimiter)
}

function loadToolchain() {
  const env = process.env
  const cargo = path.join(env.USERPROFILE, '.cargo', 'bin')
  if (!findTool('cargo.exe') && existsSync(path.join(cargo, 'cargo.exe'))) prepend(cargo)
  if (env.VSCMD_ARG_TGT_ARCH === 'x64' && findTool('cl.exe') && findTool('rc.exe')) return '开发者终端'

  const programs = env['ProgramFiles(x86)'] || env.ProgramFiles
  const vswhere = path.join(programs, 'Microsoft Visual Studio', 'Installer', 'vswhere.exe')
  const vs = read(vswhere, ['-latest', '-products', '*', '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-property', 'installationPath'])
  const local = path.join(root, '.dev-data', 'msvc')
  const pairs = [
    [vs, path.join(programs, 'Windows Kits', '10')],
    [local, path.join(local, 'SDK')],
  ]
  for (const [base, sdk] of pairs) {
    if (!base) continue
    const tools = path.join(base, 'VC', 'Tools', 'MSVC')
    const version = latest(tools, 'bin/Hostx64/x64/cl.exe')
    const kit = latest(path.join(sdk, 'Lib'), 'um/x64/kernel32.lib')
    if (!version || !kit) continue
    const vc = path.join(tools, version)
    const bin = path.join(vc, 'bin', 'Hostx64', 'x64')
    const sdkBin = path.join(sdk, 'bin', kit, 'x64')
    if (!existsSync(path.join(sdkBin, 'rc.exe')) || !existsSync(path.join(vc, 'lib/x64/legacy_stdio_definitions.lib'))) continue
    prepend(bin, sdkBin)
    Object.assign(env, {
      VSCMD_ARG_TGT_ARCH: 'x64', VSCMD_ARG_HOST_ARCH: 'x64',
      VCINSTALLDIR: path.join(base, 'VC') + path.sep,
      VCToolsInstallDir: vc + path.sep, WindowsSdkDir: sdk + path.sep, WindowsSDKVersion: kit + path.sep,
      INCLUDE: [path.join(vc, 'include'), ...['ucrt', 'shared', 'um', 'winrt', 'cppwinrt'].map(d => path.join(sdk, 'Include', kit, d))].join(';'),
      LIB: [path.join(vc, 'lib', 'x64'), ...['um', 'ucrt'].map(d => path.join(sdk, 'Lib', kit, d, 'x64'))].join(';'),
    })
    return 'MSVC ' + version + ' / SDK ' + kit
  }
  return ''
}

export function configure() {
  if (process.platform !== 'win32' || process.arch !== 'x64') throw new Error('需要 Windows x64')
  const tools = loadToolchain()
  const rust = read('rustc.exe', ['-vV'])
  const triple = 'x86_64-pc-windows-msvc'
  const programs = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA].filter(Boolean)
  const runtime = programs.map(p => latest(path.join(p, 'Microsoft', 'EdgeWebView', 'Application'), 'msedgewebview2.exe')).find(Boolean)
  const nsis = findMakensis()
  const checks = [
    ['Node ≥ 22', Number(process.versions.node.split('.')[0]) >= 22 && process.version],
    ['pnpm', findTool('pnpm.cmd')],
    ['Rust MSVC', rust.includes('host: ' + triple) && rust.split(/\r?\n/)[0]],
    ['Cargo', read('cargo.exe', ['--version'])],
    ['C++ 与 Windows SDK', tools],
    ['cl', findTool('cl.exe')], ['link', findTool('link.exe')], ['rc', findTool('rc.exe')],
    ['WebView2', runtime],
  ]
  for (const [label, value] of checks) console.log(value ? '✓' : '✗', label, value || '未找到')
  console.log('· NSIS', nsis || '未安装，仅生成 ZIP 时不需要')
  if (checks.some(([, v]) => !v)) throw new Error('请补齐以上缺项。C++ 需要 Visual Studio Build Tools 的 x64 工具和 Windows SDK。')
  // 不把外层调试环境的路径带入隔离测试，构建产物路径与 scripts/build-all.mjs 一致。
  for (const key of ['LAUNCHER_KERNEL_ENTRY', 'LAUNCHER_BUILTIN_PLUGINS', 'LAUNCHER_UI_DIST', 'LAUNCHER_DATA_ROOT', 'TAURI_CONFIG', 'CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET']) {
    delete process.env[key]
  }
  process.env.CARGO_PROFILE_DEV_DEBUG ??= '0'
}
