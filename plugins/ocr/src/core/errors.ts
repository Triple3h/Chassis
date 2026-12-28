/**
 * 业务错误映射：统一生成可读标题、说明与主操作。
 * 模型/逻辑测试见 tests；组件只消费 `errorView()`。
 */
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

export function makeFailure(code: string, message = '', hint?: string): ScriptFailure {
  return hint ? { ok: false, code, message, hint } : { ok: false, code, message }
}

export function failureFromHostError(error: unknown, fallbackCode: string): ScriptFailure {
  const code = (error as { code?: unknown } | null)?.code
  return makeFailure(code === 'CAPABILITY_DENIED' ? 'CAPABILITY_DENIED' : fallbackCode)
}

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
