import { getPersistentRustRuntime, rustRuntimeBackend, type MemoryCapacity } from '../../internal/rust-runtime/index.ts'

export const MEMORY_ITEM_TOO_LARGE = -2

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
  const capacity = new binding(limits.maxItems, limits.maxItemChars, limits.maxStoredChars)
  return rustRuntimeBackend() === 'native' ? new NativeCapacity(capacity) : new BoundCapacity(capacity)
}

export function assertMemoryCapacity(
  planned: number, id: string, limits: MemoryLimits, restoring: boolean,
): void {
  if (planned >= 0) return
  switch (planned) {
    case -1: throw new TypeError(`duplicate agent memory id '${id}'`)
    case MEMORY_ITEM_TOO_LARGE: throw new RangeError(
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
    if (chars > this.limits.maxItemChars) return MEMORY_ITEM_TOO_LARGE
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
  protected readonly binding: MemoryCapacity
  protected next: number | undefined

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

const describeFunction = Function.prototype.toString
const applyFunction = Reflect.apply

class NativeCapacity extends BoundCapacity {
  private checkedWidth: number | undefined
  private checkedTotal = 0
  private observedCheck: MemoryCapacity['check'] | undefined
  private nativeCheck: boolean | undefined
  private observedCommit: MemoryCapacity['commit'] | undefined
  private nativeCommit = false

  override check(existingChars: number, chars: number): number {
    const check = this.binding.check
    if (check !== this.observedCheck) {
      this.checkedWidth = undefined
      this.observedCheck = check
      this.nativeCheck = undefined
    }
    if (this.checkedWidth !== undefined && chars === existingChars && chars === this.checkedWidth) {
      return this.checkedTotal
    }
    const planned = applyFunction(check, this.binding, [existingChars, chars, false])
    if (planned >= 0 && existingChars === chars && chars >= 0 && this.canReuseCheck(check)) {
      // Rust already admitted this width against the unchanged stored total.
      this.checkedWidth = chars
      this.checkedTotal = planned
    }
    return planned
  }

  private canReuseCheck(check: MemoryCapacity['check']): boolean {
    return this.nativeCheck ??= describeFunction.call(check) === 'function check() { [native code] }'
  }

  override commit(existing: boolean, resultingChars: number, id: string | number): void {
    if (!existing || resultingChars !== this.checkedTotal || typeof id !== 'string') {
      this.checkedWidth = undefined
      try { super.commit(existing, resultingChars, id) } finally { this.checkedWidth = undefined }
      return
    }
    const commit = this.binding.commit
    if (commit !== this.observedCommit) {
      this.observedCommit = commit
      this.nativeCommit = describeFunction.call(commit) === 'function commit() { [native code] }'
    }
    const native = this.nativeCommit
    if (!native) this.checkedWidth = undefined
    try {
      this.next = native
        ? commit.call(this.binding, existing, resultingChars, id)
        : applyFunction(commit, this.binding, [existing, resultingChars, id])
    } finally {
      if (!native || resultingChars !== this.checkedTotal) this.checkedWidth = undefined
    }
  }

  override restore(existingChars: number, chars: number, id: string): number {
    this.checkedWidth = undefined
    try { return super.restore(existingChars, chars, id) } finally { this.checkedWidth = undefined }
  }

  override forget(chars: number): void {
    this.checkedWidth = undefined
    try { super.forget(chars) } finally { this.checkedWidth = undefined }
  }
}

export function memoryIdSuccessor(id: string): number | undefined {
  const suffix = /^memory-(\d+)$/.exec(id)?.[1]
  if (suffix === undefined) return undefined
  const numeric = Number(suffix)
  return Number.isSafeInteger(numeric) && numeric >= 1 && numeric < Number.MAX_SAFE_INTEGER
    ? numeric + 1
    : undefined
}
