import { getPersistentRustRuntime, type MemoryCapacity } from '../../internal/rust-runtime/index.ts'

export type MemoryLimits = {
  readonly maxItems: number
  readonly maxItemChars: number
  readonly maxStoredChars: number
}

type Capacity = {
  nextId(): number
  check(existingChars: number, chars: number): number
  commit(existing: boolean, resultingChars: number, id: string | number): void
  restore(existingChars: number, chars: number, id: string): number
  forget(chars: number): void
}

export function createMemoryCapacity(limits: MemoryLimits): Capacity {
  const binding = getPersistentRustRuntime()?.MemoryCapacity
  if (binding === undefined) return new CompatibleCapacity(limits)
  return new BoundCapacity(new binding(limits.maxItems, limits.maxItemChars, limits.maxStoredChars))
}

export function assertMemoryCapacity(
  planned: number, id: string, limits: MemoryLimits, restoring: boolean,
): void {
  if (planned >= 0) return
  switch (planned) {
    case -1: throw new TypeError(`duplicate agent memory id '${id}'`)
    case -2: throw new RangeError(
      `agent memory item '${id}' exceeds the ${limits.maxItemChars}-character limit`,
    )
    case -3: throw new RangeError(`agent memory reached its ${limits.maxItems}-item limit`)
    case -4: throw new RangeError(restoring
      ? `agent memory snapshot exceeds the ${limits.maxStoredChars}-character limit`
      : `agent memory reached its ${limits.maxStoredChars}-character limit`)
    default: throw new Error('invalid memory capacity response')
  }
}

class CompatibleCapacity implements Capacity {
  private readonly limits: MemoryLimits
  private next = 1
  private items = 0
  private storedChars = 0

  constructor(limits: MemoryLimits) { this.limits = limits }

  nextId(): number { return this.next }

  check(existingChars: number, chars: number): number {
    if (chars > this.limits.maxItemChars) return -2
    if (existingChars < 0 && this.items >= this.limits.maxItems) return -3
    const planned = this.storedChars - Math.max(0, existingChars) + chars
    return planned > this.limits.maxStoredChars ? -4 : planned
  }

  commit(existing: boolean, resultingChars: number, id: string | number): void {
    if (!existing) this.items++
    this.storedChars = resultingChars
    const successor = typeof id === 'string' ? memoryIdSuccessor(id) : id + 1
    if (successor !== undefined && Number.isSafeInteger(successor)) this.next = Math.max(this.next, successor)
  }

  restore(existingChars: number, chars: number, id: string): number {
    if (existingChars >= 0) return -1
    const planned = this.check(existingChars, chars)
    if (planned < 0) return planned
    this.commit(false, planned, id)
    return this.next
  }

  forget(chars: number): void {
    this.items--
    this.storedChars -= chars
  }
}

class BoundCapacity implements Capacity {
  private readonly binding: MemoryCapacity
  private next: number | undefined

  constructor(binding: MemoryCapacity) { this.binding = binding }

  nextId(): number { return this.next ??= this.binding.nextId() }

  check(existingChars: number, chars: number): number {
    return this.binding.check(existingChars, chars, false)
  }

  commit(existing: boolean, resultingChars: number, id: string | number): void {
    this.next = typeof id === 'string'
      ? this.binding.commit(existing, resultingChars, id)
      : this.binding.commitGenerated(existing, resultingChars, id)
  }

  restore(existingChars: number, chars: number, id: string): number {
    const status = this.binding.restore(existingChars, chars, id)
    if (status > 0) this.next = status
    return status
  }

  forget(chars: number): void { this.binding.forget(chars) }
}

export function memoryIdSuccessor(id: string): number | undefined {
  const suffix = /^memory-(\d+)$/.exec(id)?.[1]
  if (suffix === undefined) return undefined
  const numeric = Number(suffix)
  return Number.isSafeInteger(numeric) && numeric >= 1 && numeric < Number.MAX_SAFE_INTEGER
    ? numeric + 1
    : undefined
}
