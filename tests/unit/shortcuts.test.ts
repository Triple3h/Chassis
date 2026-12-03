/**
 * 搜索行圆钮（requirements §3.1「固定快捷入口」/ §7.5）：
 * 来源必须是面板「常用」分区的同一份固定项 —— 前 4 个、按固定顺序、点击直接执行；
 * 一个固定项都没有时才回退到设置里的插件入口。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { buildShortcutViews, MAX_SHORTCUTS } from '../../apps/launcher-ui/src/lib/shortcuts'
import type { PluginRuntimeInfo } from '../../packages/plugin-manifest/src/contract'
import type { RankedResult } from '../../apps/launcher-ui/src/lib/types'

function makeResult(key: string, title: string, stale = false): RankedResult {
  return {
    pluginId: key.split(':')[0] ?? 'demo',
    pluginTitle: 'Demo',
    command: 'open',
    item: { id: key, title, icon: 'data:image/png;base64,x', action: { type: 'command', command: 'open' } },
    itemKey: key,
    score: 1,
    pinned: true,
    ...(stale ? { stale: true } : {}),
  }
}

function makePlugin(id: string, title: string, state: PluginRuntimeInfo['state'] = 'active'): PluginRuntimeInfo {
  return {
    id,
    title,
    version: '0.0.1',
    apiVersion: '1',
    capabilities: [],
    deniedCapabilities: [],
    keywords: [],
    keywordsCustomized: false,
    settings: [],
    commands: [],
    state,
    builtin: true,
    essential: false,
    dir: `/tmp/${id}`,
  }
}

test('有固定项：圆钮取固定项前 4 个，点击携带可直接执行的结果项', () => {
  const pinned = Array.from({ length: 6 }, (_, index) => makeResult(`p${index}:open:x${index}`, `固定 ${index}`))
  const views = buildShortcutViews({
    pinned,
    shortcutIds: ['app-launcher'],
    plugins: [makePlugin('app-launcher', '应用启动器')],
  })
  assertEqual(views.length, MAX_SHORTCUTS, '最多 4 个圆钮')
  assertEqual(views.map((view) => view.title).join(','), '固定 0,固定 1,固定 2,固定 3', '按固定顺序取前 4 个')
  assert(views.every((view) => view.result?.itemKey.startsWith('p')), '每个圆钮都带着对应的固定项')
  assertEqual(views[0]?.id, pinned[0]?.itemKey, 'id 用固定项 key，避免同名项冲突')
})

test('固定项失效：圆钮置灰并给原因，仍占固定顺序', () => {
  const views = buildShortcutViews({
    pinned: [makeResult('a:open:x', '还能用'), makeResult('b:open:y', '插件没了', true)],
    plugins: [],
  })
  assertEqual(views.length, 2)
  assertEqual(views[1]?.unavailable, true)
  assertEqual(views[1]?.reason, '插件不可用')
  assertEqual(views[0]?.unavailable, false)
})

test('没有固定项：回退到设置里的插件入口，跳过禁用插件并截到 4 个', () => {
  const plugins = [
    makePlugin('app-launcher', '应用启动器'),
    makePlugin('file-search', '文件搜索'),
    makePlugin('disabled-one', '被禁用的', 'disabled'),
    makePlugin('snips', '备忘快贴'),
    makePlugin('totp', '双重验证码'),
    makePlugin('todo', '待办'),
  ]
  const views = buildShortcutViews({
    pinned: [],
    shortcutIds: ['app-launcher', 'file-search', 'disabled-one', 'snips', 'totp', 'todo'],
    plugins,
  })
  assertEqual(views.map((view) => view.id).join(','), 'app-launcher,file-search,snips,totp', '禁用项不占位')
  assertEqual(views.length, MAX_SHORTCUTS)
  assert(views.every((view) => view.result === undefined), '回退项不是固定项，点击走插件入口')
})

test('显式清空插件入口：没有固定项时一个圆钮都不出', () => {
  const views = buildShortcutViews({ pinned: [], shortcutIds: [], plugins: [makePlugin('snips', '备忘快贴')] })
  assertEqual(views.length, 0)
})

const failed = await run('搜索行固定快捷入口')
if (failed > 0) process.exit(1)
