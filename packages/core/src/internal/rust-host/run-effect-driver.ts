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

function immediate<T>(replies: Work<T>[]) {
  return replies.length === 1 ? !(replies[0] instanceof Promise) : replies.every(reply => !(reply instanceof Promise))
}

/** Feed one issued batch back to the engine, preserving its order and interruption point. */
export function applyEffects<Effect, Completion, Publication, Context = undefined>(
  signal: AbortSignal,
  effects: readonly Effect[],
  perform: Perform<Effect, Completion, Context>,
  apply: Receiver<Completion, Publication, Context>,
  context?: Context,
  reactions?: Reactions<Effect, Completion, Publication, Context>,
): Publication | Promise<Publication> {
  if (signal.aborted) {
    const settled = perform.linger?.(effects)
    if (settled) return settled.then(() => deliver(apply, undefined, context))
    return deliver(apply, undefined, context)
  }
  const replies = performAll(effects, perform, context)
  if (immediate(replies)) {
    const settled = signal.aborted ? perform.linger?.(effects, replies) : undefined
    if (settled) return settled.then(() => deliver(apply, null, context))
    return deliver(apply, signal.aborted ? null : replies as Completion[], context)
  }
  const waiter = reactions ?? new Reactions<Effect, Completion, Publication, Context>()
  return waiter.wait({ signal, effects, perform, apply, context, replies })
}

interface Batch<E, T, R, C> {
  signal: AbortSignal
  effects: readonly E[]
  perform: Perform<E, T, C>
  apply: Receiver<T, R, C>
  context: C | undefined
  replies: Work<T>[]
}

// A serial run reuses its promise handlers. An interrupted operation can still
// settle later, so retire its handlers when the signal fires.
export class Reactions<E, T, R, C> {
  private current: Batch<E, T, R, C> | undefined
  private resolve!: (value: Work<R>) => void
  private reject!: (error: unknown) => void
  private retired = false

  wait(batch: Batch<E, T, R, C>): Promise<R> {
    if (this.current || this.retired) return new Reactions<E, T, R, C>().wait(batch)
    this.current = batch
    return new Promise<R>(this.start)
  }
  private start = (resolve: (value: Work<R>) => void, reject: (error: unknown) => void) => {
    this.resolve = resolve
    this.reject = reject
    const { signal, replies } = this.current!
    signal.addEventListener("abort", this.abort, { once: true })
    const first = replies[0]
    if (replies.length === 1 && first instanceof Promise) void first.then(this.one, this.fail)
    else void Promise.all(replies).then(this.send, this.fail)
    if (signal.aborted) this.abort()
  }
  private claim() {
    const batch = this.current
    if (!batch) return
    this.current = undefined
    batch.signal.removeEventListener("abort", this.abort)
    return batch
  }
  private one = (reply: T) => this.send([reply])
  private send = (completed?: T[]) => {
    const batch = this.claim()
    if (!batch) return
    const { resolve, reject } = this
    try {
      resolve(deliver(batch.apply, batch.signal.aborted ? null : completed, batch.context))
    } catch (error) { reject(error) }
  }
  private fail = (error: unknown) => { if (this.claim()) this.reject(error) }
  private abort = () => {
    const batch = this.current
    if (!batch) return
    this.retired = true
    const settled = batch.perform.linger?.(batch.effects, batch.replies)
    if (!settled) queueMicrotask(this.send)
    else if (this.claim()) {
      settled.then(() => this.resolve(deliver(batch.apply, null, batch.context))).catch(this.reject)
    }
  }
}
