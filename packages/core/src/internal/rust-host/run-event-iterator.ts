import type { HandoffReceipt } from "./run-engine-stream.ts"
import { freezePacket, isPrepared, restoreFields } from "./freeze-packet.ts"
import type { AgentRunEvent } from "../../agent/mode/run-agent.ts"

type Item = IteratorResult<AgentRunEvent, unknown>
type Work = Item | Promise<Item>

export type Handoff = { start: string; opening: number; delta: string; reading: number }

interface DeliveryPort {
  handoff?: Handoff
  receipt?: HandoffReceipt | undefined
  interrupted?(event: string | undefined, batch: AgentRunEvent[], index: number): AgentRunEvent[]
  observeBuffer?(remaining: () => number, current: () => string | undefined): void
  read(): string | AgentRunEvent[]
  wait(): Promise<void>
  finish(): Promise<void>
  stop(): Promise<void>
}

const end = (): Item => ({ done: true, value: undefined })

/** Run one operation at a time, in the order of the calls. */
function serialWork() {
  const queue = { pending: undefined as Promise<Item> | undefined, begin, release, schedule }
  function begin(operation: () => Work): Work {
    try {
      const result = queue.pending ? queue.pending.then(operation, operation) : operation()
      if (result instanceof Promise) queue.pending = result
      return result
    } catch (error) {
      return Promise.reject(error)
    }
  }
  function release(operation: Work) {
    if (queue.pending === operation) queue.pending = undefined
  }
  function schedule(operation: () => Work) {
    const pending = Promise.resolve(begin(operation))
    const done = () => release(pending)
    void pending.then(done, done)
    return pending
  }
  return queue
}

/** The events of a port, batch by batch. */
function eventReader(port: DeliveryPort) {
  const reader = { buffered, next, close, interrupt }
  let batch: AgentRunEvent[] = []
  let index = 0
  let opened = false
  let closed = false
  port.observeBuffer?.(() => batch.length - index, () => batch[index - 1]?.type)
  function interrupt(event: string | undefined) {
    if (port.interrupted && index < batch.length) batch = freezePacket(port.interrupted(event, batch, index))
  }
  function buffered(): AgentRunEvent | undefined {
    return index < batch.length ? batch[index++]! : undefined
  }
  function next(): Work {
    if (closed) return end()
    opened = true
    const event = batch[index]
    if (event !== undefined) {
      index++
      return { done: false, value: event }
    }
    const packet = port.read()
    if (packet.length === 0) return port.wait().then(next)
    if (packet === "null") {
      closed = true
      return port.finish().then(end)
    }
    batch = typeof packet === "string" ? JSON.parse(packet) as AgentRunEvent[] : packet
    if (!isPrepared(batch)) {
      for (const item of batch) restoreFields(item)
      freezePacket(batch)
    }
    index = 0
    return next()
  }
  function close(): Promise<void> | undefined {
    if (closed) return undefined
    closed = true
    batch = []
    return opened ? port.stop() : undefined
  }
  return reader
}

// Yield to a pending read without waiting for a slow or unresponsive adapter.
function handoffTurns(type: string, handoff: Handoff) {
  if (type === handoff.start) return handoff.opening
  return type === handoff.delta ? handoff.reading : 0
}

export function runEventIterator(port: DeliveryPort): AsyncIterableIterator<AgentRunEvent, unknown> {
  const reader = eventReader(port)
  const work = serialWork()
  // An observer identifies the delivery itself. The iterator may already be reading ahead.
  const receipt = port.receipt?.observed ? undefined : port.receipt

  function fail(error: unknown): never | Promise<never> {
    const cleanup = reader.close()
    if (cleanup !== undefined) return cleanup.then(() => { throw error })
    throw error
  }

  function pull(): Work {
    try {
      const item = reader.next()
      return item instanceof Promise ? item.catch(fail) : item
    } catch (error) {
      return fail(error)
    }
  }

  const iterator: AsyncIterableIterator<AgentRunEvent, unknown> = {
    [Symbol.asyncIterator]() { return iterator },
    async next() {
      port.receipt?.returned(reader.interrupt)
      // Buffered events need no scheduling closure. Never overtake a
      // pending read, return or throw, even after a batch becomes visible.
      const value = work.pending === undefined ? reader.buffered() : undefined
      let item: Item
      if (value === undefined) {
        // next already waits for this operation. Release it in the same reaction.
        const pending = work.begin(pull)
        try { item = await pending }
        finally { work.release(pending) }
      } else item = { done: false, value }
      const handoff = port.handoff
      if (handoff && !item.done) {
        receipt?.sent(item.value.type)
        const turns = handoffTurns(item.value.type, handoff)
        for (let i = 0; i < turns; i++) await undefined
      }
      return item
    },
    return(value?: unknown) {
      port.receipt?.returned()
      return work.schedule(async () => {
        try {
          return { value: await value, done: true }
        } finally {
          await reader.close()
        }
      })
    },
    throw(error?: unknown) { return work.schedule(() => fail(error)) },
  }
  Object.defineProperty(iterator, Symbol.toStringTag, { value: "AsyncGenerator" })
  if ("asyncDispose" in Symbol && typeof Symbol.asyncDispose === "symbol") {
    Object.defineProperty(iterator, Symbol.asyncDispose, {
      async value() { await iterator.return?.() },
    })
  }
  return iterator
}

type Source = AsyncIterable<AgentRunEvent> & { runId: string; traceId: string; abort(): void }
type Frame = { options: object; hooks: object; event: unknown }
type Project = (kind: string | undefined, phase: unknown, frame: Frame) => object | string | undefined
type Delta = Extract<AgentRunEvent, { type: "text-delta" }>

function content(projection: string | object, value: unknown) {
  if (typeof projection !== "string") return projection
  const { text, index, phase, trace } = value as Delta
  return { type: projection, text, index, phase, blockId: `${trace.spanId}:${index}` }
}

// Native async generators serialize next, return and throw, including a return during an outstanding read.
async function* projectEvents(source: Source, report: Promise<object>, project: Project, frame: Frame) {
  let completed = false, sequence = 0
  function envelope(projection: string | object) {
    return Object.freeze({ runId: source.runId, traceId: source.traceId, sequence: ++sequence, schemaVersion: 1,
      ...content(projection, frame.event) })
  }
  try {
    for await (const event of source) {
      frame.event = event
      const projected = project(event.type, "phase" in event ? event.phase : undefined, frame)
      if (projected !== undefined) yield envelope(projected)
    }
    frame.event = await report
    yield envelope(project(undefined, false, frame)!)
    completed = true
  } catch {
    frame.event = await report
    yield envelope(project(undefined, true, frame)!)
    completed = true
  } finally {
    if (!completed) source.abort()
  }
}

export function runtimeEvents([source, report, result, options, hooks]:
  [Source, Promise<object>, Promise<object>, object, object], project: Project) {
  let iterated = false
  return Object.freeze({ runId: source.runId, report, result, abort: () => source.abort(),
    [Symbol.asyncIterator]() {
      if (iterated) return unavailable()
      iterated = true
      return projectEvents(source, report, project, { options, hooks, event: undefined })
    },
  })
}
async function* unavailable(): AsyncGenerator<never> {
  throw new Error("A runtime run handle can only be iterated once")
}
