import assert from 'node:assert/strict'
import { base64ToBytes, bytesToBase64, concatBytes } from '../src/core/bytes'
import {
  collectEntries,
  displayHost,
  fileNameOf,
  formatRelative,
  formatShortDate,
  groupAncestors,
  groupOptions,
  groupParent,
  groupTreeRows,
  searchEntries,
  type EntryView,
  type GroupView,
} from '../src/core/model'
import {
  entriesToCsv,
  csvRowsToDrafts,
  detectColumns,
  parseCsv,
  toCsv,
} from '../src/core/csv'
import { iconNameById } from '../src/core/icons'
import { DEFAULT_PASSPHRASE_OPTIONS, generatePassphrase } from '../src/core/passphrase'
import { buildReport, isWeakPassword } from '../src/core/report'
import { parseQuery, searchEntries as searchBySyntax } from '../src/core/search'
import { evaluatePasswordStrength, generatePassword, tokenizePassword } from '../src/core/password'
import { decodeBase32, parseOtp, totpCode, totpSecondsLeft } from '../src/core/totp'
import { formatCountdown, idleRemainingSeconds, isIdleExpired } from '../src/core/idle'
import { DEFAULT_PREFS } from '../src/core/prefs'
import { assignGroupColors, GROUP_COLOR_COUNT } from '../src/core/groupColor'
import { bumpEntryUsage, compareEntries, emptyVaultUsage, getEntryUsage, sortGroupsByUsage } from '../src/core/usage'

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

  for (let index = 0; index < 40; index++) {
    const safe = generatePassword({
      length: 32,
      uppercase: true,
      lowercase: true,
      digits: true,
      symbols: true,
      avoidAmbiguous: true,
    })
    assert.equal(safe.length, 32)
    assert.match(safe, /[A-Z]/)
    assert.match(safe, /[a-z]/)
    assert.match(safe, /[0-9]/)
    assert.match(safe, /[!@#$%^&*()\-_=+[\]{};:,.?]/)
    assert.doesNotMatch(safe, /[Il1O0o]/, '排除易混字符')
  }
})

await test('evaluatePasswordStrength 与 tokenizePassword', () => {
  const empty = evaluatePasswordStrength('')
  assert.equal(empty.score, 0)
  assert.equal(empty.tone, 'muted')

  const weak = evaluatePasswordStrength('123456')
  assert.equal(weak.score, 1)
  assert.equal(weak.tone, 'danger')

  const fair = evaluatePasswordStrength('ax9m2qzrtb')
  assert.equal(fair.score, 2)
  assert.equal(fair.tone, 'warn')

  const good = evaluatePasswordStrength('Kx9mP2qzRt')
  assert.equal(good.score, 3)
  assert.equal(good.tone, 'success')

  const strong = evaluatePasswordStrength('K9#vP2$mQ8@zL4!wR7&x')
  assert.equal(strong.score, 4)
  assert.equal(strong.tone, 'success')
  assert.ok(strong.entropyBits >= 80)

  const tokens = tokenizePassword('abc123!@#XY')
  assert.deepEqual(tokens, [
    { text: 'abc', kind: 'letter' },
    { text: '123', kind: 'digit' },
    { text: '!@#', kind: 'symbol' },
    { text: 'XY', kind: 'letter' },
  ])
})

await test('displayHost 与 formatShortDate', () => {
  assert.equal(displayHost('https://www.github.com/user/repo/'), 'github.com/user/repo')
  assert.equal(displayHost('http://localhost:3000/'), 'localhost:3000')
  assert.equal(displayHost('  '), '')

  const now = new Date('2026-12-16T10:00:00Z').getTime()
  const sameYear = new Date('2026-03-05T10:00:00Z').getTime()
  const prevYear = new Date('2024-11-20T10:00:00Z').getTime()
  assert.equal(formatShortDate(0, now), '—')
  assert.equal(formatShortDate(sameYear, now), '03-05')
  assert.equal(formatShortDate(prevYear, now), '2024-11')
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
    icon: 0,
    expires: false,
    expiryTime: 0,
    attachments: [],
    historyCount: 0,
    createdAt: 0,
    updatedAt: 0,
    usageCount: 0,
    lastAccessAt: 0,
  }
}

function group(uuid: string, name: string, depth: number, entries: EntryView[], children: GroupView[]): GroupView {
  return {
    uuid,
    name,
    path: name,
    depth,
    icon: 0,
    isRecycle: false,
    children,
    entries,
    total: entries.length + children.reduce((s, c) => s + c.total, 0),
  }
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

await test('groupTreeRows：只出组，折叠后不再展开子组', () => {
  const child = group('c', '子组', 1, [entry('e2', '条目二', 'c', '工作 / 子组')], [])
  const root = group('r', '工作', 0, [entry('e1', '条目一', 'r', '工作')], [child])

  const expanded = groupTreeRows([root], new Set())
  assert.deepEqual(expanded.map((row) => row.group.uuid), ['r', 'c'])
  assert.equal(expanded[1]?.group.depth, 1)

  const collapsed = groupTreeRows([root], new Set(['r']))
  assert.deepEqual(collapsed.map((row) => row.group.uuid), ['r'])
})

await test('collectEntries：包含子组条目并按标题排序', () => {
  const child = group('c', '子组', 1, [entry('e2', 'B 条目', 'c', '工作 / 子组')], [])
  const root = group(
    'r',
    '工作',
    0,
    [entry('e1', 'A 条目', 'r', '工作'), entry('e3', 'C 条目', 'r', '工作')],
    [child],
  )
  assert.deepEqual(collectEntries(root).map((item) => item.uuid), ['e1', 'e2', 'e3'])
  assert.deepEqual(collectEntries(child).map((item) => item.uuid), ['e2'])
})

await test('groupAncestors：给出从顶层到目标组的展开链', () => {
  const leaf = group('l', '叶子', 2, [], [])
  const child = group('c', '子组', 1, [], [leaf])
  const root = group('r', '工作', 0, [], [child])
  assert.deepEqual(groupAncestors([root], 'l'), ['r', 'c'])
  assert.deepEqual(groupAncestors([root], 'r'), [])
  assert.equal(groupAncestors([root], 'missing'), null)
  assert.equal(groupParent([root], 'l')?.uuid, 'c')
  assert.equal(groupParent([root], 'r'), null)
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

await test('高级搜索：字段前缀 / 引号 / 正则 / 未知前缀', () => {
  const list = [entry('a', 'GitHub', 'g1', '工作 / 开发'), entry('b', '邮箱', 'g2', '个人', ['个人'])]
  const parsed = parseQuery('title:git user:"alice@example.com"')
  assert.deepEqual(parsed.filters.map((item) => item.field), ['title', 'user'])
  assert.deepEqual(searchBySyntax(list, 'title:git').map((item) => item.uuid), ['a'])
  assert.deepEqual(searchBySyntax(list, 'tag:个人').map((item) => item.uuid), ['b'])
  assert.deepEqual(searchBySyntax(list, 'group:"工作 / 开发"').map((item) => item.uuid), ['a'])
  assert.deepEqual(searchBySyntax(list, 're:^GIT').map((item) => item.uuid), ['a'])
  assert.deepEqual(searchBySyntax(list, 'PIN:1234'), [], '未知前缀按字面量处理')
  assert.deepEqual(searchBySyntax(list, 'field:PIN').map((item) => item.uuid), ['a', 'b'])
  assert.deepEqual(searchBySyntax(list, 'title:mail'), [])
})

await test('密码短语：词数 / 分隔符 / 大写 / 数字', () => {
  const words = ['alpha', 'bravo', 'charlie', 'delta', 'echo']
  const phrase = generatePassphrase({ ...DEFAULT_PASSPHRASE_OPTIONS, words: 4, separator: '.', capitalize: false }, words)
  const parts = phrase.split('.')
  assert.equal(parts.length, 4)
  assert(parts.every((part) => words.includes(part)))
  const numbered = generatePassphrase(
    { ...DEFAULT_PASSPHRASE_OPTIONS, words: 3, separator: '-', capitalize: true, includeNumber: true },
    words,
  )
  assert.match(numbered, /[A-Z]/, '首字母大写')
  assert.match(numbered, /\d{2}/, '随机附加数字')
})

await test('安全报告：弱口令 / 重复 / 过期 / 陈旧 / 无 TOTP', () => {
  assert(isWeakPassword('short'))
  assert(isWeakPassword('abcdefghijkl'), '单一字符类')
  assert(isWeakPassword('aaaaaaaaaaaa1'), '重复字符')
  assert(!isWeakPassword('Tr0ub4dor&3!x'))

  const now = Date.now()
  const a = { ...entry('a', 'A', 'g', '工作'), password: 'same-pass-1', expires: true, expiryTime: now - 1000 }
  const b = { ...entry('b', 'B', 'g', '工作'), password: 'same-pass-1', updatedAt: now - 400 * 24 * 3600 * 1000 }
  const c = { ...entry('c', 'C', 'g', '工作'), password: 'Tr0ub4dor&3!x', url: 'https://x', otp: '' }
  const report = buildReport([a, b, c], now)
  assert.deepEqual(report.duplicates.map((item) => item.entries.length), [2])
  assert.deepEqual(report.expired.map((item) => item.uuid), ['a'])
  assert.deepEqual(report.stale.map((item) => item.uuid), ['b'])
  assert(report.noTotp.some((item) => item.uuid === 'c'))
})

await test('CSV：引号 / 换行 / BOM / 列识别', () => {
  const text = '\uFEFFTitle,UserName,Password\r\n"Git, Hub",alice,"p""ass"\r\nmail,,"line1\nline2"\r\n'
  const rows = parseCsv(text)
  assert.equal(rows.length, 3)
  assert.deepEqual(rows[1], ['Git, Hub', 'alice', 'p"ass'])
  assert.equal(rows[2]?.[2], 'line1\nline2')

  const map = detectColumns(rows[0] ?? [])
  assert.equal(map.Title, 0)
  assert.equal(map.Username, 1)
  assert.equal(map.Password, 2)
  const drafts = csvRowsToDrafts(rows.slice(1), map)
  assert.equal(drafts.length, 2)
  assert.equal(drafts[0]?.title, 'Git, Hub')
  assert.equal(drafts[0]?.password, 'p"ass')

  const csv = toCsv([['a,b', 'c"d']])
  assert.equal(csv, '"a,b","c""d"\r\n')
  const roundTrip = parseCsv(csv)
  assert.deepEqual(roundTrip, [['a,b', 'c"d']])

  const full = entriesToCsv([{ ...entry('x', 'X', 'g', '工作'), tags: ['a', 'b'] }])
  assert(full.startsWith('Group,Title,Username,Password,URL,Notes,TOTP,Tags'))
  assert(full.includes('工作'))
})

await test('条目图标映射：已知 id 有图标，未知回落', () => {
  assert.equal(iconNameById(0), 'key')
  assert.equal(iconNameById(1), 'globe')
  assert.equal(iconNameById(999), null)
})

await test('闲置锁定：默认 2 分钟、剩余秒数计算与倒计时格式化', () => {
  assert.equal(DEFAULT_PREFS.autoLockSeconds, 120)
  const base = 1_000_000
  assert.equal(isIdleExpired(base, base + 300_000, 0), false, '关闭自动锁定时不超时')
  assert.equal(isIdleExpired(0, base + 300_000, 120), false, '无有效活跃时间时不超时')
  assert.equal(isIdleExpired(base, base + 119_999, 120), false, '未满 2 分钟不应锁定')
  assert.equal(isIdleExpired(base, base + 120_000, 120), true, '满 2 分钟应锁定')
  assert.equal(isIdleExpired(base, base + 200_000, 120), true, '超过 2 分钟应锁定')
  assert.equal(isIdleExpired(base, base - 1_000, 120), false, '系统时间回拨不应误判超时')

  assert.equal(idleRemainingSeconds(base, base, 0), null, '关闭自动锁定无倒计时')
  assert.equal(idleRemainingSeconds(0, base, 120), null, '未解锁时无倒计时')
  assert.equal(idleRemainingSeconds(base, base, 120), 120)
  assert.equal(idleRemainingSeconds(base, base + 55_001, 120), 65)
  assert.equal(idleRemainingSeconds(base, base + 125_000, 120), 0)
  assert.equal(idleRemainingSeconds(base, base - 2_000, 120), 120, '时钟回拨时夹紧到上限')

  assert.equal(formatCountdown(120), '02:00')
  assert.equal(formatCountdown(65), '01:05')
  assert.equal(formatCountdown(9), '00:09')
  assert.equal(formatCountdown(-3), '00:00')
})

await test('分组浅色分配：同级防碰撞、避开父组且增删重排稳定', () => {
  const siblings = Array.from({ length: GROUP_COLOR_COUNT }, (_, idx) =>
    group(`g-${idx}`, `分组 ${idx}`, 0, [], idx === 0 ? [group('child-a', '子组 A', 1, [], [])] : []),
  )
  const first = assignGroupColors(siblings)
  assert.equal(first.changed, true)

  const siblingTones = siblings.map((item) => first.map[item.uuid])
  assert.equal(new Set(siblingTones).size, GROUP_COLOR_COUNT, '8 个同级分组应获得互不相同的色号')
  assert.notEqual(first.map['child-a'], first.map['g-0'], '子分组应尽量避开直接父分组颜色')

  // 再次对已分配树运行：无变更
  const repeat = assignGroupColors(siblings, first.map)
  assert.equal(repeat.changed, false)
  assert.deepEqual(repeat.map, first.map)

  // 删除一个分组并把剩余分组重排，既有分组颜色必须保持稳定；新加分组应补位空出的色号
  const removedTone = first.map['g-3']!
  const reordered = [siblings[7]!, siblings[0]!, siblings[2]!, siblings[1]!, siblings[4]!, siblings[5]!, siblings[6]!]
  const withAdded = [...reordered, group('g-new', '新分组', 0, [], [])]
  const next = assignGroupColors(withAdded, first.map)
  assert.equal(next.changed, true)
  for (const item of reordered) {
    assert.equal(next.map[item.uuid], first.map[item.uuid], '既有分组色号不应受增删重排影响')
  }
  assert.equal(next.map['g-new'], removedTone, '新增分组应拾取同级未占用的色号')
})

await test('使用统计与倒序排序：条目计数优先、同次数按最近使用、分组递归汇总', () => {
  const eA = { ...entry('a', 'Alpha', 'g1', '工作'), usageCount: 0, lastAccessAt: 9_999_999 }
  const eB = { ...entry('b', 'Beta', 'g1', '工作'), usageCount: 2, lastAccessAt: 2_000 }
  const eC = { ...entry('c', 'Gamma', 'g2', '社交'), usageCount: 0, lastAccessAt: 0 }
  const eD = { ...entry('d', 'Delta', 'g2', '社交'), usageCount: 0, lastAccessAt: 0 }

  let usage = emptyVaultUsage()
  // eA 虽然带有新建条目默认的 lastAccessAt，但 usageCount === 0，有效统计应归零
  assert.deepEqual(getEntryUsage(eA, usage), { count: 0, lastUsedAt: 0 })

  usage = bumpEntryUsage(usage, 'c', 5_000)
  usage = bumpEntryUsage(usage, 'c', 8_000)
  usage = bumpEntryUsage(usage, 'd', 9_000)
  // 此时次数：c=2(8000), b=2(2000), d=1(9000), a=0(0)
  const list = [eA, eD, eB, eC]
  const desc = [...list].sort((x, y) => compareEntries(x, y, 'usage', -1, usage))
  assert.deepEqual(
    desc.map((item) => item.uuid),
    ['c', 'b', 'd', 'a'],
    '应按使用次数降序、同次数按最近使用时间降序排列',
  )

  // 全部未使用时兜底按中文/字母标题升序
  const unused = [entry('z', 'Zebra', 'g1', '工作'), entry('m', 'Apple', 'g1', '工作')]
  const unusedSorted = [...unused].sort((x, y) => compareEntries(x, y, 'usage', -1, emptyVaultUsage()))
  assert.deepEqual(
    unusedSorted.map((item) => item.uuid),
    ['m', 'z'],
  )

  // 正序切换验证
  const asc = [...list].sort((x, y) => compareEntries(x, y, 'usage', 1, usage))
  assert.deepEqual(
    asc.map((item) => item.uuid),
    ['a', 'd', 'b', 'c'],
  )

  // 分组递归汇总：子组使用次数应冒泡至父组，且原数组不被修改
  const childHot = group('gc', '高频子组', 1, [eC], [])
  const childCold = group('gd', '低频子组', 1, [eD], [])
  const gWork = group('g1', '工作', 0, [eA, eB], [])
  const gSocial = group('g2', '社交', 0, [], [childCold, childHot])
  const rawTree = [gWork, gSocial]
  const sortedTree = sortGroupsByUsage(rawTree, usage)
  // gSocial 总次数 = c(2) + d(1) = 3；gWork 总次数 = a(0) + b(2) = 2
  assert.deepEqual(
    sortedTree.map((item) => item.uuid),
    ['g2', 'g1'],
  )
  assert.deepEqual(
    sortedTree[0]?.children.map((item) => item.uuid),
    ['gc', 'gd'],
  )
  assert.deepEqual(
    rawTree.map((item) => item.uuid),
    ['g1', 'g2'],
    'sortGroupsByUsage 不应原地修改原分组数组',
  )
})

console.log('\n' + passed + ' 个用例通过')
