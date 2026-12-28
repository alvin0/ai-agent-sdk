type Work<Completion> = Completion | Promise<Completion>

/** The answers of a batch, `null` if the signal cut it off, or `undefined` if it never started. */
type Answers<T> = T[] | null | undefined

type Receiver<T, R, C> = ((values: Answers<T>) => Work<R>)
  | { complete(packet: C, values: Answers<T>): Work<R> }

function deliver<T, R, C>(receiver: Receiver<T, R, C>, values: Answers<T>, packet?: C) {
  return typeof receiver === "function" ? receiver(values) : receiver.complete(packet!, values)
}

type Perform<Effect, Completion, Context> = ((effect: Effect, context?: Context) => Work<Completion>) & {
  wave?: (effects: readonly Effect[], context?: Context) => Work<Completion>[]
  /** Without replies the effects did not start. */
  linger?: (effects: readonly Effect[], replies?: readonly unknown[]) => Promise<unknown> | undefined
}

function performAll<E, T, C>(effects: readonly E[], perform: Perform<E, T, C>, context?: C): Work<T>[] {
  if (effects.length === 1) return [perform(effects[0]!, context)]
  return Object.hasOwn(perform, "wave") ? perform.wave!(effects, context)
    : effects.map(effect => perform(effect, context))
}

/** Feed one issued batch back to the engine, preserving its order and interruption point. */
export function applyEffects<Effect, Completion, Publication, Context = undefined>(
  signal: AbortSignal,
  effects: readonly Effect[],
  perform: Perform<Effect, Completion, Context>,
  apply: Receiver<Completion, Publication, Context>,
  context?: Context,
): Publication | Promise<Publication> {
  if (signal.aborted) {
    const settled = perform.linger?.(effects)
    if (settled) return settled.then(() => deliver(apply, undefined, context))
    return deliver(apply, undefined, context)
  }
  const replies = performAll(effects, perform, context)
  if (replies.length === 1 ? !(replies[0] instanceof Promise) : replies.every(reply => !(reply instanceof Promise))) {
    const settled = signal.aborted ? perform.linger?.(effects, replies) : undefined
    if (settled) return settled.then(() => deliver(apply, null, context))
    return deliver(apply, signal.aborted ? null : replies as Completion[], context)
  }
  return new Promise<Publication>((resolve, reject) => {
    let waiting = true
    const claim = () => {
      if (!waiting) return false
      waiting = false
      signal.removeEventListener("abort", abort)
      return true
    }
    const send = (completed?: Completion[]) => {
      if (!claim()) return
      try {
        resolve(deliver(apply, signal.aborted ? null : completed, context))
      } catch (error) {
        reject(error)
      }
    }
    const abort = () => {
      const settled = perform.linger?.(effects, replies)
      if (!settled) queueMicrotask(() => send())
      else if (claim()) settled.then(() => resolve(deliver(apply, null, context))).catch(reject)
    }
    signal.addEventListener("abort", abort, { once: true })
    const fail = (error: unknown) => { if (claim()) reject(error) }
    const first = replies[0]
    if (replies.length === 1 && first instanceof Promise) void first.then(reply => send([reply]), fail)
    else void Promise.all(replies).then(send, fail)
    if (signal.aborted) abort()
  })
}
