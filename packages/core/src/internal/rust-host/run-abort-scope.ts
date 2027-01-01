export interface RunAbortScope {
  signal: AbortSignal
  dispose(): void
}

const noop = () => {}

/** A deadline alone must not keep a script alive. Browser handles are numbers. */
export function deadlineTimer(expire: () => void, ms: number) {
  const handle = setTimeout(expire, ms)
  unrefDeadline(handle)
  return handle
}

export function unrefDeadline(handle: ReturnType<typeof setTimeout> | undefined) {
  ;(handle as { unref?(): void } | undefined)?.unref?.()
}

/** Retain the source reason and release listeners when the local effect ends. */
export function runAbortScope(local: AbortController, parent?: AbortSignal): RunAbortScope {
  if (parent === undefined) return { signal: local.signal, dispose: noop }
  if (typeof AbortSignal.any === "function") return { signal: AbortSignal.any([local.signal, parent]), dispose: noop }
  const dispose = () => parent.removeEventListener("abort", cancel)
  const cancel = () => {
    dispose()
    local.abort(parent.reason)
  }
  if (parent.aborted) cancel()
  else parent.addEventListener("abort", cancel, { once: true })
  return { signal: local.signal, dispose }
}

/** One timer and one optional abort listener, released together with the signal. */
export function timedScope(parent: AbortSignal, ms?: number, reason?: unknown): {
  signal: AbortSignal
  timeout: AbortSignal
  cancellation<T = never>(value?: () => T, source?: AbortSignal): Promise<T>
  close(): void
} {
  const local = new AbortController()
  const { signal, dispose } = runAbortScope(local, parent)
  const timer = ms === undefined ? undefined : setTimeout(() => local.abort(reason), ms)
  let release: (() => void) | undefined
  function cancellation<T = never>(value?: () => T, source = signal) {
    return new Promise<T>((resolve, reject) => {
      const abort = () => value ? resolve(value()) : reject(signal.reason)
      source.addEventListener("abort", abort, { once: true })
      release = () => source.removeEventListener("abort", abort)
      if (source.aborted) abort()
    })
  }
  function close() {
    clearTimeout(timer)
    release?.()
    dispose()
  }
  return { signal, timeout: local.signal, cancellation, close }
}
