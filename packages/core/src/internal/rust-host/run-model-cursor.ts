import type { StreamChunk } from "../../stream/index.ts"

export interface WaitReceipt { openedAt: number; lastReadAt?: number; wakeAt?: number }
type Pull = { chunks: StreamChunk[]; eof: boolean; error?: { reason: unknown }; wait?: WaitReceipt }
type Result = { value: IteratorResult<StreamChunk> } | { reason: unknown }
type Reader = (result: Result) => void

/** Read model I/O and leave at most one fenced read outstanding between batches. */
export function runModelCursor(
  iterator: AsyncIterator<StreamChunk>, observe?: (chunk: StreamChunk) => void,
) {
  // The empty slot means no outstanding read. A pending read has
  // either a receiver or a single result held for the following pull.
  let read: { accept?: Reader; result?: Result } | undefined
  let interrupted: { reason: unknown } | undefined
  let closePull: ((error: { reason: unknown }) => void) | undefined

  function wake(result: Result) {
    if (!read) return
    const { accept } = read
    if (!accept) { read.result = result; return }
    read = undefined
    accept(result)
  }

  function next(accept: Reader) {
    if (read) {
      read.accept = accept
      if (read.result) wake(read.result)
      return
    }
    read = { accept }
    try {
      void Promise.resolve(iterator.next()).then(value => wake({ value }), reason => wake({ reason }))
    } catch (reason) {
      queueMicrotask(() => wake({ reason }))
    }
  }

  function pull(
    limit: number, progressTurns: number | false, onChunk?: (chunk: StreamChunk) => void, waitMs?: number,
  ): Promise<Pull> {
    if (interrupted !== undefined) return Promise.resolve({ chunks: [], eof: true, error: interrupted })
    return new Promise((resolve, reject) => {
      const chunks: StreamChunk[] = []
      let complete = false
      const wait = waitMs === undefined ? undefined : { openedAt: performance.now() } as WaitReceipt
      let timer: ReturnType<typeof setTimeout> | undefined
      function release() {
        complete = true
        if (timer !== undefined) clearTimeout(timer)
        closePull = undefined
        if (read) delete read.accept
      }
      function finish(eof: boolean, error?: Pull["error"]) {
        release()
        resolve({ chunks, eof, ...(error === undefined ? {} : { error }), ...(wait === undefined || eof ? {} : { wait }) })
      }
      let count = 0, remaining = 0
      function checkProgress() {
        count = chunks.length
        remaining = Number(progressTurns)
        queueMicrotask(confirmProgress)
      }
      function confirmProgress() {
        if (complete) return
        if (--remaining > 0) queueMicrotask(confirmProgress)
        else if (chunks.length === count) finish(false)
        else checkProgress()
      }
      function accept(result: Result) {
        if (wait !== undefined) wait.lastReadAt = performance.now()
        if ("reason" in result) finish(true, { reason: result.reason })
        else if (result.value.done) finish(true)
        else {
          try {
            const chunk = result.value.value
            observe?.(chunk)
            onChunk?.(chunk)
          } catch (error) {
            release()
            return reject(error)
          }
          chunks.push(result.value.value)
          if (chunks.length === limit) return finish(false)
          next(accept)
          if (progressTurns && count === 0) checkProgress()
        }
      }
      closePull = error => { finish(true, error) }
      if (waitMs !== undefined && wait !== undefined) {
        timer = setTimeout(() => {
          if (complete) return
          wait.wakeAt = performance.now()
          finish(false)
        }, waitMs)
      }
      next(accept)
    })
  }

  function close(reason: unknown): void {
    if (interrupted !== undefined) return
    interrupted = { reason }
    read = undefined
    closePull?.(interrupted)
  }

  return { pull, close }
}
