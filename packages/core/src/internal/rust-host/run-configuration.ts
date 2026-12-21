import { toolPolicyRegistrations, toolRegistrations } from './run-registrations.ts'
import { sessionHooks } from './run-hook-facts.ts'
import { runStamp } from './run-engine-model.ts'
import { runGuardLimits } from './run-guard-limits.ts'
import { sessionProfile } from './session-bindings.ts'
import { hookTiming } from './run-hook-timing.ts'
import { contextRegistrations } from './run-context-section.ts'
import type { AgentSession } from '../../agent/define/session.ts'
import type { ToolDefinition } from '../../agent/tool/definition.ts'
import type { CapturedState, ownedSessionBroker, maintenanceConfig, managedSkills } from './run-engine-session.ts'
export function sessionConfig(owner: AgentSession, tools: readonly ToolDefinition[],
  broker: typeof ownedSessionBroker, maintenance: typeof maintenanceConfig, skills: typeof managedSkills, state: CapturedState = {}) {
  const { execution } = sessionProfile(owner)
  const { provider, model, memory } = owner.definition
  return { provider, model, mode: owner.definition.mode, lifecycle: state.lifecycle?.metadata, lifecycleResumed: state.resumed,
    maxTurns: execution.maxTurns,
    guardLimits: runGuardLimits(owner.runtimeLimits),
    maxTurnDurationMs: execution.maxTurnDurationMs,
    finalizeSteps: execution.finalizeSteps,
    userInput: broker(owner) === undefined ? undefined : { timeoutMs: owner.runtimeLimits.userInputTimeoutMs },
    maxToolCalls: execution.maxToolCalls,
    toolBudgetPolicy: owner.runtimeLimits.onExhausted,
    maxToolResultBytes: owner.runtimeLimits.maxToolResultBytes,
    maxToolDuration: execution.maxToolDuration,
    maxToolResultTokens: owner.runtimeLimits.maxToolResultTokens,
    spillToolOutput: execution.spillToolOutput,
    maxParallel: execution.maxParallel,
    tools: toolRegistrations(tools),
    managedSkillTools: skills(owner, tools),
    contextSections: contextRegistrations(owner.contextSections),
    useToolScheduler: execution.useToolScheduler,
    approvalBroker: owner.options.approvals !== undefined,
    toolPolicy: toolPolicyRegistrations(owner.options.interceptors),
    maxTotalTokens: execution.maxTotalTokens,
    usagePolicy: owner.options.usagePolicy === undefined ? undefined : { mode: owner.options.usagePolicy.onMissing, milliseconds: owner.options.usagePolicy.estimateTimeoutMs },
    hookTiming: hookTiming(owner.runtimeLimits),
    hooks: sessionHooks(owner),
    legacyToolErrors: owner.options.toolErrorRendering !== undefined,
    customToolErrors: typeof owner.options.toolErrorRendering === 'function',
    automaticCompaction: maintenance(owner), memory, initializedAt: runStamp().at,
    historyLimits: owner.options.historyLimits, keepLatestImages: owner.options.imageRetention?.keepLatest,
    dropPrunedImages: execution.dropPrunedImages,
    modelLimits: { maxModelResponseBytes: owner.runtimeLimits.maxModelResponseBytes, maxModelStreamEvents: owner.runtimeLimits.maxModelStreamEvents, deadlines: { totalMs: execution.modelTimeout, idleMs: owner.runtimeLimits.modelIdleTimeoutMs } },
    restoredMemory: state.memory, restoredHistory: state.history,
  }
}
