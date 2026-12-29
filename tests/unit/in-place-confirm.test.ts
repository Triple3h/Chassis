/**
 * 危险项原位二次确认状态机：
 * 验证首次武装、防误双击忽略窗口、正常确认、超时自动复位、切换目标与手动解除武装。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { createInPlaceConfirm } from '../../apps/launcher-ui/src/lib/inPlaceConfirm'

test('首次触发武装，300ms 保护窗内忽略连点，之后再次触发确认', () => {
  const confirm = createInPlaceConfirm()
  assertEqual(confirm.armedId, null)

  assertEqual(confirm.trigger('uninstall:calc', 1000), 'armed')
  assertEqual(confirm.armedId, 'uninstall:calc')
  assert(confirm.isArmed('uninstall:calc', 1000))

  assertEqual(confirm.trigger('uninstall:calc', 1150), 'ignored', '防双击保护窗内应忽略')
  assertEqual(confirm.trigger('uninstall:calc', 1299), 'ignored', '299ms 仍在保护窗内')
  assertEqual(confirm.armedId, 'uninstall:calc', '忽略后仍保持武装')

  assertEqual(confirm.trigger('uninstall:calc', 1300), 'confirmed', '达到 300ms 后再次点击应确认')
  assertEqual(confirm.armedId, null, '确认后应清空武装态')
  assert(!confirm.isArmed('uninstall:calc', 1300))
})

test('超过 4000ms 超时后重新武装而非误确认，isArmed 过期自动清理', () => {
  const confirm = createInPlaceConfirm()
  assertEqual(confirm.trigger('uninstall:totp', 5000), 'armed')
  assert(confirm.isArmed('uninstall:totp', 8999))

  assert(!confirm.isArmed('uninstall:totp', 9000), '达到 4000ms 即视为超时')
  assertEqual(confirm.armedId, null, '过期查询后应清除武装状态')

  assertEqual(confirm.trigger('uninstall:totp', 9000), 'armed', '超时后再次触发应重新武装')
  assertEqual(confirm.trigger('uninstall:totp', 13000), 'armed', '直接超时触发同样重新武装')
  assertEqual(confirm.armedId, 'uninstall:totp')
})

test('切换其他动作 id 会接管武装态，原 id 失效', () => {
  const confirm = createInPlaceConfirm()
  assertEqual(confirm.trigger('uninstall:a', 100), 'armed')
  assertEqual(confirm.trigger('uninstall:b', 200), 'armed')
  assertEqual(confirm.armedId, 'uninstall:b')
  assert(!confirm.isArmed('uninstall:a', 250))
  assert(confirm.isArmed('uninstall:b', 250))
  assertEqual(confirm.trigger('uninstall:b', 500), 'confirmed')
})

test('disarm 返回状态是否发生变化且幂等，自定义时长生效', () => {
  const confirm = createInPlaceConfirm({ guardMs: 150, timeoutMs: 1000 })
  assertEqual(confirm.disarm(), false)

  assertEqual(confirm.trigger('danger', 0), 'armed')
  assertEqual(confirm.disarm(), true)
  assertEqual(confirm.armedId, null)
  assertEqual(confirm.disarm(), false)

  assertEqual(confirm.trigger('danger', 10), 'armed')
  assertEqual(confirm.trigger('danger', 159), 'ignored')
  assertEqual(confirm.trigger('danger', 160), 'confirmed')

  assertEqual(confirm.trigger('danger', 200), 'armed')
  assertEqual(confirm.trigger('danger', 1200), 'armed', '自定义 1000ms 超时后应重新武装')
})

const failed = await run('原位二次确认状态机')
if (failed > 0) process.exit(1)
