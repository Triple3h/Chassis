import { assert, assertEqual, run, test } from '../helpers/assert'
import { KEEP_ALIVE_RESUME_MS, shouldResumePluginView, viewKey } from '../../apps/launcher-ui/src/lib/viewKeepAlive'

test('viewKey 生成 pluginId:command 唯一键', () => {
  assertEqual(viewKey('alpha', 'panel'), 'alpha:panel')
})

test('未声明 keepAlive 或无有效隐藏时刻：不恢复插件页', () => {
  const now = 1_000_000
  assertEqual(
    shouldResumePluginView({ view: null, hiddenAtMs: now - 1000, nowMs: now }),
    false,
    '无当前视图时不应恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: false }, hiddenAtMs: now - 1000, nowMs: now }),
    false,
    'keepAlive=false 时不应恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: 0, nowMs: now }),
    false,
    '没有记录隐藏时刻时不应恢复',
  )
})

test('声明 keepAlive 时：隐藏 2 分钟内恢复，超时或时钟回拨不恢复', () => {
  const hiddenAt = 1_000_000
  assertEqual(KEEP_ALIVE_RESUME_MS, 120_000)
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: hiddenAt, nowMs: hiddenAt + 10_000 }),
    true,
    '隐藏 10 秒内唤出应当恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: hiddenAt, nowMs: hiddenAt + 119_999 }),
    true,
    '隐藏差 1ms 到 2 分钟仍应恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: hiddenAt, nowMs: hiddenAt + 120_000 }),
    false,
    '恰好满 2 分钟不应恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: hiddenAt, nowMs: hiddenAt + 150_000 }),
    false,
    '超过 2 分钟不应恢复',
  )
  assertEqual(
    shouldResumePluginView({ view: { keepAlive: true }, hiddenAtMs: hiddenAt, nowMs: hiddenAt - 500 }),
    false,
    '时钟回拨时不应错误恢复',
  )
})

const failed = await run('保活插件页短时恢复判定')
if (failed > 0) process.exit(1)
