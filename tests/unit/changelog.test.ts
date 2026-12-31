/**
 * CHANGELOG 生成（scripts/changelog.mjs）：按通道从 Conventional Commits 取条目，
 * `pnpm ship` 与发布 workflow 共用同一份文件。
 *
 * 用临时 git 仓库验证真实行为：tag 作为基线、chore/docs 过滤、notes 提取与幂等。
 */
import { execFileSync, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { assert, assertEqual, run, test } from '../helpers/assert'

const repoRoot = process.env.LAUNCHER_REPO_ROOT ?? process.cwd()
const script = path.join(repoRoot, 'scripts', 'changelog.mjs')

function git(root: string, args: string[]): string {
  return execFileSync('git', ['-C', root, '-c', 'user.name=test', '-c', 'user.email=test@example.com', ...args], {
    encoding: 'utf8',
  }).trim()
}

function write(root: string, rel: string, content: string): void {
  const file = path.join(root, rel)
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.writeFileSync(file, content)
}

function commit(root: string, message: string, files: Record<string, string>): void {
  for (const [rel, content] of Object.entries(files)) write(root, rel, content)
  git(root, ['add', '-A'])
  git(root, ['commit', '-m', message])
}

function changelog(root: string, args: string[], env: Record<string, string> = {}) {
  const result = spawnSync(process.execPath, [script, ...args, '--root', root], {
    encoding: 'utf8',
    env: { ...process.env, ...env },
  })
  return { status: result.status ?? 1, stdout: result.stdout, stderr: result.stderr }
}

test('write：tag 之后按类型分组，chore / 路径外提交不进 changelog', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-tag-'))
  git(root, ['init'])
  commit(root, 'chore: init', { 'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }) })
  git(root, ['tag', 'plugins/demo/0.1.0'])

  commit(root, 'feat(ui): 增加拖动', { 'plugins/demo/src/a.ts': 'a' })
  commit(root, 'fix: 修复边界', { 'plugins/demo/src/b.ts': 'b' })
  commit(root, 'chore: 杂项', { 'plugins/demo/src/c.ts': 'c' })
  commit(root, 'feat: 文档功能', { 'docs/readme.md': 'x' })

  const result = changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(result.status, 0, result.stderr)

  const text = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  assert(/^## \[0\.2\.0\] - \d{4}-\d{2}-\d{2}$/m.test(text), text)
  assert(text.includes('### Added'), text)
  assert(text.includes('- **ui**: 增加拖动'), text)
  assert(text.includes('### Fixed'), text)
  assert(text.includes('- 修复边界'), text)
  assert(!text.includes('杂项'), 'chore 不应进 changelog')
  assert(!text.includes('文档功能'), '路径外的提交不应进 changelog')
  assert(text.indexOf('### Added') < text.indexOf('### Fixed'), '分组顺序应为 Added → Changed → Fixed')

  const again = changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(again.status, 0, again.stderr)
  const after = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  assertEqual(after.split('## [0.2.0]').length - 1, 1, '重复写入不应生成第二个段落')
})

test('write：没有 tag 时以上一次的版本位点改动为基线（首个版本）', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-first-'))
  git(root, ['init'])
  commit(root, 'chore: init', { 'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }) })
  commit(root, 'feat: 初始功能', { 'plugins/demo/src/a.ts': 'a' })

  const result = changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.1.1'])
  assertEqual(result.status, 0, result.stderr)
  const text = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  assert(text.includes('- 初始功能'), text)
})

test('notes：只输出该版本段落，并支持 --github-output', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-notes-'))
  git(root, ['init'])
  commit(root, 'chore: init', { 'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }) })
  git(root, ['tag', 'plugins/demo/0.1.0'])
  commit(root, 'feat: 新能力', { 'plugins/demo/src/a.ts': 'a' })
  changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])

  const plain = changelog(root, ['notes', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(plain.status, 0, plain.stderr)
  assert(plain.stdout.includes('- 新能力'), plain.stdout)
  assert(!plain.stdout.includes('## [0.2.0]'), 'notes 不应带版本标题')

  const output = path.join(root, 'github-output')
  fs.writeFileSync(output, '')
  const withOutput = changelog(
    root,
    ['notes', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0', '--github-output', 'notes'],
    { GITHUB_OUTPUT: output },
  )
  assertEqual(withOutput.status, 0, withOutput.stderr)
  const written = fs.readFileSync(output, 'utf8')
  assert(written.includes('notes<<CHANGELOG_EOF'), written)
  assert(written.includes('- 新能力'), written)
})

test('write：App 通道收录「新增插件清单」的提交，插件内部改动不算', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-app-plugin-'))
  git(root, ['init'])
  commit(root, 'chore: init', {
    'apps/shell/tauri.conf.json': JSON.stringify({ version: '0.1.0' }),
    'apps/launcher-ui/src/App.vue': 'x',
    'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }),
  })
  git(root, ['tag', 'app/0.1.0'])

  commit(root, 'feat(ui): 壳界面调整', { 'apps/launcher-ui/src/App.vue': 'y' })
  commit(root, 'feat(plugins): 新增密码库插件', {
    'plugins/keepass/package.json': JSON.stringify({ version: '0.1.0' }),
    'plugins/keepass/src/App.vue': 'x',
  })
  commit(root, 'feat(keepass): 插件内部改动', { 'plugins/keepass/src/App.vue': 'y' })
  commit(root, 'chore: keepass 升到 0.1.1', {
    'plugins/keepass/package.json': JSON.stringify({ version: '0.1.1' }),
  })

  const result = changelog(root, ['write', '--channel', 'app', '--version', '0.1.1'])
  assertEqual(result.status, 0, result.stderr)
  const text = fs.readFileSync(path.join(root, 'CHANGELOG.md'), 'utf8')
  assert(text.includes('- **ui**: 壳界面调整'), text)
  assert(text.includes('- **plugins**: 新增密码库插件'), text)
  assert(!text.includes('插件内部改动'), '插件内部改动仍走插件通道')
  assert(!text.includes('升到 0.1.1'), 'chore 不应进 changelog')
})

test('write：顶部存在非空 Unreleased 时直接转正并清空，不再重复收集 commit', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-unreleased-promote-'))
  git(root, ['init'])
  commit(root, 'chore: init', {
    'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }),
    'plugins/demo/CHANGELOG.md': [
      '# Changelog — demo',
      '',
      '## [Unreleased]',
      '',
      '### Added',
      '',
      '- **demo**: 面向用户的新能力描述',
      '',
      '### Fixed',
      '',
      '## [0.1.0] - 2026-12-01',
      '',
      '### Added',
      '',
      '- 初始版本',
      '',
    ].join('\n'),
  })
  git(root, ['tag', 'plugins/demo/0.1.0'])
  commit(root, 'feat: 内部开发提交标题', { 'plugins/demo/src/a.ts': 'a' })

  const result = changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(result.status, 0, result.stderr)
  const text = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  const unreleasedAt = text.indexOf('## [Unreleased]')
  const nextAt = text.indexOf('## [0.2.0]')
  const prevAt = text.indexOf('## [0.1.0]')
  assert(unreleasedAt >= 0 && nextAt > unreleasedAt && prevAt > nextAt, text)
  assertEqual(text.slice(unreleasedAt, nextAt).trim(), '## [Unreleased]', '转正后 [Unreleased] 应清空')
  const promoted = text.slice(nextAt, prevAt)
  assert(promoted.includes('- **demo**: 面向用户的新能力描述'), promoted)
  assert(!promoted.includes('### Fixed'), '空小节应被裁掉')
  assert(!promoted.includes('内部开发提交标题'), '转正 [Unreleased] 时不应再重复拼接 commit')

  const notes = changelog(root, ['notes', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(notes.status, 0, notes.stderr)
  assert(notes.stdout.includes('面向用户的新能力描述'), notes.stdout)
})

test('write：Unreleased 为空或仅有占位注释时回落到 commit 收集', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-unreleased-empty-'))
  git(root, ['init'])
  commit(root, 'chore: init', {
    'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }),
    'plugins/demo/CHANGELOG.md': [
      '# Changelog — demo',
      '',
      '## [Unreleased]',
      '',
      '<!-- 占位注释 -->',
      '',
      '### Added',
      '',
      '## [0.1.0] - 2026-12-01',
      '',
      '### Added',
      '',
      '- 初始版本',
      '',
    ].join('\n'),
  })
  git(root, ['tag', 'plugins/demo/0.1.0'])
  commit(root, 'fix(ui): 回落修复条目', { 'plugins/demo/src/a.ts': 'a' })

  const result = changelog(root, ['write', '--channel', 'plugin', '--id', 'demo', '--version', '0.2.0'])
  assertEqual(result.status, 0, result.stderr)
  const text = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  const unreleasedAt = text.indexOf('## [Unreleased]')
  const nextAt = text.indexOf('## [0.2.0]')
  const prevAt = text.indexOf('## [0.1.0]')
  assert(unreleasedAt >= 0 && nextAt > unreleasedAt && prevAt > nextAt, text)
  assertEqual(text.slice(unreleasedAt, nextAt).trim(), '## [Unreleased]', '空 [Unreleased] 应保持整洁')
  assert(text.slice(nextAt, prevAt).includes('- **ui**: 回落修复条目'), text)
})

test('write：显式传入 --notes 时优先写入该说明并保留顶部 Unreleased', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-unreleased-notes-'))
  git(root, ['init'])
  commit(root, 'chore: init', {
    'plugins/demo/package.json': JSON.stringify({ version: '0.1.0' }),
    'plugins/demo/CHANGELOG.md': [
      '# Changelog — demo',
      '',
      '## [Unreleased]',
      '',
      '### Added',
      '',
      '- 留待下版的草稿',
      '',
      '## [0.1.0] - 2026-12-01',
      '',
      '### Added',
      '',
      '- 初始版本',
      '',
    ].join('\n'),
  })
  git(root, ['tag', 'plugins/demo/0.1.0'])

  const result = changelog(root, [
    'write',
    '--channel',
    'plugin',
    '--id',
    'demo',
    '--version',
    '0.2.0',
    '--notes',
    '紧急热修复说明',
  ])
  assertEqual(result.status, 0, result.stderr)
  const text = fs.readFileSync(path.join(root, 'plugins/demo/CHANGELOG.md'), 'utf8')
  const unreleasedAt = text.indexOf('## [Unreleased]')
  const nextAt = text.indexOf('## [0.2.0]')
  const prevAt = text.indexOf('## [0.1.0]')
  assert(unreleasedAt >= 0 && nextAt > unreleasedAt && prevAt > nextAt, text)
  assert(text.slice(unreleasedAt, nextAt).includes('- 留待下版的草稿'), '不应冲掉原有 [Unreleased]')
  assert(text.slice(nextAt, prevAt).includes('- 紧急热修复说明'), text)
})

test('check：拦截错位 Unreleased、嵌套子列表、重复版本与非法标题', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'changelog-check-'))
  write(
    root,
    'CHANGELOG.md',
    [
      '# Changelog',
      '',
      '## [0.1.2] - 2026-12-30',
      '',
      '### Added',
      '',
      '- 正常条目',
      '  - 嵌套子项',
      '',
      '## [Unreleased]',
      '',
      '## [0.1.2] - 2026-12-29',
      '',
      '## [bad-heading]',
      '',
    ].join('\n'),
  )

  const failed = changelog(root, ['check'])
  assertEqual(failed.status, 1, '格式违规必须返回非零退出码')
  assert(failed.stderr.includes('嵌套子列表'), failed.stderr)
  assert(failed.stderr.includes('位于所有已发版本之前'), failed.stderr)
  assert(failed.stderr.includes('重复版本段落'), failed.stderr)
  assert(failed.stderr.includes('版本标题格式不正确'), failed.stderr)

  const writeRejected = changelog(root, ['write', '--channel', 'app', '--version', '0.1.3'])
  assertEqual(writeRejected.status, 1, 'write 在原文件格式非法时也必须阻断')

  write(
    root,
    'CHANGELOG.md',
    [
      '# Changelog',
      '',
      '## [Unreleased]',
      '',
      '### Added',
      '',
      '- 面向用户的平级条目',
      '',
      '## [0.1.2] - 2026-12-30',
      '',
      '### Fixed',
      '',
      '- 修复项',
      '',
    ].join('\n'),
  )
  const ok = changelog(root, ['check'])
  assertEqual(ok.status, 0, ok.stderr)
})

test('check：本仓库全部 CHANGELOG 文件通过格式校验', () => {
  const result = changelog(repoRoot, ['check'])
  assertEqual(result.status, 0, result.stderr)
})

run()
