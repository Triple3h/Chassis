import { assert, assertDeepEqual, assertEqual, run, test } from '../../../tests/helpers/assert'
import {
  cleanPath,
  defaultConfig,
  draft,
  isDriveRoot,
  isWindowsExe,
  key,
  normalizeConfig,
  parseArguments,
  previewRemoveRoot,
  removeItems,
  removeRootConfig,
  upsert,
} from '../src/local'

test('路径支持资源管理器的带引号复制、中文、空格、UNC 和根目录', () => {
  assertEqual(cleanPath('"D:\\绿色 软件\\工具.exe"'), 'D:\\绿色 软件\\工具.exe')
  assertEqual(cleanPath('\\\\server\\share\\tools\\'), '\\\\server\\share\\tools')
  assertEqual(key('D:/Tools/CC/'), key('d:\\tools\\CC'))
  assertEqual(cleanPath('C:\\'), 'C:\\')
  assertEqual(draft('D:\\工具\\CC-Switch.exe').name, 'CC-Switch')
  assertEqual(draft('/Users/demo/Notes.md').name, 'Notes.md')
  assert(isWindowsExe('"D:\\Tools\\App.exe" ', true))
  assert(!isWindowsExe('"D:\\Tools\\App.exe"', false))
  assert(isDriveRoot('C:\\'))
  assert(isDriveRoot('/'))
  assert(isDriveRoot('\\\\server\\share\\'))
  assert(!isDriveRoot('D:\\Tools'))
  assertDeepEqual(parseArguments('--port\r\n8080\n\r\n--dev'), ['--port', '8080', '--dev'])
})

test('重复路径不覆盖原启动项，编辑保留名称与别名', () => {
  const original = draft('D:\\Work\\App.exe')
  const config = upsert(defaultConfig(), original)
  let rejected = false
  try { upsert(config, draft('d:/work/App.exe')) } catch { rejected = true }
  assert(rejected)
  const result = upsert(config, { ...original, name: '便携程序', aliases: ['app'], enabled: false }, original)
  assertEqual(result.items.length, 1)
  assertEqual(result.items[0]?.aliases[0], 'app')
  assertEqual(result.items[0]?.enabled, false)
  assertEqual(original.enabled, true)
})

test('扫描项删除后不再自动添加，手动重新添加可恢复', () => {
  const scanned = { ...draft('D:\\Tools\\Demo.exe'), source: 'D:\\Tools' }
  const manual = draft('D:\\Notes')
  const config = upsert(upsert(defaultConfig(), scanned), manual)
  const after = removeItems(config, new Set([scanned.path, manual.path]))
  assertEqual(after.items.length, 0)
  assertEqual(after.ignored.length, 1)
  assertEqual(after.ignored[0], scanned.path)
  assertEqual(upsert(after, draft(scanned.path)).ignored.length, 0)
})

test('修复扫描项路径后变为手动项，原路径加入排除列表', () => {
  const item = { ...draft('C:\\Apps\\old.exe'), source: 'C:\\Apps' }
  const after = upsert(upsert(defaultConfig(), item), { ...item, path: 'C:\\Apps\\new.exe' }, item)
  assertEqual(after.ignored[0], item.path)
  assertEqual(after.items[0]?.source, '')
})

test('移除扫描目录仅删除未手动编辑项，保留用户改过别名或参数的项为手工项', () => {
  const untouched = { ...draft('D:\\Tools\\A.exe'), source: 'D:\\Tools' }
  const editedOrig = { ...draft('D:\\Tools\\B.exe'), source: 'D:\\Tools' }
  let config = { ...defaultConfig(), roots: ['D:\\Tools'] }
  config = upsert(config, untouched)
  config = upsert(config, editedOrig)
  config = upsert(config, { ...editedOrig, aliases: ['工具B'] }, editedOrig)

  assertDeepEqual(previewRemoveRoot(config, 'D:\\Tools'), { removed: 1, kept: 1 })
  const next = removeRootConfig(config, 'D:\\Tools')
  assertEqual(next.roots.length, 0)
  assertEqual(next.items.length, 1)
  assertEqual(next.items[0]?.path, editedOrig.path)
  assertEqual(next.items[0]?.source, '')
  assertEqual(next.items[0]?.aliases[0], '工具B')
})

test('兼容缺省 arguments 和 workingDirectory 的旧配置', () => {
  const raw = {
    enabled: true,
    roots: [],
    ignored: [],
    items: [{ name: 'Legacy', path: 'D:\\A.exe', aliases: ['a'], enabled: true, source: '' }],
  } as never
  const normalized = normalizeConfig(raw)
  assertDeepEqual(normalized.items[0]?.arguments, [])
  assertEqual(normalized.items[0]?.workingDirectory, '')
})

const failed = await run('本地启动纯逻辑')
if (failed) process.exit(1)
