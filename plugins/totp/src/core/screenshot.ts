/** TOTP 截图入口的结构化错误提示（OCR-11/12 回归）。 */
export function describeScreenshotStartError(error: unknown): string {
  const raw = (error && typeof error === 'object' ? error : {}) as { code?: unknown; message?: unknown }
  const code = typeof raw.code === 'string' ? raw.code : ''
  const detail = typeof raw.message === 'string' ? raw.message : error instanceof Error ? error.message : ''
  switch (code) {
    case 'TIMEOUT':
      return '截图超时，请重试；也可以直接系统截图后按粘贴键导入'
    case 'PERMISSION_DENIED':
      return '没有屏幕录制权限，无法截图：请到系统设置授权后重新打开启动台'
    case 'SCREENSHOT_BUSY':
      return '已有截图或系统对话框正在进行，请完成或取消后再试'
    case 'SCREENSHOT_FAILED':
      return `系统截图工具不可用${detail ? `：${detail}` : ''}`
    case 'CAPABILITY_DENIED':
      return '启动台未授予截图能力，请检查插件权限设置'
    default:
      return `无法唤起截图：${detail || '请检查宿主截图权限'}`
  }
}
