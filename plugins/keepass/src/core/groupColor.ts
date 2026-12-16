import type { GroupView } from './model'

export const GROUP_COLOR_COUNT = 8

export type GroupColorMap = Record<string, number>

/** FNV-1a 32 位确定性哈希，返回无符号整数。 */
export function hashUuid(uuid: string): number {
  let hash = 0x811c9dc5
  for (let i = 0; i < uuid.length; i += 1) {
    hash ^= uuid.charCodeAt(i)
    hash = Math.imul(hash, 0x01000193)
  }
  return hash >>> 0
}

function isValidTone(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value < GROUP_COLOR_COUNT
}

/**
 * 为分组树中尚未分配色号的分组自动分配柔和浅色：
 * - 保留 `existing` 中的既有合法映射（增删/重排/重命名后既有分组颜色不变）；
 * - 同级按 uuid 排序后分配，优先选同级用得最少的色号并尽量避开直接父分组颜色。
 */
export function assignGroupColors(
  groups: GroupView[],
  existing: GroupColorMap = {},
): { map: GroupColorMap; changed: boolean } {
  const map: GroupColorMap = {}
  for (const [uuid, tone] of Object.entries(existing)) {
    if (isValidTone(tone)) map[uuid] = tone
  }
  let changed = false

  const walk = (siblings: GroupView[], parentTone: number | null): void => {
    if (!siblings.length) return
    const ordered = [...siblings].sort((a, b) => a.uuid.localeCompare(b.uuid))
    const used = new Array<number>(GROUP_COLOR_COUNT).fill(0)
    for (const group of ordered) {
      const tone = map[group.uuid]
      if (isValidTone(tone)) used[tone] += 1
    }

    for (const group of ordered) {
      if (!isValidTone(map[group.uuid])) {
        const start = hashUuid(group.uuid) % GROUP_COLOR_COUNT
        let bestTone = start
        let bestScore = Number.POSITIVE_INFINITY
        for (let offset = 0; offset < GROUP_COLOR_COUNT; offset += 1) {
          const tone = (start + offset) % GROUP_COLOR_COUNT
          const score = used[tone]! + (parentTone === tone ? 100 : 0)
          if (score < bestScore) {
            bestScore = score
            bestTone = tone
          }
        }
        map[group.uuid] = bestTone
        used[bestTone] += 1
        changed = true
      }
      walk(group.children, map[group.uuid]!)
    }
  }

  walk(groups, null)
  return { map, changed }
}
