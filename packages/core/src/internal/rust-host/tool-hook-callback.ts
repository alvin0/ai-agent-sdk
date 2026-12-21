import { toolContract } from "./tool-host-contract.ts"
import type { PreToolDecision, ToolInterceptor } from "../../agent/tool/pipeline-contract.ts"
import type { PolicyEffect, Verdict } from "./run-interceptors.ts"
import type { ToolCapabilities } from "./run-tool-policy.ts"
import { bound, invalidReplacement } from "./tool-interceptor-decisions.ts"

export function beforeInvocation(callback: ToolInterceptor | undefined, capabilities: ToolCapabilities,
  { args, review }: Extract<PolicyEffect, { kind: "invoke" }>) {
  const policy = bound(callback, "before")
  const hook = bound(policy.before, "before")
  const call = capabilities.context(args)
  let current = args
  let updated: number | undefined
  let malformed = false
  let finished = false
  const contract = toolContract()
  const rewrites = review !== true && policy.rewritesArguments?.(call)
  const input = rewrites ? Object.assign({}, call, {
    replaceArgs(value: unknown) {
      // A retained TS callback still invokes the parser. Its private verdict
      // has expired, so never allocate a handle in a later invocation.
      // Never inspect a parser while the active replacement port owns it.
      if (finished) {
        const parse = call.tool?.parse
        if (parse !== undefined) {
          try { parse.call(call.tool, value) } catch { /* detached callback */ }
        }
        return
      }
      try { updated = current = capabilities.replace(current, value) }
      catch { malformed = true }
    },
  }) : call
  return {
    input, hook,
    enter(next: (id?: number) => Promise<PreToolDecision>) {
      if (malformed) return Promise.resolve(invalidReplacement())
      const pending = next(updated)
      updated = undefined
      return pending
    },
    finish(verdict: Verdict) {
      finished = true
      return { verdict: malformed ? { ...contract.callbacks.replacementVerdict } : verdict,
        ...(updated === undefined ? {} : { updated }) }
    },
  }
}

export function hookPayload(host: NonNullable<ToolCapabilities["lifecycle"]>,
  context: ReturnType<ToolCapabilities["context"]>, effect: Extract<PolicyEffect, { kind: "hook" }>) {
  const { runId, conversationId } = host
  const { callId, toolName, parentCallId, turn, step, args, rawArguments } = context
  return {
    toolCallId: callId, toolName, args, turn, step,
    ...(runId === undefined ? {} : { runId }),
    ...(conversationId === undefined ? {} : { conversationId }),
    ...(parentCallId === undefined ? {} : { parentCallId }),
    ...(toolContract().payloadRaw.includes(effect.wave.event) ? { rawArguments } : {}),
    ...(effect.reason == null ? {} : { reason: effect.reason }),
    ...(effect.by == null ? {} : { by: effect.by }),
  }
}
