import { deadlineTimer } from "./run-abort-scope.ts"
import type { AgentTeamEvent, SendAgentMessageRequest, SendAgentMessageResult } from "../../agent/team/types.ts"
import type { CallerMail, LinkedStart, LocalWakes } from "./run-team-wire.ts"
import { stageStart, sendMail } from "./run-team-ports.ts"
import { waitForHost } from "./run-host-wait.ts"
import { trackHost } from "./host-executor.ts"
import { workerSetupScope } from "./run-team-scopes.ts"
import { sessionBinding } from "./session-bindings.ts"
import { freezePacket } from "./freeze-packet.ts"
import { runControl } from "./run-team-control.ts"
import { runStamp } from "./run-engine-model.ts"
import { messageOf } from "../../errors/thrown-value.ts"

type Request = SendAgentMessageRequest
type Answer = SendAgentMessageResult
type Lookup = { receipt: Answer | undefined; used: boolean }
type Reply = { ticket: number; used: boolean; error: string | undefined; value: unknown }
type Call = { target: string; message: unknown; cause?: unknown }
type MailState = {
  engine: Parameters<typeof stageStart>[0]
  team: {
    finishMail(responses: Reply[]): { fault?: string }[]
    expireClock(clock: number): "done" | { wake: string } | { interrupt: number }
  }
  hostSends(): boolean
  reserved: WeakMap<object, Lookup>
  sends: Call[]
  deliveries: Set<Promise<void>>
  terminal?: unknown
  closedSignal: AbortSignal
  mail: string
  binding: { followup: Request["delivery"] }
  surface: { sendMessage(input: Request): Promise<Answer> }
  deliveryMode: NonNullable<Request["delivery"]>
  linked: { send(packet: LinkedStart, signal: AbortSignal | undefined): Promise<Answer> }
  effects: {
    cancel(member: number): Promise<void>
    ensure(member: number): Promise<unknown>
    forget(member: number): void
    wake(update: LocalWakes): void
    expiredWake(name: string): void
    expireInput(id: number): void
    rearm(row: NonNullable<LocalWakes["activations"]>[number]): void
    activateAll(ids?: number[]): void
    timeline(events?: AgentTeamEvent[]): void
  }
  wakeLead(settled: boolean): void
}

export function collaboration(state: MailState & Parameters<typeof runControl>[0],
  id: number, request: Call, signal: AbortSignal) {
  const run = () => runControl(state, id, state.mail, request, signal, state.waits.waitForLocalEffect)
  if (!state.hostSends()) return run()
  // Bind the refusal to this invocation. Equal payloads have distinct tickets.
  const tracked = { ...request }
  state.sends.push(tracked)
  const invoke = async () => run()
  return invoke().finally(() => {
    state.sends = state.sends.filter(call => call !== tracked)
  }).catch(cause => { throw tracked.cause === undefined ? cause : tracked.cause })
}

const ignore = () => {}
async function sentInTime(pending: Promise<Answer>, signal: AbortSignal) {
  const sent = Promise.resolve(pending)
  void sent.then(ignore, ignore)
  await waitForHost(sent, signal)
  signal.throwIfAborted()
  return await sent
}

async function perform(state: MailState, row: CallerMail, parent: AbortSignal) {
  const { from, ticket, target, message, receipt, delivery } = row
  const scope = workerSetupScope(parent, row.timeoutMs)
  const request = { from, target, message, delivery: delivery ?? state.deliveryMode, signal: scope.signal }
  const entry = { receipt, used: false }
  if (receipt !== undefined) state.reserved.set(request, entry)
  let failure: { cause: unknown } | undefined
  let value: unknown
  try {
    const { surface } = state
    const sent = await sentInTime(surface.sendMessage(request), scope.signal)
    if (delivery !== undefined) value = sent
  } catch (cause) { failure = { cause } }
  finally {
    scope.dispose()
    state.reserved.delete(request)
  }
  const reply = { ticket, error: failure && messageOf(failure.cause), used: entry.used, value }
  return { reply, failure }
}

function commit(state: MailState, reply: Reply, source: "setup" | "start" | "mail", signal: AbortSignal) {
  const delivery = { source, terminal: state.terminal !== undefined, aborted: signal.aborted }
  const { kind: action } = sessionBinding<{ kind: "discard" | "deliver" | "cancelled" }>({ operation: { delivery } })
  if (action === "discard") return { stopped: true }
  if (action === "cancelled") reply.error = undefined
  const [failed] = state.team.finishMail([reply])
  return { stopped: false, failed }
}

async function deliver(state: MailState, rows: CallerMail[]) {
  for (const row of rows) {
    const { reply, failure } = await perform(state, row, state.closedSignal)
    if (failure) {
      const call = state.sends.find(call =>
        call.cause === undefined && call.target === row.target && call.message === row.message)
      if (call) call.cause = failure.cause
    }
    if (commit(state, reply, "mail", state.closedSignal).stopped) return
  }
}

function wakes(state: MailState, update: LocalWakes) {
  const { deliveries } = state
  if (update.mail) {
    const task = deliver(state, update.mail).then(() => {
      if (update.wakeAfterMail) state.wakeLead(update.wakeAfterMail)
    })
    trackHost(deliveries, task)
  }
  wakeMembers(state.effects, update)
  if (update.wakeLead) state.wakeLead(update.wakeLead)
}

function wakeMembers(effects: MailState["effects"], update: LocalWakes) {
  for (const id of update.cancelSetups ?? []) void effects.cancel(id)
  for (const id of update.prepareSetups ?? []) void effects.ensure(id).catch(ignore)
  for (const id of update.removed ?? []) effects.forget(id)
  for (const row of update.activations ?? []) effects.rearm(row)
}

type MailQueue = Map<string, Promise<unknown>>

async function send(state: MailState, input: Request, accepted: (name: string) => void) {
  const staged = state.reserved.get(input)
  if (staged !== undefined) {
    staged.used = true
    return staged.receipt
  }
  const { signal, ...request } = input
  state.closedSignal.throwIfAborted()
  signal?.throwIfAborted()
  const update = sendMail(state.engine, request) as ReturnType<typeof sendMail> | { fault: { message: string } }
  if ("fault" in update) throw new TypeError(update.fault.message)
  if ("kind" in update) return state.linked.send(update, signal)
  state.effects.timeline(update.timeline)
  state.effects.wake(update)
  state.effects.activateAll(update.ready)
  accepted(request.target)
  return freezePacket(update.receipt)
}

async function startMail(state: MailState, id: number, signal: AbortSignal) {
  const rows = stageStart(state.engine, id)
  if (rows == null) return false
  for (const row of rows) {
    const { reply } = await perform(state, row, signal)
    const answer = commit(state, reply, "start", signal)
    if (answer.stopped || answer.failed !== undefined) return false
  }
  return true
}

async function handOver(state: MailState, id: number, signal: AbortSignal,
  task: { result: { worker: unknown }; mail: CallerMail }) {
  const { reply, failure } = await perform(state, task.mail, signal)
  const answer = commit(state, reply, "setup", signal)
  if (failure) throw failure.cause
  if (answer.failed) throw new Error(answer.failed.fault)
  for (const row of stageStart(state.engine, id) ?? []) {
    const { reply } = await perform(state, row, signal)
    const next = commit(state, reply, "setup", signal)
    if (next.stopped) return
    if (next.failed) task.result.worker = next.failed
  }
}

function wakeTimers(state: MailState) {
  const pending = new Map<number, ReturnType<typeof setTimeout>>()
  function stop() {
    for (const timer of pending.values()) clearTimeout(timer)
    pending.clear()
  }
  function elapsed(clock: number) {
    pending.delete(clock)
    if (!pending.size) state.closedSignal.removeEventListener("abort", stop)
    const result = state.team.expireClock(clock)
    if (result === "done") return
    if ("wake" in result) state.effects.expiredWake(result.wake)
    else state.effects.expireInput(result.interrupt)
  }
  return (rows: NonNullable<LocalWakes["wakeTimers"]>) => {
    for (const { clock, afterMs } of rows) {
      if (afterMs === null) {
        clearTimeout(pending.get(clock))
        pending.delete(clock)
      } else pending.set(clock, deadlineTimer(() => elapsed(clock), afterMs))
    }
    if (state.closedSignal.aborted) stop()
    else if (pending.size) state.closedSignal.addEventListener("abort", stop, { once: true })
    else state.closedSignal.removeEventListener("abort", stop)
  }
}

export function mailDriver(state: MailState) {
  const timers = wakeTimers(state)
  const queue: MailQueue = new Map()
  function sendMessage(input: Request) {
    let target: string | undefined
    const sent = send(state, input, name => { target = name })
    if (target !== undefined && queue.has(target)) queue.set(target, sent)
    return sent
  }
  // Consecutive host sends can extend the same wake. Drain receipts until
  // the caller stops enqueuing, before starting the member's next request.
  async function drainMail(name: string, started: Promise<unknown>) {
    queue.set(name, started)
    try {
      let pending = started
      for (;;) {
        await pending
        if (pending === queue.get(name)) return
        pending = queue.get(name)!
      }
    } finally { queue.delete(name) }
  }
  return {
    drainMail,
    sendMessage,
    leadWakeLimit() {
      const packet = state.engine.advanceLeadJoin(JSON.stringify({ wakeLimit: true, stamp: runStamp() }))
      const limit: number | null = JSON.parse(packet)
      return limit ?? undefined
    },
    wake(update: LocalWakes) {
      if (update.wakeTimers) timers(update.wakeTimers)
      wakes(state, update)
    },
    startMail: (member: number, signal: AbortSignal) => startMail(state, member, signal),
    handOver: (id: number, signal: AbortSignal, result: { worker: unknown }, mail: CallerMail) =>
      handOver(state, id, signal, { result, mail }),
    followup(from: string, target: string, message: string, signal?: AbortSignal) {
      const request = { from, target, message, delivery: state.binding.followup!,
        ...signal !== undefined && { signal } }
      if (state.hostSends()) return state.surface.sendMessage(request)
      return sendMessage(request)
    },
  }
}
