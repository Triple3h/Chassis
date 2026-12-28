import { assert, assertEqual, run, test } from '../../../tests/helpers/assert'
import { cleanPath, defaultConfig, draft, key, removeItems, upsert } from '../src/local'

test('路径支持资源管理器的带引号复制、中文、空格和根目录', () => {
  assertEqual(cleanPath('"D:\\绿色 软件\\工具.exe"'), 'D:\\绿色 软件\\工具.exe')
  assertEqual(key('D:/Tools/CC/'), key('d:\\tools\\CC'))
  assertEqual(cleanPath('C:\\'), 'C:\\')
  assertEqual(draft('D:\\工具\\CC-Switch.exe').name, 'CC-Switch')
  assertEqual(draft('/Users/demo/Notes.md').name, 'Notes.md')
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

void run()
