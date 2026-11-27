/**
 * 文件选择原语（requirements §6.1）：`ctx.dialog.pickFile` 由**壳**弹原生面板。
 *
 * 守护点：插件调用 → 内核只做能力校验 / 参数校验与审计 → 转发给壳（假壳观察到 `dialog.pickFile`），
 * 返回值就是用户选中的路径（取消 = null）。内核自己不碰任何 GUI。
 */
import fsp from 'node:fs/promises'
import path from 'node:path'
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createHarness } from '../helpers/harness'

const h = await createHarness({ fakeShell: true, label: 'dialog' })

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

test('文件选择转发给壳原语，返回用户选中的路径', async () => {
  const source = await writePlugin('picker', ['dialog.pick'])
  const installed = await h.pluginAction('installDir', { path: source, overwrite: true })
  assert(installed.ok, '安装应当成功：' + JSON.stringify(installed.error ?? {}))

  const { sid, token } = await h.openSession('picker', 'panel')
  const result = await h.bridge(sid, token, 'ctx.dialog.pickFile', { title: '选择密码库', extensions: [] })
  assertEqual(result.ok, true, JSON.stringify(result))
  assertEqual((result.result as { path?: string | null }).path, '/tmp/fake-vault.kdbx')

  await h.shell!.waitFor('dialog.pickFile')
  const call = h.shell!.calls.find((item) => item.method === 'dialog.pickFile')
  assert(call, '应向壳发起一次 dialog.pickFile')
  assertEqual((call?.params as { title?: string }).title, '选择密码库', '标题应原样转发')
})

test('未声明 dialog.pick → CAPABILITY_DENIED', async () => {
  const source = await writePlugin('picker-denied', [])
  const installed = await h.pluginAction('installDir', { path: source, overwrite: true })
  assert(installed.ok, '安装应当成功：' + JSON.stringify(installed.error ?? {}))

  const { sid, token } = await h.openSession('picker-denied', 'panel')
  const result = await h.bridge(sid, token, 'ctx.dialog.pickFile', {})
  assertEqual(result.ok, false)
  assertEqual(result.error?.code, 'CAPABILITY_DENIED')
})

test('文件选择进审计（capability = dialog.pick）', async () => {
  const rows = (await h.audit(50)).filter((row) => row.pluginId === 'picker')
  const pick = rows.find((row) => row.method === 'ctx.dialog.pickFile')
  assert(pick, '审计应记录文件选择调用：' + JSON.stringify(rows))
  assertEqual(pick?.ok, true)
  assertEqual(String(pick?.capability ?? ''), 'dialog.pick')
})

const failed = await run('文件选择原语（壳执行）')
await h.stop()
if (failed > 0) process.exit(1)
