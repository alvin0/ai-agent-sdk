import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { SessionCallConfig } from "../../agent/define/session/model-config.ts"
import type { AgentInvocationOptions } from "../../agent/session-contract.ts"
import type { RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

type RouteProjection = { callConfigProjection(provider: string, model: string, request: string): number }

export function resolveSessionCall(
  definition: AgentDefinition,
  runtime: RuntimeSessionConfiguration | undefined,
  invocation?: Pick<AgentInvocationOptions, "model" | "maxTokens">,
): SessionCallConfig {
  const base = runtime ?? definition
  const { provider, model, maxTokens } = base
  const { contextWindow, inputModalities } = definition
  const reasoningEffort = runtime === undefined ? definition.effort : runtime.reasoningEffort
  const target = invocation?.model
  const requestedTokens = invocation?.maxTokens
  const route = target == null ? undefined : { provider: target.provider, model: target.model }
  const request = route === undefined && requestedTokens == null ? "{}" : JSON.stringify({ route, maxTokens: requestedTokens != null })
  const flags = (requireRustRuntime() as unknown as RouteProjection).callConfigProjection(provider, model, request)
  const effort = (flags & 4) === 0 ? undefined : reasoningEffort
  const tokens = (flags & 3) === 1 ? maxTokens : (flags & 3) === 2 ? requestedTokens : undefined
  return {
    provider: route?.provider ?? provider,
    model: route?.model ?? model,
    ...(effort == null ? {} : { reasoningEffort: effort }),
    ...(tokens == null ? {} : { maxTokens: tokens }),
    ...(contextWindow === undefined ? {} : { contextWindow }),
    ...(inputModalities === undefined ? {} : { inputModalities }),
  }
}
