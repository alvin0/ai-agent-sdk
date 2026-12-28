import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelCallHandle } from "../../observation/report.ts"
import type { StreamChunk } from "../../stream/index.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { runModelCursor } from "./run-model-cursor.ts"
import type { BodyChunks } from "./run-session-receipts.ts"

type TransportReceipt = { attempts: AttemptUsageReport[]; open: (object | null)[]; dispatched: boolean;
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
  drive: import("./run-model-cursor.ts").Drive, publication: Publication) {
  const iterator = source[Symbol.asyncIterator]()
  return { iterator, cursor: runModelCursor(iterator, undefined, drive, publication.timing), controller, dispose,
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
  next?: string
}

export interface ReadPort {
  body?: import("./http-effects.ts").ConsumeBody
  stream?: OpenStream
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

function bodyGrant(port: ReadPort, active: OpenStream | undefined, id: number) {
  if (active && port.body) return { consume: port.body, id, start: active.publication.timing.started.monotonicMs }
  return undefined
}

// Rust grants each read. Only the iterator promise and its ordinary data receipt
// need to cross an await here. Return ownership on close, failure or cancellation.
export function bindRead(port: ReadPort) {
  port.pull = async (id, waitMs) => {
    const active = port.stream
    const window = port.pullWindow ?? port.pullBatch!
    const grant = bodyGrant(port, active, id)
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
