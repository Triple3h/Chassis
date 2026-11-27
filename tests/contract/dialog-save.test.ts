/**
 * 保存对话框原语（requirements §6.1）：`ctx.dialog.saveFile` 由**壳**弹原生面板。
 *
 * 守护点：
 * - 插件调用 → 内核只做能力校验 / 参数校验与审计 → 转发给壳（假壳观察到 `dialog.saveFile`）；
 * - 返回用户选中的目标路径（取消 = null），壳/内核都不写文件；
 * - `dialog.save` 与 `dialog.pick` 是两份能力，只有 pick 的插件不能借道保存。
 */
import fsp from 'node:fs/promises'
import path from 'node:path'
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness } from '../helpers/harness'

const h = await createHarness({ fakeShell: true, label: 'dialog-save' })

async function writePlugin(name: string, capabilities: string[]): Promise<string> {
  const dir = path.join(h.dataRoot, 'sources', name)
  await fsp.mkdir(path.join(dir, 'dist'), { recursive: true })
  await fsp.writeFile(
    path.join(dir, 'dist', 'package.json'),
    JSON.stringify(
      {
        name,
        title: '测试插件 ' + name,
        version: '1.0.0',
        type: 'module',
        apiVersion: '1',
        capabilities,
        commands: [{ name: 'panel', title: '面板', mode: 'view' }],
      },
      null,
      2,
    ),
  )
  await fsp.writeFile(path.join(dir, 'dist', 'index.html'), '<!doctype html><title>panel</title>')
  return dir
}

test('保存框转发给壳原语，返回用户选择的目标路径', async () => {
  const source = await writePlugin('saver', ['dialog.save'])
  const installed = await h.pluginAction('installDir', { path: source, overwrite: true })
  assert(installed.ok, '安装应当成功：' + JSON.stringify(installed.error ?? {}))

  const { sid, token } = await h.openSession('saver', 'panel')
  const result = await h.bridge(sid, token, 'ctx.dialog.saveFile', {
    title: '导出密码库',
    fileName: 'backup.kdbx',
    extensions: ['kdbx'],
  })
  assertEqual(result.ok, true, JSON.stringify(result))
  assertEqual((result.result as { path?: string | null }).path, '/tmp/fake-export.kdbx')

  await h.shell!.waitFor('dialog.saveFile')
  const call = h.shell!.calls.find((item) => item.method === 'dialog.saveFile')
  assert(call, '应向壳发起一次 dialog.saveFile')
  const params = call?.params as { title?: string; fileName?: string } | undefined
  assertEqual(params?.title, '导出密码库', '标题应原样转发')
  assertEqual(params?.fileName, 'backup.kdbx', '默认文件名应原样转发')
})

test('带路径分隔符的 fileName 被拒绝', async () => {
  const { sid, token } = await h.openSession('saver', 'panel')
  const result = await h.bridge(sid, token, 'ctx.dialog.saveFile', { fileName: '../evil.kdbx' })
  assertEqual(result.ok, false)
  assertEqual(result.error?.code, 'BAD_ARGS')
})

test('只有 dialog.pick 的插件不能调用 dialog.save', async () => {
  const source = await writePlugin('picker-only', ['dialog.pick'])
  const installed = await h.pluginAction('installDir', { path: source, overwrite: true })
  assert(installed.ok, '安装应当成功：' + JSON.stringify(installed.error ?? {}))

  const { sid, token } = await h.openSession('picker-only', 'panel')
  const result = await h.bridge(sid, token, 'ctx.dialog.saveFile', {})
  assertEqual(result.ok, false)
  assertEqual(result.error?.code, 'CAPABILITY_DENIED')
})

test('保存框进审计（capability = dialog.save）', async () => {
  const rows = (await h.audit(50)).filter((row) => row.pluginId === 'saver')
  const saves = rows.filter((row) => row.method === 'ctx.dialog.saveFile')
  assert(saves.length > 0, '审计应记录保存框调用：' + JSON.stringify(rows))
  const ok = saves.find((row) => row.ok === true)
  assert(ok, '成功路径也要落审计：' + JSON.stringify(saves))
  assertEqual(String(ok?.capability ?? ''), 'dialog.save')
})

const failed = await run('保存对话框原语（壳执行）')
await h.stop()
if (failed > 0) process.exit(1)
