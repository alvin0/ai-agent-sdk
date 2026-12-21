import type { ModelFailure } from '../../errors/failure.ts'
import type { ModelErrorOptions } from '../../errors/model-error.ts'
import { getRustRuntime, requireRustRuntime } from '../rust-runtime/index.ts'

export function modelErrorFacts(message: string, code: string, options?: ModelErrorOptions): ModelFailure {
  const runtime = getRustRuntime()
  // Bootstrap errors must survive a missing binding. Only the two mandatory
  // strings can be copied verbatim. Never read or infer provider options here.
  if (!runtime && options === undefined && typeof message === 'string' && message.length > 0
    && typeof code === 'string' && code.length > 0) return { message, code }
  const binding = runtime ?? requireRustRuntime()
  return binding.coreJsGlue('hostHelpers', ['modelError', [message, code, options]]) as ModelFailure
}
