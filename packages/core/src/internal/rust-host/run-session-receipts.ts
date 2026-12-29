import type { Publication, RunEffects, SessionAbort, SessionResume, SessionReceipt,
  SessionRunPort } from "./run-commands.ts"
import type { EngineSession, RunEventsHandle } from "./run-ports.ts"
import type { StreamChunk } from "../../stream/index.ts"
import { awaitingBatch } from "./run-engine-stream.ts"
import { turnDecoder } from "./freeze-packet.ts"
import type { Completion } from "./run-protocol.ts"
import { observationReceipts, type ObservationReply } from "./run-observation-effects.ts"
import type { UsageReceipt } from "./run-usage-estimator.ts"

type Work<T> = T | Promise<T>

export function deliverObservation(
  actions: NonNullable<Publication["observations"]>, effects: RunEffects,
): Work<SessionReceipt> {
  if (effects.observer === undefined) throw new Error("Missing observation capability")
  const pending = effects.observer.dispatch(actions)
  const receipt = (replies: ObservationReply[]): SessionReceipt => ({
    kind: "resume",
    input: {
      replies: [], stamp: effects.stamp(),
      observation: observationReceipts(replies),
    },
  })
  return pending instanceof Promise ? pending.then(receipt) : receipt(pending)
}

export function deliverEstimate(
  estimate: NonNullable<Publication["estimateUsage"]>, effects: RunEffects,
): Work<SessionReceipt> {
  const pending = effects.estimateUsage(estimate)
  const receipt = (estimatedUsage: UsageReceipt): SessionReceipt => ({
    kind: "resume", input: { replies: [], stamp: effects.stamp(), estimatedUsage },
  })
  return pending instanceof Promise ? pending.then(receipt) : receipt(pending)
}

export function sessionWriter(session: SessionRunPort) {
  function submit(receipt: SessionReceipt): Work<Publication> {
    return receipt.kind === "abort" ? session.abort(receipt.input) : session.resume(receipt.input)
  }
  return (command: Work<SessionReceipt>): Work<Publication> =>
    command instanceof Promise ? command.then(submit) : submit(command)
}

function completionStamp(effects: RunEffects, first?: Completion) {
  return first?.kind === "model" && !first.eof ? effects.readStamp() : effects.stamp()
}

// Only the discriminants cross back into Rust. Payloads, callbacks and
// potentially large model chunks remain in their original JS objects.
export function completeBatch(
  this: RunEffects, packet: Publication, replies: Completion[] | null | undefined,
  classify?: RunEffects["publicationScope"],
): Work<SessionReceipt> {
  const effects = this
  const stamp = classify ? effects.stamp() : completionStamp(effects, replies?.[0])
  if (!replies) {
    const pending = effects.interruptedModel(stamp)
    const abort = (metadata: Omit<SessionAbort, "stamp">): SessionReceipt => ({
      kind: "abort", input: {
        stamp, ...metadata, reaction: effects.reaction,
        providerSequence: effects.takeObservationReceipt(),
        ...(effects.markModelDispatchAbort(packet.step.effects) ? { beforeModelDispatch: true as const } : {}),
        ...(replies === null ? { performed: true as const } : {}),
        ...(effects.marks.threw ? { threw: true as const } : {}),
      },
    })
    return pending instanceof Promise ? pending.then(abort) : abort(pending)
  }
  let tags = ""
  for (const reply of replies) {
    tags += reply.kind
    if ("eof" in reply) tags += ":" + reply.eof
    tags += ","
  }
  const scope = classify ? classify(tags) : effects.publicationScope(tags)
  const input: SessionResume = { replies, stamp, background: effects.takeBackground() }
  if (scope !== "retain") input.providerSequence = effects.takeObservationReceipt()
  if (scope === "model") {
    input.modelReport = effects.modelReport
    input.modelTiming = effects.modelTiming
    input.accountingStop = effects.accountingStop
  }
  return { kind: "resume", input }
}

// Preserve the engine's raw slices through the JS promise. Only interrupted or
// mixed pulls and generic ports need to reconstruct individual values.
export class BodyChunks {
  readonly data: string[] = []
  toJSON(): StreamChunk[] { return JSON.parse(`[${this.data.join()}]`) as StreamChunk[] }
}

type Envelope = [unknown[], string, number, unknown, object, boolean]
type ModelRow = { kind?: string; chunks?: unknown; wait?: unknown; eof?: boolean }

// A nonterminal model receipt with no wall-clock effects can defer ISO formatting.
export class ReadStamp {
  get at() { return new Date().toISOString() }
  get monotonicMs() { return performance.now() }
}

function plainReceipt(input: SessionResume) {
  return input.background === undefined && Object.keys(input).length === 3 && input.replies.length === 1
}

// Use the typed carrier only for lossless UTF-8 and a JS number that fits
// its u32 parameter. Custom fields and serialization use the full codec.
function textPacket(chunk: StreamChunk) {
  if (chunk?.type !== "text-delta" || Object.keys(chunk).length !== 3 || "toJSON" in chunk) return
  const { text, index } = chunk
  if (typeof index !== "number" || (index >>> 0) !== index) return
  if (typeof text !== "string" || /[\ud800-\udfff\ue000]/u.test(text)) return
  return chunk
}

function captured(chunks: StreamChunk[] | BodyChunks): chunks is StreamChunk[] {
  return Array.isArray(chunks) && chunks.length === 1 && !Object.hasOwn(chunks, "foreign")
}

function singleRead(input: SessionResume) {
  const { replies } = input
  if (!plainReceipt(input)) return
  const row = replies[0]!
  if (row.kind !== "model" || row.eof || row.wait?.lastReadAt === undefined) return
  const { chunks, wait } = row
  if (!captured(chunks)) return
  const chunk = textPacket(chunks[0]!)
  if (!chunk) return
  return { chunk, wait, id: row.id }
}

// Direct turns publish through the iterator. Acknowledgement includes the
// clock even when there is no background work or catalog change to report.
export function inlineReceipt(input: SessionResume) {
  const { replies, stamp } = input
  if (stamp.work || replies.length !== 1) return
  const first = replies[0]!
  if (first.kind === "listened" && Object.keys(input).every(key =>
    key === "stamp" || key === "replies" || Reflect.get(input, key) === undefined)) {
    return { id: first.id, data: JSON.stringify({ listen: [stamp.at, stamp.monotonicMs] }) }
  }
  const read = singleRead(input)
  if (!read || read.wait.wakeAt !== undefined) return
  const { id, chunk, wait } = read
  return { id, data: JSON.stringify({ delta: [chunk.index, chunk.text, wait.callStartedAt, wait.openedAt,
    wait.lastReadAt, stamp.at, stamp.monotonicMs] }) }
}

export function sessionReads(engine: EngineSession, events: RunEventsHandle | undefined,
  decodeFull: (value: string) => Publication, full: SessionRunPort["resume"],
): Pick<SessionRunPort, "resume" | "body"> {
  const decode = turnDecoder(decodeFull)
  const waiting = () => events !== undefined && awaitingBatch(events)
  return {
    body(feed, bytes, read, opened) {
      return engine.resumeBody(feed, [read.id, read.start, opened, performance.now(), Number(waiting())], bytes)
    },
    resume(input) {
      const reply = input.replies[0]
      if (reply?.kind === "model" && reply.ready !== undefined) return decode(reply.ready)
      const lone = input.stamp instanceof ReadStamp ? singleRead(input) : undefined
      if (!lone || !waiting()) return full(input)
      const { callStartedAt, openedAt, lastReadAt } = lone.wait
      const times = [lone.id, callStartedAt, openedAt, lastReadAt!]
      return decode(engine.resumeText(lone.chunk.index, lone.chunk.text, times))
    },
  }
}

export function encodeTurn(encode: (value: unknown) => string, first: ModelRow, rest: Envelope) {
  if (!("chunks" in first) || !(first.chunks instanceof BodyChunks)) return encode([first, ...rest])
  const header = JSON.stringify({ ...first, chunks: undefined })
  const tail = encode(rest)
  return `[${header.slice(0, -1)},"chunks":[${first.chunks.data.join()}]},${tail.slice(1)}`
}
