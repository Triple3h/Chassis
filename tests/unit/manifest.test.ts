import { assert, assertEqual, run, test } from '../helpers/assert'
import { checkEntries, supportsRuntime, validateManifest } from '../../packages/plugin-manifest/src/index'

const VALID = {
  name: 'my-plugin',
  title: '我的插件',
  version: '0.1.0',
  type: 'module',
  apiVersion: '2',
  capabilities: ['storage'],
  commands: [
    { name: 'hello', title: '打个招呼', mode: 'view', searchable: true, placeholder: '输入名字' },
    { name: 'job', title: '后台任务', mode: 'no-view' },
    { name: 'compute', title: '脚本', mode: 'script' },
  ],
}

test('合法清单通过校验并保留可选字段', () => {
  const result = validateManifest(VALID)
  assert(result.ok, '应当通过')
  assertEqual(result.manifest.name, 'my-plugin')
  assertEqual(result.manifest.commands.length, 3)
  assertEqual(result.manifest.commands[0]?.searchable, true)
})

test('缺 name / title / version / commands 均报 MANIFEST_INVALID', () => {
  for (const patch of [
    { name: undefined },
    { title: undefined },
    { version: undefined },
    { commands: undefined },
    { commands: [] },
  ]) {
    const result = validateManifest({ ...VALID, ...patch })
    assert(!result.ok, `${JSON.stringify(patch)} 应当失败`)
    assertEqual(result.code, 'MANIFEST_INVALID', JSON.stringify(patch))
  }
})

test('name 必须符合 [a-z0-9-] 且首尾为小写字母数字', () => {
  for (const name of ['My-Plugin', '-abc', 'ab', 'a', 'x_1', 'ok-name-2']) {
    const result = validateManifest({ ...VALID, name })
    if (name === 'ok-name-2') assert(result.ok, `${name} 应当通过`)
    else assert(!result.ok, `${name} 应当失败`)
  }
})

test('essential 只接受布尔值；不写 = 未声明（不是 false）', () => {
  const absent = validateManifest(VALID)
  assert(absent.ok && absent.manifest.essential === undefined, '不写就是未声明')

  const declared = validateManifest({ ...VALID, essential: true })
  assert(declared.ok && declared.manifest.essential === true)

  const wrong = validateManifest({ ...VALID, essential: 'yes' })
  assert(!wrong.ok)
  assertEqual(wrong.code, 'MANIFEST_INVALID')
})

test('history 只接受布尔值；不写 = 未声明（默认计入最近使用）', () => {
  const absent = validateManifest(VALID)
  assert(absent.ok && absent.manifest.history === undefined, '不写就是未声明')

  const declared = validateManifest({ ...VALID, history: false })
  assert(declared.ok && declared.manifest.history === false)

  const wrong = validateManifest({ ...VALID, history: 'no' })
  assert(!wrong.ok)
  assertEqual(wrong.code, 'MANIFEST_INVALID')
})

test('settings：三类设置项都能声明，select 必须带 options 且 default 在选项内', () => {
  const result = validateManifest({
    ...VALID,
    settings: [
      {
        key: 'engine',
        type: 'select',
        title: '引擎',
        default: 'alpha',
        options: [
          { value: 'alpha', label: 'Alpha' },
          { value: 'beta', label: 'Beta' },
        ],
      },
      { key: 'flag', type: 'switch', title: '开关', default: false },
      { key: 'note', type: 'text', title: '备注' },
    ],
  })
  assert(result.ok, '应当通过')
  assertEqual(result.manifest.settings?.length, 3)
  assertEqual(result.manifest.settings?.[0]?.options?.length, 2)
})

test('settings：非法声明一律拒绝（key / type / options / default / 重复）', () => {
  const bad = [
    { settings: [{ key: 'Engine', type: 'text', title: 'x' }] },
    { settings: [{ key: 'ok', type: 'radio', title: 'x' }] },
    { settings: [{ key: 'ok', type: 'select', title: 'x' }] },
    { settings: [{ key: 'ok', type: 'select', title: 'x', options: [{ value: 'a', label: 'A' }] }] },
    { settings: [{ key: 'ok', type: 'select', title: 'x', options: [{ value: 'a', label: 'A' }, { value: 'a', label: 'B' }] }] },
    {
      settings: [
        { key: 'ok', type: 'select', title: 'x', default: 'z', options: [{ value: 'a', label: 'A' }, { value: 'b', label: 'B' }] },
      ],
    },
    { settings: [{ key: 'ok', type: 'switch', title: 'x', default: 'true' }] },
    { settings: [{ key: 'ok', type: 'text', title: 'x' }, { key: 'ok', type: 'text', title: 'y' }] },
    { settings: 'engine' },
  ]
  for (const patch of bad) {
    const result = validateManifest({ ...VALID, ...patch })
    assert(!result.ok, `${JSON.stringify(patch)} 应当失败`)
    assertEqual(result.code, 'MANIFEST_INVALID', JSON.stringify(patch))
  }
})

test('platforms / arch：省略 = 不限制；给了就必须是已知值的非空数组', () => {
  const absent = validateManifest(VALID)
  assert(absent.ok, '未声明应当通过')
  assertEqual(absent.manifest.platforms, undefined)
  assertEqual(absent.manifest.arch, undefined)

  const declared = validateManifest({ ...VALID, platforms: ['windows'], arch: ['x64'] })
  assert(declared.ok, '合法声明应当通过')
  assertEqual(declared.manifest.platforms?.join(','), 'windows')
  assertEqual(declared.manifest.arch?.join(','), 'x64')

  for (const patch of [
    { platforms: [] },
    { platforms: 'windows' },
    { platforms: ['win'] },
    { platforms: [1] },
    { arch: [] },
    { arch: ['arm'] },
  ]) {
    const result = validateManifest({ ...VALID, ...patch })
    assert(!result.ok, `${JSON.stringify(patch)} 应当失败`)
    assertEqual(result.code, 'MANIFEST_INVALID', JSON.stringify(patch))
  }
})

test('supportsRuntime：声明命中运行环境才通过（未声明的维度不限制）', () => {
  // 模拟一个 Windows x64 环境
  const win: { platform: 'windows'; arch: 'x64' } = { platform: 'windows', arch: 'x64' }

  const absent = validateManifest(VALID)
  assert(absent.ok && supportsRuntime(absent.manifest, win), '未声明 ⇒ 任何环境都通过')

  const windowsOnly = validateManifest({ ...VALID, platforms: ['windows'] })
  assert(windowsOnly.ok && supportsRuntime(windowsOnly.manifest, win), 'windows 插件在 win 上通过')
  assert(!supportsRuntime(windowsOnly.manifest, { platform: 'macos', arch: 'arm64' }), '在 mac 上不通过')

  const macArm = validateManifest({ ...VALID, platforms: ['macos'], arch: ['arm64'] })
  assert(macArm.ok && supportsRuntime(macArm.manifest, { platform: 'macos', arch: 'arm64' }))
  assert(!supportsRuntime(macArm.manifest, { platform: 'macos', arch: 'x64' }), '架构不匹配也不通过')

  const all = validateManifest({ ...VALID, platforms: ['macos', 'windows', 'linux'], arch: ['x64', 'arm64'] })
  assert(all.ok && supportsRuntime(all.manifest, win) && supportsRuntime(all.manifest, { platform: 'linux', arch: 'arm64' }))
})

test('session：引用必须是本插件已声明的 script 命令，且至少有一个动作（§3.6）', () => {
  // 不声明 = 没有「进行中」的概念（现有插件一行都不用改）
  const absent = validateManifest(VALID)
  assert(absent.ok && absent.manifest.session === undefined)

  const commands = [
    { name: 'tick-status', title: '状态', mode: 'script' },
    { name: 'tick-stop', title: '结束', mode: 'script' },
    { name: 'hello', title: '打个招呼', mode: 'view' },
  ]
  const ok = validateManifest({ ...VALID, commands, session: { status: 'tick-status', stop: 'tick-stop' } })
  assert(ok.ok, '合法 session 应当通过')
  assertEqual(ok.manifest.session?.status, 'tick-status')
  assertEqual(ok.manifest.session?.pause, undefined, '没给 pause = 托盘里只能结束')

  for (const session of [
    { status: 'tick-status', stop: 'nope' }, // 指向不存在的命令
    { status: 'hello', stop: 'tick-stop' }, // view 命令拉不起来
    { status: 'tick-status' }, // 只有状态行，点不动任何东西
    { stop: 'tick-stop' }, // 缺 status（内核按它问「还在跑吗」）
    'tick-status', // 不是对象
  ]) {
    const bad = validateManifest({ ...VALID, commands, session })
    assert(!bad.ok, `${JSON.stringify(session)} 应当失败`)
    assertEqual(bad.code, 'MANIFEST_INVALID', JSON.stringify(session))
  }
})

test('apiVersion "1" 与 "2" 都接受；未知版本报 API_VERSION_UNSUPPORTED', () => {  const v1 = validateManifest({ ...VALID, apiVersion: '1' })
  assert(v1.ok, 'apiVersion 1 仍可加载（视图层不受版本影响）')

  const v2 = validateManifest({ ...VALID, apiVersion: '2' })
  assert(v2.ok, 'apiVersion 2 应当通过')

  const unknown = validateManifest({ ...VALID, apiVersion: '3' })
  assert(!unknown.ok)
  assertEqual(unknown.code, 'API_VERSION_UNSUPPORTED')
})

test('未知 capability 报 CAPABILITY_UNKNOWN（插件级与命令级都查）', () => {
  const a = validateManifest({ ...VALID, capabilities: ['storage', 'teleport'] })
  assert(!a.ok)
  assertEqual(a.code, 'CAPABILITY_UNKNOWN')

  const b = validateManifest({
    ...VALID,
    commands: [{ name: 'hello', title: '标题', mode: 'script', capabilities: ['time-travel'] }],
  })
  assert(!b.ok)
  assertEqual(b.code, 'CAPABILITY_UNKNOWN')
})

test('命令 mode / name 非法或重名报 MANIFEST_INVALID', () => {
  const badMode = validateManifest({ ...VALID, commands: [{ name: 'a', title: 'x', mode: 'popup' }] })
  assert(!badMode.ok)

  const badName = validateManifest({ ...VALID, commands: [{ name: 'Bad_Name', title: 'x', mode: 'view' }] })
  assert(!badName.ok)

  const dup = validateManifest({
    ...VALID,
    commands: [
      { name: 'same', title: 'a', mode: 'view' },
      { name: 'same', title: 'b', mode: 'view' },
    ],
  })
  assert(!dup.ok)
  assert(String(dup.message).includes('重复'), '错误信息应说明重名')
})

test('缺 apiVersion / capabilities 一律拒绝（无兼容放行）', () => {
  const legacy = { ...VALID } as Record<string, unknown>
  delete legacy.apiVersion
  delete legacy.capabilities
  const result = validateManifest(legacy)
  assert(!result.ok, '缺 apiVersion 应当失败')
  assertEqual(result.code, 'MANIFEST_INVALID')

  const partial = { ...VALID, capabilities: undefined } as Record<string, unknown>
  delete partial.capabilities
  const noCaps = validateManifest(partial)
  assert(!noCaps.ok, '缺 capabilities 应当失败')
})

test('产物校验：view 缺 index.html、逻辑层缺同名可执行产物都报 ENTRY_MISSING', () => {
  const result = validateManifest(VALID)
  assert(result.ok)
  const { missing } = checkEntries(result.manifest, ['hello.mjs'])
  assertEqual(missing.hello, '缺少 index.html')
  assertEqual(missing.job, '缺少 job（可执行产物）')
  assertEqual(missing.compute, '缺少 compute（可执行产物）')

  const { missing: ok } = checkEntries(result.manifest, [
    'index.html',
    'assets/app.js',
    'job',
    'workers/compute.exe',
  ])
  assertEqual(Object.keys(ok).length, 0, `不应有缺失：${JSON.stringify(ok)}`)
})

test('keepAlive 只接受布尔值且只能声明在 view 命令上', () => {
  const valid = validateManifest({
    ...VALID,
    commands: [
      { name: 'hello', title: '打个招呼', mode: 'view', keepAlive: true },
      { name: 'job', title: '后台任务', mode: 'no-view', keepAlive: false },
    ],
  })
  assert(valid.ok, 'view 命令声明 keepAlive=true 应当通过')
  assertEqual(valid.manifest.commands[0]?.keepAlive, true)
  assertEqual(valid.manifest.commands[1]?.keepAlive, false)

  const badType = validateManifest({
    ...VALID,
    commands: [{ name: 'hello', title: '打个招呼', mode: 'view', keepAlive: 'yes' }],
  })
  assert(!badType.ok)
  assertEqual(badType.code, 'MANIFEST_INVALID')

  for (const mode of ['script', 'no-view'] as const) {
    const badMode = validateManifest({
      ...VALID,
      commands: [{ name: 'job', title: '任务', mode, keepAlive: true }],
    })
    assert(!badMode.ok, `${mode} 不允许声明 keepAlive=true`)
    assertEqual(badMode.code, 'MANIFEST_INVALID')
  }
})

test('windowSize：支持语义档位、带下限 Size Hint 与兼容 { width, height }，非法值一律拒绝', () => {
  for (const preset of ['compact', 'standard', 'wide', 'large'] as const) {
    const res = validateManifest({ ...VALID, windowSize: preset })
    assert(res.ok, `${preset} 语义档位应当通过`)
    assertEqual(res.manifest.windowSize, preset)
  }

  const hint = validateManifest({
    ...VALID,
    windowSize: { preset: 'large', minWidth: 760, minHeight: 500, maxWidth: 1400 },
  })
  assert(hint.ok, '带下限/上限的 Size Hint 应当通过')

  const minOnly = validateManifest({ ...VALID, windowSize: { minWidth: 800, minHeight: 520 } })
  assert(minOnly.ok, '仅声明 minWidth/minHeight 的 Size Hint 应当通过')

  const legacy = validateManifest({ ...VALID, windowSize: { width: 1024, height: 700 } })
  assert(legacy.ok, '旧版 { width, height } 声明应当兼容通过')

  for (const bad of [
    'xl',
    {},
    { width: 900 },
    { preset: 'huge' },
    { width: 900, height: 600, minWidth: 1000 },
    { minWidth: 1100, maxWidth: 900 },
    { width: 300, height: 600 },
    { width: 900, height: 100 },
    1200,
  ]) {
    const res = validateManifest({ ...VALID, windowSize: bad })
    assert(!res.ok, `非法 windowSize 应当拒绝：${JSON.stringify(bad)}`)
    assertEqual(res.code, 'MANIFEST_INVALID')
  }
})

const failed = await run('插件清单校验')
if (failed > 0) process.exit(1)
