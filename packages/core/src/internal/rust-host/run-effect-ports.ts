import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { toolHandles, programHandles } from "./run-tool-handles.ts"
import { effectCapabilities } from "./run-effect-capabilities.ts"
import type { EffectLease } from "./run-leases.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { createApprovalRequest } from "../../agent/tool/approval.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { bindWave } from "./run-wave-delivery.ts"
import { bindBatch } from "./run-wave-tools.ts"
import { bindRelease } from "./run-effect-lifetime.ts"
import { bindLinger } from "./run-linger.ts"
import { settlesWithin } from "./run-host-wait.ts"
import { stageTeardown } from "./run-settlement.ts"
import { runAround } from "./run-tool-around.ts"
import { resultPort, performLifecycleWave } from "./run-lifecycle-wave.ts"
import { runObservationEffects } from "./run-observation-effects.ts"
import { toolFaultSink } from "./run-engine-tools.ts"
import { runWorkClock } from "./run-work-clock.ts"
import { closePolicy, policy, toolPolicyPort } from "./run-tool-policy.ts"
import { modelPorts, type ModelOptions } from "./run-engine-model.ts"
import { type Argument, type Prepared, type Outcome, execute, prepare, start } from "./run-tool-handles.ts"
import type { Effect, Completion, ToolFault } from "./run-protocol.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { HookContext } from "./run-callbacks.ts"
import { missing } from "./tool-host-contract.ts"
import { review } from "./run-tool-after.ts"

export type EffectOptions = ModelOptions<RunCapabilities>


export type Action<K> = Extract<Effect, { kind: K }>
type Start = Action<"startTool">
type Pending<T> = T | Promise<T>
export type Reply = Pending<Completion>
type Perform = (effect: Effect, context?: HookContext) => Reply
type Mode = "parallel" | "exclusive" | boolean
type Leases = ReturnType<typeof toolHandles>
type Capabilities = typeof effectCapabilities
type Port = ReturnType<typeof toolPolicyPort>
export type Context = HookContext & { heard?: unknown; notification?: string }
export interface OpenRun extends EffectLease,
  Pick<Parameters<typeof toolHandles>[0], "fault" | "teardown" | "logContext"> {
  marks: { reached: boolean; threw: boolean }
  resume: Resume
  resumeHook: Resume
  batchTeardown?: number
  drainTools(): Promise<void> | undefined
  disposeTools(): void
  closeProgram(slot: number): unknown
  lingerExecution(effect: Effect): Promise<unknown> | undefined
  errors: unknown[]
  leases: Leases
  tools: readonly ToolDefinition[]
  runSignal: AbortSignal
  capabilities: ReturnType<Capabilities>
  issueCapability: ReturnType<Capabilities>["perform"] | Perform
  perform: Perform
  performWave: (effects: Effect[], context?: HookContext) => Reply[]
  issueOther: Perform
  policy: { slot: number; port: Port } | undefined
  host: { toolPolicyPort: typeof toolPolicyPort }
  control(name: string): ToolDefinition | undefined
  mode(context: Argument["context"], tool: Prepared): Mode
  exclusive(effect: Effect, slot: number, tool: Prepared, context: Argument["context"]): Reply
  executed(effect: Effect, receipt: ToolFault): Completion
  settle(effect: Effect, slots: number[]): Reply
  joinProgram(slot: number, task: Pending<Outcome>): Pending<Outcome>
  attach(effect: Start, program: unknown, entry: Argument, context?: HookContext): void
  timedLaunch(slot: number, timer: ReturnType<typeof import("./run-pipeline-timer.ts").runPipelineTimer>,
    launch: (signal: AbortSignal) => Pending<Outcome>,
    track: Leases["track"]): Pending<Outcome>
}

function openTools(run: OpenRun, programs: boolean, issue: Parameters<Capabilities>[1]) {
  run.fault = toolFaultSink(run.errors)
  const leases = run.leases = toolHandles(run, programs ? programHandles : undefined)
  run.resultWave = resultPort(run)
  run.timers = leases.timers
  run.retireTimer = leases.retireTimer
  run.forget = leases.forget
  run.loggerContext = () => run.logContext?.logger === undefined ? {} : { logger: run.logContext.logger }
  run.capabilities = effectCapabilities(run, issue)
  bindRelease(run)
  bindLinger(run)
  bindBatch(run)
  bindWave(run)
  bindTiming(run)
  run.issueCapability = run.capabilities.perform
  run.perform = (effect, context) => {
    try {
      if (run.policy && effect.kind !== "toolPolicy" && effect.kind !== "lifecycleAdmission") closePolicy(run)
      return issueTool(run, effect, context)
    } catch (error) { return run.failed(effect.id, error) }
  }
  // Each earlier callback can replace a later catalog entry.
  run.performWave = (effects, context) => effects.map(effect => run.perform(effect, context))
}

function issueTool(run: OpenRun, effect: Effect, context?: Context): Reply {
  switch (effect.kind) {
    case "execute":
    case "executeTool": return execute(run, effect)
    case "prepareTool": return prepare(run, effect)
    case "toolPolicy": return policy(run, effect)
    case "settleTools": return run.settle(effect, effect.slots)
    case "startTool": return start(run, effect, context)
    case "toolAfter": return review(run, effect)
    default: return continuation(run, effect, context)
  }
}

export function effectPorts() {
  return { ...modelPorts(), openTools,
    settlesWithin, stageTeardown, createApprovalRequest, runAbortScope,
    runAround, performLifecycleWave, runObservationEffects, runWorkClock, toolPolicyPort }
}

function continuation(run: OpenRun, effect: Effect, context?: HookContext) {
  switch (effect.kind) {
    case "model":
    case "dispatchModel":
    case "pull":
    case "listen":
    case "beforeStep":
    case "afterToolBatch":
    case "requestError":
    case "terminalHook": return run.capabilities.perform(effect, context)
    default: return run.issueOther(effect, context)
  }
}


type Apply = (replies: Completion[] | null | undefined) => unknown
type Resume = (effects: Effect[], apply: Apply, context?: Context, signal?: AbortSignal, late?: boolean) => unknown

function bindTiming(run: OpenRun) {
  const resume = run.resume
  run.resume = (effects, apply, context) => {
    if (!context?.hookTiming || context.step?.plan || context.heard !== undefined) {
      return resume(effects, apply, context)
    }
    run.marks.threw = run.marks.reached = false
    return run.resumeHook(effects, apply, context)
  }
  run.resumeHook = (effects, apply, context, signal = run.runSignal, late = false) => {
    const first = effects[0]!
    const timing = context?.hookTiming
    if (timing && (effects.length !== 1 || first.id !== timing.id)) missing("timer")
    if (!late && signal.aborted) return apply(undefined)
    return Promise.resolve(run.perform(first, context)).then(reply => {
      if (!signal.aborted) return apply([reply])
      return interrupted(run, first, reply, apply)
    })
  }
}

function interrupted(run: OpenRun, effect: Effect, reply: Completion, apply: Apply) {
  const answer = toolPolicy<{ report: boolean; threw: boolean; returned: boolean }>("hookInterrupted", {
    reply: reply.kind, effect: effect.kind, reached: run.marks.reached,
    code: reply.kind === "failure" ? reply.diagnostic.code : undefined,
  })
  if (answer.threw) run.marks.threw = true
  if (answer.report) return apply([Object.assign(reply, { aborted: true })])
  return apply(answer.returned ? null : undefined)
}
