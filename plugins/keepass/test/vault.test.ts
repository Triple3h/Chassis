/**
 * 密码库加密与数据操作的集成用例（无头）：
 * 新建/打开（含密钥文件）、图标/过期/附件落盘、历史恢复、回收站、跨库导入。
 * 全部走真实 kdbxweb + hash-wasm 路径（与插件视图同一套代码），只把 KDF 换成 AES 以加速。
 */
import assert from 'node:assert/strict'
import { createVault, openVault, saveVault } from '../src/core/kdbx'
import {
  buildSnapshot,
  entryHistoryViews,
  moveToRecycleBin,
  pushHistoryEntry,
  restoreHistoryEntry,
  searchEntries,
} from '../src/core/model'

let passed = 0
async function test(name: string, fn: () => void | Promise<void>): Promise<void> {
  try {
    await fn()
    passed++
    console.log('  ✓ ' + name)
  } catch (err) {
    console.error('  ✗ ' + name)
    console.error(err instanceof Error ? err.stack : err)
    process.exitCode = 1
  }
}

const PASSWORD = ['demo', 'pass'].join('-')

function bytes(size: number, fill = 7): Uint8Array {
  const out = new Uint8Array(size)
  out.fill(fill)
  return out
}

await test('新建密码库：往返解密；错误密码被拒', async () => {
  const db = await createVault({ name: '往返库', password: PASSWORD, kdf: 'aes' })
  const saved = await saveVault(db)
  assert(saved.length > 0)

  const opened = await openVault(saved, PASSWORD)
  assert.equal(opened.getDefaultGroup().name, '往返库')
  await assert.rejects(() => openVault(saved, 'wrong-pass'))
})

await test('密钥文件：空密码 + 密钥文件可开；缺密钥文件被拒', async () => {
  const key = bytes(32, 9)
  const db = await createVault({ name: '密钥库', password: '', keyFile: key, kdf: 'aes' })
  const saved = await saveVault(db)

  const opened = await openVault(saved, '', key)
  assert.equal(opened.getDefaultGroup().name, '密钥库')
  await assert.rejects(() => openVault(saved, ''), '没有密钥文件不能开')
  await assert.rejects(() => openVault(saved, 'pw', bytes(32, 1)), '错误密钥文件不能开')
})

await test('快照：图标 / 过期 / 附件摘要可读，且写盘后仍保留', async () => {
  const db = await createVault({ name: '元数据库', password: 'p', kdf: 'aes' })
  const group = db.getDefaultGroup()
  const entry = db.createEntry(group)
  entry.fields.set('Title', 'Alpha')
  entry.icon = 14
  entry.times.expires = true
  entry.times.expiryTime = new Date(Date.now() + 86_400_000)
  const binary = await db.createBinary(bytes(3, 1))
  entry.binaries.set('note.bin', binary)

  const saved = await saveVault(db)
  const reopened = await openVault(saved, 'p')
  const view = buildSnapshot(reopened).entries.find((item) => item.title === 'Alpha')
  assert(view, '条目应存在')
  assert.equal(view?.icon, 14)
  assert.equal(view?.expires, true)
  assert.ok((view?.expiryTime ?? 0) > Date.now())
  assert.equal(view?.attachments.length, 1)
  assert.equal(view?.attachments[0]?.name, 'note.bin')
  assert.equal(view?.attachments[0]?.size, 3)
})

await test('历史：编辑后能读到旧版本并恢复（附件也跟随）', async () => {
  const db = await createVault({ name: '历史库', password: 'p', kdf: 'aes' })
  const group = db.getDefaultGroup()
  const entry = db.createEntry(group)
  entry.fields.set('Title', '旧标题')
  entry.binaries.set('h.bin', await db.createBinary(bytes(2, 4)))
  pushHistoryEntry(entry)
  entry.fields.set('Title', '新标题')
  entry.binaries.delete('h.bin')

  const views = entryHistoryViews(entry, group.uuid.id, '历史库')
  assert.equal(views.length, 1)
  assert.equal(views[0]?.title, '旧标题')
  assert.equal(views[0]?.attachments.length, 1, '历史版本要带上附件')

  assert(restoreHistoryEntry(entry, 0))
  assert.equal(entry.fields.get('Title'), '旧标题')
  assert(entry.binaries.has('h.bin'), '恢复后附件应回来')
  // 恢复动作本身也应该留下历史（恢复前的「新标题」+ 当时的附件表）
  assert.equal(entry.history.length, 2)
  assert(entry.history.some((item) => item.fields.get('Title') === '新标题'))
})

await test('回收站：删除进回收站、全局搜索不命中、可移回', async () => {
  const db = await createVault({ name: '回收库', password: 'p', kdf: 'aes' })
  const group = db.getDefaultGroup()
  const entry = db.createEntry(group)
  entry.fields.set('Title', 'BinItem')
  moveToRecycleBin(db, entry)

  const snapshot = buildSnapshot(db)
  const previous = entry.previousParentGroup as unknown
  const previousId = typeof previous === 'string' ? previous : (previous as { id?: string } | undefined)?.id
  assert.equal(previousId, group.uuid.id, '删除时应记住原分组')
  assert(snapshot.recycle, '应有回收站')
  assert.equal(snapshot.recycle?.entries.length, 1)
  assert.equal(snapshot.entries.length, 0, '回收站条目不属于主库条目')
  assert.equal(searchEntries(snapshot.entries, 'BinItem').length, 0)

  const target = snapshot.entryObjects.get(snapshot.recycle!.entries[0]!.uuid)
  assert(target, '回收站条目对象应可取到')
  db.move(target!, group)
  const after = buildSnapshot(db)
  assert.equal(after.recycle?.entries.length, 0)
  assert.equal(after.entries.length, 1)
  assert.equal(after.entries[0]?.title, 'BinItem')
})

await test('跨库导入：importEntry 落到新分组且保留历史/附件', async () => {
  const source = await createVault({ name: '来源', password: 'p', kdf: 'aes' })
  const sourceEntry = source.createEntry(source.getDefaultGroup())
  sourceEntry.fields.set('Title', 'Imported')
  sourceEntry.pushHistory()
  sourceEntry.fields.set('Title', 'Imported v2')
  sourceEntry.binaries.set('a.bin', await source.createBinary(bytes(2, 3)))

  const dest = await createVault({ name: '目标', password: 'p', kdf: 'aes' })
  const target = dest.createGroup(dest.getDefaultGroup(), '导入 · 来源')
  dest.importEntry(sourceEntry, target, source)

  const view = buildSnapshot(dest).entries.find((item) => item.title === 'Imported v2')
  assert(view, '导入条目应存在')
  assert.equal(view?.groupPath, '导入 · 来源')
  assert.equal(view?.historyCount, 1)
  assert.equal(view?.attachments.length, 1)
})

await test('同根合并：db.merge 取并集', async () => {
  const base = await createVault({ name: '合并库', password: 'p', kdf: 'aes' })
  const saved = await saveVault(base)
  const left = await openVault(saved, 'p')
  const right = await openVault(saved, 'p')

  const extra = right.createEntry(right.getDefaultGroup())
  extra.fields.set('Title', 'FromCopy')
  left.merge(right)

  const titles = buildSnapshot(left).entries.map((item) => item.title)
  assert(titles.includes('FromCopy'), '合并后应包含另一边的条目：' + titles.join(','))
})
