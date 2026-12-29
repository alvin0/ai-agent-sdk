import { ModelCallObservationError, type ModelCallHandle } from "../../observation/report.ts"
import { safeErrorRecord } from "../../observation/event.ts"
import { openRegistrySource, openAdapter, closeAdapter, failureChunk, type CallInput,
  takeAdapterItem, type OpenAdapter } from "./run-engine-registry.ts"
import { bindCallHost, modelClock, callReceipt, endCall, callReport,
  modelCallPacket, type Terminal, type Evidence } from "./run-engine-model.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { StreamChunk } from "../../stream/index.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { registerModelRead, runModelCursor } from "./run-model-cursor.ts"
import type { BodyChunks } from "./run-session-receipts.ts"

type TransportReceipt = {
  usageAt?: [started: number, ended: number][]
  attempts: AttemptUsageReport[]; open: (object | null)[]; dispatched: boolean;
  declared: boolean; retry?: import("../../runtime/model-stream.ts").RuntimeAdapterRegistration["retryPolicy"] }
type ReadReceipt = { callStartedAt: number; openedAt: number; lastReadAt?: number; wakeAt?: number }
export type ModelCompletion = {
  ready?: string
  kind: "model"; id: number; chunks: StreamChunk[] | BodyChunks; eof: boolean; wait?: ReadReceipt
}
export type ModelClosed = { kind: "modelClosed"; id: number; close:
  { status: "closed" } | { status: "teardownTimedOut"; milliseconds: number } }

export const runStamp = () => ({ at: new Date().toISOString(), monotonicMs: performance.now() })
export type Stamp = ReturnType<typeof runStamp>
export type Timing = {
  transport?: TransportReceipt
  modelCallId: string
  spanId: string
  started: Stamp
  firstOutputMs?: number
}
export type ModelTiming = Timing & { ended: Stamp }

type Publication = { kind: "registry"; handle: ModelCallHandle; request: GenerateOptions; timing: Timing }
  | { kind: "direct"; timing: Timing }
export type OpenStream = ReturnType<typeof attachModel>

export function attachModel(source: AsyncIterable<StreamChunk>, controller: AbortController, dispose: () => void,
  publication: Publication) {
  const iterator = source[Symbol.asyncIterator]()
  return { iterator, cursor: runModelCursor(iterator, undefined, publication.timing), controller, dispose,
    publication }
}

export function returnStream(active: OpenStream) {
  const close = () => active.iterator.return?.()
  return active.cursor.host.pending?.then(close, close) ?? close()
}

export async function disposeModel(active: OpenStream | undefined, signal: AbortSignal) {
  if (!active) return
  active.cursor.close(signal.reason)
  try {
    const cleanup = returnStream(active)
    // A blocked iterator may queue return behind next.
    if (signal.aborted) void Promise.resolve(cleanup).catch(() => {})
    else await cleanup
  } finally {
    active.dispose()
  }
}

type ReadTask = {
  id: number
  active: OpenStream | undefined
  reply: Awaited<ReturnType<OpenStream["cursor"]["pull"]>> | undefined
  completion?: ModelCompletion
  pending?: unknown
  next?: string | undefined
}

export interface ReadPort {
  body?: import("./http-effects.ts").ConsumeBody
  stream?: OpenStream | undefined
  pullBatch?: number
  pullWindow?: Parameters<OpenStream["cursor"]["pull"]>[0]
  pullProgress?: number | false
  acceptRead(task: ReadTask, receipt?: unknown): void
  pull(id: number, waitMs?: number): Promise<ModelCompletion>
}

function completion(id: number, active: OpenStream, reply: NonNullable<ReadTask["reply"]>): ModelCompletion {
  const result: ModelCompletion = { kind: "model", id, chunks: reply.body ?? reply.chunks, eof: false }
  if (reply.ready !== undefined) result.ready = reply.ready
  if (reply.wait) result.wait = { callStartedAt: active.publication.timing.started.monotonicMs, ...reply.wait }
  return result
}

type PacketListener = { listen: () => Promise<void>; signal: AbortSignal }
function bodyGrant(port: ReadPort, active: OpenStream | undefined, id: number, handoff?: PacketListener) {
  if (active?.cursor.reader) active.cursor.reader.handoff = handoff
  if (active && port.body) return { consume: port.body, id, start: active.publication.timing.started.monotonicMs }
  return undefined
}

// Rust grants each read. Only the iterator promise and its ordinary data receipt
// need to cross an await here. Return ownership on close, failure or cancellation.
export function bindRead(port: ReadPort, handoff?: PacketListener) {
  port.pull = async (id, waitMs) => {
    const active = port.stream
    const window = port.pullWindow ?? port.pullBatch!
    const grant = bodyGrant(port, active, id, handoff)
    const reply = active && await active.cursor.pull(window, port.pullProgress!, undefined, waitMs, grant)
    if (grant) id = grant.id
    if (active && reply && !reply.eof && !reply.error && port.stream === active) {
      return completion(id, active, reply)
    }
    const task: ReadTask = { id, active, reply }
    port.acceptRead(task)
    while (task.next) port.acceptRead(task, await task.pending)
    return task.completion!
  }
}

type Iterator = AsyncIterator<StreamChunk>
type Host = ReturnType<typeof bindCallHost>
type ModelReport = Awaited<ModelCallHandle["report"]>
type Call = { host: Host; evidence: Evidence; resolve(report: ModelReport): void }
type Slot = { owner?: Call | undefined; iterator?: Iterator }
type ReadItem = Awaited<ReturnType<typeof takeAdapterItem>>
const snapshots = new WeakMap<Iterator, () => ModelReport>()

export function snapshotUnsettledModelCall(iterator: Iterator) {
  return snapshots.get(iterator)?.()
}

// The output classifier is a pure function of a single scalar. Keep this
// bounded even for an adapter that supplies an open set of chunk names.
const outputs = new Map<string | false, boolean>()
function marksOutput(tag: string) {
  const kind = typeof tag === "string" && tag
  const known = outputs.get(kind)
  if (known !== undefined) return known
  const decision = modelCallPacket<boolean>("output", { kind })
  if (outputs.size < 32 && (!kind || kind.length <= 64)) outputs.set(kind, decision)
  return decision
}

function captureTime({ host, evidence }: Call, kind: string) {
  const attempts = host.attempts.active
  if ((evidence.first === undefined || attempts?.awaitingFirstOutput)
    && marksOutput(kind)) {
    const now = modelClock()
    evidence.first ??= now
    attempts?.markFirstOutput(now)
  }
}

function record(call: Call, chunk: StreamChunk, kind: string = chunk.type) {
  const { evidence, host } = call
  captureTime(call, kind)
  if (kind === "usage") {
    const usage = chunk as Extract<StreamChunk, { type: "usage" }>
    evidence.usage = usage.usage
    const value = usage.usage
    host.attempts.active?.recordUsage(value)
  }
  if (kind === "finish") {
    const finish = chunk as Extract<StreamChunk, { type: "finish" }>
    evidence.finishReason = finish.reason.kind
    const { status, failure } = terminal(finish)
    evidence.status = status
    evidence.error = failure ? readFailure(finish, host.input.isRetryable) : undefined
  }
  return chunk
}

type Finish = Extract<StreamChunk, { type: "finish" }>
function terminal(chunk: Finish): Terminal {
  const abort = chunk.reason.kind
  const error = abort !== "aborted" && chunk.reason.kind
  const failed = chunk.reason.kind
  const cancelled = failed !== "error" && chunk.reason.kind
  return modelCallPacket("terminal", { event: "finish", abort, error, failed, cancelled })
}

function streamError({ host, evidence }: Call, error: unknown) {
  const aborted = host.input.options.signal?.aborted === true
  evidence.status = modelCallPacket<Terminal>("terminal", { event: "throw", aborted }).status
  evidence.error = safeErrorRecord(error)
}

function returned(evidence: Evidence) {
  evidence.status = modelCallPacket<Terminal>("terminal", { event: "return" }).status
}

async function settle({ host, evidence, resolve }: Call) {
  const summary = callReceipt(host, evidence, false)
  const checkpoint = endCall(host, summary)
  const failed = checkpoint && await checkpoint
  const report = callReport(host, evidence, summary, false)
  resolve(report)
  if (failed) throw new ModelCallObservationError(host.plan.auditError, report)
}

function accept(opened: OpenAdapter, item: ReadItem) {
  if (item.done || item.failed) opened.source = undefined
  if (item.done) return
  return item.failed ? failureChunk(item.value, opened.signal) : item.value
}

function delegate(call: Call, opened: OpenAdapter) {
  return {
    packetSource: opened.source,
    record(value: unknown, kind?: string, terminal?: object) {
      const chunk = terminal ? accept(opened, terminal as ReadItem) : value
      if (terminal && chunk === undefined) return undefined!
      return record(call, chunk as StreamChunk, kind as StreamChunk["type"])
    },
  }
}

type Slots = Partial<ReturnType<typeof delegate>>
function receive(call: Call, opened: OpenAdapter, slots: Slots, item: ReadItem) {
  const chunk = accept(opened, item)
  if (item.done) return
  const first = call.evidence.first
  record(call, chunk!)
  if (first === undefined && call.evidence.first !== undefined && opened.source) {
    Object.assign(slots, delegate(call, opened))
  }
  return chunk
}

async function cancelSource(evidence: Evidence, thrown: unknown, opened?: OpenAdapter, iterator?: Iterator) {
  if (thrown === undefined) returned(evidence)
  try {
    if (opened?.source) await closeAdapter(opened.source)
    else await iterator?.return?.()
  } catch (error) { evidence.error ??= safeErrorRecord(error) }
}

async function finish(call: Call, slot: Slot, slots: Slots) {
  try { await settle(call) }
  finally {
    snapshots.delete(slot.iterator!)
    delete slots.record
    delete slots.packetSource
  }
}

async function* consume(slot: Slot, slots: Slots): AsyncGenerator<StreamChunk> {
  const call = slot.owner!
  slot.owner = undefined
  const { host, evidence } = call
  let iterator: Iterator | undefined, opened: OpenAdapter | undefined
  let done = false, thrown: unknown
  try {
    const source = openRegistrySource({ input: host.input, context: host.context,
      onDispatch() { evidence.sent = true } })
    iterator = source.iterator
    if (!source.adapter) {
      for (;;) {
        const item = await iterator!.next()
        if (item.done) break
        yield record(call, item.value)
      }
      done = true
      return
    }
    opened = await openAdapter(source.adapter)
    if (opened.failure) yield record(call, opened.failure)
    while (opened.source) {
      const item = await takeAdapterItem(opened)
      const chunk = receive(call, opened, slots, item)
      if (!item.done) yield chunk!
    }
    done = true
  } catch (error) {
    thrown = error
    streamError(call, error)
    throw error
  } finally {
    if (!done) await cancelSource(evidence, thrown, opened, iterator)
    await finish(call, slot, slots)
  }
}

function retainSnapshot(iterator: Iterator, { host, evidence }: Call) {
  snapshots.set(iterator, () => callReport(host, evidence, callReceipt(host, evidence, true), true))
}

function iteratorFor(slot: Slot) {
  const slots = {}
  const iterator = consume(slot, slots)
  const close = iterator.return.bind(iterator), fail = iterator.throw.bind(iterator)
  slot.iterator = iterator
  retainSnapshot(iterator, slot.owner!)
  registerModelRead(iterator, slots as ReturnType<typeof delegate>)
  iterator.return = async value => {
    const owner = slot.owner
    slot.owner = undefined
    try { return await close(value) }
    finally {
      if (owner) {
        returned(owner.evidence)
        await finish(owner, slot, slots)
      }
    }
  }
  iterator.throw = async reason => {
    const owner = slot.owner
    slot.owner = undefined
    try { return await fail(reason) }
    finally {
      if (owner) {
        streamError(owner, reason)
        await finish(owner, slot, slots)
      }
    }
  }
  return iterator
}

async function* unavailable(message: string): AsyncGenerator<StreamChunk> { throw new Error(message) }

export function bindModelCall(input: CallInput): ModelCallHandle {
  const host = bindCallHost(input)
  const { runId, modelCallId, plan: { duplicate } } = host
  let resolve!: Call["resolve"]
  const report = new Promise<ModelReport>(done => { resolve = done })
  const { status } = host.plan.initial
  let owner: Call | undefined = { host, evidence: { sent: false, status }, resolve }
  return Object.freeze({ runId, modelCallId, report, [Symbol.asyncIterator]() {
    if (!owner) return unavailable(duplicate)
    const iterator = iteratorFor({ owner })
    owner = undefined
    return iterator
  } })
}

function readFailure(chunk: Finish, retry: CallInput["isRetryable"]) {
  const { failure } = chunk.reason as Extract<typeof chunk.reason, { kind: "aborted" | "error" }>
  return Object.freeze({ type: "ModelError", message: failure.message, code: failure.code,
    ...retry !== undefined && { retryable: retry(failure.code) },
    ...failure.status !== undefined && { status: failure.status } })
}
