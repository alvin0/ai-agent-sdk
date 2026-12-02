export class ProgramWaits {
  private pending = 0
  private readonly listeners = new Set<(waiting: boolean) => void>()

  readonly subscribe = (listener: (waiting: boolean) => void) => {
    this.listeners.add(listener)
    if (this.pending > 0) listener(true)
    return () => { this.listeners.delete(listener) }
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
    for (const listener of this.listeners) listener(waiting)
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
