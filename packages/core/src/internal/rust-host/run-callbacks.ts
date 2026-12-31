import { skillEvents } from "./run-skill-events.ts"
import type { Accepted as LifecycleReceipt } from "./run-lifecycle-wave.ts"
import { performLifecycleAdmission } from "./run-lifecycle-admission.ts"
import type { TurnOutcome } from "../../agent/loop/event-types.ts"
import type { HookTiming } from "./run-hook-timing.ts"
import type { Completion, Effect } from "./run-protocol.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { EffectLease } from "./run-leases.ts"
import type { HistorySnapshot } from "../../agent/history/history.ts"
import { timedScope } from "./run-abort-scope.ts"
import { hookTeardown, hookExpired } from "./run-settlement.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { settlesWithin } from "./run-host-wait.ts"
import { toolPolicy } from "../../agent/tool/rust-tool.ts"
import { toolContract, missing } from "./tool-host-contract.ts"
import { deepFreeze } from "../../primitives/index.ts"
import type { AgentMaintenanceEvent, StepDecision, TurnEndDecision } from "../../agent/loop/event-types.ts"

export interface HookContext {
  releaseEvent?(): void
  handoff?: number
  step?: { plan?: import("./run-commands.ts").Publication["step"]["plan"] }
  hookTiming?: HookTiming
  finalizing?: true
  modelWaitMs?: number | undefined
  modelTools?: GenerateOptions["tools"]
  snapshot?: HistorySnapshot | undefined
  turnOutcome?: TurnOutcome | undefined
}


type Host = EffectLease["direct"]
type Action<K> = Extract<Effect, { kind: K }>
type Failed = (id: number, error: unknown) => Completion

interface SkillList { discover(): unknown; value?: unknown }

async function listSkills(list: SkillList, id: number, failed: Failed, resume: () => unknown,
  direct: Host, signal: AbortSignal) {
  try {
    list.value = await list.discover()
    const events = skillEvents(direct, signal)
    if (events) await events
  }
  catch (error) { return { ...failed(id, error), skills: true } }
  return resume()
}

export function admitLifecycle(effect: Action<"lifecycleAdmission">, direct: Host, signal: AbortSignal,
  context: HookContext | undefined, failed: Failed, list?: SkillList,
): unknown {
  if (list) return listSkills(list, effect.id, failed,
    () => admitLifecycle(effect, direct, signal, context, failed), direct, signal)
  const settle = (reply: LifecycleReceipt): Completion => ({ kind: "lifecycleAdmission", id: effect.id, reply })
  try {
    const registration = direct?.lifecycle
    if (registration === undefined) throw new Error("Missing lifecycle admission capability")
    const admit = (current: AbortSignal) =>
      performLifecycleAdmission(registration, effect, current, direct!.lifecycleIdentity)
    const timing = context?.hookTiming
    const receipt = timing === undefined ? admit(signal) : invokeTimedHook(signal, timing, admit)
    if (receipt instanceof Promise) return receipt.then(settle, error => failed(effect.id, error))
    const then = (receipt as unknown as PromiseLike<LifecycleReceipt>).then
    if (typeof then !== "function") return settle(receipt)
    return Promise.resolve<LifecycleReceipt>({ then: then.bind(receipt) }).then(
      settle, error => failed(effect.id, error))
  } catch (error) {
    return failed(effect.id, error)
  }
}


type Deadline = "return" | "throw" | { wait: number }
type Failure = "abort" | "timeout" | "teardown"

export async function invokeTimedHook<T>(
  parent: AbortSignal, timing: HookTiming, invoke: (signal: AbortSignal) => T | PromiseLike<T>,
): Promise<T> {
  const { message, name } = toolContract().hookTimeout
  const scope = timedScope(parent, timing.timeoutMs, new DOMException(message, name))
  try {
    const cancellation = scope.cancellation(() => undefined)
    const result = Promise.allSettled([invoke(scope.signal)] as const)
    const raced = await Promise.race([cancellation, result])
    const reply = raced?.[0]
    const action = toolPolicy<Deadline>("hookDeadline", { cancelled: !raced, aborted: scope.signal.aborted,
      rejected: reply?.status === "rejected", teardownMs: timing.teardownMs })
    if (action === "return") return (reply as PromiseFulfilledResult<T>).value
    if (action === "throw") throw (reply as PromiseRejectedResult).reason
    const settled = await settlesWithin(result, action.wait)
    const cause = new StreamAbortError(scope.signal.reason)
    const failure = toolPolicy<Failure>("hookDeadline", { settled, parent: parent.aborted })
    if (failure === "abort") throw cause
    if (failure === "timeout") throw hookExpired(timing.timeoutMs, timing.name, cause)
    throw hookTeardown(timing.teardownMs, timing.name, cause)
  } finally { scope.close() }
}

type Turn = Action<"beforeStep" | "requestError" | "terminalHook">
type Batch = Action<"afterToolBatch"> & { position?: object }
type Task = { complete: ((value: unknown) => Completion) | undefined }

type Copy = { kind?: string; fields?: string[]; reuse?: true; again?: true }
type Live = { kind?: unknown; [key: string]: unknown }

function read(at: string, value: Live, facts?: object) {
  const word = value.kind
  return toolPolicy<Copy>("readHook", { at, word: typeof word === "string" ? word : undefined, ...facts })
}

function copy(value: Live, { kind, fields }: Copy) {
  const result: Live = kind === undefined ? {} : { kind }
  for (const name of fields ?? []) {
    const item = value[name]
    if (item !== undefined) result[name] = item
  }
  return result
}

function stepDecision(answer: unknown) {
  if (answer == null) return null
  const value = answer as Live
  const session = read("session", value)
  const first = session.fields && copy(value, session)
  const step = read("step", value, { copied: first !== undefined })
  return (step.reuse ? first : copy(value, step)) as StepDecision
}

function terminalDecision(answer: unknown, canContinue: boolean) {
  if (answer == null) return null
  const value = answer as Live
  const plan = read("turn", value, { extend: canContinue })
  return copy(value, plan.again ? read("extension", value) : plan) as TurnEndDecision
}

function completeTurn(effect: Turn, events: AgentMaintenanceEvent[], parent: AbortSignal, outcome?: TurnOutcome) {
  const { id } = effect
  return (value: unknown): Completion => {
    switch (effect.kind) {
      case "beforeStep": return { kind: "stepDecision", id, decision: stepDecision(value), events }
      case "requestError": {
        const decision = toolPolicy<"retry" | "fail">("hookRetry", typeof value === "string" ? value : null)
        return { kind: "retryDecision", id, decision, events,
          ...(decision === "fail" && { failure: effect.failure }) } as Completion
      }
      case "terminalHook": {
        const decision = terminalDecision(parent.aborted ? undefined : value, effect.canContinue)
        const text = outcome?.text
        return { kind: "terminalDecision", id, decision, ...(typeof text === "string" && { text }) }
      }
    }
  }
}

async function afterBatch(handles: EffectLease, effect: Batch, signal: AbortSignal) {
  const { calls } = effect
  if (effect.invoke) {
    const task = handles.direct!.hooks!.afterToolBatch?.(calls, signal)
    if (task !== undefined) await task
  } else {
    // The lifecycle adapter awaits the optional user handler.
    await undefined
    // The session awaits that adapter before firing PostToolBatch.
    await undefined
  }
  const events = skillEvents(handles.direct, signal, effect.position)
  if (events) await events
  if (effect.hook) return handles.resultWave(effect.hook, { calls, ...effect.position }, signal)
  return undefined
}

function turnInput(effect: Turn, context: HookContext, signal: AbortSignal) {
  if (effect.kind === "terminalHook") return { outcome: context.turnOutcome,
    snapshot: deepFreeze(context.snapshot!), canContinue: effect.canContinue, signal }
  const { turn, step } = effect
  if (effect.kind === "requestError") return { turn, step, consecutiveFailures: effect.consecutiveFailures,
    retries: effect.retries, failure: effect.failure, snapshot: deepFreeze(context.snapshot!), signal }
  const { stage } = effect
  const phase = toolContract().stepPhase[stage ?? "standard"] ?? stage
  return { turn, step, workStep: effect.workStep, messages: deepFreeze(effect.messages),
    snapshot: deepFreeze(context.snapshot!), signal, phase }
}

export function issueCallback(handles: EffectLease, task: Task, effect: Turn | Batch, context?: HookContext) {
  const { signal } = handles
  const timing = context?.hookTiming
  function issue(callback: (child: AbortSignal) => unknown, parent = signal) {
    return timing ? invokeTimedHook(parent, timing, callback) : callback(parent)
  }
  if (effect.kind === "afterToolBatch") {
    task.complete = hook => ({ kind: "hookComplete", id: effect.id, ...(hook !== undefined &&
      { hook: hook as LifecycleReceipt }) })
    return issue(child => afterBatch(handles, effect, child))
  }
  return turnCallback(handles, task, effect, context, issue)
}

function hookKey(effect: Turn) {
  if (effect.kind === "requestError") return "onRequestError"
  return effect.kind === "beforeStep" ? effect.kind : effect.hook
}

function turnCallback(handles: EffectLease, task: Task, effect: Turn, context: HookContext | undefined,
  issue: (fn: (child: AbortSignal) => unknown, signal: AbortSignal) => unknown) {
  const { direct, signal } = handles
  const callback = currentHook(handles, effect, context)
  const terminal = effect.kind === "terminalHook"
  if (!context) missing(effect.kind)
  if (effect.kind === "beforeStep" && direct?.inlineStream) handles.entered()
  const events: AgentMaintenanceEvent[] = []
  const pending = issue(child => {
    const input = { ...turnInput(effect, context, child), ...handles.loggerContext(),
      ...(effect.kind === "beforeStep" && context.finalizing && { finalizing: true }),
      ...(!terminal && { async emit(event: AgentMaintenanceEvent) { events.push(event) } }) }
    if (callback !== undefined) return Reflect.apply(callback, direct?.hooks, [input])
  }, terminal && signal.aborted ? new AbortController().signal : signal)
  context.releaseEvent?.()
  task.complete = completeTurn(effect, events, signal, context.turnOutcome)
  return pending
}

function currentHook(handles: EffectLease, effect: Turn, context: HookContext | undefined) {
  const hooks = handles.direct?.hooks
  const callback = hooks?.[hookKey(effect)]
  if (!hooks || !context?.snapshot) missing(effect.kind)
  if (effect.kind === "terminalHook" && context.turnOutcome === undefined) missing(effect.kind)
  return callback
}
