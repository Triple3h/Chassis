import type { RetryTarget, SourceKind } from './types'

/**
 * 按图片来源选择正确的失败重试目标（OCR-10）：
 * - 截图：临时图在识别失败后会被清理，重试必须重新发起截图，不能引用已删除路径；
 * - 剪贴板：临时图同样可能已清理，重试应重新读取剪贴板；
 * - 用户选择的本地文件：原文件不受插件清理影响，继续识别同一路径。
 */
export function retryTargetForSource(sourceKind: SourceKind, path: string): RetryTarget {
  if (sourceKind === 'screenshot') return { kind: 'screenshot' }
  if (sourceKind === 'clipboard') return { kind: 'clipboard' }
  return { kind: 'file', path }
}
