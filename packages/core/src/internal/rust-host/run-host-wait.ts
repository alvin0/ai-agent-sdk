/** Combine an in-flight host call with signal and deadline subscriptions.
 * A caller that needs settlement irrespective of outcome passes a settled
 * promise. Other callers retain exactly the original rejection value. */
export function waitForHost(
  work: Promise<unknown>, signal?: AbortSignal, timeoutMs?: number, expired?: Error, ignoreRejection = false,
): Promise<void> {
  signal?.throwIfAborted()
  if (signal === undefined && timeoutMs === undefined) return work.then(() => undefined, ignoreRejection ? () => {}
    : undefined)
  return new Promise<void>((resolve, reject) => {
    const cleanup = () => {
      if (timer !== undefined) clearTimeout(timer)
      signal?.removeEventListener("abort", abort)
    }
    const finish = () => { cleanup(); resolve() }
    const fail = (reason: unknown) => { cleanup(); reject(reason) }
    const abort = () => fail(signal?.reason)
    const timer = timeoutMs === undefined ? undefined : setTimeout(expired === undefined ? finish : () => fail(expired),
      timeoutMs)
    signal?.addEventListener("abort", abort, { once: true })
    void work.then(finish, ignoreRejection ? finish : fail)
  })
}

const settlementLimit = new Error("settlement deadline")
export function settlesWithin(work: Promise<unknown>, ms: number) {
  return waitForHost(work, undefined, ms, settlementLimit, true).then(() => true, () => false)
}

// Team deliveries are ordered. Only a real pending capability suspends a batch.
export const stopSteps = Symbol("completed delivery")
export function executeSteps<K>(
  batch: { steps: readonly K[] }, perform: (effect: K) => void | Promise<void | typeof stopSteps>,
): void | Promise<void> {
  const effects = batch.steps.values()
  for (const effect of effects) {
    const pending = perform(effect)
    if (pending) return resume(pending)
  }
  async function resume(pending: Promise<void | typeof stopSteps>) {
    if (await pending === stopSteps) return
    for (const effect of effects) {
      const next = perform(effect)
      if (next && await next === stopSteps) return
    }
  }
}
