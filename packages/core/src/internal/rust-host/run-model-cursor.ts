import type { StreamChunk } from "../../stream/index.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface WaitReceipt { openedAt: number; lastReadAt?: number; wakeAt?: number }
type Pull = { chunks: StreamChunk[]; eof: boolean; error?: { reason: unknown }; wait?: WaitReceipt | undefined }
type Task = { direct: boolean; take(result: IteratorResult<StreamChunk>): void }
export type Drive = (host: object, event: string | undefined, value: unknown, current?: object, timing?: object) => void

type Window = { size: number; initial?: number | undefined; until?: string | undefined; ahead?: string[] }
  | { size: number; readBytes: number; readChunks: number }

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

function openCursor(iterator: AsyncIterator<StreamChunk>, send: Drive, timing?: object) {
  const host = {
    now: () => performance.now(),
    delegated: false,
    buffered: undefined, interrupted: undefined, current: undefined as Task | undefined, unread: [], late: undefined,
    next() {
      const failed = (reason: unknown) => drive("error", { reason })
      const read = (value: IteratorResult<StreamChunk>) => host.current?.direct ? host.current.take(value)
        : drive(undefined, value)
      try { void Promise.resolve(iterator.next()).then(read, failed) }
      catch (reason) { queueMicrotask(() => failed(reason)) }
    },
  }
  function drive(event: string | undefined, value: unknown) { send(host, event, value, host.current, timing) }
  return { host, drive }
}

/** Iterator promises, timer handles and buffered JS values stay in this realm.
 * Rust starts each pull and decides how it ends. In a direct pull the chunks up
 * to its limit are read here, without a call per delta. */
export function runModelCursor(iterator: AsyncIterator<StreamChunk>, observe?: (chunk: StreamChunk) => void,
  send = effectReceipt<Drive>("cursor"), timing?: object) {
  const { host, drive } = openCursor(iterator, send, timing)
  const append = chunkWriter()
  function pull(batch: number | Window, progressTurns: number | false,
    onChunk?: (chunk: StreamChunk) => void, waitMs?: number): Promise<Pull> {
    const limit = typeof batch === "number" ? batch : pullSize(batch)
    const window = typeof batch === "number" ? undefined : batch
    return new Promise((resolve, reject) => {
      const chunks: StreamChunk[] = []
      let timer: ReturnType<typeof setTimeout> | undefined
      let sampled = 0, turns = 0
      function sample() { sampled = chunks.length; turns = Number(progressTurns); queueMicrotask(tick) }
      function tick() {
        if (host.current !== task) return
        if (--turns > 0) queueMicrotask(tick)
        else if (chunks.length === sampled) drive("progress", task)
        else sample()
      }
      const task = {
        limit, chunks, waitMs, reject, resolve, direct: false, wait: undefined as WaitReceipt | undefined,
        arm() { timer = setTimeout(() => drive("timeout", task), waitMs) },
        cancel() { if (timer !== undefined) clearTimeout(timer) },
        /** Watch for an iterator that stays silent for the requested turns. */
        check() { if (progressTurns && !sampled) sample() },
        append: (result: IteratorYieldResult<StreamChunk>) => append(chunks, result.value, limit, window),
        deliver(result: IteratorResult<StreamChunk>) {
          const chunk = result.value
          observe?.(chunk)
          onChunk?.(chunk)
        },
        full() {
          if (!host.delegated) return drive("full", task)
          task.cancel()
          host.current = undefined
          resolve({ chunks, eof: false, wait: task.wait })
        },
        take(result: IteratorResult<StreamChunk>) {
          if (task.wait) task.wait.lastReadAt = performance.now()
          if (result.done) return drive("end", task)
          try {
            task.deliver(result)
            if (task.append(result) === limit) return task.full()
          } catch (reason) { return drive("refused", { reason }) }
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
  return { pull, host, close(reason: unknown) { drive("close", { reason }) } }
}
