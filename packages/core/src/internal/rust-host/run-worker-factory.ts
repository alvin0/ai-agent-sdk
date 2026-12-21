type FactoryValue<T> = { kind: "value"; value: T } | { kind: "pending"; promise: Promise<T> }

export function launchFactory<T>(invoke: () => T | Promise<T>, signal: AbortSignal): FactoryValue<T> {
  signal.throwIfAborted()
  const result = invoke()
  const then: unknown = result != null && (typeof result === "object" || typeof result === "function")
    ? Reflect.get(result, "then") : undefined
  if (typeof then !== "function") {
    signal.throwIfAborted()
    return { kind: "value", value: result as T }
  }
  const promise = new Promise<T>((resolve, reject) => {
    const abort = () => reject(signal.reason)
    const accept = (value: T) => { signal.removeEventListener("abort", abort); resolve(value) }
    const fail = (error: unknown) => { signal.removeEventListener("abort", abort); reject(error) }
    signal.addEventListener("abort", abort, { once: true })
    if (signal.aborted) { signal.removeEventListener("abort", abort); abort() }
    queueMicrotask(() => {
      try { Reflect.apply(then, result, [accept, fail]) } catch (error) { fail(error) }
    })
  })
  return { kind: "pending", promise }
}
