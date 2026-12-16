/**
 * 网格 hover 门控（App.vue onGridHover）：
 * 结果在静止指针下重排时浏览器会补发 mouseenter，坐标没变就不该改选中项；
 * 指针真的移动后必须恢复响应，重新唤出后第一次 hover 也要被采纳。
 */
import { assert, run, test } from '../helpers/assert'
import { createHoverGate } from '../../apps/launcher-ui/src/lib/pointerGate'

test('指针没动：重复到达的 hover 被丢弃', () => {
  const gate = createHoverGate()
  assert(gate.accept(120.5, 88.25), '第一次 hover 一定采纳')
  assert(!gate.accept(120.5, 88.25), '同一坐标是重排回声')
  assert(!gate.accept(120.5, 88.25))
})

test('指针真的移动：换格子后重新采纳', () => {
  const gate = createHoverGate()
  assert(gate.accept(10, 20))
  assert(gate.accept(10, 21), '纵向移动一个像素也算动过')
  assert(gate.accept(11, 21))
  assert(!gate.accept(11, 21))
})

test('重新唤出后重置：静止指针下的第一次 hover 也采纳', () => {
  const gate = createHoverGate()
  assert(gate.accept(40, 50))
  assert(!gate.accept(40, 50))
  gate.reset()
  assert(gate.accept(40, 50))
})

run()
