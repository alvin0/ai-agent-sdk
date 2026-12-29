import type { CancellationScope, RuntimeResources } from "../../platform/resources.ts"
import { compositionPolicy } from "./composition.ts"

type Reason = "failed" | "timed-out" | "aborted"
type Failure = { reason: Reason; sanitize: boolean }
type Options = { caller?: AbortSignal | undefined; sanitizeFailure?: (error: unknown) => Error | undefined }

export class BoundaryFailure extends Error {
  constructor(readonly reason: Reason, safeCause?: Error) {
    super("Capability operation did not complete", safeCause === undefined ? undefined : { cause: safeCause })
    this.name = "BoundaryFailure"
  }
}

function receipt<T>(...packet: unknown[]) {
  return compositionPolicy<T>("boundedDeadline", packet, undefined,
    fault => new BoundaryFailure(fault.message as Reason))
}

function open(resources: RuntimeResources, deadline: string, caller?: AbortSignal) {
  const clock = () => String(resources.platform.monotonicNow())
  const timeout = receipt<number>("open", deadline, clock(), caller?.aborted === true)
  const scope = resources.cancellation(caller === undefined ? [] : [caller], timeout)
  function failure() {
    const aborted = caller?.aborted === true
    const start = receipt<Failure | "scope">("rejection", deadline, aborted)
    if (start !== "scope") return start
    const stopped = scope.signal.aborted
    const next = receipt<Failure | "clock">("rejection", deadline, aborted, stopped)
    return next === "clock" ? receipt<Failure>("rejection", deadline, aborted, stopped, clock()) : next
  }
  function check() {
    if (receipt<{ cancel: boolean }>("sample", deadline, clock()).cancel) scope.cancel()
    if (scope.signal.aborted) throw new BoundaryFailure(failure().reason)
  }
  return { scope, check, failure }
}

function compete<T>(
  active: { scope: CancellationScope; check(): void; failure(): Failure },
  work: (signal: AbortSignal) => T | Promise<T>, options?: Options,
) {
  return Promise.resolve().then(() => {
    active.check()
    return work(active.scope.signal)
  }).then(value => {
    active.check()
    return value
  }, (error: unknown) => {
    const { reason, sanitize } = active.failure()
    throw new BoundaryFailure(reason, sanitize ? options?.sanitizeFailure?.(error) : undefined)
  })
}

/** Work and its abort observer share one absolute deadline, including queued promise jobs. */
export async function atDeadline<T>(
  resources: RuntimeResources, deadlineAt: number, work: (signal: AbortSignal) => T | Promise<T>, options?: Options,
): Promise<T> {
  const caller = options?.caller
  const active = open(resources, String(deadlineAt), caller)
  let release = (): void => undefined
  try {
    const interrupted = new Promise<never>((_, reject) => {
      release = resources.onAbort(active.scope.signal, () => reject(new BoundaryFailure(active.failure().reason)))
    })
    const task = compete(active, work, options)
    return await Promise.race([task, interrupted])
  } finally {
    release()
    active.scope.dispose()
  }
}
