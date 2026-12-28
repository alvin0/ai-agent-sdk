import { adapterRead, type ModelRead } from "../../agent/loop/turn/model-read-host.ts"
import type { Publication } from "./run-commands.ts"
import { bodyPackets } from "./http-effects.ts"
import type { StreamChunk } from "../../stream/index.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface WaitReceipt { openedAt: number; lastReadAt?: number; wakeAt?: number }
type Pull = {
  chunks: StreamChunk[]
  body?: BodyChunks | undefined
  eof: boolean
  error?: { reason: unknown }
  wait?: WaitReceipt | undefined
}
type Read = IteratorResult<StreamChunk> | string
type Task = { direct: boolean; take(result: Read): void }
export type Drive = (host: object, event: string | undefined, value: unknown, current?: object, timing?: object) => void

type Window = { size: number; initial?: number | undefined; until?: string | undefined; ahead?: string[] }
  | { size: number; readBytes: number; readChunks: number }

// Preserve the engine's raw slices through the JS promise. Only interrupted or
// mixed pulls and generic ports need to reconstruct individual values.
export class BodyChunks {
  readonly data: string[] = []
  toJSON(): StreamChunk[] { return JSON.parse(`[${this.data.join()}]`) as StreamChunk[] }
}

type Envelope = [unknown[], string, number, unknown, object, boolean]
type ModelRow = { kind?: string; chunks?: unknown; wait?: unknown; eof?: boolean }

function singleRead(row: ModelRow, [more, , , work, meta, waiting]: Envelope) {
  if (!waiting || more.length || work !== undefined) return false
  if (Object.values(meta).some(value => value !== undefined)) return false
  if (row.kind !== "model" || row.eof !== false) return false
  return row.chunks instanceof BodyChunks ? row.chunks.data.length === 1
    : Array.isArray(row.chunks) && row.chunks.length === 1
}

export function encodeTurn(encode: (value: unknown) => string, first: ModelRow, rest: Envelope) {
  if (singleRead(first, rest)) {
    const [, at, now] = rest
    const { chunks, wait } = first
    if (!(chunks instanceof BodyChunks)) return "^" + encode([chunks, wait, at, now])
    return `^[[${chunks.data.join()}],${encode([wait, at, now]).slice(1)}`
  }
  if (!("chunks" in first) || !(first.chunks instanceof BodyChunks)) return encode([first, ...rest])
  const header = JSON.stringify({ ...first, chunks: undefined })
  const tail = encode(rest)
  return `[${header.slice(0, -1)},"chunks":[${first.chunks.data.join()}]},${tail.slice(1)}`
}

export function decodeTurn(decodeFull: (packet: string) => Publication, packet: string): Publication {
  if (packet.startsWith("^")) {
    const [effect, modelWaitMs, dispatch, events] = JSON.parse(packet.slice(1)) as [
      Publication["step"]["effects"][number], number, string,
      NonNullable<Publication["events"]>]
    const result = { step: { effects: [effect] }, modelWaitMs, eventsReady: true, dispatch, events }
    return result
  }
  return decodeFull(packet)
}

function decode<T extends IteratorResult<StreamChunk>>(value: T | string) {
  if (typeof value !== "string") return value
  return { done: false as const, value: JSON.parse(value.slice(value.indexOf("\n") + 1)) as StreamChunk }
}

function pullSize(batch: Window) {
  return "initial" in batch ? batch.initial ?? batch.size : batch.size
}

function readWindow() {
  const encoder = new TextEncoder()
  let bytes = 0, count = 0
  return (chunk: StreamChunk, budget: { readBytes: number; readChunks: number }) => {
    bytes += encoder.encode(JSON.stringify(chunk)).byteLength
    count++
    return bytes >= budget.readBytes || count >= budget.readChunks
  }
}

function captureChunk(value: StreamChunk) {
  return value && !Object.hasOwn(value, "type")
    ? effectReceipt<StreamChunk>("inheritedChunk", value) : value && { ...value }
}

function granted(window: { ahead?: string[] }, chunk: StreamChunk) {
  return !window.ahead || window.ahead.includes(chunk?.type)
}

// The first handoff can end a pull early. Later batches keep their normal size.
function chunkWriter() {
  let crossed = false
  let full: ReturnType<typeof readWindow> | undefined
  return (chunks: StreamChunk[], value: StreamChunk, limit: number, window?: Window) => {
    const chunk = captureChunk(value)
    chunks.push(chunk)
    if (!window) return chunks.length
    if ("readBytes" in window) {
      full ??= readWindow()
      return full(chunk, window) ? limit : chunks.length
    }
    if (window.until && chunk?.type === window.until) crossed = true
    if (crossed || !granted(window, chunk)) return limit
    return chunks.length
  }
}

const readers = new WeakMap<object, { next: unknown; slots: ModelRead }>()

export function registerModelRead(iterator: AsyncIterator<StreamChunk>, slots: ModelRead) {
  readers.set(iterator, { next: iterator.next, slots })
}

function modelReader(iterator: AsyncIterator<StreamChunk>) {
  const binding = readers.get(iterator)
  if (!binding || binding.next !== iterator.next) return
  const { slots } = binding
  readers.delete(iterator)
  let packets: ReturnType<typeof bodyPackets>
  let direct: (() => Promise<Read>) | undefined
  function next() {
    const source = slots.packetSource
    if (!source) return iterator.next()
    slots.packetSource = undefined
    packets = bodyPackets(source)
    direct = packets ? read : adapterRead(iterator, source, slots)
    return direct()
  }
  async function read(): Promise<Read> {
    const pending = packets!
    const packet = await pending.read()
    if (packets !== pending) return { done: true, value: undefined }
    if (packet !== undefined) return packet
    pending.close()
    direct = packets = undefined
    return iterator.next()
  }
  return {
    next: () => direct ? direct() : next(),
    readingBody: () => packets !== undefined,
    close() { packets?.close(); packets = undefined },
  }
}

function openCursor(iterator: AsyncIterator<StreamChunk>, send: Drive, timing?: object) {
  const reader = timing && modelReader(iterator)
  const host = {
    now: () => performance.now(),
    delegated: false,
    pending: undefined as Promise<unknown> | undefined,
    buffered: undefined, interrupted: undefined, current: undefined as Task | undefined, unread: [], late: undefined,
    next() {
      try {
        const pending = Promise.resolve(reader ? reader.next() : iterator.next())
        if (reader && !reader.readingBody()) host.pending = pending
        void pending.then(read, failed)
      }
      catch (reason) { queueMicrotask(() => failed(reason)) }
    },
  }
  const failed = (reason: unknown) => { host.pending = undefined; drive("error", { reason }) }
  const read = (value: Read) => {
    host.pending = undefined
    if (host.current?.direct) host.current.take(value)
    else drive(undefined, decode(value))
  }
  function drive(event: string | undefined, value: unknown) { send(host, event, value, host.current, timing) }
  return { host, drive, reader }
}

class BatchBuffer {
  private chunks: StreamChunk[] = []
  private body: BodyChunks | undefined
  private readonly window: Exclude<Window, { readBytes: number }> | undefined
  private readonly canStore: boolean
  constructor(window: Window | undefined, private readonly limit: number, observed: boolean) {
    this.window = window && "readBytes" in window ? undefined : window
    this.canStore = !observed && this.window === window
  }
  materialize() {
    if (this.body) {
      this.chunks = this.body.toJSON()
      this.body = undefined
    }
    return this.chunks
  }
  length() { return this.body?.data.length ?? this.chunks.length }
  store(packet: Read) {
    if (typeof packet !== "string" || this.chunks.length || !this.canStore) return
    const split = packet.indexOf("\n")
    const kind = packet.slice(0, split)
    this.body ??= new BodyChunks()
    this.body.data.push(packet.slice(split + 1))
    const { until, ahead } = this.window ?? {}
    if (kind === until || ahead && !ahead.includes(kind)) return true
    return this.length() === this.limit
  }
  reply(wait?: WaitReceipt): Pull {
    if (!this.body) return { chunks: this.chunks, eof: false, wait }
    const buffer = this
    return { get chunks() { return buffer.materialize() }, body: this.body, eof: false, wait }
  }
}

function acceptItem(buffer: BatchBuffer, result: IteratorYieldResult<StreamChunk> | string,
  task: { limit: number; deliver(item: IteratorResult<StreamChunk>): void
    append(item: IteratorYieldResult<StreamChunk>): number }) {
  const stored = buffer.store(result)
  if (stored !== undefined) return stored
  const item = decode(result)
  task.deliver(item)
  return task.append(item) === task.limit
}

/** Iterator promises, timer handles and buffered JS values stay in this realm.
 * Rust starts each pull and decides how it ends. In a direct pull the chunks up
 * to its limit are read here, without a call per delta. */
export function runModelCursor(iterator: AsyncIterator<StreamChunk>, observe?: (chunk: StreamChunk) => void,
  send = effectReceipt<Drive>("cursor"), timing?: object) {
  const { host, drive, reader } = openCursor(iterator, send, timing)
  const append = chunkWriter()
  function pull(batch: number | Window, progressTurns: number | false,
    onChunk?: (chunk: StreamChunk) => void, waitMs?: number): Promise<Pull> {
    const limit = typeof batch === "number" ? batch : pullSize(batch)
    const window = typeof batch === "number" ? undefined : batch
    return new Promise((resolve, reject) => {
      const buffer = new BatchBuffer(window, limit, !!(observe || onChunk))
      let timer: ReturnType<typeof setTimeout> | undefined
      let sampled = 0, turns = 0
      function sample() { sampled = buffer.length(); turns = Number(progressTurns); queueMicrotask(tick) }
      function tick() {
        if (host.current !== task) return
        if (--turns > 0) queueMicrotask(tick)
        else if (buffer.length() === sampled) drive("progress", task)
        else sample()
      }
      const task = {
        limit, get chunks() { return buffer.materialize() }, waitMs, reject, resolve,
        direct: false, wait: undefined as WaitReceipt | undefined,
        arm() { timer = setTimeout(() => drive("timeout", task), waitMs) },
        cancel() { if (timer !== undefined) clearTimeout(timer) },
        /** Watch for an iterator that stays silent for the requested turns. */
        check() { if (progressTurns && !sampled) sample() },
        append: (result: IteratorYieldResult<StreamChunk>) => append(buffer.materialize(), result.value, limit, window),
        deliver(result: IteratorResult<StreamChunk>) {
          const chunk = result.value
          observe?.(chunk)
          onChunk?.(chunk)
        },
        full() {
          if (!host.delegated) return drive("full", task)
          task.cancel()
          host.current = undefined
          resolve(buffer.reply(task.wait))
        },
        take(result: Read) {
          if (task.wait) task.wait.lastReadAt = performance.now()
          if (typeof result !== "string" && result.done) return drive("end", task)
          try { if (acceptItem(buffer, result, task)) return task.full() }
          catch (reason) { return drive("refused", { reason }) }
          host.next()
          task.check()
        },
      }
      if (!host.delegated) return drive("pull", task)
      host.current = task
      task.direct = true
      if (waitMs !== undefined) {
        task.wait = { openedAt: performance.now() }
        task.arm()
      }
      host.next()
    })
  }
  return { pull, host, close(reason: unknown) { reader?.close(); drive("close", { reason }) } }
}
