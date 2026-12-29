import { pathToFileURL } from 'node:url'
import path from 'node:path'
import { assert, assertDeepEqual, assertEqual, run, test } from '../helpers/assert'

const moduleUrl = pathToFileURL(path.join(process.env.LAUNCHER_REPO_ROOT ?? process.cwd(), 'scripts/lib/windowsDeploy.mjs'))
const { mergeManual } = await import(moduleUrl.href)
const first = { name: '便携版', path: 'D:\\工具\\A.exe', aliases: ['a'], enabled: true, source: '', arguments: ['a b'], workingDirectory: '' }
const other = { ...first, path: 'D:\\工具\\B.exe', name: '第二项' }

test('首次迁移只复制手工启动项，重复执行不增加记录并补齐可选字段', () => {
  const legacy = { name: '无参数项', path: 'D:\\工具\\B.exe', aliases: ['a'], enabled: true, source: '' }
  const input = { items: [first, legacy, { ...first, path: 'D:\\C.exe', source: 'D:\\' }], roots: ['D:\\'] }
  const { merged, added } = mergeManual(undefined, input)
  assertEqual(added, 2)
  assertDeepEqual(merged.items, [first, { ...legacy, arguments: [], workingDirectory: '' }])
  assertDeepEqual(merged.roots, [])
  assertEqual(mergeManual(merged, input).added, 0)
})

test('保留安装版的别名、开关及排除项，路径忽略大小写和斜杠差异', () => {
  const current = { enabled: false, roots: ['D:\\工具'], ignored: [other.path], items: [{ ...first, name: '自定义', aliases: ['old'] }] }
  const copy = structuredClone(current)
  const { merged, added } = mergeManual(current, { items: [{ ...first, path: 'd:/工具/a.EXE' }, other] })
  assertEqual(added, 0)
  assertDeepEqual(merged, copy)
  assertDeepEqual(current, copy)
})

test('无效的调试启动项不会造成部分导入', () => {
  const target = { enabled: true, roots: [], ignored: [], items: [] }
  let rejected = false
  try {
    mergeManual(target, { items: [first, { ...other, path: 'relative.exe' }] })
  } catch {
    rejected = true
  }
  assert(rejected)
  assertEqual(target.items.length, 0)
})

const failed = await run('Windows 本地部署')
if (failed) process.exit(1)
