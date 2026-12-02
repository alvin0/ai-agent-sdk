function notifyListener(listener: (waiting: boolean) => void, waiting: boolean): void {
  try { listener(waiting) } catch { /* Observers do not own the waiter. */ }
}

export class ProgramWaits {
  private pending = 0
  private readonly listeners = new Set<(waiting: boolean) => void>()

  readonly subscribe = (listener: (waiting: boolean) => void) => {
    this.listeners.add(listener)
    if (this.pending > 0) notifyListener(listener, true)
    return () => { this.listeners.delete(listener) }
  }

  static trackActivity(activity: ((person: boolean, active: boolean) => void) | undefined,
    direct: boolean, waits?: ProgramWaits): () => void {
    let person = direct
    activity?.(person, true)
    const unsubscribe = waits?.subscribe(waiting => {
      const next = direct || waiting
      if (next === person) return
      activity?.(person, false)
      person = next
      activity?.(person, true)
    })
    return () => { unsubscribe?.(); activity?.(person, false) }
  }

  // Both the scheduler and the tool body charge active time to their own deadline.
  // Only child human waits stop these clocks. Caller cancellation stays live.
  timer(remaining: number, expire: () => void): () => void {
    let started = performance.now()
    let timer = setTimeout(expire, remaining)
    const unsubscribe = this.subscribe(waiting => {
      if (waiting) {
        clearTimeout(timer)
        remaining -= performance.now() - started
        if (remaining <= 0) expire()
      } else if (remaining > 0) {
        started = performance.now()
        timer = setTimeout(expire, Math.ceil(remaining))
      }
    })
    return () => { clearTimeout(timer); unsubscribe() }
  }

  start(): () => void {
    if (++this.pending === 1) this.notify(true)
    let active = true
    return () => {
      if (!active) return
      active = false
      if (--this.pending === 0) this.notify(false)
    }
  }

  private notify(waiting: boolean): void {
    for (const listener of this.listeners) notifyListener(listener, waiting)
  }
}

const children = new WeakMap<object, ProgramWaits>()

export function attachChildWaits(call: object, waits: ProgramWaits): void {
  children.set(call, waits)
}

export function bindChildWaits(call: object, context: object): void {
  const waits = children.get(call)
  if (waits) children.set(context, waits)
}

export function startChildWait(context: object): (() => void) | undefined {
  return children.get(context)?.start()
}
