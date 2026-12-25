import type { StreamChunk } from "../../stream/index.ts"
import { effectReceipt } from "./run-effect-binding.ts"

export interface WaitReceipt { openedAt: number; lastReadAt?: number; wakeAt?: number }
type Pull = { chunks: StreamChunk[]; eof: boolean; error?: { reason: unknown }; wait?: WaitReceipt }
type Task = { direct: boolean; take(result: IteratorResult<StreamChunk>): void }
export type Drive = (host: object, event: string | undefined, value: unknown, current?: object, timing?: object) => void

/** Iterator promises, timer handles and buffered JS values stay in this realm.
 * Rust starts each pull and decides how it ends. In a direct pull the chunks up
 * to its limit are read here, without a call per delta. */
export function runModelCursor(iterator: AsyncIterator<StreamChunk>, observe?: (chunk: StreamChunk) => void,
  send = effectReceipt<Drive>("cursor"), timing?: object) {
  const host = {
    now: () => performance.now(),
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
  function pull(limit: number, progressTurns: number | false, onChunk?: (chunk: StreamChunk) => void,
    waitMs?: number): Promise<Pull> {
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
        append(result: IteratorResult<StreamChunk>) { chunks.push(result.value); return chunks.length },
        deliver(result: IteratorResult<StreamChunk>) {
          const chunk = result.value
          observe?.(chunk)
          onChunk?.(chunk)
        },
        take(result: IteratorResult<StreamChunk>) {
          if (task.wait) task.wait.lastReadAt = performance.now()
          if (result.done) return drive("end", task)
          try { task.deliver(result) } catch (reason) { return drive("refused", { reason }) }
          if (task.append(result) === limit) return drive("full", task)
          host.next()
          task.check()
        },
      }
      drive("pull", task)
    })
  }
  return { pull, host, close(reason: unknown) { drive("close", { reason }) } }
}
