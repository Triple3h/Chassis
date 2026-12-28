import { APP, ERROR_TEXT } from '../locales/zh-CN'
import type { ScriptFailure } from './types'

export type ErrorAction = 'retry' | 'redetect'

export interface ErrorView {
  title: string
  message: string
  hint: string
  action: ErrorAction
  actionLabel: string
}

/** 这些错误重试原操作无意义，主操作改为重新检测环境/引擎。 */
const REDETECT_CODES = new Set(['ENGINE_MISSING', 'UNSUPPORTED_PLATFORM', 'LANGUAGE_MISSING', 'PERMISSION_DENIED'])

export function errorView(failure: ScriptFailure): ErrorView {
  const copy = ERROR_TEXT[failure.code] ?? ERROR_TEXT.UNKNOWN
  const action: ErrorAction = REDETECT_CODES.has(failure.code) ? 'redetect' : 'retry'
  return {
    title: copy.title,
    message: failure.message?.trim() ? failure.message.trim() : copy.message,
    hint: failure.hint?.trim() ? failure.hint.trim() : copy.hint,
    action,
    actionLabel: action === 'redetect' ? APP.actions.redetect : APP.actions.retry,
  }
}
