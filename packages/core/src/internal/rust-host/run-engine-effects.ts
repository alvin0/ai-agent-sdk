import { performWire } from "./host-executor.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { defaultTeardownMs } from "./run-settlement.ts"
import { admitLifecycle, prepareSources, type HookContext } from "./run-callbacks.ts"
import { toolRegistrations } from "./run-registrations.ts"
import { performMemoryStore } from "./run-memory-store-effect.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { resolveProgramContexts } from "./run-program-contexts.ts"
import { completeBatch } from "./run-session-receipts.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { reviewEffects } from "./run-tool-after.ts"
import { estimatorPorts, type UsageEstimation, type UsageReceipt } from "./run-usage-estimator.ts"
import { attachProgram } from "./run-program-host.ts"
import { captured as immutableTools } from "../../agent/tool/callback-binding.ts"
import { programToolFacts } from "./run-program-capabilities.ts"
import { concurrency, prepare } from "./run-engine-tools.ts"
import { workStamp } from "./run-work-clock.ts"
import { runPipelineTimer } from "./run-pipeline-timer.ts"
import { live, runStamp } from "./run-engine-model.ts"
import type { Effect, Completion } from "./run-protocol.ts"
import type { EffectLease } from "./run-leases.ts"
import { effectPorts, type EffectOptions } from "./run-effect-ports.ts"
export { toolRegistrations, toolPolicyRegistrations } from "./run-registrations.ts"
export { runStamp } from "./run-engine-model.ts"
export type { Effect, Completion } from "./run-protocol.ts"
export type { HookContext } from "./run-callbacks.ts"

import type { DetachedAroundTicket } from "./run-tool-around.ts"
import type { CorrelationContext } from "../../observation/context.ts"

type Model = EffectLease["model"]
interface Effects {
  errors: unknown[]
  reports: Model["reports"]
  perform(effect: Effect, context?: HookContext): Completion | Promise<Completion>
  signal: AbortSignal
  observer: EffectLease["observer"]
  bindRunLogger(correlation: CorrelationContext): void
  publishDetached(ticket: DetachedAroundTicket | undefined): void
  modelHost: { accounting: true | undefined; native: true | undefined; report: true | undefined; policy: true | undefined; observer: true | undefined } | undefined
  stamp(): ReturnType<typeof workStamp>
  complete: typeof completeBatch
  issueCapability: Effects["perform"]
  publicationScope(tags: string): "retain" | "sequence" | "model"
  beginObservationScope: Model["beginObservationScope"]
  takeObservationReceipt: Model["takeObservationReceipt"]
  estimateUsage(input: UsageEstimation): UsageReceipt | Promise<UsageReceipt>
  resume<T>(effects: readonly Effect[], apply: (completions: Completion[] | undefined) => T | Promise<T>, context?: HookContext): T | Promise<T>
  takeBackground(): ReturnType<NonNullable<RunCapabilities["lifecycle"]>["drain"]> | undefined
  projectProgramTools(slots: readonly number[]): void
  retireToolTimers(slots?: readonly number[]): void
  markModelDispatchAbort(effects: readonly Effect[]): boolean
  readonly abortedBeforeModelDispatch: boolean
  readonly modelReport: Model["report"]
  readonly accountingStop: Model["accountingStop"]
  readonly modelTiming: Model["timing"]
  interruptedModel(stamp: ReturnType<typeof runStamp>): ReturnType<Model["interrupted"]>
  close(): Promise<void>
}

export function sessionSources(slots: RunCapabilities, tools: readonly ToolDefinition[]) {
  return effectReceipt<{ skills: boolean; runtime: boolean; contexts: boolean } | undefined>("sessionSources", slots, tools)
}

function effectView(port: object, state: Model & Pick<Effects, "abortedBeforeModelDispatch" | "issueCapability">) {
  Object.defineProperties(port, {
    complete: { value: completeBatch },
    issueCapability: live(() => state.issueCapability),
    abortedBeforeModelDispatch: live(() => state.abortedBeforeModelDispatch),
    modelReport: live(() => state.report), modelTiming: live(() => state.timing),
    accountingStop: live(() => state.accountingStop),
  })
}

export function runEffects(
  registry: EffectLease["registry"], request: EffectLease["request"],
  initialTools: readonly ToolDefinition[], ...options: EffectOptions
) {
  const deleteTools = (target: { tools?: unknown }) => { delete target.tools }
  const appendTool = (captured: { tools: Iterable<ToolDefinition> }, tool: ToolDefinition) => [...captured.tools, tool]
  const host = { ...effectPorts(), deleteTools, appendTool, effectView, performWire, defaultTeardownMs, admitLifecycle, prepareSources,
    toolRegistrations, performMemoryStore, resolveProgramContexts, applyEffects,
    deepFreeze, messageOf, ToolError, reviewEffects, estimatorPorts, attachProgram, immutableTools,
    programToolFacts, concurrency, prepare, runPipelineTimer }
  return effectReceipt<Effects>("bindEffects", { registry, request, initialTools, options, host })
}
