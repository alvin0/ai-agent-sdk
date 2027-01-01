import type { OpenRun, Reply, Action, Context } from "./run-effect-ports.ts"
import { renderToolBody } from "./run-render-tool.ts"
import { parseJson } from "./run-engine-tools.ts"
import { resumeHost } from "./host-executor.ts"
import { runAround } from "./run-tool-around.ts"
import type { Completion, ToolSettlement } from "./run-protocol.ts"
import { missing, toolFlow, toolContract } from "./tool-host-contract.ts"
import type { SdkLogger } from "../../logging/types.ts"
import type { ToolCallRequest, ToolCallContext } from "../../agent/tool/pipeline-contract.ts"
import type { ToolDefinition, ToolExecutionResult } from "../../agent/tool/definition.ts"
import { executionHost, type ToolReply, type toolFaultSink } from "./run-engine-tools.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runToolDeadline } from "./run-tool-deadline.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { BodyReceipt, ToolReceipt, StartedReceipt, Effect } from "./run-protocol.ts"
import type { Answer } from "./run-tool-around.ts"
import { matchExpression } from "./run-lifecycle-wave.ts"
import { runPipelineTimer } from "./run-pipeline-timer.ts"

export const programHandles = () => ({ retained: new Map(), closes: new Map(), deadlines: new Map() })
type Task<T> = T | Promise<T>
type Scope = ReturnType<typeof runAbortScope> & { controller: AbortController }
export type Prepared = { tool: ToolDefinition; call: ToolCallRequest; args: unknown; wrapped?: true }
export type Decoded = Prepared | { error: NonNullable<ToolReply["error"]> }
export type Argument = { slot: number; context: ToolCallContext; tool: Prepared; checkpoint?: unknown
  metadata?: ToolReply["meta"]; reviewResult?: ToolExecutionResult; clock?: ToolClock }
export type Outcome = StartedReceipt | Answer
export type Tracking = Set<Promise<Outcome>>
type Start = Extract<Effect, { kind: "startTool" }>

// Handles are local to one run. Only Rust tells us when a slot is finished.
function argumentsForRun() {
  const prepared = new Map<number, Argument>()
  const slots = new Map<number, number[]>()
  let next = 0
  return {
    prepared,
    capability(id: number) { return prepared.get(id) ?? effectReceipt<never>("missingArgument", true) },
    current(slot: number) { return slots.get(slot)?.at(-1) },
    store(value: Argument) {
      if (next > toolContract().limit) missing("limit")
      const id = next++
      const ids = slots.get(value.slot)
      if (ids) ids.push(id)
      else slots.set(value.slot, [id])
      prepared.set(id, value)
      return id
    },
    forget(slot: number) {
      const ids = slots.get(slot)
      if (ids) for (const id of ids) prepared.delete(id)
      slots.delete(slot)
    },
    release() { prepared.clear(); slots.clear() },
  }
}

export function toolHandles(
  run: { signal: AbortSignal; fault: ReturnType<typeof toolFaultSink>; teardown: () => number
    logContext?: { runId: string; conversationId: string; logger?: SdkLogger } },
  open: typeof programHandles | undefined,
) {
  const { signal, fault, teardown } = run
  const host = { ...executionHost, fault }
  const programs = open?.()
  const inFlightTools: Tracking = new Set()
  const timers = new Map<number, ReturnType<typeof runPipelineTimer>>()
  const handles = {
    ...argumentsForRun(), signal, fault, executionHost: host, programs, inFlightTools, timers,
    started: new Map<number, Task<Outcome>>(), names: new Map<number, string>(),
    scopeHandle: undefined as Scope | undefined, scope() { return handles.scopeHandle },
    toolSignal() {
      if (!handles.scopeHandle) {
        const controller = new AbortController()
        handles.scopeHandle = { controller, ...runAbortScope(controller, signal) }
      }
      return handles.scopeHandle.signal
    },
    retireTimer(slot: number) {
      const timer = timers.get(slot)
      if (timers.delete(slot)) timer!.dispose()
    },
    track<T extends Outcome>(task: Promise<T>, group = inFlightTools) {
      group.add(task)
      void task.then(() => group.delete(task))
      return task
    },
    launchTool(tool: Decoded, turn: number, step: number, parent: AbortSignal,
      group = inFlightTools): Task<ToolReceipt> {
      const frame: BodyFrame = [turn, step, parent, undefined, run.logContext, undefined]
      const done = (result: ToolReply): ToolReceipt => ({ kind: "result", result })
      let value: Task<ToolReply>
      try { value = host.execute(tool, frame) } catch (error) { return fault(error) }
      return value instanceof Promise ? handles.track(value.then(done, fault), group) : done(value)
    },
    invoke(effect: Start, tool: Prepared, parent: AbortSignal, group: Tracking): Task<BodyReceipt> {
      const { turn, step, deadline, slot } = effect
      if (!deadline) return handles.launchTool(tool, turn, step, parent, group)
      try {
        const result = runToolDeadline<ToolReply>(parent, deadline, tool.tool.name, teardown(),
          (child, expired, wait) => {
          toolFlow("link", programs, slot, wait)
          return host.execute(tool, [turn, step, child, expired, run.logContext, undefined])
        }, { prepared: tool, host })
        return result instanceof Promise ? handles.track(result.catch(fault), group) : result
      } catch (error) { return fault(error) }
    },
  }
  return handles
}

type BodyFrame = [number, number, AbortSignal, (() => boolean) | undefined,
  Parameters<typeof executionHost.invoke>[5], "caller" | undefined]

/** The promise retains its own tool and context, including for a nested or detached next. */
export function executeBody(this: typeof executionHost, prepared: Decoded, frame: BodyFrame): Task<ToolReply> {
  if ("error" in prepared) return { ...prepared, admitted: toolContract().callbacks.admittedFailure }
  const [turn, step, signal, expired, run, caller] = frame
  const { call, tool, args } = prepared
  const child = typeof AbortSignal.any === "function" && caller !== "caller" ? this.isolate(signal) : signal
  const state = { ...this.state(false), host: this, tool, args, signal, expired, wrapped: prepared.wrapped }
  const fail = (cause: unknown) => toolFlow<ToolReply>("bodyFailed", cause, state)
  const render = (value: unknown) => renderToolBody(state, value)
  let value: unknown
  try {
    value = this.invoke(state, call, tool, args, child, run, turn, step)
    if (value !== null && typeof value === "object" && "then" in value) return Promise.resolve(value).then(render, fail)
  } catch (error) { return fail(error) }
  return render(value)
}

function measure<T>(run: OpenRun, slot: number, { tool }: Prepared, invoke: () => Task<T>) {
  return run.work ? run.work.measure(slot, tool.awaitsPerson ? "person" : "tool", invoke) : invoke()
}

function failureMessage(cause: unknown) {
  if (cause instanceof Error && cause.message.length) return cause.message
  return String(cause) || toolContract().emptyMessage
}

export function prepareCall(call: ToolCallRequest, tool?: ToolDefinition): Decoded {
  if (tool === undefined) return { error: { missing: call.toolName } }
  let value: unknown
  try { value = parseJson(call.rawArguments.trim() || toolContract().emptyArguments) }
  catch (cause) { return { error: { decode: failureMessage(cause) } } }
  try { return { call, tool, args: tool.parse ? tool.parse(value) : value } }
  catch (cause) { return { error: { parse: failureMessage(cause) } } }
}

export function execute(run: OpenRun, effect: Action<"execute" | "executeTool">): Reply {
  const { call, turn, step, id } = effect
  const definition = effect.kind === "executeTool" ? run.tools[effect.tool] :
    run.tools.find(candidate => candidate.name === call.toolName)
  const tool = prepareCall(call, definition)
  const launch = () => run.leases.launchTool(tool, turn, step, run.leases.toolSignal())
  const task = effect.kind === "executeTool" && !("error" in tool) ? measure(run, effect.slot, tool, launch) : launch()
  return resumeHost(task, (receipt): Completion => receipt.kind === "result" ?
    { kind: "tool", id, result: receipt.result } : run.executed(effect, receipt))
}

function requestedMode(run: OpenRun, { mode, modeIfMatched, call }: Action<"prepareTool">) {
  if (modeIfMatched === undefined) return mode
  const { callbacks } = run.direct!.lifecycle!
  return modeIfMatched.some(id => matchExpression(callbacks, id, call.toolName)) ? mode : undefined
}

export function prepare(run: OpenRun, effect: Action<"prepareTool">): Reply {
  const { slot, call, turn, step, id } = effect
  const { leases } = run
  const definition = definitionOf(run, effect)
  const tool = prepareCall(call, definition)
  if ("error" in tool) return { kind: "toolPrepared", id, preparation: { kind: "failed", error: tool.error } }
  leases.forget(slot)
  const signal = leases.timers.get(slot)?.signal ?? leases.toolSignal()
  const context = { ...run.logContext, ...call, turn, step, signal, tool: tool.tool, args: tool.args }
  const mode = requestedMode(run, effect) ?? run.mode(context, tool)
  if (effect.exclusiveProgram && (mode === false || mode === "exclusive")) {
    return run.exclusive(effect, slot, tool, context)
  }
  leases.names.set(slot, call.toolName)
  const args = leases.store({ tool, context, slot })
  return { kind: "toolPrepared", id, preparation: { kind: "ready", args, mode } }
}

export type ToolClock = { start: number; end?: number }

/** Observe settlement without changing which promise the tool pipeline awaits. */
export function timeBody(start: number, task: unknown) {
  const clock: ToolClock = { start }
  const end = () => { clock.end = performance.now() }
  if (task instanceof Promise) void task.then(end, end)
  else end()
  return clock
}

export function start(run: OpenRun, effect: Start, context?: Context): Reply {
  const { slot, retain, action, id, settle } = effect
  const { leases } = run
  const entry = leases.capability(effect.args)
  if (entry.slot !== slot || leases.started.has(slot)) missing("capability")
  const startedAt = retain ? performance.now() : undefined
  const result = action.op === "finish" ? action.value : launch(run, effect, entry, context)
  if (startedAt !== undefined) entry.clock = timeBody(startedAt, result)
  const task = leases.programs ? run.joinProgram(slot, result) : result
  leases.started.set(slot, task)
  if (!settle || run.runSignal.aborted) return { kind: "toolStarted", id }
  return announced(run, context, () => settleLaunch(run, effect, settle, task))
}

function announced(run: OpenRun, context: Context | undefined, commit: () => Reply) {
  const listen = run.direct?.listen
  // A held call still has to reach the listener before a synchronous result can commit.
  const delivered = context?.heard !== undefined && context.notification !== "hold"
  return delivered || !listen ? commit() : resumeHost(listen(), commit)
}

function launch(run: OpenRun, effect: Start, entry: Argument, context?: Context) {
  const { slot, action } = effect
  const { leases } = run
  const program = "args" in action && action.args[0]
  if (program) run.attach(effect, program, entry, context)
  if (effect.retain === undefined) leases.forget(slot)
  const timer = leases.timers.get(slot)
  const group: Tracking = timer ? new Set() : leases.inFlightTools
  function body(signal: AbortSignal) {
    if (!effect.around) return leases.invoke(effect, entry.tool, signal, group)
    const bodies: Tracking = new Set()
    const wrapped = { ...entry.tool, wrapped: true as const }
    const next = () => measure(run, slot, wrapped, () => leases.invoke(effect, wrapped, signal, bodies))
    return leases.track(runAround(effect.around, entry.context, run.direct?.policies ?? [],
      run.errors, run.fault, next, effect.deadline, leases.executionHost), group)
  }
  const pipeline = () => timer ? run.timedLaunch(slot, timer, body, leases.track) : body(leases.toolSignal())
  return effect.around ? pipeline() : measure(run, slot, entry.tool, pipeline)
}

function settleLaunch(run: OpenRun, effect: Start, slots: number[], task: Task<Outcome>): Reply {
  const { leases } = run
  const { slot, id } = effect
  // With only this slot and no timer or program to close, no other result can delay its receipt.
  if (slots.length !== 1 || slots[0] !== slot || leases.programs || run.timers.size) return run.settle(effect, slots)
  function commit(outcome: Outcome): Reply {
    if (outcome.kind === "fault") {
      leases.started.set(slot, outcome)
      return run.settle(effect, slots)
    }
    leases.started.delete(slot)
    if (effect.retain !== undefined) {
      const cap = leases.capability(effect.args)
      if (outcome.kind === "returned") cap.reviewResult = outcome.result
      else if (outcome.kind === "result") cap.metadata = outcome.result.meta
    }
    return { kind: "toolsSettled", id, results: [{ slot, outcome } as ToolSettlement] }
  }
  return task instanceof Promise ? task.then(commit).catch(error => run.failed(id, error)) : commit(task)
}


function definitionOf(run: OpenRun, { slot, call, tool, pipeline }: Action<"prepareTool">) {
  const { leases } = run
  const registered = run.tools[tool]
  const definition = registered?.name === call.toolName ? registered :
    run.direct?.managedControl?.(call.toolName) ?? run.control(call.toolName)
  leases.retireTimer(slot)
  if (pipeline && definition !== undefined) {
    const timer = runPipelineTimer(pipeline.milliseconds, leases.toolSignal(), definition.name, run.teardown(),
      pipeline)
    leases.timers.set(slot, timer)
  }
  return definition
}
