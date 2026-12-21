type Work<Completion> = Completion | Promise<Completion>

/** Feed one issued batch back to the engine, preserving its order and interruption point. */
export function applyEffects<Effect, Completion, Publication, Context = undefined>(
  signal: AbortSignal,
  effects: readonly Effect[],
  perform: (effect: Effect, context?: Context) => Work<Completion>,
  apply: (completions: Completion[] | undefined) => Work<Publication>,
  context?: Context,
): Publication | Promise<Publication> {
  if (signal.aborted) return apply(undefined)
  const replies = effects.length === 1 ? [perform(effects[0]!, context)] : effects.map(effect => perform(effect, context))
  if (replies.length === 1 ? !(replies[0] instanceof Promise) : replies.every(reply => !(reply instanceof Promise))) {
    return apply(signal.aborted ? undefined : replies as Completion[])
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
        resolve(apply(signal.aborted ? undefined : completed))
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
