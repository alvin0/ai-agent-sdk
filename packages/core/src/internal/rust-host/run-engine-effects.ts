import { performWire } from "./host-executor.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { admitLifecycle, prepareSources, type HookContext } from "./run-callbacks.ts"
import { toolRegistrations } from "./run-registrations.ts"
import { performMemoryStore } from "./run-memory-store-effect.ts"
import { effectReceipt, methodBinder } from "./run-effect-binding.ts"
import { resolveProgramContexts } from "./run-program-contexts.ts"
import { completeBatch } from "./run-session-receipts.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { messageOf } from "../../errors/thrown-value.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import { ToolError } from "../../agent/tool/errors.ts"
import { reviewEffects } from "./run-tool-after.ts"
import { estimatorPorts, type UsageEstimation, type UsageReceipt } from "./run-usage-estimator.ts"
import { programState } from "./run-program-host.ts"
import { captured as immutableTools } from "../../agent/tool/callback-binding.ts"
import { programToolFacts } from "./run-program-capabilities.ts"
import { parseJson } from "./run-engine-tools.ts"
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
type Effects = ReturnType<typeof effectView> & {
  complete: typeof completeBatch
  issueCapability: Perform
  readonly abortedBeforeModelDispatch: boolean
  readonly modelReport: Model["report"]
  readonly accountingStop: Model["accountingStop"]
  readonly modelTiming: Model["timing"]
}

export function sessionSources(slots: RunCapabilities, tools: readonly ToolDefinition[]) {
  return effectReceipt<{ skills: boolean; runtime: boolean; contexts: boolean } | undefined>("sessionSources", slots,
    tools)
}

type Perform = (effect: Effect, context?: HookContext) => Completion | Promise<Completion>
type ModelHost = Record<"accounting" | "native" | "report" | "policy" | "observer" | "checked", true | undefined>
type Resume = <T>(effects: readonly Effect[], apply: (completions: Completion[] | undefined) => T | Promise<T>,
  context?: HookContext) => T | Promise<T>

interface RunState extends Model, Pick<EffectLease, "observer"> {
  abortedBeforeModelDispatch: boolean
  issueCapability: Perform
  errors: unknown[]
  runSignal: AbortSignal
  perform: Perform & { wave?: RunState["performWave"] }
  performWave: (effects: readonly Effect[], context?: HookContext) => (Completion | Promise<Completion>)[]
  bindRunLogger: (correlation: CorrelationContext) => void
  publishDetached: (ticket: DetachedAroundTicket | undefined) => void
  estimateUsage: (input: UsageEstimation) => UsageReceipt | Promise<UsageReceipt>
  resume: Resume
  takeBackground: () => ReturnType<NonNullable<RunCapabilities["lifecycle"]>["drain"]> | undefined
  projectProgramTools: (slots: readonly number[]) => void
  retireToolTimers: (slots?: readonly number[]) => void
  markModelDispatchAbort: (effects: readonly Effect[]) => boolean
  interruptedModel: (stamp: ReturnType<typeof runStamp>) => ReturnType<Model["interrupted"]>
  closeRun: () => Promise<void>
}

function effectView(state: RunState, modelHost: ModelHost | undefined, stamp: () => ReturnType<typeof workStamp>,
  publicationScope: (tags: string) => "retain" | "sequence" | "model") {
  const { errors, reports, perform, runSignal: signal, observer, bindRunLogger, publishDetached, beginObservationScope,
    takeObservationReceipt, estimateUsage, resume, takeBackground, projectProgramTools, retireToolTimers,
    markModelDispatchAbort, interruptedModel, closeRun: close } = state
  perform.wave = state.performWave
  const port = { errors, reports, perform, signal, observer, bindRunLogger, publishDetached, modelHost, stamp,
    publicationScope, beginObservationScope, takeObservationReceipt, estimateUsage, resume, takeBackground,
    projectProgramTools, retireToolTimers, markModelDispatchAbort, interruptedModel, close }
  Object.defineProperties(port, {
    complete: { value: completeBatch },
    issueCapability: live(() => state.issueCapability),
    abortedBeforeModelDispatch: live(() => state.abortedBeforeModelDispatch),
    modelReport: live(() => state.report), modelTiming: live(() => state.timing),
    accountingStop: live(() => state.accountingStop),
  })
  return port
}

// The ports hold no run data, so all runs share them. The first run makes them.
const openPorts = () => ({
  ...effectPorts(), methodBinder, effectView, performWire, admitLifecycle, prepareSources,
  toolContext: (run: object, call: object) => ({ ...run, ...call }),
  deleteTools(target: { tools?: unknown }) { delete target.tools },
  appendTool: (captured: { tools: Iterable<ToolDefinition> }, tool: ToolDefinition) => [...captured.tools, tool],
  toolRegistrations, performMemoryStore, resolveProgramContexts, applyEffects,
  deepFreeze, messageOf, ToolError, reviewEffects, estimatorPorts, programState, immutableTools,
  programToolFacts, parseJson, runPipelineTimer,
})
let ports: ReturnType<typeof openPorts> | undefined

export function runEffects(
  registry: EffectLease["registry"], request: EffectLease["request"],
  initialTools: readonly ToolDefinition[], ...options: EffectOptions
) {
  const host = ports ??= openPorts()
  return effectReceipt<Effects>("bindEffects", { registry, request, initialTools, options, host })
}
