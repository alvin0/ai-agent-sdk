import type { Publication, RunEffects, SessionRunPort, SessionStart } from "./run-commands.ts"
import { sessionBinding } from "./session-bindings.ts"
import { pullBatches, type EventHandoff } from "./host-executor.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { StreamAbortError } from "../../agent/loop/turn/cancellation.ts"
import { freezePacket } from "./freeze-packet.ts"
import { turnCatalog } from "./run-turn-policy.ts"
import { endLifecycleEffect } from "./run-lifecycle-admission.ts"
import type { AgentEvent } from "../../agent/loop/types.ts"
import type { RunTurnOptions } from "../../agent/loop/turn/types.ts"
import type { AgentRunEvent, RunAgentOptions } from "../../agent/mode/run-agent.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { runStamp } from "./run-engine-effects.ts"
import { driveWithLifecycle } from "./agent-hook-run.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"
import { turnAccounting } from "./run-turn-accounting.ts"
import { executeHost, advanceRunSession, settlesWithin } from "./run-host-executor.ts"
import { captureTurn } from "./run-program-capabilities.ts"
import type { TurnEngine } from "./run-ports.ts"
import { openTurn } from "./run-turn-opening.ts"
import type { Options, Pinned } from "./run-turn-prepare.ts"

type Emit<T> = (batch: readonly T[], controller: AbortController, defer: EventHandoff,
  reason: string) => Promise<boolean>

async function refuse(options: RunAgentOptions, emit: Emit<AgentRunEvent>, reason: unknown,
  start: AgentRunEvent | null) {
  const controller = new AbortController()
  const scope = runAbortScope(controller, options.signal)
  async function send(event: AgentRunEvent) {
    await emit([Object.freeze(event)], controller, false, "error")
  }
  try {
    await driveWithLifecycle(options, scope.signal, send, async (_, __, publish) => {
      if (start) await publish(start)
      throw reason
    })
  } finally {
    scope.dispose()
  }
}

function turnPort<T>(input: RunTurnOptions | RunAgentOptions, purpose: "Turn" | "Agent") {
  const ports = turnCatalog()
  try {
    const { packet, value } = captureTurn(input, purpose)
    const options = value as Options
    const pinned = ports.pinTurnCatalog(options.tools) as Pinned
    return (emit: Emit<T>, sink?: boolean) => {
      const handoff: Emit<AgentRunEvent> = (batch, ctrl, defer, reason) =>
        emit(batch as readonly T[], ctrl, ports.wait() ?? defer, reason)
      return openTurn({ options, ports, pinned, packet, host: { emit: handoff, sink }, deliver,
        refuse: (reason, event) => refuse(value as RunAgentOptions, handoff, reason, event) })
    }
  } catch (error) {
    return () => { throw error }
  }
}

export function runInlineAgentHost(options: RunAgentOptions): AsyncIterable<AgentRunEvent> {
  return pullBatches<AgentRunEvent>(emit => turnPort<AgentRunEvent>(options, "Agent")(emit))
}

export function runTurnHost(options: RunTurnOptions): AsyncIterable<AgentEvent> {
  return pullBatches<AgentEvent>(emit => turnPort<AgentEvent>(options, "Turn")(emit))
}

export async function deliverTurnHost(options: RunTurnOptions, receive: (event: AgentEvent) => Promise<void>) {
  return turnPort<AgentEvent>(options, "Turn")(async batch => {
    for (const event of batch) await receive(event)
    return true
  }, true)
}

type End = Parameters<typeof endLifecycleEffect>
export interface Turn {
  command: SessionStart
  effects: RunEffects
  controller: AbortController
  identity: { conversationId: string | undefined }
  scope: ReturnType<typeof runAbortScope>
  engine: TurnEngine
  lifecycle: End[1] | undefined
  ledger?: ReturnType<typeof turnAccounting>
  opening: EventHandoff
  options: RunTurnOptions
  host: { emit: Emit<AgentRunEvent>; sink: boolean | undefined }
  inline: boolean
  started?: boolean
  stopped: string
  releaseInput?(): void
}
interface Decision {
  handoff: EventHandoff | "opening"
  project: number[]
  reading: boolean
  failed: boolean
  finish: boolean
  finished: boolean
  reject: boolean
  publishEnd: boolean
  reason: "close" | "error"
  fault: string | null
}
interface Grant extends Pick<Decision, "handoff" | "project" | "finished"> {
  count: number
  reading?: boolean
  whileReading?: EventHandoff
  finish?: false
}
interface Stop {
  abort: boolean; interrupt: boolean; error: boolean; stopped: string; timeout: number; message: string; code: string
}

function verify(packet: Publication, effects: RunEffects, fault: Decision["fault"]) {
  if (packet.hookFailures) effects.warnHooks(packet.hookFailures)
  const exit = packet.turnExit!
  const message = "message" in exit ? exit.message : undefined
  switch (fault) {
    case null: return
    case "rethrow": throw effects.errors[Reflect.get(exit, "error")]
    case "typeError": case "reject": throw new TypeError(message)
    case "rangeError": throw new RangeError(message)
    case "stopped": throw new LifecycleHookStop(message)
    case "aborted": throw new StreamAbortError(effects.signal.reason)
    default: throw new TypeError(fault)
  }
}

function project(turn: Turn, events: AgentRunEvent[], plan: Decision | Grant) {
  for (const index of plan.project) {
    const event = { ...events[index]! }
    Reflect.deleteProperty(event, "runId")
    Reflect.deleteProperty(event, "conversationId")
    const { conversationId } = turn.identity
    if (conversationId !== undefined) Object.assign(event, { conversationId })
    events[index] = event
  }
  // Ordinary publications come directly from JSON. Only projected hooks can
  // hold references supplied by the caller. The delivery array stays private.
  if (turn.inline && plan.project.length) return events.map(event => deepFreeze(event))
  return freezePacket(events)
}

function deaf(plan: Stop, cause: Error) {
  return Object.assign(new Error(plan.message, { cause }), { code: plan.code })
}

async function interrupt(turn: Turn, session: SessionRunPort, plan: Stop) {
  const cause = Error(plan.stopped)
  if (plan.abort) turn.controller.abort(cause)
  if (!plan.interrupt) return
  const { effects } = turn
  const stamp = runStamp()
  const meta = await effects.interruptedModel(stamp)
  const pending = session.abort({ ...meta, stamp })
  const task = executeHost({ kind: "delivery", session, effects, pending, pull: false })
  const settled = await settlesWithin(task, plan.timeout)
  if (settled) {
    const packet = await task
    if (packet.hookFailures) effects.warnHooks(packet.hookFailures)
  }
  if (!settled || meta.teardownExpired) throw deaf(plan, cause)
}

function handoffGrant(grant: Grant, reading: boolean) {
  if (reading && grant.whileReading !== undefined) grant.handoff = grant.whileReading
  return grant
}

function reader(turn: Turn, failures: unknown[]) {
  const { effects, host, inline, controller, lifecycle, engine } = turn
  const sink = Boolean(host.sink)
  let reason: Decision["reason"] = "close"
  let reading = false
  let finished = false
  let ended = false
  const stop = () => sessionBinding<Stop>({ stop: { inline, timeout: turn.options.teardownTimeoutMs,
    started: Boolean(turn.started), finished, aborted: effects.signal.aborted, failed: failures.length > 0 } })
  function review(packet: Publication & { hookAborted?: boolean; turnGrant?: Grant }) {
    const grant = packet.turnGrant
    // An earlier queued event can be prepended to this publication.
    if (grant && grant.count === packet.events?.length) {
      reading = grant.reading ?? reading
      return handoffGrant(grant, reading)
    }
    const plan = sessionBinding<Decision>({ pull: { inline, sink, reading,
      events: packet.events?.map(e => e.type) ?? [],
      exit: packet.turnExit?.kind, hookAborted: packet.hookAborted,
      admission: packet.admissionFailure !== undefined } })
    reading = plan.reading
    if (plan.reject) verify(packet, effects, plan.fault)
    if (plan.failed) reason = plan.reason
    return plan
  }
  function emit(events: AgentRunEvent[], plan: Decision | Grant) {
    const handoff = plan.handoff === "opening" ? turn.opening : plan.handoff
    return host.emit(project(turn, events, plan), controller, handoff, turn.stopped)
  }
  async function end(publish: boolean) {
    if (ended || !lifecycle) return
    ended = true
    const events: AgentRunEvent[] = []
    await endLifecycleEffect(engine, lifecycle, reason, turn.identity.conversationId, events.push.bind(events))
    if (publish && events.length) await emit(events, review({ events } as Publication))
  }
  function stopped() {
    if (Reflect.get(effects.marks, "teardownExpired")) throw deaf(stop(), Error(turn.stopped))
  }
  function finish(packet: Publication, plan: Decision) {
    verify(packet, effects, plan.fault)
    reason = plan.reason
    return plan.publishEnd && lifecycle ? end(true) : undefined
  }
  return { review, emit, stop, stopped, finish, release: () => end(sink && !failures.length),
    failed() { reason = "error" },
    finished(value: boolean) { finished = value } }
}

async function drive(turn: Turn, session: SessionRunPort, owner: ReturnType<typeof reader>) {
  const { effects } = turn
  let pending = session.start(turn.command)
  for (;;) {
    const work = turn.host.sink ? pending : executeHost({ kind: "delivery", session, effects, pending, pull: true })
    const packet = work instanceof Promise ? await work : work
    const plan = owner.review(packet)
    owner.finished(plan.finished)
    if (packet.events?.length && !await owner.emit(packet.events, plan)) {
      return owner.stopped()
    }
    if (plan.finish) {
      const tail = owner.finish(packet, plan)
      if (tail) await tail
      return
    }
    pending = advanceRunSession(session, packet, effects)
  }
}

async function deliver(turn: Turn, session: SessionRunPort, release: (engine: TurnEngine) => void) {
  const failures: unknown[] = []
  const owner = reader(turn, failures)
  try { await drive(turn, session, owner) } catch (error) { failures.push(error) }
  const plan = owner.stop()
  if (plan.error) owner.failed()
  try { await interrupt(turn, session, plan) } catch (error) {
    try { turn.ledger?.fail(error, turn.scope.signal.aborted) } catch (fault) { failures.push(fault) }
    failures.push(error)
  }
  await releaseTurn(turn, owner, failures, release)
  if (failures.length) throw failures[0]
}

async function releaseTurn(turn: Turn, owner: ReturnType<typeof reader>, failures: unknown[],
  release: (engine: TurnEngine) => void) {
  try { turn.scope.dispose() } catch (error) { failures.push(error) }
  try { await owner.release() } catch (error) { failures.push(error) }
  try { await turn.effects.close() } catch (error) { failures.push(error) }
  try { turn.releaseInput?.() } catch (error) { failures.push(error) }
  if (turn.options.lifecycleScope) turn.lifecycle?.close()
  try { release(turn.engine) } catch (error) { failures.push(error) }
}
