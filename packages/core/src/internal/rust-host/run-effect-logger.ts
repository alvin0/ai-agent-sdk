import type { SdkLogger } from "../../logging/types.ts"
import type { CorrelationContext } from "../../observation/context.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import type { runModelPort } from "./run-engine-model.ts"

type Model = ReturnType<typeof runModelPort>

export function bindEffectLogger(direct: RunCapabilities | undefined, model: Model, bindLogger: boolean) {
  let callbacks: { runId: string; conversationId: string; logger?: SdkLogger } | undefined =
    direct === undefined ? undefined : { runId: direct.runId, conversationId: direct.conversationId }
  function bindRunLogger(correlation: CorrelationContext): void {
    const logger = direct?.logger?.(correlation)
    if (logger !== undefined && callbacks !== undefined) {
      callbacks = { ...callbacks, logger }
      model.bindRunLogger(logger)
    }
  }
  if (bindLogger && direct !== undefined) {
    bindRunLogger({
      traceId: direct.traceId, spanId: direct.parentSpanId, parentSpanId: null,
      runId: direct.runId, conversationId: direct.conversationId, sessionId: direct.conversationId,
    })
  }
  const loggerContext = () => callbacks?.logger === undefined ? {} : { logger: callbacks.logger }
  return { callbacks: () => callbacks, loggerContext, bindRunLogger }
}
