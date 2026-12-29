import { effectReceipt } from "./run-effect-binding.ts"
import { toolPolicyRegistrations, toolRegistrations } from './run-registrations.ts'
import { sessionHooks } from './run-hook-facts.ts'
import { runStamp } from './run-engine-model.ts'
import { sessionProfile } from './session-bindings.ts'
import { hookTiming } from './run-hook-timing.ts'
import { contextRegistrations } from './run-context-section.ts'
import { imagePlaceholderHandle } from '../../agent/history/image-retention.ts'
import type { AgentSession } from '../../agent/define/session.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import type { CapturedState, ownedSessionBroker, maintenanceConfig, managedSkills } from './run-engine-session.ts'

type Limits = AgentSession["runtimeLimits"]
type Execution = ReturnType<typeof sessionProfile>["execution"]

// "auto" is the optional integer's spelling in TypeScript. The engine chooses the actual threshold.
const guardNumber = (value: number | "auto" | undefined) => value === "auto" ? undefined : value

function guardLimits(limits: Limits) {
  return {
    errorWarning: limits.consecutiveToolErrorWarningAt, repeatWarning: limits.repeatToolWarningAt,
    cycleWarning: limits.toolCycleWarningAt, maximumCycleLength: limits.maxToolCycleLength,
    errors: guardNumber(limits.maxConsecutiveToolErrors), repeats: guardNumber(limits.repeatToolLimit),
    cycles: guardNumber(limits.toolCycleLimit),
  }
}

function modelLimits(owner: AgentSession, execution: Execution) {
  return {
    maxModelResponseBytes: owner.runtimeLimits.maxModelResponseBytes,
    maxModelStreamEvents: owner.runtimeLimits.maxModelStreamEvents,
    deadlines: { totalMs: execution.modelTimeout, idleMs: owner.runtimeLimits.modelIdleTimeoutMs },
  }
}

function record<T>(value: T) {
  if (value != null && typeof value === "object" && !Array.isArray(value)) return value
  return undefined
}

function images(policy: AgentSession["options"]["imageRetention"]) {
  if (policy == null) return
  // A custom renderer lives in the Rust image handle table, held weakly while its History is alive.
  return effectReceipt("sessionImages", policy, imagePlaceholderHandle())
}

function policyFields(owner: AgentSession, execution: Execution, maintenance: typeof maintenanceConfig) {
  const usage = record(owner.options.usagePolicy)
  return {
    approvalBroker: owner.options.approvals !== undefined,
    toolPolicy: toolPolicyRegistrations(owner.options.interceptors),
    maxTotalTokens: execution.maxTotalTokens, finalReportReserveTokens: owner.runtimeLimits.finalReportReserveTokens,
    ledgerLimits: record(owner.options.ledgerLimits),
    usagePolicy: usage && { mode: usage.onMissing ?? undefined, milliseconds: usage.estimateTimeoutMs },
    hookTiming: hookTiming(owner.runtimeLimits), hooks: sessionHooks(owner),
    legacyToolErrors: owner.options.toolErrorRendering !== undefined,
    customToolErrors: typeof owner.options.toolErrorRendering === "function",
    automaticCompaction: maintenance(owner),
  }
}

// Project only named fields. Preserve live reads of options and runtimeLimits across user callbacks.
export function sessionConfig(owner: AgentSession, tools: readonly ToolDefinition[],
  broker: typeof ownedSessionBroker, maintenance: typeof maintenanceConfig, skills: typeof managedSkills,
  state: CapturedState = {}) {
  const { execution } = sessionProfile(owner)
  const { provider, model, memory, mode, inputModalities } = owner.definition
  return {
    provider, model, mode, projectInputs: inputModalities != null,
    lifecycle: state.lifecycle?.metadata, lifecycleResumed: state.resumed, maxTurns: execution.maxTurns,
    guardLimits: guardLimits(owner.runtimeLimits), maxTurnDurationMs: execution.maxTurnDurationMs,
    finalizeSteps: execution.finalizeSteps,
    userInput: broker(owner) === undefined ? undefined : { timeoutMs: owner.runtimeLimits.userInputTimeoutMs },
    maxToolCalls: execution.maxToolCalls, toolBudgetPolicy: owner.runtimeLimits.onExhausted,
    maxToolResultBytes: owner.runtimeLimits.maxToolResultBytes, maxToolDuration: execution.maxToolDuration,
    maxToolResultTokens: owner.runtimeLimits.maxToolResultTokens, spillToolOutput: execution.spillToolOutput,
    maxParallel: execution.maxParallel, tools: toolRegistrations(tools), managedSkillTools: skills(owner, tools),
    contextSections: contextRegistrations(owner.contextSections), useToolScheduler: execution.useToolScheduler,
    ...policyFields(owner, execution, maintenance),
    memory, initializedAt: runStamp().at, historyLimits: record(owner.options.historyLimits),
    images: images(owner.options.imageRetention), modelLimits: modelLimits(owner, execution),
    restoredMemory: state.memory, restoredHistory: state.history,
  }
}
