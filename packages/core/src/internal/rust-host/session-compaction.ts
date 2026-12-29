import type { AgentDefinition } from "../../agent/define/definition.ts"
import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentInvocationOptions, AgentSessionOptions } from "../../agent/define/session-contract.ts"
import { renderRuntimeMemory } from "../../agent/define/session/runtime-memory.ts"
import { ContextCompactor, type ContextCompactorOptions } from "../../agent/memory/compaction.ts"
import { resolveCompactionConfig, type AgentCompactionOptions } from "../../agent/memory/compaction-config.ts"
import { sessionBinding } from "./session-bindings.ts"

export type CompactionSource = "session" | "definition" | "disabled"

export interface CompactionHost {
  owner: AgentSession
  compactor: ContextCompactor | undefined
  activeInvocation: AgentInvocationOptions | undefined
  currentMemory: AgentSession["memory"]
  callConfig(invocation?: AgentInvocationOptions): ReturnType<ContextCompactorOptions["config"]>
  systemInstructions: AgentSession["systemInstructions"]
  compactionTools: ContextCompactorOptions["tools"]
}

export function compactionSettings(definition: AgentDefinition, { compaction }: AgentSessionOptions) {
  return { defaultEnabled: definition.compaction !== false, enabled: compaction === undefined ? undefined
    : compaction !== false }
}

// At construction the selection is part of admission. Reset and runtime overlays see the live options.
export function configureCompactor(this: CompactionHost, selection?: CompactionSource) {
  const { owner } = this
  const { options, definition } = owner
  const source = selection ?? sessionBinding<CompactionSource>({ compaction: compactionSettings(definition, options) })
  if (source === "disabled") {
    this.compactor = undefined
    return
  }
  const policy = source === "definition" ? definition.compaction as ContextCompactorOptions["policy"]
    : resolveCompactionConfig((options.compaction || undefined) as AgentCompactionOptions | undefined)
  this.compactor = new ContextCompactor({
    registry: options.registry, policy,
    config: () => this.callConfig(this.activeInvocation),
    history: () => owner.currentHistory,
    system: () => this.systemInstructions(owner.activeAdditionalInstructions),
    pinnedMessages: () => renderRuntimeMemory(this.currentMemory, owner.definition.memory.maxInjectedChars),
    tools: () => this.compactionTools(),
    lifecycle: () => owner.lifecycle.scope,
  })
}
