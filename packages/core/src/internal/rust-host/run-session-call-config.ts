import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { SessionCallConfig } from "../../agent/define/session/model-config.ts"
import type { AgentInvocationOptions } from "../../agent/define/session-contract.ts"
import type { RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

import { CallGrant as Grant } from "./run-guard-limits.ts"

type Binding = { callConfigProjection(provider: string, model: string, request: string): number }
type GrantKey = { provider: string; model: string; request: string; grant: number }
let previous: GrantKey | undefined

function projection(provider: string, model: string, request: string) {
  if (previous && previous.provider === provider && previous.model === model && previous.request === request) {
    return previous.grant
  }
  const binding = requireRustRuntime() as ReturnType<typeof requireRustRuntime> & Binding
  const grant = binding.callConfigProjection(provider, model, request)
  if (typeof provider === "string" && typeof model === "string") previous = { provider, model, request, grant }
  return grant
}

function tokens(grant: number, base?: number, requested?: number) {
  if (grant & Grant.defaultTokens) return base
  if (grant & Grant.invocationTokens) return requested
  return undefined
}

function project(provider: string, model: string, target?: AgentInvocationOptions["model"], requested?: number) {
  const route = target == null ? undefined : { provider: target.provider, model: target.model }
  const request = route === undefined && requested == null ? "{}"
    : JSON.stringify({ route, maxTokens: requested != null })
  return { grant: projection(provider, model, request),
    provider: route?.provider ?? provider, model: route?.model ?? model }
}

export function resolveSessionCall(
  definition: AgentDefinition, runtime: RuntimeSessionConfiguration | undefined,
  invocation?: Pick<AgentInvocationOptions, "model" | "maxTokens">,
): SessionCallConfig {
  const { provider, model, maxTokens } = runtime ?? definition
  const { contextWindow, inputModalities } = definition
  const effort = runtime === undefined ? definition.effort : runtime.reasoningEffort
  const target = invocation?.model
  const requested = invocation?.maxTokens
  const { grant, ...selected } = project(provider, model, target, requested)
  const limit = tokens(grant, maxTokens, requested)
  return {
    ...selected,
    ...Boolean(grant & Grant.sameModel) && effort != null && { reasoningEffort: effort },
    ...limit != null && { maxTokens: limit },
    ...contextWindow !== undefined && { contextWindow },
    ...inputModalities !== undefined && { inputModalities },
  }
}
