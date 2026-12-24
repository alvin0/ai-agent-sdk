import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { SessionCallConfig } from "../../agent/define/session/model-config.ts"
import type { AgentInvocationOptions } from "../../agent/define/session-contract.ts"
import type { RuntimeSessionConfiguration } from "./agent-session-runtime-binding.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"

export function resolveSessionCall(
  definition: AgentDefinition, runtime: RuntimeSessionConfiguration | undefined,
  invocation?: Pick<AgentInvocationOptions, "model" | "maxTokens">,
): SessionCallConfig {
  const binding = requireRustRuntime()
  return binding.coreJsGlue("sessionCall", [definition, runtime, invocation, binding]) as SessionCallConfig
}
