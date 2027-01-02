import type { AgentSession } from "../../agent/define/session.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { isGeneratedControl } from "../../agent/tool/generated-control.ts"
import { resolveCompactionConfig } from "../../agent/memory/compaction-config.ts"
import { registryTable } from "./run-catalog-capabilities.ts"
import { sessionProfile, hostError, sessionDiagnostics } from "./session-bindings.ts"
import { callerMemory } from "./run-engine-memory.ts"
import { sessionConfig } from "./run-configuration.ts"
import { captureLifecycle, lifecycleMailbox } from "./run-lifecycle-wave.ts"
import { capturedInputs } from "./run-engine.ts"
import { flow, type CapturedState } from "./run-engine-session.ts"

type Tools = readonly ToolDefinition[]

function registered(owner: AgentSession, extra: AgentSession["options"]["tools"]) {
  const { catalog } = sessionProfile(owner)
  if (catalog === "effective") {
    const effective = owner.effectiveCatalog()
    const table = registryTable(effective)
    if (effective && !table) throw hostError(sessionDiagnostics().catalog)
    return table ? Array.from(table.values()) : []
  }
  const { tools } = owner.definition
  return catalog === "extended" ? tools.concat(extra as Tools) : tools
}

// A team may return a catalog view with no registry identity. Pin its handles in declaration order.
export function projectedTools(owner: AgentSession) {
  const catalog = owner.effectiveCatalog()
  const tools = catalog?.names().map(name => {
    const tool = catalog.get(name)
    if (!tool) throw hostError(sessionDiagnostics().catalog)
    return tool
  }) ?? []
  return withSpillReader(owner, tools)
}

export function registeredTools(owner: AgentSession) {
  const tools = registered(owner, owner.options.tools)
  return withSpillReader(owner, tools)
}

function withSpillReader(owner: AgentSession, tools: Tools) {
  const { spillStore } = owner.options
  return spillStore ? flow<Tools>("spillReader", tools, spillStore) : tools
}

export function selectTools(tools: Tools, slots?: readonly number[]) {
  if (slots === undefined) return tools
  const selected: ToolDefinition[] = []
  for (const slot of slots) {
    const tool = tools[slot]
    if (!tool) throw hostError(sessionDiagnostics().toolSlot)
    selected.push(tool)
  }
  return selected
}

export function managedSkills(owner: AgentSession, tools: Tools) {
  if (sessionProfile(owner).skillControls) return Array.from(tools, tool => isGeneratedControl(tool) ? tool.name : null)
  return undefined
}

export function ownedSessionBroker(owner: AgentSession) {
  if (sessionProfile(owner).broker) return owner.options.userInput
  return undefined
}

export function maintenanceConfig(owner: AgentSession) {
  const { compaction } = sessionProfile(owner)
  if (compaction === "disabled") return
  const policy = compaction === "definition" ? owner.definition.compaction
    : resolveCompactionConfig(owner.options.compaction as Parameters<typeof resolveCompactionConfig>[0])
  if (policy) return { auto: !!policy.auto, pressureRetries: policy.compactionRetries,
    overflowRetries: policy.maxOverflowRetries }
  return undefined
}

function capturedMemory(owner: AgentSession) {
  const { memory } = owner.options
  if (memory != null && !callerMemory(memory)) return owner.memory.snapshot()
  return undefined
}

export function captureWorkerSession(owner: AgentSession, restored?: CapturedState, defer?: boolean) {
  const tools = defer ? [] : registeredTools(owner)
  const inputs = capturedInputs(owner.options)
  const { lifecycleHooks } = inputs
  const lifecycle = lifecycleHooks === undefined ? undefined
    : captureLifecycle(lifecycleHooks, lifecycleMailbox(owner.lifecycle?.registry, true))
  const state = { lifecycle, ...restored ?? { memory: capturedMemory(owner) } }
  const configuration = sessionConfig(owner, tools, ownedSessionBroker, maintenanceConfig, managedSkills, state)
  const status = inputs.supported
  if (status != null && typeof status === "object") {
    configuration.usagePolicy = undefined
    configuration.ledgerLimits = undefined
  }
  return { tools, lifecycle, configuration, status }
}
