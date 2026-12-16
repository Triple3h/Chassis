/**
 * hover 门控：结果在光标下重排时，浏览器会给新格子补发一次 mouseenter，
 * 但指针其实没动 —— 这时不该把选中项抢过去。
 *
 * 只比较「上一次 mouseenter 的坐标」：指针真的移到另一个格子时坐标必然变化；
 * 同一个坐标重复到达就当作重排的回声丢掉。
 */
export interface HoverGate {
  /** true = 指针确实动过，可以采纳这次 hover */
  accept(x: number, y: number): boolean
  /** 重新唤出时清掉旧坐标，让第一次 hover 一定被采纳 */
  reset(): void
}

export function createHoverGate(): HoverGate {
  let x = Number.NaN
  let y = Number.NaN
  return {
    accept(nextX: number, nextY: number): boolean {
      const moved = nextX !== x || nextY !== y
      x = nextX
      y = nextY
      return moved
    },
    reset(): void {
      x = Number.NaN
      y = Number.NaN
    },
  }
}
