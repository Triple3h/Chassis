import { assert, assertEqual, run, test } from '../helpers/assert'
import { fileSearchArgs, suggestPlugins } from '../../apps/launcher-ui/src/lib/suggestions'
import { buildSections, buildGridRows, flattenItems } from '../../apps/launcher-ui/src/lib/grid'
import type { PluginRuntimeInfo } from '../../packages/plugin-manifest/src/contract'

function plugin(id: string): PluginRuntimeInfo {
  return {
    id, title: id, state: 'active', version: '1', apiVersion: '1', dir: '', builtin: true, essential: false,
    capabilities: [], deniedCapabilities: [], keywords: [], keywordsCustomized: false, settings: [],
    commands: [{
      name: 'panel', title: id, mode: 'view', hidden: false, contributes: false, searchable: true,
      keywords: [], keywordsCustomized: false,
    }],
  }
}
const plugins = ['file-search', 'json-tools', 'calc-pad', 'translate', 'todo'].map(plugin)
const ids = (query: string) => suggestPlugins(query, plugins, []).map(item => item.pluginId).join(',')

test('按文本内容推荐能接收输入的插件，空输入不推荐', () => {
  assertEqual(ids('  '), '')
  assertEqual(ids('文'), 'file-search,translate')
  assertEqual(ids('明天开会'), 'file-search,translate,todo')
  assertEqual(ids('季度汇总.xlsx'), 'file-search')
  assertEqual(ids('12 + 34'), 'calc-pad,file-search')
  assertEqual(ids('{"test":1}'), 'json-tools,file-search')
})

test('已命中、停用、隐藏和加载出错的入口不重复推荐', () => {
  const file = plugin('file-search')
  const hidden = plugin('translate')
  hidden.commands[0]!.hidden = true
  const broken = plugin('todo')
  broken.commands[0]!.error = '加载失败'
  const hits = suggestPlugins('文件搜索', [file], [])
  assertEqual(hits.length, 1)
  assertEqual(suggestPlugins('明天开会', [file, hidden, broken], hits).length, 0)
  file.state = 'disabled'
  assertEqual(suggestPlugins('文档', [file], []).length, 0)
})

test('最佳匹配排在插件建议前，网格可选且命令快照不附带搜索词', () => {
  const query = '私人文件.doc'
  const best = suggestPlugins('1+2', [plugin('calc-pad')], [])
  const suggestions = suggestPlugins(query, plugins, best)
  const sections = buildSections({
    query, best, suggestions, pinned: [], recent: [], plugins: [], columns: 7,
    expanded: { best: false, pinned: false, recent: false, plugins: false },
  })
  assertEqual(sections.map(s => s.label).join(','), '最佳匹配,用插件处理')
  assertEqual(flattenItems(buildGridRows(sections, 7))[1]?.pluginId, 'file-search')
  assert(!JSON.stringify(suggestions).includes(query))
})

test('文件搜索带入本次原文，直接打开插件或使用别名时清空输入', () => {
  const file = plugin('file-search')
  file.title = '文件搜索'
  file.keywords = ['文件', 'fs', 'File']
  file.commands[0]!.keywords = ['找文件']
  const args = (query: string) => fileSearchArgs(file, 'panel', query)
  assertEqual(args('文件搜')?.text, '文件搜')
  assertEqual(args('fs  项目 A.zip')?.text, '项目 A.zip')
  assertEqual(args('FS 文件')?.text, '文件')
  for (const query of ['', '  ', '文件搜索', '找文件', ' FS ', 'file']) assertEqual(args(query), undefined)
  assertEqual(args('第二次')?.text, '第二次')
  assertEqual(fileSearchArgs(plugin('translate'), 'panel', '测试'), undefined)
  assertEqual(fileSearchArgs(file, 'files', '测试'), undefined)
})

test('显式 fs 搜索优先打开文件搜索，避免误选其他应用', () => {
  const query = 'fs 山野'
  const best = suggestPlugins('12+3', [plugin('calc-pad')], [])
  const suggestions = suggestPlugins(query, plugins, best)
  const sections = buildSections({
    query, best, suggestions, pinned: [], recent: [], plugins: [], columns: 7,
    expanded: { best: false, pinned: false, recent: false, plugins: false },
  })
  assertEqual(flattenItems(buildGridRows(sections, 7))[0]?.pluginId, 'file-search')
  assertEqual(suggestions.length, 1)
})

const failed = await run('搜索文本推荐插件')
if (failed) process.exit(1)
