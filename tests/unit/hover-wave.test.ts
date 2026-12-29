/**
 * 折叠态快捷圆钮余弦波浪权重：
 * 验证指针离开归零、中心峰值、左右对称单调衰减、范围截断与自定义参数。
 */
import { assert, assertEqual, run, test } from '../helpers/assert'
import { computeWaveWeights } from '../../apps/launcher-ui/src/lib/hoverWave'

test('指针离开、非有限值或 rangePx <= 0 时全部复位', () => {
  const centers = [40, 100, 160]
  for (const pointerX of [null, Number.NaN, Number.POSITIVE_INFINITY]) {
    const samples = computeWaveWeights(pointerX, centers)
    assertEqual(samples.length, 3)
    for (const s of samples) {
      assertEqual(s.weight, 0)
      assertEqual(s.scale, 1)
      assertEqual(s.liftPx, 0)
      assert(!Object.is(s.liftPx, -0), 'liftPx 归零时不应产生 -0')
    }
  }

  const nonPositive = computeWaveWeights(100, centers, { rangePx: 0 })
  for (const s of nonPositive) {
    assertEqual(s.weight, 0)
    assertEqual(s.scale, 1)
    assertEqual(s.liftPx, 0)
  }
})

test('命中中心点时达到最大缩放与最大上浮', () => {
  const [hit] = computeWaveWeights(100, [100])
  assert(hit !== undefined)
  assertEqual(hit.weight, 1)
  assert(Math.abs(hit.scale - 1.08) < 1e-12, `默认最大缩放应为 1.08，实际 ${hit.scale}`)
  assert(Math.abs(hit.liftPx - -2) < 1e-12, `默认最大上浮应为 -2px，实际 ${hit.liftPx}`)
})

test('距离对称且随距离单调衰减，半程权重为 0.5', () => {
  const samples = computeWaveWeights(200, [90, 145, 175, 200, 225, 255, 310], { rangePx: 110 })
  const [farLeft, halfLeft, nearLeft, center, nearRight, halfRight, farRight] = samples
  assert(farLeft && halfLeft && nearLeft && center && nearRight && halfRight && farRight)

  assertEqual(farLeft.weight, 0, '正好在 rangePx 边界应截断为 0')
  assertEqual(farRight.weight, 0, '右侧边界同样截断为 0')
  assert(Math.abs(halfLeft.weight - 0.5) < 1e-12, `半程权重应为 0.5，实际 ${halfLeft.weight}`)
  assert(Math.abs(halfLeft.weight - halfRight.weight) < 1e-12, '半程左右应对称')
  assert(Math.abs(nearLeft.weight - nearRight.weight) < 1e-12, '近侧左右应对称')
  assert(center.weight > nearRight.weight && nearRight.weight > halfRight.weight && halfRight.weight > farRight.weight)
})

test('超出 rangePx 完全不受影响，支持自定义参数与空列表', () => {
  assertEqual(computeWaveWeights(100, []).length, 0)

  const [inRange, outRange] = computeWaveWeights(50, [50, 130], {
    rangePx: 60,
    maxScaleDelta: 0.12,
    maxLiftPx: 3,
  })
  assert(inRange && outRange)
  assert(Math.abs(inRange.scale - 1.12) < 1e-12)
  assert(Math.abs(inRange.liftPx - -3) < 1e-12)
  assertEqual(outRange.weight, 0)
  assertEqual(outRange.scale, 1)
  assertEqual(outRange.liftPx, 0)
})

const failed = await run('快捷圆钮余弦波浪')
if (failed > 0) process.exit(1)
