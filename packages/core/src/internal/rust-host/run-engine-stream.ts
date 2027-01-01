import { waitForSettlement } from "../../async/index.ts"
import { toolContract } from "./tool-host-contract.ts"
import { deepFreeze } from "../../primitives/index.ts"
import { deferred } from "./executor.ts"
import type { Publication } from "./run-host-executor.ts"
import type { RunEventsHandle } from "./run-ports.ts"
import { AgentRunError } from "../../agent/accounting/error.ts"
import { diagnosticErrorCode } from "../../errors/diagnostic-code.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import type { ToolSourceRunReference } from "../../agent/tool/source-types.ts"
import type { AgentResponse } from "../../agent/define/session-contract.ts"
import type { RuntimeSessionRunHandle } from "./agent-session-runtime-binding.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"
import { runEventIterator, type Handoff } from "./run-event-iterator.ts"

export type { RunEventsHandle } from "./run-ports.ts"

const readers = new WeakSet<RunEventsHandle>()

function queue<T>(state: object, operation: string, ...args: unknown[]): T {
  return effectReceipt<T>("streamQueue", state, operation, ...args)
}

export function awaitingBatch(events: RunEventsHandle): boolean {
  const slot: Slot | undefined = events.attached
  return slot ? slot.drained && !slot.buffered?.() : readers.has(events)
}

export function streamDelivery(
  events: RunEventsHandle, controller: AbortController, sealing?: AbortController, waitsForSources?: boolean,
  waitsForEnd?: boolean, observed?: boolean,
) {
  const sources = waitsForSources ? deferred<readonly ToolSourceRunReference[]>() : undefined
  const state: Delivery = Object.assign({ controller, events, readable: true, disposed: false, published: undefined,
    wake: undefined }, { sealing, readers, waitsForEnd, observed, windows, hold,
    diagnosticErrorCode, terminalBatch: "null", opened: false, stopped: false, closing: undefined })
  const handoff = state.receipt = new HandoffReceipt(observed === true, sealing !== undefined)
  return {
    notify: (batch?: AgentRunEvent[], packet?: Publication & { notification?: string }) =>
      notify(state, packet?.notification ?? state.notification ?? "notify", batch, packet),
    notifyProgram(notification?: "hold") {
      notify(state, notification ?? state.notification ?? "notify")
      // Child callbacks run inside the parent effect, outside the session's listen loop.
      if (notification) state.afterListen?.()
    },
    expose: (runId: string, traceId: string, result: Promise<AgentResponse>) =>
      expose(state, { runId, traceId, result }, sources),
    sourceSnapshots: (references: readonly ToolSourceRunReference[]) => sources?.resolve(references),
    settled: Object.assign((late?: number) => settled(state, late), { handoff }),
    closingEvent: (event: AgentRunEvent) => queue<void>(state, "closing", event),
  }
}

export function publisher(stream?: Pick<ReturnType<typeof streamDelivery>, "notify" | "sourceSnapshots">,
  lease?: { bound?: boolean }) {
  return (packet: Publication) => {
    if (lease) lease.bound = true
    if (packet.toolSourceSnapshots !== undefined) stream?.sourceSnapshots?.(deepFreeze(packet.toolSourceSnapshots))
    if (packet.eventsReady) return stream?.notify(packet.events, packet)
    return undefined
  }
}

interface Slot {
  drained: boolean
  buffered?(): number
}

/** Snapshot the last delivery before a stop. The iterator and observer share its receipt. */
export class HandoffReceipt {
  signal?: AbortSignal
  event?: string
  later = false
  constructor(readonly observed: boolean, readonly runtime: boolean) {}
  private interrupted = false
  returned(interrupt?: (event: string | undefined) => void) {
    if (!this.signal?.aborted) this.later = true
    else if (!this.interrupted && interrupt) {
      this.interrupted = true
      interrupt(this.event)
    }
  }
  sent(event: string) {
    if (this.signal?.aborted) return
    this.event = event
    this.later = false
  }
  snapshot() { return { event: this.event, observed: this.observed, runtime: this.runtime, later: this.later } }
}

interface Delivery {
  sealing?: AbortController | undefined
  observed?: boolean | undefined
  waitsForEnd?: boolean | undefined
  opened: boolean
  closing: AgentRunEvent[] | undefined
  terminalBatch: string
  failure?: { reason: unknown }
  receipt?: HandoffReceipt
  controller: AbortController
  events: RunEventsHandle
  readable: boolean
  disposed: boolean
  notification?: string
  pendingEvent?: AgentRunEvent
  beforeListen?(): void
  afterListen?(): void
  wake: (() => void) | undefined
  stopped?: boolean
  published: AgentRunEvent[] | undefined
  buffered?: () => number
}

// An attached queue has one JS slot for packets already admitted by Rust.
function notify(state: Delivery, op: string, batch?: AgentRunEvent[], packet?: Publication) {
  const slot = state.events.attached
  if (op !== "notify" || !slot || !batch || state.stopped || state.published || packet && "eventAdmission" in packet) {
    return queue<void | Promise<void>>(state, op, batch, packet)
  }
  slot.drained = false
  state.published = batch
  const wake = state.wake
  state.wake = undefined
  wake?.()
  return undefined
}

function read(state: Delivery) {
  const slot = state.events.attached
  if (state.published !== undefined) {
    const batch = state.published
    state.published = undefined
    if (slot) slot.drained = true
    return batch
  }
  if (state.disposed) return tail(state)
  if (!state.readable) return ""
  state.readable = false
  const value = state.events.take()
  return state.waitsForEnd && value === "null" ? "" : value
}

// Preserve the original batch identity. Already committed events precede closing events.
function tail(state: Delivery) {
  if (state.terminalBatch === "null" && state.closing !== undefined) {
    const batch = state.closing
    state.closing = undefined
    return batch
  }
  const batch = state.terminalBatch
  state.terminalBatch = "null"
  return batch
}

function dispose(state: Delivery) {
  if (state.disposed) return
  try {
    if (state.failure !== undefined) state.events.close(false)
    state.terminalBatch = state.events.take() || "null"
  } finally {
    if (state.pendingEvent !== undefined) queue(state, "announce")
    state.disposed = true
    state.events.free?.()
    if (!state.events.attached) readers.delete(state.events)
    state.readable = true
    const wake = state.wake
    state.wake = undefined
    wake?.()
  }
}

function consumer(state: Delivery, result: Promise<AgentResponse>) {
  const handoff = effectReceipt<Handoff | string>("streamHandoff", state.opened,
    !state.observed && state.sealing !== undefined)
  if (typeof handoff === "string") return unavailable(handoff)
  state.opened = true
  return iterate(state, result, handoff)
}

const unread = ({ published, buffered }: Delivery) => (published?.length ?? 0) + (buffered?.() ?? 0)

// Returning an iterator closes the reader before the next callback can enter.
function allowance(state: Delivery, late: number) {
  return late === 2 && !state.receipt?.observed ? 0 : late
}

function inFlight(state: Delivery, late: number, now: number) {
  return late > 0 && now + Number(state.pendingEvent !== undefined) <= late
}

/** Give a consumer that reacts at once its turn. A slow one never holds the run, nor do the last `late` events. */
async function settled(state: Delivery, late = 0) {
  late = allowance(state, late)
  state.beforeListen?.()
  let left = -1
  for (let idle = 0; idle < 32 && !state.wake && !state.stopped; idle++) {
    const now = unread(state)
    if (inFlight(state, late, now)) idle = 32
    if (now !== left) idle = 0
    left = now
    await undefined
  }
  // With the opening span and its held call in flight, yield through delivery of the span.
  if (late === 2) await undefined
  state.afterListen?.()
}

async function windows(state: object, batch: AgentRunEvent[], packet: Publication) {
  let offset = 0
  for (;;) {
    const window = queue<AgentRunEvent[] | undefined>(state, "window", batch, packet, offset)
    if (!window) return
    for await (const event of window) {
      if (!queue<boolean>(state, "publish", event)) return
      offset++
      await Promise.resolve()
    }
  }
}

type Snapshots = readonly ToolSourceRunReference[]

function expose(state: Delivery, fields: { runId: string; traceId: string; result: Promise<AgentResponse> },
  sources?: ReturnType<typeof deferred<Snapshots>>): RuntimeSessionRunHandle {
  const { result } = fields
  const owner = { terminal: false }
  const report = result.then(value => {
    owner.terminal = true
    return value.report
  }, error => {
    owner.terminal = true
    return effectReceipt<AgentResponse["report"]>("rejectedReport", error, AgentRunError)
  })
  Object.assign(owner, { report })
  const finish = () => dispose(state)
  const eventsSettled = result.then(finish, reason => {
    Object.assign(state, { failure: { reason } })
    finish()
  })
  const toolSourceSnapshots = sources?.promise ?? report.then(value => value.toolSourceSnapshots)
  if (sources) void report.then(value => sources.resolve(value.toolSourceSnapshots), sources.reject)
  void toolSourceSnapshots.catch(() => undefined)
  return Object.freeze({
    ...fields, report, eventsSettled, toolSourceSnapshots,
    abort(reason?: unknown) { queue(state, "abort", owner, reason) },
    seal: () => queue<typeof report>(state, "seal", owner),
    [Symbol.asyncIterator]() { return consumer(state, result) },
  })
}

// Keep the timer and its callback with the consumer. Rust grants the grace period.
function hold(state: Delivery, call: AgentRunEvent, turns?: number) {
  const release = () => {
    if (state.pendingEvent === call) queue(state, "announce")
  }
  Object.assign(state, { pendingEvent: call, notification: "pending" })
  if (turns === undefined) state.afterListen = () => queueMicrotask(release)
  else state.afterListen = () => {
    Reflect.deleteProperty(state, "afterListen")
    state.beforeListen = release
    let tick = Promise.resolve()
    for (let i = 0; i < turns; i++) tick = tick.then()
    return tick.then(release)
  }
}

function iterate(state: Delivery, result: Promise<AgentResponse>, handoff: Handoff) {
  async function drain(cancel: boolean) {
    if (cancel) {
      queue(state, "stop")
      await waitForSettlement(result, toolContract().teardownMs)
    } else await result.catch(() => undefined)
    if (state.failure !== undefined) queue(state, "done", cancel)
  }
  function wait(resolve: () => void) {
    if (state.events.attached) state.wake = resolve
    else queue(state, "wait", resolve)
  }
  return runEventIterator({
    handoff, receipt: state.receipt,
    // Disposal also aborts the scope. The queue has already committed its final packet.
    interrupted: (event, batch, index) =>
      state.disposed ? batch : queue<AgentRunEvent[]>(state, "interrupted", event, batch, index),
    observeBuffer(remaining, current) {
      Object.assign(state.controller, { current })
      state.buffered = remaining
      if (state.events.attached) Object.assign(state.events.attached, { buffered: remaining })
    },
    read: () => read(state),
    wait: () => new Promise<void>(wait),
    finish: () => drain(false),
    stop: () => drain(true),
  })
}

async function* unavailable(message: string): AsyncGenerator<AgentRunEvent> {
  throw new Error(message)
}
