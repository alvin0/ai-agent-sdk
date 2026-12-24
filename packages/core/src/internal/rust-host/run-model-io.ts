import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelCallHandle } from "../../observation/report.ts"
import type { StreamChunk } from "../../stream/index.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { runModelCursor } from "./run-model-cursor.ts"

type TransportReceipt = { attempts: AttemptUsageReport[]; open: (object | null)[]; dispatched: boolean;
  declared: boolean; retry?: import("../../runtime/model-stream.ts").RuntimeAdapterRegistration["retryPolicy"] }
type ReadReceipt = { callStartedAt: number; openedAt: number; lastReadAt?: number; wakeAt?: number }
export type ModelCompletion = { kind: "model"; id: number; chunks: StreamChunk[]; eof: boolean; wait?: ReadReceipt }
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

export async function disposeModel(active: OpenStream | undefined, signal: AbortSignal) {
  if (!active) return
  active.cursor.close(signal.reason)
  try {
    const cleanup = active.iterator.return?.()
    // A blocked iterator may queue return behind next.
    if (signal.aborted) void Promise.resolve(cleanup).catch(() => {})
    else await cleanup
  } finally {
    active.dispose()
  }
}
