import { adapterRead, type ModelRead } from "../../agent/loop/turn/model-read-host.ts"
import { BodyChunks } from "./run-session-receipts.ts"
import { PUBLISHED, SILENT } from "./freeze-packet.ts"
import { bodyPackets, isHttpStream, type BodyRead } from "./http-effects.ts"
import type { StreamChunk } from "../../stream/index.ts"
import { cursorReceipts, cursorDrive, type PullHost } from "./run-cursor-receipts.ts"
import type { Timing } from "./run-model-io.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface WaitReceipt { openedAt: number; lastReadAt?: number; wakeAt?: number }
type Pull = {
  chunks: StreamChunk[]
  ready?: string
  body?: BodyChunks | undefined
  eof: boolean
  error?: { reason: unknown }
  wait?: WaitReceipt | undefined
}
type Read = IteratorResult<StreamChunk> | string

type Window =
  | { size: number; initial?: number | undefined; until?: string | undefined; ahead?: string[]; index?: number
    together?: readonly string[] | undefined }
  | { size: number; readBytes: number; readChunks: number }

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

function captureChunk(chunks: StreamChunk[], value: StreamChunk) {
  if (value && !Object.hasOwn(value, "type")) {
    // An unknown inherited type can leave the original user object in the batch.
    Object.assign(chunks, { foreign: true })
    return effectReceipt<StreamChunk>("inheritedChunk", value)
  }
  return value && { ...value }
}

function granted(window: { ahead?: string[]; index?: number }, chunk: StreamChunk) {
  if (window.index !== undefined && chunk && typeof chunk === "object" && "index" in chunk
    && (!Number.isSafeInteger(chunk.index) || chunk.index < window.index)) return false
  return !window.ahead || window.ahead.includes(chunk?.type)
}

// Only capture positions in the reservation and completion logs. The engine
// already has the counters and associates them with the right attempt.
function usagePosition(timing: Timing | undefined, chunk: StreamChunk) {
  const transport = timing?.transport
  if (!transport || chunk?.type !== "usage") return
  const positions = transport.usageAt ??= []
  positions.push([transport.open.length, transport.attempts.length])
}

// The first handoff can end a pull early. Later batches keep their normal size.
function chunkWriter(timing?: Timing) {
  let crossed = false
  let full: ReturnType<typeof readWindow> | undefined
  return (chunks: StreamChunk[], value: StreamChunk, limit: number, window?: Window) => {
    const chunk = captureChunk(chunks, value)
    usagePosition(timing, chunk)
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
  let grant: BodyRead | undefined
  let arrivals = 0
  function next() {
    const source = slots.packetSource
    if (!source) return iterator.next()
    slots.packetSource = undefined
    packets = bodyPackets(source)
    const pull = packets ? read : adapterRead(iterator, source, slots, () => { arrivals++ })
    direct = reader.handoff && isHttpStream(source) ? afterHandoff(pull, reader.handoff) : pull
    return direct()
  }
  // A delegated adapter can already have the next row buffered, even when it
  // keeps ownership of the HTTP body. Give the reader the same turn on either path.
  function afterHandoff(pull: () => Promise<Read>, handoff: NonNullable<typeof reader.handoff>) {
    return async (): Promise<Read> => {
      await handoff.listen()
      if (handoff.signal.aborted || closed) return { done: true, value: undefined }
      return pull()
    }
  }
  let closed = false
  async function read(): Promise<Read> {
    const pending = packets!
    const packet = await pending.read(grant)
    if (packets !== pending) return { done: true, value: undefined }
    if (packet !== undefined) return packet
    pending.close()
    direct = packets = undefined
    return iterator.next()
  }
  const reader = {
    handoff: undefined as { listen: () => Promise<void>; signal: AbortSignal } | undefined,
    next(value?: BodyRead) { grant = value; return direct ? direct() : next() },
    readingBody: () => packets !== undefined,
    arrivals: () => arrivals,
    close() { closed = true; packets?.close(); packets = undefined },
  }
  return reader
}

function openCursor(iterator: AsyncIterator<StreamChunk>, timing?: Timing) {
  const reader = timing && modelReader(iterator)
  const host: PullHost = {
    now: () => performance.now(),
    delegated: false,
    pending: undefined as Promise<unknown> | undefined,
    buffered: undefined, interrupted: undefined, current: undefined, unread: [], late: undefined,
    next() {
      try {
        const pending = Promise.resolve(reader ? reader.next(host.current?.grant) : iterator.next())
        if (timing && !reader?.readingBody()) host.pending = pending
        void pending.then(read, failed)
      }
      catch (reason) { queueMicrotask(() => failed(reason)) }
    },
  }
  const failed = (reason: unknown) => { host.pending = undefined; drive("error", { reason }) }
  const read = (value: Read) => {
    host.pending = undefined
    // A completed publication belongs only to the pull that requested it.
    // Abort can retire that pull before this reaction runs.
    if (typeof value === "string" && value.startsWith(PUBLISHED)) return host.current?.published(value.slice(1))
    if (host.current?.direct) host.current.take(value)
    else drive("value", decode(value))
  }
  const drive = cursorReceipts(host, cursorDrive(timing !== undefined), timing)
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

type Observer = (chunk: StreamChunk) => void
type Cursor = ReturnType<typeof openCursor> & { append: ReturnType<typeof chunkWriter>; observe: Observer | undefined }

function timeout(task: PullTask) {
  task.cursor.drive("timeout", task)
}

// Progress checks keep the identity of their original pull, even after it settles.
export class PullTask {
  private readonly buffer: BatchBuffer
  private timer: ReturnType<typeof setTimeout> | undefined
  private sampled = 0
  private turns = 0
  private received = 0
  private consumed = 0
  private tick?: () => void
  grant?: BodyRead | undefined
  direct = false
  wait?: WaitReceipt
  resolve!: (value: Pull) => void
  reject!: (error: unknown) => void
  constructor(readonly cursor: Cursor, readonly limit: number, private window: Window | undefined,
    private progress: number | false, private onChunk?: Observer, readonly waitMs?: number) {
    this.buffer = new BatchBuffer(window, limit, !!(cursor.observe || onChunk))
  }
  get chunks() { return this.buffer.materialize() }
  arm() { this.timer = setTimeout(timeout, this.waitMs, this) }
  cancel() { if (this.timer !== undefined) clearTimeout(this.timer) }
  check() {
    if (this.progress && !this.sampled) {
      this.tick = this.checkProgress.bind(this)
      this.sample()
    }
  }
  private sample() {
    this.sampled = this.buffer.length()
    this.received = this.cursor.reader?.arrivals() ?? 0
    this.turns = Number(this.progress)
    queueMicrotask(this.tick!)
  }
  // The adapter can already have received the next item while its Promise
  // still owes the cursor a reaction. Do not split this granted pair in two.
  private grew() {
    if (this.buffer.length() !== this.sampled) return true
    const allowed = this.window && "together" in this.window ? this.window.together : undefined
    if (!allowed || !this.cursor.reader || this.received === this.cursor.reader.arrivals()) return false
    const batch = this.chunks
    return !Object.hasOwn(batch, "foreign") && allowed.includes(batch.at(-1)?.type ?? "")
  }
  private checkProgress() {
    if (this.cursor.host.current !== this) return
    if (--this.turns > 0) queueMicrotask(this.tick!)
    else if (!this.grew()) this.cursor.drive("progress", this)
    else this.sample()
  }
  append(result: IteratorYieldResult<StreamChunk>) {
    return this.cursor.append(this.chunks, result.value, this.limit, this.window)
  }
  deliver(result: IteratorResult<StreamChunk>) {
    const chunk = result.value
    this.cursor.observe?.(chunk)
    this.onChunk?.(chunk)
  }
  private accept(result: IteratorYieldResult<StreamChunk> | string) {
    const stored = this.buffer.store(result)
    if (stored !== undefined) return stored
    const item = decode(result)
    this.deliver(item)
    return this.append(item) === this.limit
  }
  published(packet: string) {
    // A silent pull may use the rest of its original read window and timer.
    if (packet[0] === SILENT && this.grant && this.wait && ++this.consumed < this.limit) {
      this.grant.id = Number(packet.slice(1, packet.indexOf(",")))
      this.wait.openedAt = performance.now()
      return this.cursor.host.next()
    }
    this.full(packet)
  }
  private full(ready?: string) {
    const { host, drive } = this.cursor
    if (!host.delegated) return drive("full", this)
    this.cancel()
    host.current = undefined
    this.resolve(ready === undefined ? this.buffer.reply(this.wait) : { chunks: [], eof: false, ready })
  }
  take(result: Read) {
    const { host, drive } = this.cursor
    if (this.wait) this.wait.lastReadAt = performance.now()
    if (typeof result !== "string" && result.done) return drive("end", this)
    try { if (this.accept(result)) return this.full() }
    catch (reason) { return drive("refused", { reason }) }
    this.grant = undefined
    host.next()
    this.check()
  }
  start() {
    const { host, drive } = this.cursor
    if (!host.delegated) return drive("pull", this)
    host.current = this
    this.direct = true
    if (this.waitMs !== undefined) {
      this.wait = { openedAt: performance.now() }
      if (this.grant) this.grant.wait = this.wait
      this.arm()
    }
    host.next()
  }
}

/** Rust owns demand. The iterator, timer, and pending JS values belong to this cursor. */
export function runModelCursor(iterator: AsyncIterator<StreamChunk>, observe?: Observer,
  timing?: Timing) {
  const cursor = { ...openCursor(iterator, timing), append: chunkWriter(timing), observe }
  const { host, drive, reader } = cursor
  let opening: PullTask | undefined
  function start(resolve: PullTask["resolve"], reject: PullTask["reject"]) {
    const task = opening!
    opening = undefined
    task.resolve = resolve
    task.reject = reject
    task.start()
  }
  function pull(batch: number | Window, progress: number | false, onChunk?: Observer, waitMs?: number,
    grant?: BodyRead): Promise<Pull> {
    const limit = typeof batch === "number" ? batch : pullSize(batch)
    const window = typeof batch === "number" ? undefined : batch
    const task = new PullTask(cursor, limit, window, progress, onChunk, waitMs)
    if (grant && host.delegated && waitMs !== undefined) task.grant = grant
    opening = task
    return new Promise<Pull>(start)
  }
  return { pull, host, reader, close(reason: unknown) { reader?.close(); drive("close", { reason }) } }
}
