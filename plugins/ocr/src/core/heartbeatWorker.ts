/**
 * 后台心跳 worker：页面隐藏 / 后台窗口时，主线程 setInterval 可能被 WebView 节流或暂停，
 * 独立 worker 定时器仍会按间隔提醒主线程续约会话临时图租约（OCR-09）。
 */
const HEARTBEAT_INTERVAL_MS = 25_000

setInterval(() => {
  self.postMessage('tick')
}, HEARTBEAT_INTERVAL_MS)
