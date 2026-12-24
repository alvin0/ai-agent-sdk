type Work<Completion> = Completion | Promise<Completion>

type Receiver<T, R, C> = ((values: T[] | undefined) => Work<R>)
  | { complete(packet: C, values: T[] | undefined): Work<R> }

function deliver<T, R, C>(receiver: Receiver<T, R, C>, values: T[] | undefined, packet?: C) {
  return typeof receiver === "function" ? receiver(values) : receiver.complete(packet!, values)
}

type Perform<Effect, Completion, Context> = ((effect: Effect, context?: Context) => Work<Completion>) & {
  wave?: (effects: readonly Effect[], context?: Context) => Work<Completion>[]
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
  if (signal.aborted) return deliver(apply, undefined, context)
  const replies = performAll(effects, perform, context)
  if (replies.length === 1 ? !(replies[0] instanceof Promise) : replies.every(reply => !(reply instanceof Promise))) {
    return deliver(apply, signal.aborted ? undefined : replies as Completion[], context)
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
        resolve(deliver(apply, signal.aborted ? undefined : completed, context))
      } catch (error) {
        reject(error)
      }
    }
    const abort = () => queueMicrotask(() => send())
    signal.addEventListener("abort", abort, { once: true })
    const fail = (error: unknown) => { if (claim()) reject(error) }
    const first = replies[0]
    if (replies.length === 1 && first instanceof Promise) void first.then(reply => send([reply]), fail)
    else void Promise.all(replies).then(send, fail)
    if (signal.aborted) abort()
  })
}
