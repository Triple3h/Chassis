import assert from 'node:assert/strict'
import { base64ToBytes, bytesToBase64, concatBytes } from '../src/core/bytes'
import {
  fileNameOf,
  formatRelative,
  groupOptions,
  searchEntries,
  treeRows,
  type EntryView,
  type GroupView,
} from '../src/core/model'
import { generatePassword } from '../src/core/password'
import { decodeBase32, parseOtp, totpCode, totpSecondsLeft } from '../src/core/totp'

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

/** RFC 6238 的种子：ASCII "12345678901234567890" 的 Base32 */
const RFC_SECRET_B32 = ['GEZD', 'GNBV', 'GY3T', 'QOJQ', 'GEZD', 'GNBV', 'GY3T', 'QOJQ'].join('')
const RFC_SECRET_ASCII = '12345678901234567890'

/* --------------------------------------------------------------- Base32 */

await test('Base32 解码：RFC 4648 向量与容错', () => {
  assert.equal(new TextDecoder().decode(decodeBase32('MZXW6YTBOI') ?? new Uint8Array()), 'foobar')
  const groups = RFC_SECRET_B32.match(/.{4}/g) ?? []
  const variants = [RFC_SECRET_B32, RFC_SECRET_B32.toLowerCase(), groups.join(' '), groups.join('-'), RFC_SECRET_B32 + '====']
  for (const variant of variants) {
    assert.equal(new TextDecoder().decode(decodeBase32(variant) ?? new Uint8Array()), RFC_SECRET_ASCII)
  }
  assert.equal(decodeBase32('GEZD1NBV'), null, '非法字符应返回 null')
  assert.equal(decodeBase32(''), null)
})

/* --------------------------------------------------------------- TOTP */

await test('parseOtp：otpauth 链接与裸 Base32', () => {
  const params = parseOtp('otpauth://totp/Example:alice?secret=' + RFC_SECRET_B32 + '&digits=8&period=60&algorithm=SHA256')
  assert.ok(params, '应能解析')
  assert.equal(params.digits, 8)
  assert.equal(params.period, 60)
  assert.equal(params.algorithm, 'SHA-256')

  const raw = parseOtp(RFC_SECRET_B32)
  assert.ok(raw && raw.digits === 6 && raw.period === 30 && raw.algorithm === 'SHA-1')

  // KeePassXC 会把 secret 写成百分号编码，URL 解析后应还原
  const encoded = parseOtp('otpauth://totp/x?secret=' + encodeURIComponent(RFC_SECRET_B32.toLowerCase()))
  assert.ok(encoded, '小写 secret 也要认')

  assert.equal(parseOtp('https://example.com'), null)
  assert.equal(parseOtp('otpauth://hotp/x?secret=' + RFC_SECRET_B32), null, '只做 TOTP')
  assert.equal(parseOtp('otpauth://totp/x?secret=%%%'), null)
})

await test('totpCode：RFC 6238 标准向量', async () => {
  const params = parseOtp('otpauth://totp/RFC?secret=' + RFC_SECRET_B32 + '&digits=8')
  assert.ok(params)
  assert.equal(await totpCode(params, 59_000), '94287082')
  assert.equal(await totpCode(params, 1_111_111_109_000), '07081804')
  assert.equal(await totpCode(params, 1_111_111_111_000), '14050471')
  assert.equal(await totpCode(params, 1_234_567_890_000), '89005924')
})

await test('totpSecondsLeft：按时间步递减', () => {
  const params = parseOtp(RFC_SECRET_B32)
  assert.ok(params)
  assert.equal(totpSecondsLeft(params, 30_000), 30)
  assert.equal(totpSecondsLeft(params, 31_000), 29)
  assert.equal(totpSecondsLeft(params, 59_999), 1)
})

/* --------------------------------------------------------------- 密码生成 */

await test('generatePassword：长度与字符集约束', () => {
  const password = generatePassword({
    length: 24,
    uppercase: true,
    lowercase: true,
    digits: true,
    symbols: true,
    avoidAmbiguous: false,
  })
  assert.equal(password.length, 24)
  assert.match(password, /[A-Z]/)
  assert.match(password, /[a-z]/)
  assert.match(password, /[0-9]/)
  assert.match(password, /[!@#$%^&*()\-_=+[\]{};:,.?]/)

  const digitsOnly = generatePassword({
    length: 100,
    uppercase: false,
    lowercase: false,
    digits: true,
    symbols: false,
    avoidAmbiguous: false,
  })
  assert.equal(digitsOnly.length, 64, '长度上限 64')
  assert.match(digitsOnly, /^[0-9]+$/)

  const none = generatePassword({
    length: 20,
    uppercase: false,
    lowercase: false,
    digits: false,
    symbols: false,
    avoidAmbiguous: true,
  })
  assert.equal(none, '')

  for (let index = 0; index < 20; index++) {
    const safe = generatePassword({
      length: 32,
      uppercase: true,
      lowercase: true,
      digits: true,
      symbols: true,
      avoidAmbiguous: true,
    })
    assert.doesNotMatch(safe, /[Il1O0o]/, '排除易混字符')
  }
})

/* --------------------------------------------------------------- 字节工具 */

await test('base64 往返与拼接', () => {
  const bytes = new Uint8Array(70000)
  for (let index = 0; index < bytes.length; index++) bytes[index] = index % 251
  const roundTrip = base64ToBytes(bytesToBase64(bytes))
  assert.equal(roundTrip.length, bytes.length)
  assert.deepEqual([...roundTrip.subarray(0, 400)], [...bytes.subarray(0, 400)])

  const joined = concatBytes([new Uint8Array([1, 2]), new Uint8Array([]), new Uint8Array([3])])
  assert.deepEqual([...joined], [1, 2, 3])
})

/* --------------------------------------------------------------- 快照 / 搜索 */

function entry(uuid: string, title: string, groupUuid: string, groupPath: string, tags: string[] = ['工作']): EntryView {
  return {
    uuid,
    groupUuid,
    groupPath,
    title,
    username: 'alice@example.com',
    password: 'p@ss',
    url: 'https://example.com',
    notes: '',
    otp: '',
    tags,
    custom: [{ key: 'PIN', value: '1234', secret: false }],
    createdAt: 0,
    updatedAt: 0,
  }
}

function group(uuid: string, name: string, depth: number, entries: EntryView[], children: GroupView[]): GroupView {
  return { uuid, name, path: name, depth, children, entries, total: entries.length + children.reduce((s, c) => s + c.total, 0) }
}

await test('searchEntries：标题 / 用户名 / 标签 / 自定义字段 / 路径', () => {
  const list = [entry('a', 'GitHub', 'g1', '工作'), entry('b', '邮箱', 'g2', '个人', ['个人'])]
  assert.deepEqual(searchEntries(list, 'git').map((item) => item.uuid), ['a'])
  assert.deepEqual(searchEntries(list, 'alice').map((item) => item.uuid), ['a', 'b'])
  assert.deepEqual(searchEntries(list, '工作').map((item) => item.uuid), ['a'])
  assert.deepEqual(searchEntries(list, '个人').map((item) => item.uuid), ['b'])
  assert.deepEqual(searchEntries(list, 'PIN').map((item) => item.uuid), ['a', 'b'])
  assert.deepEqual(searchEntries(list, '  '), [])
})

await test('treeRows：折叠后不再展开子组与条目', () => {
  const child = group('c', '子组', 1, [entry('e2', '条目二', 'c', '工作 / 子组')], [])
  const root = group('r', '工作', 0, [entry('e1', '条目一', 'r', '工作')], [child])

  const expanded = treeRows([root], new Set())
  assert.deepEqual(
    expanded.map((row) => (row.kind === 'group' ? 'g:' + row.group.uuid : 'e:' + row.entry.uuid)),
    ['g:r', 'g:c', 'e:e2', 'e:e1'],
  )
  assert.equal(expanded.find((row) => row.kind === 'entry')?.depth, 2)

  const collapsed = treeRows([root], new Set(['r']))
  assert.deepEqual(collapsed.map((row) => (row.kind === 'group' ? 'g:' + row.group.uuid : 'e:' + row.entry.uuid)), ['g:r'])
})

await test('groupOptions：子组带缩进', () => {
  const child = group('c', '子组', 1, [], [])
  const root = group('r', '工作', 0, [], [child])
  const options = groupOptions([root])
  assert.deepEqual(options.map((item) => item.id), ['r', 'c'])
  assert.ok(options[1]?.label.endsWith('子组'))
  assert.ok((options[1]?.label.length ?? 0) > 2, '应有缩进')
})

await test('fileNameOf 与相对时间', () => {
  assert.equal(fileNameOf('/Users/a/Library/Mobile Documents/x/密码库'), '密码库')
  assert.equal(fileNameOf('C:\\Users\\a\\vault.kdbx'), 'vault.kdbx')
  assert.equal(formatRelative(0, 1000), '未知')
  assert.equal(formatRelative(1000, 1500), '刚刚')
  assert.equal(formatRelative(1, 120_001), '2 分钟前')
})

console.log('\n' + passed + ' 个用例通过')
